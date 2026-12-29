//! A trigger is inert data until the exact workflow has been authorized. Armed
//! listeners belong to that approval and are dropped when it is revoked.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

mod file;
mod webhook;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
    #[default]
    #[serde(deserialize_with = "super::operations::no_fields")]
    Manual,
    Schedule {
        seconds: u32,
    },
    File {
        path: PathBuf,
    },
    Webhook {
        port: u16,
        credential: String,
    },
    #[serde(deserialize_with = "super::operations::no_fields")]
    Shortcut,
}

impl Trigger {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Manual | Self::Shortcut => {}
            Self::Schedule { seconds } => ensure!(
                (10..=31_536_000).contains(seconds),
                "Choose an interval from 10 seconds to 365 days."
            ),
            Self::File { path } => {
                super::operations::validate_path(path.to_str().unwrap_or_default())?;
            }
            Self::Webhook { port, credential } => {
                ensure!(*port >= 1024, "Choose a webhook port from 1024 to 65535.");
                ensure!(
                    (1..=48).contains(&credential.len())
                        && credential
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
                    "Choose a webhook credential reference."
                );
            }
        }
        Ok(())
    }

    pub fn arm(&self, secret: Option<&str>, workspace: &Path) -> Result<Listener> {
        self.validate()?;
        Ok(Listener(match self {
            Self::Manual => Source::Manual,
            Self::Shortcut => Source::Shortcut,
            Self::Schedule { seconds } => Source::Schedule {
                interval: Duration::from_secs(u64::from(*seconds)),
                last: Instant::now(),
            },
            Self::File { path } => Source::File(file::Watch::new(workspace, path)?),
            Self::Webhook { port, .. } => {
                Source::Webhook(webhook::Server::bind(*port, secret.unwrap_or_default())?)
            }
        }))
    }
}

pub struct Listener(Source);

enum Source {
    Manual,
    Shortcut,
    Schedule { interval: Duration, last: Instant },
    File(file::Watch),
    Webhook(webhook::Server),
}

impl Listener {
    pub fn shortcut(&self) -> bool {
        matches!(self.0, Source::Shortcut)
    }

    /// Poll from a worker. Missed intervals coalesce to one event after sleep,
    /// and each listener emits at most one signal per poll. A paused listener
    /// still consumes changes so they cannot replay when the user resumes.
    pub fn poll(&mut self, accept: bool) -> Result<bool> {
        match &mut self.0 {
            Source::Manual | Source::Shortcut => Ok(false),
            Source::Schedule { interval, last } => {
                let now = Instant::now();
                if now.duration_since(*last) < *interval {
                    return Ok(false);
                }
                *last = now;
                Ok(accept)
            }
            Source::File(watch) => Ok(watch.changed()? && accept),
            Source::Webhook(server) => server.poll(accept),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn schedule_skips_missed_intervals_and_drops_paused_signals() {
        for seconds in [0, 9, 31_536_001, u32::MAX] {
            assert!(Trigger::Schedule { seconds }.validate().is_err());
        }
        let mut listener = Trigger::Schedule { seconds: 60 }
            .arm(None, Path::new(""))
            .unwrap();
        for accept in [true, false] {
            let Source::Schedule { last, .. } = &mut listener.0 else {
                unreachable!()
            };
            *last -= Duration::from_secs(180);
            assert_eq!(listener.poll(accept).unwrap(), accept);
            assert!(!listener.poll(true).unwrap());
        }
    }

    #[test]
    fn only_shortcut_responds_to_a_key_and_neither_fires_itself() {
        for trigger in [Trigger::Manual, Trigger::Shortcut] {
            let mut listener = trigger.arm(None, Path::new("")).unwrap();
            assert_eq!(listener.shortcut(), trigger == Trigger::Shortcut);
            assert!(!listener.poll(true).unwrap());
        }
    }

    #[test]
    fn reference_is_serialized_and_literal_secret_fields_rejected() {
        let item = Trigger::Webhook {
            port: 5001,
            credential: "hook_1".into(),
        };
        assert_eq!(
            serde_json::to_value(&item).unwrap(),
            serde_json::json!({"kind":"webhook", "port":5001, "credential":"hook_1"})
        );
        assert!(
            serde_json::from_str::<Trigger>(
                r#"{"kind":"webhook","port":5001,"credential":"hook_1","token":"literal"}"#
            )
            .is_err()
        );
        for kind in ["manual", "shortcut"] {
            let valid = serde_json::json!({"kind":kind});
            assert!(serde_json::from_value::<Trigger>(valid).is_ok());
            let extra = serde_json::json!({"kind":kind, "token":"literal"});
            assert!(serde_json::from_value::<Trigger>(extra).is_err());
        }
        for token in [None, Some("short"), Some("token with spaces")] {
            assert!(item.arm(token, Path::new("")).is_err());
        }
        for (port, credential) in [(80, "hook"), (5020, ""), (5030, "a/b"), (5040, "a b")] {
            assert!(
                Trigger::Webhook {
                    port,
                    credential: credential.into()
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn file_events_follow_a_single_regular_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::create_dir(root.join("inbox")).unwrap();
        let path = root.join("inbox/a.csv");
        let trigger = Trigger::File {
            path: "inbox/a.csv".into(),
        };
        let mut listener = trigger.arm(None, &root).unwrap();
        fs::write(root.join("inbox/b.csv"), "1").unwrap();
        assert!(!listener.poll(true).unwrap());
        fs::write(&path, "1").unwrap();
        assert!(listener.poll(true).unwrap());
        assert!(!listener.poll(true).unwrap());
        fs::write(&path, "more").unwrap();
        assert!(!listener.poll(false).unwrap());
        assert!(!listener.poll(true).unwrap());
        fs::remove_file(&path).unwrap();
        assert!(listener.poll(true).unwrap());
        fs::create_dir(path).unwrap();
        assert!(listener.poll(true).is_err());
        for path in [
            "",
            "../outside",
            "/etc/passwd",
            "C:\\secret",
            ".env",
            "a/../b",
        ] {
            assert!(Trigger::File { path: path.into() }.validate().is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn file_watch_fails_closed_on_link_replacement() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let inbox = root.join("inbox");
        fs::create_dir(&inbox).unwrap();
        fs::write(root.join("outside"), "private").unwrap();
        let mut listener = Trigger::File {
            path: "inbox/a".into(),
        }
        .arm(None, &root)
        .unwrap();
        symlink(root.join("outside"), inbox.join("a")).unwrap();
        assert!(listener.poll(true).is_err());
        fs::remove_file(inbox.join("a")).unwrap();
        fs::hard_link(root.join("outside"), inbox.join("a")).unwrap();
        assert!(listener.poll(true).is_err());
        fs::remove_dir_all(&inbox).unwrap();
        symlink(&root, &inbox).unwrap();
        assert!(listener.poll(true).is_err());
    }
}
