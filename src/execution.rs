//! Local dataflow for custom Function nodes. Ordinary planning nodes contribute
//! to ordering but never supply a value. Only explicit Run starts a worker.
mod lua;
mod worker;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::graph::{Blueprint, Edge, Graph, Node, NodeId};
pub(crate) use worker::{WORKER_ARG, worker_main};

type Values = BTreeMap<String, Value>;
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESULT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum Outcome {
    Done(Values),
    Failed(String),
    Blocked(String),
}

impl Outcome {
    pub(crate) fn output(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Done(values) => values.get(name),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) nodes: HashMap<NodeId, Outcome>,
    pub(crate) first_failure: Option<NodeId>,
    pub(crate) completed: usize,
}

fn literal(raw: &str) -> Result<Value, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("enter a value or connect an output".into());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Null) => {
            Err("null isn’t a Lua value. Use a number, boolean, text or table".into())
        }
        Ok(value) => Ok(value),
        Err(_) if text.starts_with(['[', '{', '"']) => {
            Err("invalid JSON. Check the quotes and brackets".into())
        }
        Err(_) => Ok(Value::String(raw.to_owned())),
    }
}

fn resolve_inputs(
    node: &Node,
    definition: &Blueprint,
    incoming: &[&Edge],
    report: &Report,
) -> Result<Values, Outcome> {
    let mut inputs = Values::new();
    for name in &definition.inputs {
        let value = if let Some(edge) = incoming.iter().find(|e| e.input.as_ref() == Some(name)) {
            let Some(output) = &edge.output else {
                return Err(Outcome::Failed(format!(
                    "“{name}” is wired to a planning node. Connect a LuaJIT output or remove the wire and enter a value."
                )));
            };
            let Some(value) = report
                .nodes
                .get(&edge.from)
                .and_then(|result| result.output(output))
            else {
                return Err(Outcome::Blocked(format!(
                    "“{name}” needs “{output}” from an upstream node that didn’t finish."
                )));
            };
            value.clone()
        } else {
            let text = node.input_values.get(name).map_or("", String::as_str);
            literal(text)
                .map_err(|message| Outcome::Failed(format!("Input “{name}” — {message}.")))?
        };
        inputs.insert(name.clone(), value);
    }
    Ok(inputs)
}

pub(crate) fn run(graph: &Graph, cancel: &AtomicBool) -> anyhow::Result<Report> {
    let dir = aero::private_temp::private_tempdir("aero-run-")?;
    let binary = std::env::current_exe()?;
    run_with(graph, cancel, |node, definition, mut inputs, deadline| {
        if let Some(source) = crate::reading::Source::for_node(graph, node) {
            let feed = source.fetch(cancel).map_err(|e| format!("{e:#}"))?;
            inputs.insert("feed".to_string(), feed);
        }
        worker::invoke(&binary, dir.path(), definition, &inputs, cancel, deadline)
    })
}

fn run_with(
    graph: &Graph,
    cancel: &AtomicBool,
    mut evaluate: impl FnMut(&Node, &Blueprint, Values, Instant) -> Result<Values, String>,
) -> anyhow::Result<Report> {
    let deadline = Instant::now() + RUN_TIMEOUT;
    let mut report = Report::default();
    let nodes: HashMap<_, _> = graph
        .nodes()
        .iter()
        .filter(|n| n.blueprint.is_some())
        .map(|n| (n.id, n))
        .collect();
    let mut incoming: HashMap<NodeId, Vec<&Edge>> = HashMap::new();
    for edge in graph.edges() {
        if edge.input.is_some() {
            incoming.entry(edge.to).or_default().push(edge);
        }
    }
    let mut remaining = MAX_RESULT_BYTES;
    for id in graph.dependency_order()? {
        let Some(node) = nodes.get(&id) else {
            continue;
        };
        let definition = node.blueprint.as_ref().expect("filtered custom nodes");
        anyhow::ensure!(!cancel.load(Ordering::Acquire), "Run cancelled.");
        anyhow::ensure!(
            Instant::now() < deadline,
            "Canvas run exceeded 30 seconds. Try a smaller graph."
        );
        let result = match resolve_inputs(
            node,
            definition,
            incoming.get(&id).map_or(&[], Vec::as_slice),
            &report,
        ) {
            Err(problem) => problem,
            Ok(inputs) => match evaluate(node, definition, inputs, deadline) {
                Ok(values) => {
                    remaining = remaining
                        .checked_sub(serde_json::to_vec(&values)?.len())
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "Canvas output exceeded 4 MiB. Reduce the returned data."
                            )
                        })?;
                    report.completed += 1;
                    Outcome::Done(values)
                }
                Err(message) => Outcome::Failed(message),
            },
        };
        if matches!(result, Outcome::Failed(_)) {
            report.first_failure.get_or_insert(id);
        }
        report.nodes.insert(id, result);
    }
    anyhow::ensure!(!cancel.load(Ordering::Acquire), "Run cancelled.");
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NodeEdit, NodeKind};
    use serde_json::json;

    fn node(graph: &mut Graph, title: &str, inputs: &[(&str, &str)], expr: &str) -> NodeId {
        let id = graph
            .add_node(NodeKind::Function, title, "sample", 0., 0.)
            .unwrap();
        graph
            .edit_node(
                id,
                NodeEdit {
                    blueprint: Some(Some(Blueprint {
                        inputs: inputs.iter().map(|(k, _)| k.to_string()).collect(),
                        outputs: vec!["out".into()],
                        code: format!("return function(input) return {{ out = {expr} }} end"),
                    })),
                    input_values: Some(
                        inputs
                            .iter()
                            .map(|(k, v)| (k.to_string(), v.to_string()))
                            .collect(),
                    ),
                    ..Default::default()
                },
            )
            .unwrap();
        id
    }

    fn evaluate(graph: &Graph) -> Report {
        run_with(graph, &AtomicBool::new(false), |_, bp, inputs, _| {
            lua::evaluate(bp, &inputs)
        })
        .unwrap()
    }

    fn reader_graph() -> (Graph, [NodeId; 3]) {
        let mut graph = Graph::new();
        let ids = crate::reading::templates().map(|(template, values)| {
            let id = graph
                .add_node(
                    NodeKind::Function,
                    template.title,
                    template.description,
                    0.,
                    0.,
                )
                .unwrap();
            graph
                .edit_node(
                    id,
                    NodeEdit {
                        blueprint: Some(Some(template.blueprint)),
                        input_values: Some(values),
                        ..Default::default()
                    },
                )
                .unwrap();
            id
        });
        for (source, pin) in [(ids[0], "news"), (ids[1], "research")] {
            graph
                .connect_ports(source, Some(pin.into()), ids[2], Some(pin.into()))
                .unwrap();
        }
        (graph, ids)
    }

    // Substitute only the fixed feed lookups. Scheduling, named wires, input
    // decoding and all three sandboxed Lua scripts are the real implementation.
    fn run_reader(graph: &Graph, stories: &[(&str, u32)], papers: &[(&str, &str)]) -> Report {
        use crate::reading::Source;
        let news: Vec<_> = stories
            .iter()
            .enumerate()
            .map(|(i, (title, points))| {
                json!({"title":title, "id":i.to_string(), "points":points, "comments":3,
                "url":format!("https://example.org/{i}")})
            })
            .collect();
        let research: Vec<_> = papers
            .iter()
            .enumerate()
            .map(|(i, (title, summary))| {
                json!({"title":title, "summary":summary, "authors":"A. Reader", "category":"cs.SE",
                "url":format!("https://arxiv.org/abs/2612.{i:05}")})
            })
            .collect();
        run_with(graph, &AtomicBool::new(false), |node, bp, mut inputs, _| {
            let feed = match Source::for_node(graph, node) {
                Some(Source::HackerNews) => json!({"date":"2026-12-29", "items":news}),
                Some(Source::Arxiv) => json!({"date":"2026-12-28", "items":research}),
                None => return lua::evaluate(bp, &inputs),
            };
            inputs.insert("feed".into(), feed);
            lua::evaluate(bp, &inputs)
        })
        .unwrap()
    }

    #[test]
    fn daily_reader_ranks_by_distinct_terms_and_allocates_a_full_hour() {
        let (graph, [_, _, plan]) = reader_graph();
        let report = run_reader(
            &graph,
            &[
                ("The new database in Rust", 80),
                ("Compilers", 99),
                ("Storage", 80),
                ("Linux", 70),
                ("Networking", 60),
                ("Omitted", 1),
            ],
            &[
                ("The new study", "The new"),
                ("Survey", "RUST rust Rust"),
                ("Rust", "Tools"),
                ("Rust database", "Tools"),
                ("Database", "Tools"),
                ("Omitted", "Tools"),
            ],
        );
        assert_eq!(report.completed, 3, "{report:?}");
        assert_eq!(report.first_failure, None);
        let Outcome::Done(out) = &report.nodes[&plan] else {
            panic!("{report:?}")
        };
        let result = crate::reading::Plan::from_outputs(out).unwrap();
        assert_eq!(
            result.stories.iter().map(|s| &*s.id).collect::<Vec<_>>(),
            ["1", "0", "2", "3", "4"]
        );
        assert_eq!(
            result.papers.iter().map(|p| &*p.title).collect::<Vec<_>>(),
            [
                "Rust database",
                "Rust",
                "Database",
                "Survey",
                "The new study"
            ]
        );
        let schedule = result.schedule;
        assert_eq!(schedule.day, "2026-12-29");
        assert_eq!(schedule.edition, "2026-12-28");
        assert_eq!(schedule.minutes, 60);
        assert_eq!(schedule.slots.len(), 5);
        assert_eq!(schedule.slots.iter().map(|s| s.minutes).sum::<u32>(), 60);
        assert!(
            schedule
                .slots
                .iter()
                .all(|s| s.minutes > 0 && !s.task.is_empty())
        );

        // Users can edit the example's Lua source. Never surface malformed
        // output or unsafe link schemes in the clickable reading report.
        for (pin, path, bad) in [
            ("schedule", "/minutes", json!(61)),
            ("schedule", "/slots/0/task", json!(" ")),
            ("stories", "/0/url", json!("file:///tmp/article")),
            (
                "papers",
                "/0/url",
                json!("https://arxiv.org.example.org/abs/1"),
            ),
        ] {
            let mut changed = out.clone();
            *changed.get_mut(pin).unwrap().pointer_mut(path).unwrap() = bad;
            assert!(
                crate::reading::Plan::from_outputs(&changed).is_none(),
                "{pin} {path}"
            );
        }
    }

    #[test]
    fn daily_reader_handles_sparse_feeds_and_reports_the_first_failed_node() {
        let (mut graph, [news, papers, plan]) = reader_graph();
        let headlines = [("A compiler", 1)];
        let articles = [("First", "One"), ("Second", "Two")];
        for minutes in [0, 23] {
            graph
                .edit_node(
                    plan,
                    NodeEdit {
                        input_values: Some(BTreeMap::from([(
                            "minutes".into(),
                            minutes.to_string(),
                        )])),
                        ..Default::default()
                    },
                )
                .unwrap();
            let report = run_reader(&graph, &headlines, &articles);
            if minutes == 0 {
                assert_eq!(report.first_failure, Some(plan));
                assert_eq!(report.completed, 2);
                continue;
            }
            let Outcome::Done(out) = &report.nodes[&plan] else {
                panic!("{report:?}")
            };
            let result = crate::reading::Plan::from_outputs(out).unwrap();
            assert_eq!(result.stories.len(), 1);
            assert_eq!(result.papers.len(), 2);
            assert_eq!(result.papers[0].title, "First");
            assert_eq!(result.schedule.minutes, 23);
        }
        // A UTC day can start with no qualifying stories. Preserve the
        // distinction between a JSON array and a fresh, empty Lua object.
        let early = run_reader(&graph, &[], &articles);
        let Outcome::Done(out) = &early.nodes[&plan] else {
            panic!("{early:?}")
        };
        assert_eq!(out["stories"], json!([]));
        assert_eq!(
            early.nodes[&news].output("news").unwrap()["items"],
            json!([])
        );
        let early_plan = crate::reading::Plan::from_outputs(out).unwrap();
        assert!(early_plan.stories.is_empty());
        assert_eq!(early_plan.papers[0].title, "First");
        assert_eq!(early_plan.papers[1].title, "Second");

        let report = run_reader(&graph, &headlines, &[]);
        assert_eq!(report.first_failure, Some(papers));
        assert!(matches!(report.nodes[&news], Outcome::Done(_)));
        assert!(matches!(report.nodes[&papers], Outcome::Failed(_)));
        assert!(matches!(report.nodes[&plan], Outcome::Blocked(_)));
    }

    #[test]
    fn daily_reader_wired_feed_tokens_are_plain_data_and_mask_saved_sources() {
        let (mut graph, [news, papers, _]) = reader_graph();
        assert!(crate::reading::needs_feeds(&graph));
        for id in [news, papers] {
            let token = graph.node(id).unwrap().input_values["feed"].clone();
            let source = node(
                &mut graph,
                "Forward token",
                &[("value", &token)],
                "input.value",
            );
            graph
                .connect_ports(source, Some("out".into()), id, Some("feed".into()))
                .unwrap();
        }
        assert!(!crate::reading::needs_feeds(&graph));
        let report = evaluate(&graph);
        for id in [news, papers] {
            assert!(matches!(report.nodes[&id], Outcome::Failed(_)));
        }
    }

    #[test]
    fn literals_preserve_user_text_and_diagnose_invalid_structures() {
        assert_eq!(literal("  café ✓  ").unwrap(), json!("  café ✓  "));
        assert_eq!(literal("  false ").unwrap(), json!(false));
        assert_eq!(literal(r#""null""#).unwrap(), json!("null"));
        assert_eq!(literal(r#"[{"key":41}]"#).unwrap(), json!([{"key":41}]));
        for (raw, reason) in [
            ("  \u{2009}", "enter a value"),
            (" null\n", "null isn’t a Lua value"),
            ("[", "invalid JSON"),
            ("{", "invalid JSON"),
            ("\"open", "invalid JSON"),
        ] {
            let Err(message) = literal(raw) else {
                panic!("expected a failed input for {raw:?}");
            };
            assert!(message.contains(reason), "{message}");
        }
    }

    #[test]
    fn execution_counts_serialized_bytes_across_successive_workers() {
        let mut graph = Graph::new();
        for _ in 0..65 {
            node(&mut graph, "large output", &[], "1");
        }
        let mut calls = 0;
        let result = run_with(&graph, &AtomicBool::new(false), |_, _, _, _| {
            calls += 1;
            // {"out":""} adds ten bytes. The 64th output reaches exactly 4 MiB.
            Ok(Values::from([(
                "out".to_owned(),
                json!("x".repeat(65536 - 10)),
            )]))
        });
        assert_eq!(calls, 65);
        assert!(result.unwrap_err().to_string().contains("4 MiB"));
    }

    #[test]
    fn ordered_execution_routes_values_to_named_inputs_and_restores_fallbacks() {
        let mut g = Graph::new();
        let sum = node(
            &mut g,
            "sum",
            &[("a", "1"), ("b", "6")],
            "input.a + input.b",
        );
        let double = node(&mut g, "double", &[("x", "2")], "input.x*2");
        let src = node(&mut g, "source", &[], "3");
        g.connect(src, double).unwrap();
        g.connect_ports(double, Some("out".into()), sum, Some("a".into()))
            .unwrap();
        let e = g
            .connect_ports(double, Some("out".into()), sum, Some("b".into()))
            .unwrap();
        let report = evaluate(&g);
        assert_eq!(report.completed, 3);
        assert_eq!(report.nodes[&sum].output("out"), Some(&json!(12)));
        g.disconnect(e).unwrap();
        g.edit_node(
            double,
            NodeEdit {
                input_values: Some(BTreeMap::from([("x".into(), "99".into())])),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(evaluate(&g).nodes[&sum].output("out"), Some(&json!(12)));
        g.disconnect(g.edges()[0].id).unwrap();
        assert_eq!(evaluate(&g).nodes[&sum].output("out"), Some(&json!(204)));
    }

    #[test]
    fn data_is_copied_across_fanout_and_preserves_json_types() {
        let mut g = Graph::new();
        let a = node(
            &mut g,
            "read",
            &[("obj", r#"{"items":[3,4],"enabled":true}"#)],
            "input.obj",
        );
        let b = node(
            &mut g,
            "edit",
            &[("v", "")],
            "(function() input.v.items[1]=9 return input.v end)()",
        );
        let c = node(
            &mut g,
            "check",
            &[("v", ""), ("label", "hello")],
            "input.v.enabled and input.label .. input.v.items[1]",
        );
        g.connect(a, b).unwrap();
        g.connect(a, c).unwrap();
        let report = evaluate(&g);
        assert_eq!(report.completed, 3);
        assert_eq!(report.nodes[&c].output("out"), Some(&json!("hello3")));
        assert_eq!(
            report.nodes[&b].output("out").unwrap()["items"][0],
            json!(9)
        );
    }

    #[test]
    fn failure_blocks_only_consumers_and_never_reads_an_old_literal() {
        let mut g = Graph::new();
        let bad = node(&mut g, "bad", &[("value", "")], "input.value");
        let dependent = node(&mut g, "child", &[("x", "7")], "input.x");
        let other = node(&mut g, "independent", &[("flag", "false")], "input.flag");
        g.connect(bad, dependent).unwrap();
        let report = evaluate(&g);
        assert_eq!(report.first_failure, Some(bad));
        assert!(matches!(report.nodes[&dependent], Outcome::Blocked(_)));
        assert_eq!(report.nodes[&other].output("out"), Some(&json!(false)));
        assert_eq!(report.completed, 1);
        assert!(run_with(&g, &AtomicBool::new(true), |_, _, _, _| panic!("cancelled")).is_err());
    }

    #[test]
    fn plain_planning_nodes_do_not_run_or_masquerade_as_data() {
        let mut g = Graph::new();
        let text = g
            .add_node(
                NodeKind::Function,
                "Plan",
                "return function(input) end",
                0.,
                0.,
            )
            .unwrap();
        let a = node(&mut g, "read", &[("x", "12")], "input.x");
        g.connect(text, a).unwrap();
        let report = evaluate(&g);
        assert_eq!(report.nodes.len(), 1);
        assert!(
            matches!(&report.nodes[&a],Outcome::Failed(reason) if reason.contains("planning node"))
        );
    }
}
