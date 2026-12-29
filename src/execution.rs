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
    run_with(graph, cancel, |definition, inputs, deadline| {
        worker::invoke(&binary, dir.path(), definition, inputs, cancel, deadline)
    })
}

fn run_with(
    graph: &Graph,
    cancel: &AtomicBool,
    mut evaluate: impl FnMut(&Blueprint, &Values, Instant) -> Result<Values, String>,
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
            Ok(inputs) => match evaluate(definition, &inputs, deadline) {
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
        run_with(graph, &AtomicBool::new(false), |bp, inputs, _| {
            lua::evaluate(bp, inputs)
        })
        .unwrap()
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
        assert!(run_with(&g, &AtomicBool::new(true), |_, _, _| panic!("cancelled")).is_err());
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
