//! A small command interface keeps the editable Graph and its file format in Rust.
//! Godot owns the viewport, live drag/ink previews and text fields.
use anyhow::{Context, Result, ensure};
use godot::prelude::*;
use looseleaf_domain::graph::{Graph, ImageId, InkPoint, NodeEdit, NodeId, NodeKind, Stroke};
use serde::{Deserialize, Serialize};
use serde_json::json;

mod ask;
mod automation;
mod editing;
mod library;
mod navigation;
mod run;
use looseleaf_runtime::NodeTemplate;
use std::collections::BTreeMap;
struct LooseleafExtension;
#[gdextension]
unsafe impl ExtensionLibrary for LooseleafExtension {}

#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct LooseleafGraph {
    session: Session,
    run: run::Run,
}

#[godot_api]
impl LooseleafGraph {
    #[func]
    fn image_bytes(&self, image_id: GString) -> PackedByteArray {
        image_id
            .to_string()
            .parse::<ImageId>()
            .ok()
            .and_then(|id| self.session.graph.image(id))
            .map(|image| PackedByteArray::from(image.bytes()))
            .unwrap_or_default()
    }

    #[func]
    fn catalog(&self) -> GString {
        GString::from(&library::catalog())
    }

    #[func]
    fn brief(&self) -> GString {
        let reply = match self.session.graph.compile() {
            Ok(brief) => json!({"text":brief.markdown}),
            Err(e) => json!({"error":e.to_string(),"text":""}),
        };
        GString::from(&reply.to_string())
    }

    #[func]
    fn needs_live(&self) -> bool {
        looseleaf_runtime::reading::needs_feeds(&self.session.graph)
    }

    #[func]
    fn live_sources(&self) -> GString {
        GString::from(&json!(run::live_sources(&self.session.graph)).to_string())
    }

    #[func]
    fn start_live(&mut self) -> GString {
        self.launch(true)
    }

    #[func]
    fn start_run(&mut self) -> GString {
        self.launch(false)
    }

    fn launch(&mut self, live: bool) -> GString {
        match self.run.start(&self.session.graph, live) {
            Ok(()) => GString::new(),
            Err(e) => GString::from(&e.to_string()),
        }
    }

    #[func]
    fn poll_run(&mut self) -> GString {
        self.run.poll()
    }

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
    Kit {
        id: String,
    },
    CreateFunction {
        template: NodeTemplate,
        x: f32,
        y: f32,
    },
    Template {
        id: String,
        x: f32,
        y: f32,
    },
    Inputs {
        id: NodeId,
        values: BTreeMap<String, String>,
    },
    Code {
        id: NodeId,
        code: String,
    },
    Wire {
        from: NodeId,
        to: NodeId,
        output: Option<String>,
        input: Option<String>,
    },
    Disconnect {
        id: NodeId,
    },
    Duplicate {
        id: NodeId,
    },
    Attach {
        id: NodeId,
        path: String,
    },
    Detach {
        id: NodeId,
        image_id: ImageId,
    },
    Navigation {
        action: navigation::Action,
    },
    InsertFunction {
        document: String,
    },
    Copy {
        ids: Vec<NodeId>,
    },
    Paste,
    DuplicateSelection {
        ids: Vec<NodeId>,
    },
    DeleteSelection {
        ids: Vec<NodeId>,
    },
    MoveSelection {
        positions: Vec<(NodeId, f32, f32)>,
    },
    Group {
        ids: Vec<NodeId>,
    },
    Ungroup {
        ids: Vec<NodeId>,
    },
    ToggleFrame {
        id: NodeId,
    },
    Arrange,
    Instruction {
        text: String,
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

struct Session {
    graph: Graph,
    undo: Vec<Graph>,
    redo: Vec<Graph>,
    clipboard: editing::Clipboard,
}

impl Default for Session {
    fn default() -> Self {
        // The desktop Graph::default() includes starter cards.
        Self {
            graph: Graph::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            clipboard: Default::default(),
        }
    }
}

impl Session {
    // The view omits e.g. embedded image bytes. It is
    // deliberately never used to reconstruct the document when saving.
    fn snapshot(&self) -> String {
        #[derive(Serialize)]
        struct View<'a> {
            frames: &'a [looseleaf_domain::graph::Frame],
            bookmarks: &'a [looseleaf_domain::graph::Bookmark],
            instruction: String,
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
            frames: self.graph.frames(),
            bookmarks: self.graph.bookmarks(),
            instruction:self.graph.build_instruction().unwrap_or_default().into(),
            nodes: self
                .graph
                .nodes()
                .iter()
                .map(|n| {
                    let bp = n.blueprint.as_ref();
                    let inputs: BTreeMap<_,_> = bp.into_iter().flat_map(|b| &b.inputs)
                        .map(|k| (k,n.input_values.get(k).map_or("",String::as_str))).collect();
                    json!({
                        "id": n.id, "x": n.x, "y": n.y, "kind": n.kind,
                        "images":n.image_ids, "inputs":inputs,
                        "input_order":bp.map_or(&[][..],|b| b.inputs.as_slice()),
                        "outputs":bp.map_or(&[][..],|b| b.outputs.as_slice()),
                        "code":bp.map_or("",|b| b.code.as_str()),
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
                        "from": e.from, "to": e.to, "id":e.id,
                        "output":e.output.as_deref().unwrap_or(""), "input":e.input.as_deref().unwrap_or(""),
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
            Copy { ids } => self.clipboard.copy(&self.graph, &ids),
            Save { path } => self.graph.save_to_path(path),
            Open { .. } | Demo | New => {
                let graph = match command {
                    Open { path } => Graph::load_from_path(path)?,
                    Demo => demo()?,
                    _ => Graph::new(),
                };
                *self = Self {
                    graph,
                    clipboard: std::mem::take(&mut self.clipboard),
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
                    Navigation { action } => {
                        navigation::apply(&mut next, action)?;
                        if next == self.graph {
                            return Ok(());
                        }
                    }
                    InsertFunction { document } => next = automation::insert(&next, &document)?,
                    Paste => self.clipboard.paste(&mut next)?,
                    DuplicateSelection { ids } => editing::duplicate(&mut next, &ids)?,
                    DeleteSelection { ids } => next.delete_nodes(&ids)?,
                    MoveSelection { positions } => next.move_nodes(&positions)?,
                    Group { ids } => next.group_nodes(&ids)?,
                    Ungroup { ids } => next.ungroup_nodes(&ids)?,
                    ToggleFrame { id } => next.toggle_frame(id)?,
                    Arrange => library::arrange(&mut next)?,
                    Instruction { text } => next.set_build_instruction(Some(text))?,
                    Attach { id, path } => {
                        next.attach_image(id, path)?;
                    }
                    Detach { id, image_id } => next.detach_image(id, image_id)?,
                    Kit { id } => library::kit(&mut next, &id)?,
                    CreateFunction { template, x, y } => {
                        library::place(&mut next, (template, BTreeMap::new()), x, y)?;
                    }
                    Template { id, x, y } => library::template(&mut next, &id, x, y)?,
                    Inputs { id, values } => {
                        let n = next.node(id).context("Missing node")?;
                        ensure!(
                            n.links.is_empty() && n.blueprint.is_some(),
                            "Choose an editable function"
                        );
                        let mut inputs = n.input_values.clone();
                        inputs.extend(values);
                        next.edit_node(
                            id,
                            NodeEdit {
                                input_values: Some(inputs),
                                ..Default::default()
                            },
                        )?;
                    }
                    Code { id, code } => {
                        let n = next.node(id).context("Missing node")?;
                        ensure!(n.links.is_empty(), "Linked nodes are read-only");
                        let mut blueprint = n.blueprint.clone().context("Choose a function")?;
                        blueprint.code = code;
                        let template = NodeTemplate {
                            title: n.title.clone(),
                            description: n.body.clone(),
                            blueprint,
                        };
                        template.check_source()?;
                        next.edit_node(
                            id,
                            NodeEdit {
                                blueprint: Some(Some(template.blueprint)),
                                ..Default::default()
                            },
                        )?;
                    }
                    Wire {
                        from,
                        to,
                        output,
                        input,
                    } => {
                        next.connect_ports(
                            from,
                            output.filter(|s| !s.is_empty()),
                            to,
                            input.filter(|s| !s.is_empty()),
                        )?;
                    }
                    Disconnect { id } => {
                        next.disconnect(id)?;
                    }
                    Duplicate { id } => {
                        let clip = next.copy_nodes(&[id])?;
                        next.paste_nodes(&clip, 36., 48.)?;
                    }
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

    #[test]
    fn all_library_entries_insert_and_undo_without_disturbing_existing_notes() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"demo"}"#)?;
        let original = session.graph.clone();
        let catalog: serde_json::Value = serde_json::from_str(&library::catalog())?;
        for (key, op) in [("kits", "kit"), ("templates", "template")] {
            for entry in catalog[key].as_array().unwrap() {
                session.command(&json!({"op":op,"id":entry["id"],"x":-10,"y":5}).to_string())?;
                session.graph.compile()?;
                assert!(session.graph.node_count() > original.node_count());
                session.command(r#"{"op":"undo"}"#)?;
                assert_eq!(session.graph, original);
            }
        }
        Ok(())
    }

    #[test]
    fn ports_inputs_and_checked_code_round_trip() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"kit","id":"clean-list"}"#)?;
        let e = session.graph.edges()[0].clone();
        session.command(&json!({"op":"disconnect","id":e.id}).to_string())?;
        session.command(
            &json!({"op":"wire","from":e.from,"to":e.to,"output":"items","input":"items"})
                .to_string(),
        )?;
        session
            .command(&json!({"op":"inputs","id":e.from,"values":{"text":"mango"}}).to_string())?;
        let code = "return function(input) return {items={input.text},count=1} end";
        session.command(&json!({"op":"code","id":e.from,"code":code}).to_string())?;
        assert!(
            session
                .command(&json!({"op":"code","id":e.from,"code":"broken"}).to_string())
                .is_err()
        );
        session.command(&json!({"op":"duplicate","id":e.from}).to_string())?;
        let view: serde_json::Value = serde_json::from_str(&session.snapshot())?;
        assert_eq!(view["nodes"][3]["inputs"]["text"], "mango");
        assert_eq!(view["nodes"][3]["code"], code);
        assert_eq!(view["nodes"][3]["outputs"], json!(["items", "count"]));
        assert_eq!(view["edges"][1]["input"], "items");
        Ok(())
    }

    #[test]
    fn image_attachments_are_undoable() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"demo"}"#)?;
        let id = session.graph.nodes()[0].id;
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/looseleaf.png");
        session.command(&json!({"op":"attach","id":id,"path":path}).to_string())?;
        let view: serde_json::Value = serde_json::from_str(&session.snapshot())?;
        let image_id = &view["nodes"][0]["images"][0];
        session.command(&json!({"op":"detach","id":id,"image_id":image_id}).to_string())?;
        assert_eq!(session.graph.image_count(), 0);
        session.command(r#"{"op":"undo"}"#)?;
        assert_eq!(session.graph.images()[0].bytes(), std::fs::read(path)?);
        Ok(())
    }

    #[test]
    fn illustrated_notebook_and_feed_disclosures_need_no_network() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"kit","id":"learn-topic"}"#)?;
        assert_eq!(session.graph.nodes().len(), 13);
        assert_eq!(session.graph.strokes().len(), 29);
        assert_eq!(session.graph.edges().len(), 8);
        assert!(run::live_sources(&session.graph).is_empty());
        let id = session.graph.nodes()[0].id;
        session.command(
            &json!({"op":"inputs","id":id,"values":{"mode":"live","topic":"Clouds"}}).to_string(),
        )?;
        let disclosure = run::live_sources(&session.graph);
        assert_eq!(disclosure.len(), 1);
        assert_eq!(disclosure[0]["topic"], "Clouds");
        session.command(r#"{"op":"kit","id":"daily-reading-plan"}"#)?;
        assert_eq!(run::live_sources(&session.graph).len(), 3);
        Ok(())
    }

    #[test]
    fn layout_and_build_instructions_are_undoable() -> Result<()> {
        let mut session = Session::default();
        session.command(r#"{"op":"demo"}"#)?;
        session.command(r#"{"op":"instruction","text":"Keep it brief"}"#)?;
        assert!(session.graph.compile()?.markdown.contains("Keep it brief"));
        let original = session.graph.clone();
        session.command(r#"{"op":"arrange"}"#)?;
        assert_ne!(session.graph.nodes(), original.nodes());
        assert_eq!(session.graph.strokes(), original.strokes());
        session.command(r#"{"op":"undo"}"#)?;
        assert_eq!(session.graph, original);
        session.command(r#"{"op":"undo"}"#)?;
        assert!(session.graph.build_instruction().is_none());
        Ok(())
    }
}
