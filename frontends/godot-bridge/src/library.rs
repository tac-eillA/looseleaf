//! Built-in templates and starter workflows. Placement itself is always offline.
use anyhow::{Context, Result};
use looseleaf_domain::graph::{Blueprint, Graph, NODE_W, Node, NodeEdit, NodeId, NodeKind};
use looseleaf_runtime::reading::starter::{self, Kit, Seed};
use serde_json::{Value, json};

const KITS: [Kit; 4] = [Kit::Learn, Kit::Clean, Kit::Estimate, Kit::Daily];

const BASIC: [(&str, NodeKind, &str); 3] = [
    (
        "basic-note",
        NodeKind::Note,
        "Capture a thought or a reference.",
    ),
    (
        "basic-system",
        NodeKind::System,
        "Set a rule for the whole canvas.",
    ),
    (
        "basic-function",
        NodeKind::Function,
        "Describe a task for the brief.",
    ),
];

// The desktop library presents this example before the workflow templates.
fn function_templates() -> impl Iterator<Item = Seed> {
    let example = looseleaf_runtime::NodeTemplate {
        title: "Clamp value".into(),
        description: "Keep a number between a minimum and maximum. Also report whether it changed."
            .into(),
        blueprint: Blueprint {
            inputs: vec!["value".into(), "minimum".into(), "maximum".into()],
            outputs: vec!["result".into(), "changed".into()],
            code: r#"return function(input)
    local result = math.max(input.minimum, math.min(input.maximum, input.value))
    return { result = result, changed = result ~= input.value }
end"#
                .into(),
        },
    };
    let defaults = [("value", "15"), ("minimum", "1"), ("maximum", "10")]
        .map(|(k, v)| (k.into(), v.into()))
        .into();
    std::iter::once((example, defaults)).chain(starter::catalog())
}

pub fn catalog() -> String {
    let kits = KITS.map(|k| {
        let (id, title, description) = k.label();
        json!({"id":id, "title":title, "description":description})
    });
    let mut items:Vec<Value> = BASIC.into_iter().map(|(id,kind,description)|
        json!({"id":id, "title":kind.label(), "description":description})
    ).collect();
    items.extend(
        function_templates()
            .map(|(t, _)| json!({"id":t.title, "title":t.title, "description":t.description})),
    );
    json!({"kits":kits, "templates":items}).to_string()
}

pub(super) fn place(graph: &mut Graph, (template, inputs): Seed, x: f32, y: f32) -> Result<NodeId> {
    template.check_source()?;
    let id = graph.add_node(
        NodeKind::Function,
        template.title,
        template.description,
        x,
        y,
    )?;
    graph.edit_node(
        id,
        NodeEdit {
            blueprint: Some(Some(template.blueprint)),
            input_values: Some(inputs),
            ..Default::default()
        },
    )?;
    Ok(id)
}

pub fn template(graph: &mut Graph, id: &str, x: f32, y: f32) -> Result<()> {
    if let Some((_, kind, description)) = BASIC.into_iter().find(|(key, _, _)| *key == id) {
        graph.add_node(kind, kind.label(), description, x, y)?;
        return Ok(());
    }
    let seed = function_templates()
        .find(|(t, _)| t.title == id)
        .context("Unknown template")?;
    place(graph, seed, x, y)?;
    Ok(())
}

// Match the Godot renderer's card sizes, including its named pin rows.
fn function_height(bp: &Blueprint) -> f32 {
    118. + 30. * bp.inputs.len().max(bp.outputs.len()) as f32
}

fn height(node: &Node) -> f32 {
    match &node.blueprint {
        Some(bp) => function_height(bp),
        None if node.kind == NodeKind::Note => 128.,
        None if node.kind == NodeKind::System => 108.,
        None => 118.,
    }
}

pub fn kit(graph: &mut Graph, id: &str) -> Result<()> {
    let kit = KITS
        .into_iter()
        .find(|k| k.label().0 == id)
        .context("Unknown workflow")?;
    let top = graph
        .nodes()
        .iter()
        .map(|n| n.y + height(n) + 64.)
        .chain(
            graph
                .strokes()
                .iter()
                .flat_map(|s| s.points.iter().map(|p| p.y + 80.)),
        )
        .fold(0., f32::max);
    let left = graph
        .nodes()
        .iter()
        .map(|n| n.x)
        .reduce(f32::min)
        .unwrap_or_default();
    *graph = looseleaf_runtime::reading::placement::place(
        graph,
        kit,
        |_| Ok((left, top)),
        NODE_W,
        function_height,
    )?;
    Ok(())
}

/// Arrange connected cards in dependency order. Unwired notes form a compact
/// grid underneath. Keep ink fixed in world coordinates.
pub fn arrange(graph: &mut Graph) -> Result<()> {
    use std::collections::{HashMap, HashSet};
    anyhow::ensure!(
        graph.node_count() >= 2,
        "Add at least two cards to arrange."
    );
    anyhow::ensure!(
        graph.frames().is_empty(),
        "Use the desktop editor to arrange grouped cards."
    );
    let mut successors = HashMap::<_, Vec<_>>::new();
    let mut wired = HashSet::new();
    for edge in graph.edges() {
        successors.entry(edge.from).or_default().push(edge.to);
        wired.extend([edge.from, edge.to]);
    }
    let mut depth = HashMap::new();
    for id in graph.dependency_order()? {
        let level = depth.get(&id).copied().unwrap_or(0usize);
        for &next in successors.get(&id).into_iter().flatten() {
            let d = depth.entry(next).or_insert(0);
            *d = (*d).max(level + 1);
        }
    }
    let left = graph.nodes().iter().map(|n| n.x).reduce(f32::min).unwrap();
    let top = graph.nodes().iter().map(|n| n.y).reduce(f32::min).unwrap();
    let mut y = vec![top; graph.node_count()];
    let mut loose = Vec::new();
    let mut positions = Vec::new();
    let step = NODE_W + 104.;
    for node in graph.nodes() {
        if !wired.contains(&node.id) {
            loose.push(node);
            continue;
        }
        let column = depth.get(&node.id).copied().unwrap_or(0);
        positions.push((node.id, left + column as f32 * step, y[column]));
        y[column] += height(node) + 78.;
    }
    let mut bottom = y.into_iter().fold(top, f32::max);
    for row in loose.chunks((loose.len() as f32).sqrt().ceil().max(1.) as usize) {
        let mut tallest = 0f32;
        for (i, node) in row.iter().enumerate() {
            positions.push((node.id, left + i as f32 * step, bottom));
            tallest = tallest.max(height(node));
        }
        bottom += tallest + 78.;
    }
    graph.move_nodes(&positions)
}
