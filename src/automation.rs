//! Local automation is intentionally outside the graph and agent formats.
//! Saving a recipe stores no permission. Only the reviewed snapshot can run.
pub mod flow;
mod operations;
pub mod tray;
pub mod triggers;
pub mod worker;

use crate::lifecycle::{Lifecycle, RunId, Terminal};
use crate::{disk, graph::Graph};
use anyhow::{Context, Result, ensure};
use flow::{Recipe, Review};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use triggers::Trigger;
use zeroize::Zeroizing;

const MAX_RUNS: u32 = 100;
const SESSION_LIMIT: Duration = Duration::from_secs(30 * 24 * 3600);
pub const DATA_FOLDER: &str = "Looseleaf Data";
const LEGACY_DATA_FOLDER: &str = "Aero Data";
pub type Credentials = BTreeMap<String, Zeroizing<String>>;

// Select the folder once for each review. A later change to either folder
// must not redirect a running job to a path that wasn't approved.
pub fn data_folder(workspace: &Path) -> &'static str {
    if workspace
        .join(DATA_FOLDER)
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && workspace
            .join(LEGACY_DATA_FOLDER)
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_dir())
    {
        LEGACY_DATA_FOLDER
    } else {
        DATA_FOLDER
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Saved,
    Armed,
    Running,
    Completed,
    Failed,
    Stopped,
    Expired,
}

impl Status {
    pub fn recovered(self) -> &'static str {
        match self {
            Self::Running => {
                "Interrupted. Check for partial effects before you review and run again."
            }
            Self::Armed => "Previous trigger is off. Review before arming it again.",
            Self::Saved => "Saved locally. No permissions granted.",
            Self::Stopped => "Stopped. Earlier changes may still be present.",
            Self::Failed => "Last job failed. Check its inputs and targets before trying again.",
            Self::Completed => "Last job completed.",
            Self::Expired => "Session limit reached. Review again to renew access.",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub text: String,
    pub status: Status,
}

/// A single writer holds the lock for the open draft and every active job.
/// A crash releases it without authorizing a replay.
pub struct Journal {
    path: PathBuf,
    _lock: std::fs::File,
}

impl Journal {
    pub fn open(path: PathBuf) -> Result<(Arc<Self>, Option<Record>)> {
        let lock = disk::open_private_lock_file(&path.with_extension("lock"))?;
        lock.try_lock()
            .context("Another window has this automation open.")?;
        let record = if let Some(file) = disk::open_private_file_if_exists(&path)? {
            let mut data = Vec::new();
            let max = flow::MAX_TEXT * 6 + 256;
            file.take(max as u64 + 1).read_to_end(&mut data)?;
            ensure!(data.len() <= max);
            let record: Record = serde_json::from_slice(&data)?;
            ensure!(record.text.len() <= flow::MAX_TEXT);
            Some(record)
        } else {
            None
        };
        Ok((Arc::new(Self { path, _lock: lock }), record))
    }

    pub fn save(&self, text: &str, status: Status) -> Result<()> {
        ensure!(text.len() <= flow::MAX_TEXT);
        disk::atomic_write(
            &self.path,
            &serde_json::to_vec(&Record {
                text: text.to_owned(),
                status,
            })?,
        )?;
        Ok(())
    }
}

pub struct Pending {
    pub review: Review,
    recipe: Recipe,
    pub text: String,
    graph: Graph,
    pub directory: PathBuf,
}

impl Pending {
    pub fn prepare(text: String, graph: &Graph, workspace: &Path) -> Result<Self> {
        ensure!(
            disk::canonicalize(workspace)? == workspace,
            "Reopen the workspace at its canonical path."
        );
        let folder = data_folder(workspace);
        let (recipe, review) = Recipe::parse(&text, graph, folder)?;
        let graph = if review.uses_graph {
            graph.clone()
        } else {
            Graph::new()
        };
        Ok(Self {
            review,
            recipe,
            graph,
            text,
            directory: workspace.join(folder),
        })
    }

    pub fn trigger(&self) -> &Trigger {
        &self.recipe.trigger
    }

    pub fn trigger_label(&self) -> String {
        match self.trigger() {
            Trigger::Manual => "Run once".into(),
            Trigger::Schedule { seconds } => format!("Every {seconds} seconds"),
            Trigger::File { path } => {
                format!("On change to {}/{}", self.review.folder, path.display())
            }
            Trigger::Webhook { port, credential } => {
                format!("POST http://127.0.0.1:{port}/looseleaf · bearer {credential}")
            }
            Trigger::Shortcut => "When you press F9 in Looseleaf".into(),
        }
    }

    pub fn initial_input(&self) -> Option<String> {
        self.recipe.initial_input()
    }

    pub fn notifications(&self) -> bool {
        self.recipe.notify
    }

    // No serialization or Clone on this grant. Consume the exact preview.
    pub fn approve(self, journal: Arc<Journal>, credentials: Credentials) -> Result<Job> {
        ensure!(
            credentials.keys().eq(self.review.credentials.iter()),
            "Supply every listed credential."
        );
        for value in credentials.values() {
            ensure!(
                (1..=4096).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic()),
                "Use a token without spaces or non-ASCII characters."
            );
            ensure!(
                !self.text.contains(value.as_str()),
                "Keep credential values out of the recipe."
            );
        }
        if let Trigger::Webhook { credential, .. } = self.trigger() {
            ensure!(
                (16..=256).contains(&credentials[credential].len()),
                "Use a 16–256 character webhook token."
            );
            ensure!(
                !credentials
                    .iter()
                    .any(|(name, token)| name != credential && token == &credentials[credential]),
                "Use a separate token for the webhook."
            );
        }
        let state = Arc::new(Control::default());
        let shared = state.clone();
        let worker = state.lifecycle().worker();
        let id = state.lifecycle().id;
        let shortcut = matches!(self.trigger(), Trigger::Shortcut);
        let manual = matches!(self.trigger(), Trigger::Manual);
        let label = self.trigger_label();
        let thread = std::thread::Builder::new()
            .name("automation".into())
            .spawn(move || {
                let _worker = worker;
                let result = self.serve(&journal, credentials, &shared);
                let status = result.unwrap_or(Status::Failed);
                let durable = journal.save(&self.text, status).is_ok();
                if status == Status::Failed && self.recipe.notify {
                    tray::notify(false);
                }
                shared.update(|report| {
                    report.message = if !durable {
                        "Could not save the job state. Check for partial effects.".into()
                    } else if status == Status::Failed && !report.problem.is_empty() {
                        report.problem.clone()
                    } else {
                        status.recovered().to_string()
                    };
                });
                let terminal = match status {
                    Status::Completed if durable => Terminal::Completed,
                    Status::Expired => Terminal::Expired,
                    Status::Stopped => Terminal::Cancelled,
                    _ => Terminal::Failed,
                };
                shared.lifecycle().finish(id, terminal);
                drop(journal);
            })?;
        Ok(Job {
            id,
            state,
            manual,
            shortcut,
            label,
            thread,
        })
    }

    fn serve(
        &self,
        journal: &Journal,
        mut credentials: Credentials,
        control: &Control,
    ) -> Result<Status> {
        let once = matches!(self.trigger(), Trigger::Manual);
        let key = match self.trigger() {
            Trigger::Webhook { credential, .. } => credentials.remove(credential),
            _ => None,
        };
        journal.save(&self.text, Status::Armed)?;
        if control.stop.load(Ordering::Acquire) {
            return Ok(Status::Stopped);
        }
        let mut listener = self
            .trigger()
            .arm(key.as_ref().map(|s| s.as_str()), &self.directory)
            .inspect_err(|_| {
                control.problem("Could not arm this trigger. Check the folder, file or port.")
            })?;
        drop(key);
        let start = Instant::now();
        let mut next = start;
        let mut runs = 0;
        control.update(|r| {
            r.message = if once {
                "Starting…"
            } else {
                "Armed and waiting."
            }
            .into()
        });
        while !control.stop.load(Ordering::Acquire) {
            if start.elapsed() >= SESSION_LIMIT || runs >= MAX_RUNS {
                return Ok(Status::Expired);
            }
            let accept = !control.paused.load(Ordering::Acquire) && Instant::now() >= next;
            let signal =
                once || listener.poll(accept).inspect_err(|_| {
                    control.problem("Trigger failed. Check the watched file or webhook.")
                })? || (listener.shortcut() && control.fire.swap(false, Ordering::AcqRel));
            if signal && accept && !control.paused.load(Ordering::Acquire) {
                journal.save(&self.text, Status::Running)?;
                runs += 1;
                control.update(|r| {
                    r.message = format!("Running job {runs}…");
                    r.output.clear();
                });
                let result = self
                    .recipe
                    .run(&self.graph, &control.stop, |op, value, deadline| {
                        let secret = op
                            .credential()
                            .map(|name| credentials.get(name).context("Credential unavailable."))
                            .transpose()?;
                        worker::invoke(
                            op,
                            value,
                            secret.map(|s| s.as_str()),
                            &self.directory,
                            &control.stop,
                            deadline,
                        )
                        .inspect_err(|_| {
                            control.problem(&format!(
                                "Failed at {}. Check access, input and limits.",
                                op.scope(self.review.folder)
                            ))
                        })
                    });
                if control.stop.load(Ordering::Acquire) {
                    return Ok(Status::Stopped);
                }
                let value = result.inspect_err(|_| {
                    control.update(|r| {
                        if r.problem.is_empty() {
                            r.problem =
                                "Job failed. Check branch inputs, pointers and time limits.".into();
                        }
                    })
                })?;
                let output = serde_json::to_string(&value)?;
                control.update(|r| {
                    r.problem.clear();
                    r.message = format!("Completed {runs} · waiting for next trigger.");
                    r.output = output;
                });
                if self.recipe.notify {
                    tray::notify(true);
                }
                if once {
                    return Ok(Status::Completed);
                }
                journal.save(&self.text, Status::Armed)?;
                next = Instant::now() + Duration::from_secs(2);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(Status::Stopped)
    }
}

struct Control {
    stop: Arc<AtomicBool>,
    paused: AtomicBool,
    fire: AtomicBool,
    latest: Mutex<Lifecycle<Progress>>,
}

impl Default for Control {
    fn default() -> Self {
        let run = Lifecycle::new(Progress::default());
        Self {
            stop: run.flag(),
            latest: Mutex::new(run),
            paused: AtomicBool::default(),
            fire: AtomicBool::default(),
        }
    }
}

#[derive(Default, Clone)]
pub struct Progress {
    pub message: String,
    pub output: String,
    problem: String,
    changed: bool,
}

impl Control {
    fn lifecycle(&self) -> std::sync::MutexGuard<'_, Lifecycle<Progress>> {
        self.latest.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn update(&self, f: impl FnOnce(&mut Progress)) {
        let mut run = self.lifecycle();
        let id = run.id;
        if let Some(latest) = run.current(id) {
            f(latest);
            latest.changed = true;
        }
    }
    fn problem(&self, message: &str) {
        self.update(|r| r.problem = message.to_string());
    }
}

pub struct Job {
    pub(crate) id: RunId,
    state: Arc<Control>,
    pub manual: bool,
    pub shortcut: bool,
    pub label: String,
    thread: std::thread::JoinHandle<()>,
}

impl Job {
    pub fn paused(&self) -> bool {
        self.state.paused.load(Ordering::Acquire)
    }
    pub fn pause(&self, paused: bool) {
        if !self.manual {
            self.state.paused.store(paused, Ordering::Release);
            self.state.fire.store(false, Ordering::Release);
        }
    }
    pub fn fire(&self) {
        if self.shortcut && !self.paused() {
            self.state.fire.store(true, Ordering::Release);
        }
    }
    pub fn stop(&self) {
        self.state.lifecycle().cancel();
    }
    pub fn finished(&self) -> bool {
        self.thread.is_finished()
    }
    pub fn terminal(&self) -> Option<Terminal> {
        // A panicking worker cannot publish its final progress.
        self.finished().then(|| {
            self.state
                .lifecycle()
                .terminal()
                .unwrap_or(Terminal::Failed)
        })
    }
    pub fn progress(&self) -> Option<Progress> {
        let latest = &mut self.state.lifecycle().progress;
        if !latest.changed {
            return None;
        }
        latest.changed = false;
        Some(latest.clone())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
