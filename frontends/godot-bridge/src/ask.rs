//! Session-only chat. Build requires a fresh preview and consumes it exactly once.
use anyhow::{Result, ensure};
use godot::prelude::*;
use looseleaf_agents::agent::{self, Access, Event, LocalConfig, Model, Request, Source};
use looseleaf_agents::supervision_git::{History, Repository, Review};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc::TryRecvError},
    thread,
    time::Duration,
};

#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct LooseleafAsk {
    run: Option<agent::Run>,
    trusted: Option<Trusted>,
    pending: Option<Request>,
    history: History,
    job: Option<thread::JoinHandle<Result<Value>>>,
    discovery: Option<agent::CancellationHandle>,
}

fn source(provider: &str) -> Result<Source> {
    Ok(match provider {
        "Codex" => Source::Codex,
        "Claude Code" => Source::ClaudeCode,
        "Pi" => Source::Pi,
        "OpenCode" => Source::OpenCode,
        _ => anyhow::bail!("Unknown provider."),
    })
}

fn request(folder: String, provider: &str, model: &str, prompt: String) -> Result<Request> {
    let workspace = PathBuf::from(folder);
    ensure!(
        workspace.is_absolute() && workspace.is_dir(),
        "Choose a trusted workspace folder first."
    );
    let source = source(provider)?;
    let id = model.trim();
    ensure!(
        !id.is_empty()
            && id.len() <= 512
            && !id.starts_with('-')
            && !id.chars().any(|c| c.is_control() || c.is_whitespace()),
        "Enter a valid model ID."
    );
    ensure!(!prompt.trim().is_empty(), "Enter a question.");
    Ok(Request {
        workspace,
        model: Model {
            source,
            id: id.into(),
            label: id.into(),
        },
        prompt,
        images: vec![],
        access: Access::Ask,
        local: LocalConfig {
            base_url: String::new(),
            key_env: String::new(),
        },
    })
}

// Keep the canonical path and reject a replaced directory at authorization.
struct Trusted {
    root: PathBuf,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl Trusted {
    fn select(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute(), "Choose an absolute workspace path.");
        let root = path.canonicalize()?;
        ensure!(
            root.is_dir() && root.to_str().is_some_and(plain),
            "Choose a readable workspace folder."
        );
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            let meta = root.metadata()?;
            (meta.dev(), meta.ino())
        };
        Ok(Self {
            root,
            #[cfg(unix)]
            identity,
        })
    }

    fn check(&self, folder: &str) -> Result<()> {
        let current = Self::select(Path::new(folder))?;
        ensure!(
            current.root == self.root,
            "Workspace changed. Trust the folder again."
        );
        #[cfg(unix)]
        ensure!(
            current.identity == self.identity,
            "Workspace replaced. Trust the folder again."
        );
        Ok(())
    }
}

fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn plain(s: &str) -> bool {
    !s.chars().any(unsafe_char)
}

fn display(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '\n' | '\t') || !unsafe_char(c) {
            out.push(c);
        } else {
            out.extend(c.escape_default());
        }
    }
    out
}

fn build_request(
    trust: &Trusted,
    folder: String,
    provider: &str,
    model: &str,
    prompt: String,
) -> Result<Request> {
    trust.check(&folder)?;
    let mut req = request(folder, provider, model, prompt)?;
    ensure!(
        plain(&req.model.id) && display(&req.prompt) == req.prompt,
        "Remove control or directional formatting characters before approving a Build."
    );
    req.workspace = trust.root.clone();
    req.access = Access::Build;
    Ok(req)
}

fn consume(pending: &mut Option<Request>, current: Result<Request>) -> Result<Request> {
    let frozen = pending
        .take()
        .ok_or_else(|| anyhow::anyhow!("Preview this Build first."))?;
    ensure!(frozen == current?, "Build inputs changed. Preview again.");
    Ok(frozen)
}

fn reply(result: Result<Value>) -> GString {
    GString::from(
        &result
            .unwrap_or_else(|e| json!({"error": e.to_string()}))
            .to_string(),
    )
}

fn review(history: &History, root: &Path, id: &str) -> Result<Arc<Review>> {
    history
        .reviews(root)
        .into_iter()
        .find(|r| r.id.to_string() == id)
        .ok_or_else(|| anyhow::anyhow!("Checkpoint expired. Refresh the review."))
}

// Git can return up to 16 MiB per view. Keep the main-thread JSON parse
// bounded even when a repository contains generated patches.
fn git_text(text: &str) -> String {
    let end = text.floor_char_boundary(text.len().min(256 * 1024));
    let mut shown = display(&text[..end]);
    if end < text.len() {
        shown.push_str("\n… Git preview shortened. Open Git for the complete output.");
    }
    shown
}

fn repository(root: &Path, history: History) -> Value {
    let views = match Repository::inspect(root) {
        Ok(repo) => vec![
            repo.status,
            repo.branches,
            repo.commits,
            repo.unstaged,
            repo.staged,
        ],
        Err(e) => vec![e.to_string()],
    };
    let builds = history
        .reviews(root)
        .iter()
        .map(|r| {
            let files = r
                .changes
                .iter()
                .map(|c| {
                    let kind = if r.originals_only {
                        "Original"
                    } else {
                        c.kind()
                    };
                    format!(
                        "{} · {:?}{}",
                        kind,
                        c.path(),
                        if c.restored() { " · restored" } else { "" }
                    )
                })
                .collect::<Vec<_>>();
            json!({"id":r.id.to_string(),"time":r.time.format("%b %d %H:%M:%S").to_string(),
            "files":files,"warning":r.warning.unwrap_or_default(),"skipped":r.skipped})
        })
        .collect::<Vec<_>>();
    json!({"views":views.iter().map(|s|git_text(s)).collect::<Vec<_>>(),"builds":builds})
}

// Godot autosaves only in user://. Also protect exported graph JSON and
// Looseleaf-managed data even if a parent directory was selected.
fn restorable(path: &Path) -> bool {
    path.to_str().is_some_and(plain)
        && !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        && !path.components().any(|part| {
            matches!(
                part.as_os_str()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .as_str(),
                "looseleaf data" | "aero data" | "godot-drafts" | ".looseleaf"
            )
        })
}

#[godot_api]
impl LooseleafAsk {
    fn trust(&self, folder: &str) -> Result<&Trusted> {
        let trust = self
            .trusted
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Choose a trusted folder first."))?;
        trust.check(folder)?;
        Ok(trust)
    }

    #[func]
    fn trust_folder(&mut self, folder: GString) -> GString {
        self.pending = None;
        reply((|| {
            ensure!(
                self.run.is_none() && self.job.is_none(),
                "Wait for the current task."
            );
            let trusted = Trusted::select(Path::new(&folder.to_string()))?;
            let result = json!({"path":trusted.root});
            self.trusted = Some(trusted);
            Ok(result)
        })())
    }

    fn build(
        &self,
        folder: String,
        provider: GString,
        model: GString,
        prompt: GString,
    ) -> Result<Request> {
        ensure!(
            self.run.is_none() && self.job.is_none(),
            "Wait for the current task."
        );
        build_request(
            self.trusted
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Choose a trusted folder first."))?,
            folder,
            &provider.to_string(),
            &model.to_string(),
            prompt.to_string(),
        )
    }

    #[func]
    fn preview_build(
        &mut self,
        folder: GString,
        provider: GString,
        model: GString,
        prompt: GString,
    ) -> GString {
        self.pending = None;
        reply(
            self.build(folder.to_string(), provider, model, prompt)
                .map(|req| {
                    let result = json!({
                        "folder": req.workspace,
                        "provider": req.model.source.title(),
                        "model": req.model.id,
                        "prompt": req.prompt,
                    });
                    self.pending = Some(req);
                    result
                }),
        )
    }

    #[func]
    fn discard_preview(&mut self) {
        self.pending = None;
    }

    #[func]
    fn authorize_build(
        &mut self,
        folder: GString,
        provider: GString,
        model: GString,
        prompt: GString,
    ) -> GString {
        let current = self.build(folder.to_string(), provider, model, prompt);
        match consume(&mut self.pending, current) {
            Ok(req) => {
                self.run = Some(agent::start_supervised(req, self.history.clone()));
                GString::new()
            }
            Err(e) => GString::from(&e.to_string()),
        }
    }

    #[func]
    fn agent_status(&self) -> GString {
        GString::from(&agent::monitor::safe_log())
    }

    #[func]
    fn file_preview(&self, folder: GString, id: GString, index: i64) -> GString {
        reply((|| {
            let root = &self.trust(&folder.to_string())?.root;
            let r = review(&self.history, root, &id.to_string())?;
            let c = r
                .changes
                .get(index as usize)
                .ok_or_else(|| anyhow::anyhow!("Unknown file."))?;
            Ok(
                json!({"text":display(&format!("{:?}\n{}\n\n{}",c.path(),c.description(),c.preview())),
                "allowed":r.warning.is_none() && !c.restored() && restorable(&root.join(c.path())),
                "action":if c.created() {"Remove added file"} else {"Restore original file"}}),
            )
        })())
    }

    fn launch_job(&mut self, work: impl FnOnce() -> Result<Value> + Send + 'static) -> Result<()> {
        ensure!(
            self.run.is_none() && self.job.is_none(),
            "Wait for the current task."
        );
        self.pending = None;
        self.job = Some(
            thread::Builder::new()
                .name("looseleaf-chat-task".into())
                .spawn(work)?,
        );
        Ok(())
    }

    #[func]
    fn inspect_git(&mut self, folder: GString) -> GString {
        let result = (|| {
            let root = self.trust(&folder.to_string())?.root.clone();
            let history = self.history.clone();
            self.launch_job(move || Ok(repository(&root, history)))
        })();
        result
            .err()
            .map(|e| GString::from(&e.to_string()))
            .unwrap_or_default()
    }

    #[func]
    fn restore_file(
        &mut self,
        folder: GString,
        id: GString,
        index: i64,
        user_data: GString,
        data_dir: GString,
    ) -> GString {
        let result = (|| {
            let root = self.trust(&folder.to_string())?.root.clone();
            let r = review(&self.history, &root, &id.to_string())?;
            let history = self.history.clone();
            let managed = PathBuf::from(user_data.to_string());
            let data = PathBuf::from(data_dir.to_string());
            self.launch_job(move || {
                let change = r
                    .changes
                    .get(index as usize)
                    .ok_or_else(|| anyhow::anyhow!("Unknown file."))?;
                let path = root.join(change.path());
                ensure!(
                    managed.is_absolute()
                        && !path.starts_with(managed.canonicalize()?)
                        && data.is_absolute()
                        && !["looseleaf", "aero"].iter().any(|dir| {
                            let profile = data.join(dir);
                            path.starts_with(profile.canonicalize().unwrap_or(profile))
                        })
                        && restorable(&path),
                    "Managed or ambiguous path. Restore unavailable."
                );
                history.restore(&root, r.id, index as usize)?;
                Ok(json!({"restored":true}))
            })
        })();
        result
            .err()
            .map(|e| GString::from(&e.to_string()))
            .unwrap_or_default()
    }

    #[func]
    fn discover_models(&mut self, provider: GString) -> GString {
        let result = (|| {
            let source = source(&provider.to_string())?;
            let cancel = agent::CancellationHandle::new();
            let token = cancel.clone();
            self.launch_job(move || {
                let config = LocalConfig {
                    base_url: String::new(),
                    key_env: String::new(),
                };
                let models = agent::discover_cancellable(source, &config, &token)?;
                let choices = models
                    .into_iter()
                    .filter(|m| plain(&m.id))
                    .map(|m| json!({"id":m.id,"label":display(&m.label)}))
                    .collect::<Vec<_>>();
                Ok(json!({"models":choices}))
            })?;
            self.discovery = Some(cancel);
            Ok::<_, anyhow::Error>(())
        })();
        result
            .err()
            .map(|e| GString::from(&e.to_string()))
            .unwrap_or_default()
    }

    #[func]
    fn cancel_discovery(&self) {
        if let Some(token) = &self.discovery {
            token.cancel();
        }
    }

    #[func]
    fn poll_job(&mut self) -> GString {
        if !self.job.as_ref().is_some_and(|job| job.is_finished()) {
            return GString::new();
        }
        self.discovery = None;
        reply(
            self.job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| anyhow::bail!("Background task failed.")),
        )
    }

    #[func]
    fn start(
        &mut self,
        folder: GString,
        provider: GString,
        model: GString,
        prompt: GString,
    ) -> GString {
        self.pending = None;
        if self.run.is_some() || self.job.is_some() {
            return "A reply is already in progress.".into();
        }
        let folder = folder.to_string();
        if let Some(trust) = &self.trusted
            && let Err(e) = trust.check(&folder)
        {
            return GString::from(&e.to_string());
        }
        match request(
            folder,
            &provider.to_string(),
            &model.to_string(),
            prompt.to_string(),
        ) {
            Ok(req) => {
                self.run = Some(agent::start(req));
                GString::new()
            }
            Err(err) => GString::from(&err.to_string()),
        }
    }

    #[func]
    fn poll(&mut self) -> GString {
        let Some(run) = &self.run else {
            return GString::new();
        };
        let mut text = String::new();
        let mut status = String::new();
        let mut error = String::new();
        let mut done = false;
        // Batch small deltas while limiting the work done in one frame.
        for _ in 0..128 {
            match run.events.try_recv() {
                Ok(Event::Text(delta)) => text.push_str(&delta),
                Ok(Event::Tool(note) | Event::Status(note)) => status = note,
                Ok(Event::Error(message)) => error = message,
                Ok(Event::Done) => {
                    done = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    error = "Agent disconnected.".into();
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.run = None;
        } else if text.is_empty() && status.is_empty() && error.is_empty() {
            return GString::new();
        }
        GString::from(&json!({"text":text,"status":status,"error":error,"done":done}).to_string())
    }

    #[func]
    fn stop(&mut self) {
        // Run::drop kills the process group and discards any queued deltas.
        self.run = None;
        self.pending = None;
        self.cancel_discovery();
    }

    #[func]
    fn shutdown(&mut self) {
        self.stop();
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
        agent::shutdown_workers_for_exit(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_is_one_use_and_bound_to_the_complete_request() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let trusted = Trusted::select(dir.path())?;
        let path = trusted.root.to_str().unwrap().to_owned();
        let original = build_request(
            &trusted,
            path.clone(),
            "Codex",
            "model",
            "Brief\nTask".into(),
        )?;
        assert_eq!(original.access, Access::Build);
        let mut preview = Some(original.clone());
        assert_eq!(consume(&mut preview, Ok(original.clone()))?, original);
        assert!(consume(&mut preview, Ok(original.clone())).is_err());
        for (provider, model, prompt) in [
            ("Codex", "other", "Brief\nTask"),
            ("Pi", "model", "Brief\nTask"),
            ("Codex", "model", "Task"),
        ] {
            let mut pending = Some(original.clone());
            let changed = build_request(&trusted, path.clone(), provider, model, prompt.into());
            assert!(consume(&mut pending, changed).is_err());
            assert!(pending.is_none());
        }
        assert!(
            build_request(
                &trusted,
                path,
                "Codex",
                "model",
                "hidden\u{202e}direction".into()
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn workspace_identity_and_managed_files_are_guarded() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("trusted");
        std::fs::create_dir(&folder)?;
        let trusted = Trusted::select(&folder)?;
        assert!(trusted.check(dir.path().to_str().unwrap()).is_err());
        #[cfg(unix)]
        {
            std::fs::rename(&folder, dir.path().join("moved"))?;
            std::fs::create_dir(&folder)?;
            assert!(trusted.check(folder.to_str().unwrap()).is_err());
        }
        for path in [
            "graph.JSON",
            "godot-drafts/a",
            "Looseleaf Data/notes",
            "name\nspoof",
        ] {
            assert!(!restorable(Path::new(path)));
        }
        assert!(restorable(Path::new("src/main.rs")));
        Ok(())
    }

    #[test]
    fn git_preview_bounds_utf8_and_escapes_controls() {
        assert_eq!(git_text("a\n\tb\u{202e}"), "a\n\tb\\u{202e}");
        let long = "文".repeat(100_000);
        let preview = git_text(&long);
        assert!(preview.len() < long.len() && preview.contains("shortened"));
    }

    #[test]
    fn cancelled_ask_finishes_without_launching_a_provider() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap().to_owned();
        let req = request(path, "Codex", "model", "question".into()).unwrap();
        // Even a regression in cancellation must fail validation before dispatch.
        dir.close().unwrap();
        let cancel = agent::CancellationHandle::new();
        cancel.cancel();
        let run = agent::start_cancellable(req, &cancel);
        assert_eq!(
            run.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::Done
        );
    }

    #[test]
    fn requires_explicit_directory_and_read_only_access() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap().to_owned();
        for folder in ["", ".", "res://"] {
            assert!(request(folder.into(), "Codex", "model", "question".into()).is_err());
        }
        for provider in ["Codex", "Claude Code", "Pi", "OpenCode"] {
            let req = request(path.clone(), provider, "model", "question".into()).unwrap();
            assert_eq!(req.access, Access::Ask);
            assert!(req.images.is_empty());
        }
        assert!(request(path.clone(), "Codex", "--help", "question".into()).is_err());
        assert!(request(path, "Codex", "model", "  ".into()).is_err());
    }
}
