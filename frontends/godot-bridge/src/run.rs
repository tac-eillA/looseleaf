//! Only an explicit run launches the workflow helper. Keep Godot APIs on the main thread.
use anyhow::{Context, Result, ensure};
use godot::{classes::Engine, prelude::*};
use looseleaf_domain::graph::Graph;
use looseleaf_runtime::{execution, reading};
use serde_json::json;
use std::{
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Match the runtime's predicates exactly. Wired values and edited Lua cannot
/// silently promote a topic to a network request.
pub fn live_sources(graph: &Graph) -> Vec<serde_json::Value> {
    graph
        .nodes()
        .iter()
        .filter_map(|node| {
            let (topic, services) = if let Some(topic) = reading::live_topic(graph, node) {
                (topic, "Wikipedia, Crossref and DataCite")
            } else {
                (
                    "",
                    match reading::Source::for_node(graph, node)? {
                        reading::Source::HackerNews => "Hacker News via Algolia",
                        reading::Source::Arxiv => "arXiv",
                    },
                )
            };
            Some(json!({"title":node.title,"topic":topic,"services":services}))
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Run {
    thread: Option<thread::JoinHandle<Result<String>>>,
    cancel: Arc<AtomicBool>,
}

impl Run {
    pub fn start(&mut self, graph: &Graph, live: bool) -> Result<()> {
        ensure!(self.thread.is_none(), "A workflow is already running.");
        if live {
            ensure!(
                reading::needs_feeds(graph),
                "Choose a live topic or add the Daily reading plan first."
            );
        }
        let mut settings = Engine::singleton()
            .get_singleton("ProjectSettings")
            .context("ProjectSettings unavailable")?;
        let path = settings
            .call(
                "globalize_path",
                &["res://bin/looseleaf-offline".to_variant()],
            )
            .to::<GString>();
        let path = PathBuf::from(path.to_string()).with_extension(std::env::consts::EXE_EXTENSION);
        ensure!(
            path.is_absolute() && path.is_file(),
            "Rebuild the workflow helper with scripts/godot.sh."
        );
        let graph = graph.clone();
        let cancel = self.cancel.clone();
        self.thread = Some(thread::Builder::new().name("looseleaf-run".into()).spawn(
            move || {
                let mut cmd = Command::new(path);
                if live {
                    cmd.arg("--live");
                }
                cmd.env_clear()
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null());
                let data = execution::exchange(
                    cmd,
                    graph.to_json()?.into_bytes(),
                    16 * 1024 * 1024,
                    &cancel,
                    Instant::now() + Duration::from_secs(35),
                )
                .map_err(anyhow::Error::msg)?;
                Ok(String::from_utf8(data)?)
            },
        )?);
        Ok(())
    }

    pub fn poll(&mut self) -> GString {
        let Some(worker) = self.thread.take_if(|h| h.is_finished()) else {
            return GString::new();
        };
        let result = worker
            .join()
            .map_err(|_| anyhow::anyhow!("Run interrupted"))
            .and_then(|r| r);
        match result {
            Ok(s) => GString::from(&s),
            Err(e) => GString::from(&json!({"results":[],"error":e.to_string()}).to_string()),
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if let Some(worker) = self.thread.take() {
            self.cancel.store(true, Ordering::Release);
            let _ = worker.join();
        }
    }
}
