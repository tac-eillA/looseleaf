//! Data-only portable snapshots. Only an explicit approval starts the offline helper.
use super::{LooseleafGraph, run::Run};
use godot::prelude::*;
use looseleaf_domain::disk;
use serde_json::json;
use std::{fs, io::Read, path::Path};

use anyhow::{Result, ensure};
use looseleaf_domain::graph::{Graph, NodeId};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<'a> {
    version: u32,
    name: String,
    description: String,
    #[serde(borrow)]
    graph: &'a RawValue,
    #[serde(default, rename = "info")]
    _info: Option<serde_json::Value>,
}

fn decode(text: &str) -> Result<(Document<'_>, Graph)> {
    ensure!(text.len() <= 16 * 1024 * 1024, "Snapshot exceeds 16 MiB.");
    let doc: Document = serde_json::from_str(text)?;
    ensure!(doc.version == 1, "Unsupported function version.");
    ensure!(
        !doc.name.trim().is_empty()
            && doc.name.len() <= 256
            && !doc.name.chars().any(char::is_control),
        "Enter a single-line name of up to 256 bytes."
    );
    ensure!(
        doc.description.len() <= 16384 && !doc.description.contains('\0'),
        "Description must be plain text up to 16 KiB."
    );
    let graph = Graph::from_json(doc.graph.get())?;
    ensure!(
        graph.node_count() > 0 && graph.strokes().is_empty() && graph.build_instruction().is_none(),
        "Expected cards without ink or build instructions."
    );
    Ok((doc, graph))
}

pub(super) fn insert(graph: &Graph, document: &str) -> Result<Graph> {
    graph.insert_function(&decode(document)?.1)
}

fn capture(
    graph: &Graph,
    name: &str,
    description: &str,
    selection: &[NodeId],
    upstream: bool,
) -> Result<String> {
    let ids = if selection.is_empty() {
        graph.nodes().iter().map(|n| n.id).collect()
    } else if upstream {
        ensure!(
            selection.len() == 1,
            "Select a single endpoint for dependencies."
        );
        graph.function_dependencies(selection[0])?
    } else {
        selection.to_vec()
    };
    let fragment = graph.function_fragment(&ids)?;
    let text =
        json!({"version":1,"name":name.trim(),"description":description.trim(),"graph":fragment})
            .to_string();
    decode(&text)?;
    Ok(text)
}

fn read_document(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= 16 * 1024 * 1024,
        "Choose a regular function file up to 16 MiB."
    );
    let mut text = String::new();
    fs::File::open(path)?
        .take(16 * 1024 * 1024 + 1)
        .read_to_string(&mut text)?;
    decode(&text)?;
    Ok(text)
}

fn reply(result: Result<String>) -> GString {
    GString::from(
        &match result {
            Ok(document) => json!({"document":document}),
            Err(error) => json!({"error":error.to_string()}),
        }
        .to_string(),
    )
}

#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct LooseleafLocal {
    worker: Run,
}

#[godot_api]
impl LooseleafLocal {
    #[func]
    fn capture(
        &self,
        graph: Gd<LooseleafGraph>,
        name: GString,
        description: GString,
        selection: GString,
        upstream: bool,
    ) -> GString {
        reply(
            serde_json::from_str::<Vec<NodeId>>(&selection.to_string())
                .map_err(anyhow::Error::from)
                .and_then(|ids| {
                    capture(
                        &graph.bind().session.graph,
                        &name.to_string(),
                        &description.to_string(),
                        &ids,
                        upstream,
                    )
                }),
        )
    }

    #[func]
    fn read_document(&self, path: GString) -> GString {
        reply(read_document(Path::new(&path.to_string())))
    }

    #[func]
    fn write_document(&self, path: GString, document: GString) -> GString {
        let save = || -> Result<()> {
            let text = document.to_string();
            decode(&text)?;
            disk::atomic_write(Path::new(&path.to_string()), text.as_bytes())?;
            Ok(())
        };
        save()
            .err()
            .map(|e| GString::from(&e.to_string()))
            .unwrap_or_default()
    }

    #[func]
    fn start_offline(&mut self, document: GString) -> GString {
        decode(&document.to_string())
            .and_then(|(_, graph)| self.worker.start(&graph, false))
            .err()
            .map(|e| GString::from(&e.to_string()))
            .unwrap_or_default()
    }

    #[func]
    fn poll(&mut self) -> GString {
        self.worker.poll()
    }

    #[func]
    fn cancel(&mut self) {
        self.worker = Run::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_snapshot_preserves_wires_and_remaps_ids() -> Result<()> {
        let mut graph = Graph::new();
        crate::library::kit(&mut graph, "clean-list")?;
        let order = graph.dependency_order()?;
        let last = &order[order.len() - 1..];
        let pair = capture(&graph, "Pair", "", &order[..2], false)?;
        assert_eq!(decode(&pair)?.1.node_count(), 2);
        let text = capture(&graph, "Clean", "Test", last, true)?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("clean.json");
        disk::atomic_write(&path, text.as_bytes())?;
        let copy = insert(&graph, &read_document(&path)?)?;
        assert_eq!(copy.node_count(), 2 * graph.node_count());
        assert_eq!(copy.edge_count(), 2 * graph.edge_count());
        assert_eq!(
            decode(&capture(&graph, "Single", "", last, false)?)?
                .1
                .node_count(),
            1
        );
        assert!(insert(&graph, &text.replace("\"version\":1", "\"version\":99")).is_err());
        assert!(capture(&graph, " ", "", &[], false).is_err());
        Ok(())
    }
}
