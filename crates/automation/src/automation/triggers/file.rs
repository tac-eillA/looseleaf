//! Watch metadata only, through the same directory capability as file actions.
//! Treat a missing file as a state so creation and removal both signal.
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::super::operations;

#[derive(PartialEq, Eq)]
struct Stamp {
    modified: cap_std::time::SystemTime,
    len: u64,
    #[cfg(unix)]
    inode: u64,
}

pub(super) struct Watch {
    root: PathBuf,
    path: String,
    last: Option<Stamp>,
}

impl Watch {
    pub(super) fn new(workspace: &Path, path: &Path) -> Result<Self> {
        let path = path.to_str().context("Choose a valid file name.")?;
        let last = stamp(workspace, path)?;
        Ok(Self {
            root: workspace.to_owned(),
            path: path.to_owned(),
            last,
        })
    }

    pub(super) fn changed(&mut self) -> Result<bool> {
        let current = stamp(&self.root, &self.path)?;
        let changed = self.last != current;
        self.last = current;
        Ok(changed)
    }
}

fn stamp(root: &Path, path: &str) -> Result<Option<Stamp>> {
    let (dir, name) = operations::file_target(root, path)?;
    let metadata = match dir.symlink_metadata(name) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        result => result.context("Could not inspect watched file.")?,
    };
    ensure!(metadata.is_file(), "Watch a regular file, without links.");
    #[cfg(unix)]
    ensure!(
        cap_std::fs::MetadataExt::nlink(&metadata) == 1,
        "Watch a file without hard links."
    );
    Ok(Some(Stamp {
        modified: metadata.modified()?,
        len: metadata.len(),
        #[cfg(unix)]
        inode: cap_std::fs::MetadataExt::ino(&metadata),
    }))
}
