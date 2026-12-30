//! Reuse the runtime's built-in Lua definitions and sample values. The online
//! Daily Reading Plan is intentionally absent from this offline catalog.
use anyhow::{Context, Result, bail};
use looseleaf_domain::graph::{Graph, NodeEdit, NodeId, NodeKind};
use looseleaf_runtime::reading::starter::{self, Kit, Seed};
use serde_json::{Value, json};

const OFFLINE: [Kit; 3] = [Kit::Clean, Kit::Estimate, Kit::Learn];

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

fn templates() -> Vec<Seed> {
    let mut nodes = starter::catalog();
    if let Some((topic, _)) = nodes.iter_mut().find(|(t, _)| t.title == "Enter topic") {
        topic.description =
            "Run the solar panel example in sample mode. Live research is unavailable here.".into();
    }
    nodes
}

pub fn catalog() -> String {
    let kits = OFFLINE.map(|k| {
        let (id, title, description) = k.label();
        let description = if k == Kit::Learn {
            "Offline · Explore the solar panel example"
        } else {
            description
        };
        json!({"id":id, "title":title, "description":description})
    });
    let mut items:Vec<Value> = BASIC.into_iter().map(|(id,kind,description)|
        json!({"id":id, "title":kind.label(), "description":description})
    ).collect();
    items.extend(
        templates()
            .into_iter()
            .map(|(t, _)| json!({"id":t.title, "title":t.title, "description":t.description})),
    );
    json!({"kits":kits, "templates":items}).to_string()
}

fn place(graph: &mut Graph, (template, inputs): Seed, x: f32, y: f32) -> Result<NodeId> {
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
    let seed = templates()
        .into_iter()
        .find(|(t, _)| t.title == id)
        .context("Unknown template")?;
    place(graph, seed, x, y)?;
    Ok(())
}

pub fn kit(graph: &mut Graph, id: &str) -> Result<()> {
    let kit = OFFLINE
        .into_iter()
        .find(|k| k.label().0 == id)
        .context("Unknown offline workflow")?;
    let mut seeds = match kit {
        Kit::Clean => starter::clean().to_vec(),
        Kit::Estimate => starter::estimate().to_vec(),
        Kit::Learn => {
            let mut nodes = starter::learn();
            nodes[0].0.description = "Explore the solar panel example in sample mode.".into();
            nodes
        }
        Kit::Daily => bail!("Daily reading requires a network connection"),
    };
    let wires: &[(usize, &str, usize, &str)] = match kit {
        Kit::Clean => &[(0, "items", 1, "items"), (1, "unique", 2, "items")],
        Kit::Estimate => &[(0, "count", 1, "words"), (1, "minutes", 2, "left")],
        _ => &[
            (0, "collection", 1, "collection"),
            (0, "collection", 2, "collection"),
            (0, "collection", 3, "collection"),
            (1, "items", 4, "a"),
            (2, "items", 4, "b"),
            (3, "items", 4, "c"),
            (4, "items", 5, "items"),
            (5, "sources", 6, "sources"),
        ],
    };
    let top = graph
        .nodes()
        .iter()
        .map(|n| n.y + 255.)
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
    for &(_, _, to, pin) in wires {
        seeds[to].1.remove(pin);
    }
    let mut ids = Vec::new();
    for (i, seed) in seeds.into_iter().enumerate() {
        let (col, row) = if kit == Kit::Learn {
            [(0, 1), (1, 0), (1, 1), (1, 2), (2, 1), (3, 1), (4, 1)][i]
        } else {
            (i, 0)
        };
        ids.push(place(
            graph,
            seed,
            left + col as f32 * 350.,
            top + row as f32 * 210.,
        )?);
    }
    for &(from, out, to, input) in wires {
        graph.connect_ports(ids[from], Some(out.into()), ids[to], Some(input.into()))?;
    }
    Ok(())
}
