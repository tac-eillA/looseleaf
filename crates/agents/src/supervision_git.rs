//! Bounded session-only checkpoints for approved builds. Keep actual working
//! bytes (including local edits), never a Git reset target. Changes observed
//! during a build can include edits from outside Looseleaf.
mod files;
mod repository;

use anyhow::{Result, anyhow, ensure};
use files::{Identity, Image, Tree};
pub use repository::Repository;
use repository::Stamp;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct History {
    // A cancelled provider may still be reaping children and capturing its
    // final state. Never let a restore or another Build race this work.
    writer: Arc<Mutex<()>>,
    reviews: Arc<Mutex<VecDeque<Arc<Review>>>>,
}

pub struct Review {
    pub id: Uuid,
    pub time: chrono::DateTime<chrono::Local>,
    pub changes: Vec<Change>,
    pub skipped: usize,
    pub originals_only: bool,
    pub warning: Option<&'static str>,
    root: PathBuf,
    identity: Identity,
    stamp: Stamp,
}

pub struct Change {
    path: PathBuf,
    before: Option<Image>,
    after: Option<Image>,
    restored: AtomicBool,
}

impl Change {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn restored(&self) -> bool {
        self.restored.load(Ordering::Acquire)
    }

    pub fn created(&self) -> bool {
        self.before.is_none()
    }

    pub fn kind(&self) -> &'static str {
        match (&self.before, &self.after) {
            (Some(_), None) => "Deleted",
            (None, Some(_)) => "Added",
            _ => "Modified",
        }
    }

    pub fn description(&self) -> String {
        let describe = |image: &Option<Image>| match image {
            None => "absent".to_owned(),
            Some(image) => {
                #[cfg(unix)]
                {
                    use cap_std::fs::PermissionsExt;
                    format!(
                        "{} bytes · {:03o}",
                        image.bytes.len(),
                        image.permissions.mode() & 0o777
                    )
                }
                #[cfg(not(unix))]
                format!("{} bytes", image.bytes.len())
            }
        };
        format!("{}  →  {}", describe(&self.before), describe(&self.after))
    }

    /// Show the exact span of changed text on each side, without running a
    /// diff engine or writing private checkpoint contents to disk.
    pub fn preview(&self) -> String {
        fn text(image: &Option<Image>) -> Option<&str> {
            let bytes = image.as_ref().map_or(&[][..], |i| &i.bytes);
            std::str::from_utf8(bytes)
                .ok()
                .filter(|s| !s.contains('\0'))
        }
        let (Some(before), Some(after)) = (text(&self.before), text(&self.after)) else {
            return "Binary or non-UTF-8 content. No text preview.".into();
        };
        if before == after {
            return "No text difference.".into();
        }
        let common = before
            .bytes()
            .zip(after.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let start = before.as_bytes()[..common]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |n| n + 1);
        let line = 1 + before[..start].bytes().filter(|b| *b == b'\n').count();
        let before = &before[start..];
        let after = &after[start..];
        let same_tail = before
            .bytes()
            .rev()
            .zip(after.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let tail = before.as_bytes()[before.len() - same_tail..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(0, |n| same_tail - n - 1);
        let mut output = format!("From line {line}\n");
        for (sign, block) in [('-', before), ('+', after)] {
            let changed = &block[..block.len() - tail];
            let mut shown = 0;
            for row in changed.split_inclusive('\n') {
                let n = row.floor_char_boundary((16_384 - shown).min(row.len()));
                output.push(sign);
                output.push(' ');
                output.push_str(&row[..n]);
                shown += n + 2;
                if shown >= 16_384 {
                    output.push_str("\n… preview shortened …\n");
                    break;
                }
                if !row.ends_with('\n') {
                    output.push_str("  [no final newline]\n");
                }
            }
        }
        output
    }
}

impl History {
    pub fn reviews(&self, root: &Path) -> Vec<Arc<Review>> {
        self.reviews
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|r| r.root == root)
            .cloned()
            .collect()
    }

    pub(crate) fn around_build(&self, root: &Path, run: impl FnOnce() -> Result<()>) -> Result<()> {
        let _guard = self.writer.try_lock().map_err(|_| {
            anyhow!("Another build or restore is finishing. Review and approve again.")
        })?;
        let time = chrono::Local::now();
        let before = Tree::capture(root)
            .map_err(|e| anyhow!("Build did not start. Checkpoint failed. {e}"))?;
        let stamp = Stamp::read(root);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        let review = Review::compare(root, time, before, stamp);
        {
            let mut reviews = self.reviews.lock().unwrap_or_else(|e| e.into_inner());
            reviews.push_front(Arc::new(review));
            reviews.truncate(3);
        }
        // Do not poison the writer gate if a provider panics.
        drop(_guard);
        // A changed index can limit rollback even when the agent succeeded.
        // Surface this in Review without changing the provider's outcome.
        outcome.unwrap_or_else(|e| std::panic::resume_unwind(e))
    }

    pub fn restore(&self, root: &Path, id: Uuid, index: usize) -> Result<()> {
        let _guard = self
            .writer
            .try_lock()
            .map_err(|_| anyhow!("Wait for the current build or restore to finish."))?;
        let review = self
            .reviews(root)
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| anyhow!("Checkpoint expired or workspace changed."))?;
        let change = review
            .changes
            .get(index)
            .ok_or_else(|| anyhow!("Unknown file."))?;
        ensure!(
            !change.restored() && review.warning.is_none(),
            "Restore unavailable."
        );
        ensure!(
            review.stamp == Stamp::read(root),
            "Git branch, commit or staged files changed. No files were restored."
        );
        files::restore(root, review.identity, change)?;
        change.restored.store(true, Ordering::Release);
        Ok(())
    }
}

impl Review {
    fn compare(
        root: &Path,
        time: chrono::DateTime<chrono::Local>,
        before: Tree,
        stamp: Stamp,
    ) -> Self {
        let mut review = Self {
            id: Uuid::new_v4(),
            time,
            changes: Vec::new(),
            skipped: before.skipped,
            originals_only: false,
            warning: None,
            root: root.to_owned(),
            identity: before.root,
            stamp,
        };
        let Ok(mut after) = Tree::capture(root) else {
            review.originals_only = true;
            review.warning =
                Some("Final scan failed. These are the original files only. Restore is disabled.");
            for (path, image) in before.files {
                if image.is_some() {
                    review.add(path, image, None);
                }
            }
            return review;
        };
        if after.root != before.root {
            review.warning = Some("Workspace replaced during the build. Restore is disabled.");
            return review;
        }
        if review.stamp == Stamp::Unavailable || review.stamp != Stamp::read(root) {
            review.warning =
                Some("Git state changed or could not be verified. Restore is disabled.");
        }
        review.skipped = review.skipped.max(after.skipped);
        for (path, old) in before.files {
            let new = after.files.remove(&path);
            let Some(old) = old else { continue };
            match new {
                Some(Some(new)) if !old.same_contents(&new) => {
                    review.add(path, Some(old), Some(new))
                }
                None => review.add(path, Some(old), None),
                _ => {}
            }
        }
        for (path, new) in after.files {
            if new.is_some() {
                review.add(path, None, new);
            }
        }
        review.changes.sort_by(|a, b| a.path.cmp(&b.path));
        review
    }

    fn add(&mut self, path: PathBuf, before: Option<Image>, after: Option<Image>) {
        self.changes.push(Change {
            path,
            before,
            after,
            restored: AtomicBool::new(false),
        });
    }
}

#[cfg(test)]
mod tests;
