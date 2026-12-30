//! A small command interface keeps the editable Graph and its file format in Rust.
//! Godot owns the viewport, live drag/ink previews and text fields.
use anyhow::{Context, Result, ensure};
use godot::prelude::*;
use looseleaf_domain::graph::{Graph, InkPoint, NodeEdit, NodeId, NodeKind, Stroke};
use serde::{Deserialize, Serialize};
use serde_json::json;

struct LooseleafExtension;
#[gdextension]
unsafe impl ExtensionLibrary for LooseleafExtension {}

#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct LooseleafGraph {
    session: Session,
}

#[godot_api]
impl LooseleafGraph {
    #[func]
    fn snapshot(&self) -> GString {
        GString::from(&self.session.snapshot())
    }

    #[func]
    fn command(&mut self, request: GString) -> GString {
        match self.session.command(&request.to_string()) {
            Ok(()) => GString::new(),
            Err(error) => GString::from(&error.to_string()),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Command {
    Open {
        path: String,
    },
    Save {
        path: String,
    },
    Demo,
    New,
    Undo,
    Redo,
    Move {
        id: NodeId,
        x: f32,
        y: f32,
    },
    Edit {
        id: NodeId,
        title: String,
        body: String,
    },
    Add {
        x: f32,
        y: f32,
        title: String,
        body: String,
    },
    Delete {
        id: NodeId,
    },
    Connect {
        from: NodeId,
        to: NodeId,
    },
    Ink {
        points: Vec<[f32; 3]>,
        color: u32,
        width: f32,
    },
    Erase {
        index: usize,
    },
}

#[derive(Default)]
struct Session {
    graph: Graph,
    undo: Vec<Graph>,
    redo: Vec<Graph>,
}

impl Session {
    // The view omits e.g. embedded images, blueprints and pin values. It is
    // deliberately never used to reconstruct the document when saving.
    fn snapshot(&self) -> String {
        #[derive(Serialize)]
        struct View {
            nodes: Vec<serde_json::Value>,
            edges: Vec<serde_json::Value>,
            strokes: Vec<Ink>,
        }
        #[derive(Serialize)]
        struct Ink {
            points: Vec<[f32; 3]>,
            color: u32,
            width: f32,
        }
        let view = View {
            nodes: self
                .graph
                .nodes()
                .iter()
                .map(|n| {
                    json!({
                        "id": n.id, "x": n.x, "y": n.y, "kind": n.kind,
                        "title": n.title, "body": n.body, "editable": n.links.is_empty(),
                    })
                })
                .collect(),
            edges: self
                .graph
                .edges()
                .iter()
                .map(|e| {
                    json!({
                        "from": e.from, "to": e.to,
                    })
                })
                .collect(),
            strokes: self
                .graph
                .strokes()
                .iter()
                .map(|s| Ink {
                    points: s.points.iter().map(|p| [p.x, p.y, p.pressure]).collect(),
                    color: s.color,
                    width: s.width,
                })
                .collect(),
        };
        serde_json::to_string(&view).expect("graph view contains only JSON values")
    }

    fn command(&mut self, request: &str) -> Result<()> {
        use Command::*;
        let command = serde_json::from_str(request)?;
        match command {
            Save { path } => self.graph.save_to_path(path),
            Open { .. } | Demo | New => {
                let graph = match command {
                    Open { path } => Graph::load_from_path(path)?,
                    Demo => demo()?,
                    _ => Graph::new(),
                };
                *self = Self {
                    graph,
                    ..Self::default()
                };
                Ok(())
            }
            Undo => {
                let prior = self.undo.pop().context("Nothing to undo")?;
                self.redo.push(std::mem::replace(&mut self.graph, prior));
                Ok(())
            }
            Redo => {
                let next = self.redo.pop().context("Nothing to redo")?;
                self.undo.push(std::mem::replace(&mut self.graph, next));
                Ok(())
            }
            change => {
                let mut next = self.graph.clone();
                match change {
                    Move { id, x, y } => next.edit_node(
                        id,
                        NodeEdit {
                            x: Some(x),
                            y: Some(y),
                            ..Default::default()
                        },
                    )?,
                    Edit { id, title, body } => {
                        ensure!(
                            next.node(id).context("Missing node")?.links.is_empty(),
                            "Linked nodes are read-only"
                        );
                        next.edit_node(
                            id,
                            NodeEdit {
                                title: Some(title),
                                body: Some(body),
                                ..Default::default()
                            },
                        )?;
                    }
                    Add { x, y, title, body } => {
                        next.add_node(NodeKind::Note, title, body, x, y)?;
                    }
                    Delete { id } => {
                        next.remove_node(id)?;
                    }
                    Connect { from, to } => {
                        next.connect(from, to)?;
                    }
                    Ink {
                        points,
                        color,
                        width,
                    } => next.add_stroke(Stroke {
                        points: points
                            .into_iter()
                            .map(|[x, y, pressure]| InkPoint { x, y, pressure })
                            .collect(),
                        color,
                        width,
                    })?,
                    Erase { index } => {
                        let mut strokes = next.strokes().to_vec();
                        ensure!(index < strokes.len(), "Missing stroke");
                        strokes.remove(index);
                        next.replace_strokes(strokes)?;
                    }
                    _ => unreachable!(),
                }
                if self.undo.len() >= 50 {
                    self.undo.remove(0);
                }
                self.undo.push(std::mem::replace(&mut self.graph, next));
                self.redo.clear();
                Ok(())
            }
        }
    }
}

fn demo() -> Result<Graph> {
    let mut graph = Graph::new();
    let start = graph.add_node(
        NodeKind::System,
        "A sound walk",
        "Follow the river at dawn. Record a minute at each stop before the city wakes up.",
        0.,
        115.,
    )?;
    let bridge = graph.add_node(
        NodeKind::Note,
        "Under the bridge",
        "Bicycle wheels on steel. Catch the long echo after each rider passes.",
        345.,
        0.,
    )?;
    let water = graph.add_node(
        NodeKind::Note,
        "At the waterline",
        "Reeds brushing the dock. Keep the microphone low and out of the wind.",
        345.,
        230.,
    )?;
    let mix = graph.add_node(
        NodeKind::Function,
        "Mix a minute",
        "Start with the reeds. Fade in the bridge and let the last echo ring out.",
        690.,
        115.,
    )?;
    for id in [bridge, water] {
        graph.connect(start, id)?;
        graph.connect(id, mix)?;
    }
    // A small editable sound wave sketched under the first card.
    graph.add_stroke(Stroke {
        points: [
            0., 1., -2., 8., -7., 4., -4., 14., -24., 20., -10., 7., -4., 10., -17., 13., -5., 3.,
            -2., 1., 0.,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, dy)| InkPoint {
            x: 35. + i as f32 * 9.5,
            y: 329. + dy,
            pressure: 0.8,
        })
        .collect(),
        width: 3.,
        color: 0x9be4c3,
    })?;
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_edit_and_save_preserves_graph_fields_outside_the_view() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source.json");
        let copy = dir.path().join("copy.json");
        let mut original = demo()?;
        original.set_build_instruction(Some("Keep the field recordings".into()))?;
        original.save_to_path(&source)?;
        let mut session = Session::default();
        session.command(&json!({"op": "open", "path": source}).to_string())?;
        let view: serde_json::Value = serde_json::from_str(&session.snapshot())?;
        assert_eq!(view["nodes"][0]["kind"], "system");
        assert_eq!(view["edges"].as_array().unwrap().len(), 4);
        assert_eq!(view["strokes"][0]["points"][0], json!([35.0, 329.0, 0.8]));
        let id = original.nodes()[0].id;
        session.command(
            &json!({"op":"edit","id":id,"title":"A walk","body":"A river."}).to_string(),
        )?;
        session.command(&json!({"op":"save","path":copy}).to_string())?;
        original.edit_node(
            id,
            NodeEdit {
                title: Some("A walk".into()),
                body: Some("A river.".into()),
                ..Default::default()
            },
        )?;
        assert_eq!(Graph::load_from_path(copy)?, original);
        Ok(())
    }

    #[test]
    fn failed_commands_preserve_document_and_redo_branch() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"demo"}"#)?;
        let demo = session.graph.clone();
        let id = demo.nodes()[0].id;
        session.command(&json!({"op":"move","id":id,"x":10,"y":50}).to_string())?;
        session.command(r#"{"op":"undo"}"#)?;
        assert!(session.command(r#"{"op":"erase","index":99}"#).is_err());
        assert!(
            session
                .command(&json!({"op":"connect","from":demo.nodes()[3].id, "to":id}).to_string())
                .is_err()
        );
        assert_eq!(session.graph, demo);
        session.command(r#"{"op":"redo"}"#)?;
        assert_eq!(session.graph.nodes()[0].x, 10.);
        session.command(r#"{"op":"new"}"#)?;
        assert!(session.command(r#"{"op":"undo"}"#).is_err());
        assert!(session.graph.is_empty());
        Ok(())
    }

    #[test]
    fn ink_edit_is_undoable() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"ink","points":[[1,2,0.4],[3,4,0.9]],"color":123,"width":3}"#)?;
        session.command(r#"{"op":"erase","index":0}"#)?;
        assert!(session.graph.strokes().is_empty());
        session.command(r#"{"op":"undo"}"#)?;
        assert_eq!(session.graph.strokes()[0].points[1].pressure, 0.9);
        Ok(())
    }
}
