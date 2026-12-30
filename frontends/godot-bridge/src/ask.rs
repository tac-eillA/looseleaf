//! Ask only. Provider CLIs run on the agents crate's workers, never during setup.
use anyhow::{Result, ensure};
use godot::prelude::*;
use looseleaf_agents::agent::{self, Access, Event, LocalConfig, Model, Request, Source};
use serde_json::json;
use std::{path::PathBuf, sync::mpsc::TryRecvError, time::Duration};

#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct LooseleafAsk {
    run: Option<agent::Run>,
}

fn request(folder: String, provider: &str, model: &str, prompt: String) -> Result<Request> {
    let workspace = PathBuf::from(folder);
    ensure!(
        workspace.is_absolute() && workspace.is_dir(),
        "Choose a trusted workspace folder first."
    );
    let source = match provider {
        "Codex" => Source::Codex,
        "Claude Code" => Source::ClaudeCode,
        "Pi" => Source::Pi,
        "OpenCode" => Source::OpenCode,
        _ => anyhow::bail!("Unknown provider."),
    };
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

#[godot_api]
impl LooseleafAsk {
    #[func]
    fn start(
        &mut self,
        folder: GString,
        provider: GString,
        model: GString,
        prompt: GString,
    ) -> GString {
        if self.run.is_some() {
            return "A reply is already in progress.".into();
        }
        match request(
            folder.to_string(),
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
    }

    #[func]
    fn shutdown(&mut self) {
        self.stop();
        agent::shutdown_workers_for_exit(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
