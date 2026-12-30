//! Bounded, local-only Git queries. No shell, network, index refresh,
//! hooks, fsmonitor, text conversion or external diff drivers.
use crate::agent::{capture, host};
use anyhow::{Result, anyhow, ensure};
use sha2::{Digest as _, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[derive(Default)]
pub struct Repository {
    pub status: String,
    pub branches: String,
    pub commits: String,
    pub unstaged: String,
    pub staged: String,
}

struct Git<'a> {
    root: &'a Path,
    binary: PathBuf,
    filters: Vec<String>,
}

impl<'a> Git<'a> {
    fn new(root: &'a Path) -> Result<Self> {
        let binary = host::resolve_cli("LOOSELEAF_GIT_CLI", "git")
            .map_err(|_| anyhow!("Git was not found. Install Git to inspect the repository."))?;
        #[cfg(windows)]
        ensure!(
            binary
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
            "Use git.exe."
        );
        Ok(Self {
            root,
            binary,
            filters: Vec::new(),
        })
    }

    fn read(&self, args: &[&str]) -> Result<String> {
        let mut cmd = Command::new(&self.binary);
        // Ignore inherited repository selectors, credentials and trace paths.
        cmd.env_clear().current_dir(self.root);
        for key in ["PATH", "SystemRoot", "WINDIR", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .args([
                "--no-pager",
                "--no-replace-objects",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=",
                "-c",
                "color.ui=false",
                "-c",
                "log.showSignature=false",
                "-c",
                "diff.submodule=short",
                "-c",
                "core.quotePath=true",
            ]);
        for filter in &self.filters {
            cmd.arg("-c").arg(format!("{filter}="));
        }
        cmd.args(args);
        capture(cmd, Duration::from_secs(4))
            .map_err(|_| anyhow!("Git could not read this view. Check repository access and size."))
    }

    fn disable_filters(&mut self) -> Result<()> {
        // Even a plain status can run a configured clean or process filter.
        let keys = self.read(&["config", "--null", "--list", "--name-only"])?;
        for key in keys.split_terminator('\0') {
            if key.starts_with("filter.") && (key.ends_with(".clean") || key.ends_with(".process"))
            {
                ensure!(
                    !key.contains(['=', '\n', '\r', '\u{fffd}']) && self.filters.len() < 128,
                    "Unsupported Git filter configuration."
                );
                self.filters.push(key.to_owned());
            }
        }
        Ok(())
    }
}

impl Repository {
    pub fn inspect(root: &Path) -> Result<Self> {
        let mut git = Git::new(root)?;
        ensure!(
            git.read(&["rev-parse", "--is-inside-work-tree"])
                .is_ok_and(|s| s.trim() == "true"),
            "No readable Git worktree here. Build checkpoints also work without Git."
        );
        git.disable_filters()?;
        let view = |args: &[&str]| git.read(args).unwrap_or_else(|err| err.to_string());
        let patch = |cached: bool| {
            let mut args = vec![
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--ignore-submodules=all",
                "--relative",
            ];
            if cached {
                args.push("--cached");
            }
            args.extend(["--", "."]);
            view(&args)
        };
        Ok(Self {
            status: view(&[
                "status",
                "--short",
                "--branch",
                "--no-ahead-behind",
                "--untracked-files=normal",
                "--ignore-submodules=all",
                "--",
                ".",
            ]),
            branches: view(&[
                "for-each-ref",
                "--format=%(HEAD) %(refname:short)  %(objectname:short)",
                "refs/heads",
                "refs/remotes",
            ]),
            commits: if git.read(&["rev-parse", "--verify", "HEAD"]).is_ok() {
                view(&[
                    "log",
                    "-30",
                    "--no-show-signature",
                    "--format=%h  %as  %s",
                    "--",
                    ".",
                ])
            } else {
                "No commits yet.".to_owned()
            },
            unstaged: patch(false),
            staged: patch(true),
        })
    }
}

/// Only permit rollback over the same branch, HEAD and staged paths. Never
/// use Git to restore files, write objects, stash work or alter the index.
#[derive(PartialEq, Eq)]
pub(super) enum Stamp {
    Plain,
    Unavailable,
    Git([u8; 32]),
}

impl Stamp {
    pub(super) fn read(root: &Path) -> Self {
        if !root
            .ancestors()
            .any(|p| p.join(".git").symlink_metadata().is_ok())
        {
            return Self::Plain;
        }
        Self::git(root).unwrap_or(Self::Unavailable)
    }

    fn git(root: &Path) -> Result<Self> {
        let git = Git::new(root)?;
        let branch = git.read(&["symbolic-ref", "-q", "HEAD"]).ok();
        let head = git.read(&["rev-parse", "--verify", "HEAD"]).ok();
        ensure!(head.is_some() || branch.is_some(), "Unknown HEAD.");
        let index = git.read(&["ls-files", "--stage", "--", "."])?;
        let mut digest = Sha256::new();
        for part in [
            branch.as_deref().unwrap_or(""),
            head.as_deref().unwrap_or(""),
            &index,
        ] {
            digest.update(part);
            digest.update([0]);
        }
        Ok(Self::Git(digest.finalize().into()))
    }
}
