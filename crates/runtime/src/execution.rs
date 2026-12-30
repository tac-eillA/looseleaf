//! Local dataflow for custom Function nodes. Ordinary planning nodes contribute
//! to ordering but never supply a value. Only explicit Run starts a worker.
mod lua;
mod worker;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::graph::{Blueprint, Edge, Graph, Node, NodeId};
pub use worker::{WORKER_ARG, exchange, worker_main};

pub type Values = BTreeMap<String, Value>;
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESULT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum Outcome {
    Done(Values),
    Failed(String),
    Blocked(String),
}

impl Outcome {
    pub fn output(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Done(values) => values.get(name),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub nodes: HashMap<NodeId, Outcome>,
    pub first_failure: Option<NodeId>,
    pub completed: usize,
    pub inputs: HashMap<NodeId, Values>,
    pub timings: HashMap<NodeId, Duration>,
    pub elapsed: Duration,
    pub scope: Scope,
    input_bytes: usize,
    output_bytes: usize,
    queue: VecDeque<NodeId>,
}

impl Report {
    pub fn paused_at(&self) -> Option<NodeId> {
        self.queue.front().copied()
    }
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
    variables: &BTreeMap<String, String>,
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
                .or_else(|| {
                    if report.scope == Scope::Node(node.id) {
                        report.inputs.get(&node.id)?.get(name)
                    } else {
                        None
                    }
                })
            else {
                return Err(Outcome::Blocked(format!(
                    "“{name}” needs “{output}” from an upstream node that didn’t finish. Run the branch first."
                )));
            };
            value.clone()
        } else {
            let text = node.input_values.get(name).map_or("", String::as_str);
            let text = match text.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
                Some(key) if !key.is_empty() && !key.contains(['{', '}']) => variables
                    .get(key)
                    .ok_or_else(|| {
                        Outcome::Failed(format!(
                            "Input “{name}” needs a workspace variable. Check the active profile."
                        ))
                    })?
                    .as_str(),
                _ => text,
            };
            literal(text)
                .map_err(|message| Outcome::Failed(format!("Input “{name}” — {message}.")))?
        };
        inputs.insert(name.clone(), value);
    }
    Ok(inputs)
}

/// Execution always needs an explicit user gesture. A branch runs the target
/// and all of its prerequisites. A node uses the last run's upstream values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Canvas,
    Branch(NodeId),
    Node(NodeId),
}

#[derive(Default)]
pub struct Request {
    pub scope: Scope,
    pub previous: Option<Report>,
    pub resume: bool,
    pub step: bool,
    pub breakpoints: HashSet<NodeId>,
    pub variables: BTreeMap<String, String>,
    pub allow_feeds: bool,
}

fn schedule(graph: &Graph, scope: Scope) -> anyhow::Result<VecDeque<NodeId>> {
    if let Scope::Branch(id) | Scope::Node(id) = scope {
        anyhow::ensure!(
            graph.node(id).is_some_and(|node| node.blueprint.is_some()),
            "Choose an executable node."
        );
        if matches!(scope, Scope::Node(_)) {
            return Ok(VecDeque::from([id]));
        }
    }
    let executable: HashSet<_> = graph
        .nodes()
        .iter()
        .filter(|n| n.blueprint.is_some())
        .map(|n| n.id)
        .collect();
    let order = graph.dependency_order()?;
    let mut needed = HashSet::new();
    if let Scope::Branch(target) = scope {
        needed.insert(target);
        let mut parents: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        for edge in graph.edges() {
            parents.entry(edge.to).or_default().push(edge.from);
        }
        for id in order.iter().rev() {
            if needed.contains(id)
                && let Some(ids) = parents.get(id)
            {
                needed.extend(ids);
            }
        }
    }
    Ok(order
        .into_iter()
        .filter(|id| executable.contains(id) && (scope == Scope::Canvas || needed.contains(id)))
        .collect())
}

/// Run an isolated definition without resolving any graph source or variable.
/// Used by explicit proposal and fixture tests only.
pub fn test_blueprint(
    definition: &Blueprint,
    inputs: &Values,
    cancel: &AtomicBool,
) -> anyhow::Result<Values> {
    let dir = looseleaf_domain::private_temp::private_tempdir("looseleaf-test-")?;
    worker::invoke(
        &std::env::current_exe()?,
        dir.path(),
        definition,
        inputs,
        cancel,
        Instant::now() + RUN_TIMEOUT,
    )
    .map_err(anyhow::Error::msg)
}

pub fn test_offline(graph: &Graph, cancel: &AtomicBool) -> anyhow::Result<Report> {
    run(graph, cancel, Request::default())
}

pub fn run(graph: &Graph, cancel: &AtomicBool, request: Request) -> anyhow::Result<Report> {
    run_until(graph, cancel, request, Instant::now() + RUN_TIMEOUT)
}

/// Automation can impose a tighter outer budget without changing the Lua VM.
pub fn run_until(
    graph: &Graph,
    cancel: &AtomicBool,
    request: Request,
    until: Instant,
) -> anyhow::Result<Report> {
    let dir = looseleaf_domain::private_temp::private_tempdir("looseleaf-run-")?;
    let binary = std::env::current_exe()?;
    advance(graph, cancel, request, |_, definition, inputs, deadline| {
        if Instant::now() >= until {
            return Err("Workflow deadline reached.".into());
        }
        worker::invoke(
            &binary,
            dir.path(),
            definition,
            inputs,
            cancel,
            deadline.min(until),
        )
    })
}

#[cfg(test)]
fn run_with(
    graph: &Graph,
    cancel: &AtomicBool,
    mut evaluate: impl FnMut(&Node, &Blueprint, Values, Instant) -> Result<Values, String>,
) -> anyhow::Result<Report> {
    advance(
        graph,
        cancel,
        Request::default(),
        |node, definition, inputs, deadline| evaluate(node, definition, inputs.clone(), deadline),
    )
}

fn advance(
    graph: &Graph,
    cancel: &AtomicBool,
    mut request: Request,
    mut evaluate: impl FnMut(&Node, &Blueprint, &Values, Instant) -> Result<Values, String>,
) -> anyhow::Result<Report> {
    let started = Instant::now();
    let mut report = if request.resume {
        request
            .previous
            .take()
            .filter(|r| r.paused_at().is_some())
            .ok_or_else(|| anyhow::anyhow!("No paused workflow."))?
    } else {
        Report {
            queue: schedule(graph, request.scope)?,
            scope: request.scope,
            ..Report::default()
        }
    };
    // Only active time counts. The output and time budgets survive every pause.
    let deadline = started + RUN_TIMEOUT.saturating_sub(report.elapsed);
    let nodes: HashMap<_, _> = graph.nodes().iter().map(|n| (n.id, n)).collect();
    let mut incoming: HashMap<NodeId, Vec<&Edge>> = HashMap::new();
    for edge in graph.edges() {
        if edge.input.is_some() {
            incoming.entry(edge.to).or_default().push(edge);
        }
    }
    let mut first = true;
    while let Some(&id) = report.queue.front() {
        anyhow::ensure!(!cancel.load(Ordering::Acquire), "Run cancelled.");
        anyhow::ensure!(
            Instant::now() < deadline,
            "Canvas run exceeded 30 seconds. Try a smaller graph."
        );
        // Step always advances exactly one node. Resume skips the breakpoint
        // we already stopped at, including when two breakpoints are adjacent.
        if (!first && request.step)
            || (!matches!(report.scope, Scope::Node(_))
                && !(first && (request.resume || request.step))
                && request.breakpoints.contains(&id))
        {
            break;
        }
        first = false;
        report.queue.pop_front();
        let Some(node) = nodes.get(&id).copied() else {
            anyhow::bail!("The paused node was removed. Start a new run.");
        };
        let Some(definition) = node.blueprint.as_ref() else {
            anyhow::bail!("The paused node is no longer executable. Start a new run.");
        };
        let node_start = Instant::now();
        let prior = request.previous.as_ref().unwrap_or(&report);
        let inputs = resolve_inputs(
            node,
            definition,
            incoming.get(&id).map_or(&[], Vec::as_slice),
            prior,
            &request.variables,
        )
        .and_then(|mut inputs| {
            // Only an explicit literal on the graph can opt into a feed.
            // Substituted variables, wires and offline tests cannot do so.
            if request.allow_feeds
                && let Some(source) = crate::reading::Source::for_node(graph, node)
            {
                let feed = source
                    .fetch(cancel)
                    .map_err(|e| Outcome::Failed(format!("{e:#}")))?;
                inputs.insert("feed".to_string(), feed);
            }
            if request.allow_feeds
                && let Some(topic) = crate::reading::live_topic(graph, node)
            {
                let collection = crate::reading::research(topic, cancel)
                    .map_err(|e| Outcome::Failed(format!("{e:#}")))?;
                inputs.insert("topic".into(), collection);
            }
            Ok(inputs)
        });
        let result = match inputs {
            Err(problem) => problem,
            Ok(inputs) => {
                let result = evaluate(node, definition, &inputs, deadline);
                // Bound retained inspection data independently of output data.
                // A high-fanout wire can otherwise multiply a large table by
                // the number of consumers. Never reject a valid run for this.
                let bytes = serde_json::to_vec(&inputs)?.len();
                if report.input_bytes + bytes <= MAX_RESULT_BYTES {
                    report.input_bytes += bytes;
                    report.inputs.insert(id, inputs);
                }
                match result {
                    Ok(values) => {
                        report.output_bytes += serde_json::to_vec(&values)?.len();
                        anyhow::ensure!(
                            report.output_bytes <= MAX_RESULT_BYTES,
                            "Canvas output exceeded 4 MiB. Reduce the returned data."
                        );
                        report.completed += 1;
                        Outcome::Done(values)
                    }
                    Err(message) => Outcome::Failed(message),
                }
            }
        };
        if matches!(result, Outcome::Failed(_)) {
            report.first_failure.get_or_insert(id);
        }
        report.timings.insert(id, node_start.elapsed());
        report.nodes.insert(id, result);
    }
    report.elapsed += started.elapsed();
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

    fn debug_run(graph: &Graph, request: Request) -> Report {
        advance(
            graph,
            &AtomicBool::new(false),
            request,
            |_, definition, inputs, _| lua::evaluate(definition, inputs),
        )
        .unwrap()
    }

    #[test]
    fn debugging_distinguishes_node_and_branch_and_reuses_only_live_inputs() {
        let mut graph = Graph::new();
        let a = node(&mut graph, "upstream", &[], "4");
        let b = node(&mut graph, "target", &[("value", "10")], "input.value * 2");
        let c = node(
            &mut graph,
            "downstream",
            &[("value", "")],
            "input.value + 1",
        );
        let other = node(&mut graph, "unrelated", &[], "error('unreachable')");
        graph.connect(a, b).unwrap();
        graph.connect(b, c).unwrap();
        let isolated = debug_run(
            &graph,
            Request {
                scope: Scope::Node(b),
                ..Default::default()
            },
        );
        assert_eq!(isolated.nodes.len(), 1);
        assert!(matches!(isolated.nodes[&b], Outcome::Blocked(_)));
        let mut previous = debug_run(
            &graph,
            Request {
                scope: Scope::Branch(b),
                ..Default::default()
            },
        );
        assert_eq!(previous.completed, 2);
        assert!(!previous.nodes.contains_key(&c) && !previous.nodes.contains_key(&other));
        for _ in 0..2 {
            previous = debug_run(
                &graph,
                Request {
                    scope: Scope::Node(b),
                    previous: Some(previous),
                    breakpoints: HashSet::from([b]),
                    ..Default::default()
                },
            );
            assert_eq!(previous.completed, 1);
            assert_eq!(previous.inputs[&b]["value"], json!(4));
            assert_eq!(previous.nodes[&b].output("out"), Some(&json!(8)));
        }
    }

    #[test]
    fn debugging_pauses_before_breaks_steps_without_replay_and_preserves_budgets() {
        let mut graph = Graph::new();
        let a = node(&mut graph, "first", &[], "1");
        let b = node(&mut graph, "second", &[("x", "")], "input.x + 1");
        let c = node(&mut graph, "third", &[("x", "")], "input.x + 1");
        graph.connect(a, b).unwrap();
        graph.connect(b, c).unwrap();
        let calls = std::cell::RefCell::new(Vec::new());
        let drive = |previous: Option<Report>, step| {
            advance(
                &graph,
                &AtomicBool::new(false),
                Request {
                    resume: previous.is_some(),
                    previous,
                    step,
                    breakpoints: HashSet::from([a, b]),
                    ..Default::default()
                },
                |node, bp, inputs, _| {
                    calls.borrow_mut().push(node.id);
                    lua::evaluate(bp, inputs)
                },
            )
        };
        let report = drive(None, false).unwrap();
        assert!(report.nodes.is_empty());
        assert_eq!(report.paused_at(), Some(a));
        let report = drive(Some(report), false).unwrap();
        assert_eq!(report.paused_at(), Some(b));
        let report = drive(Some(report), true).unwrap();
        assert_eq!(report.paused_at(), Some(c));
        let report = drive(Some(report), false).unwrap();
        assert_eq!(report.paused_at(), None);
        assert_eq!(report.completed, 3);
        assert_eq!(report.timings.len(), 3);
        assert_eq!(report.nodes[&c].output("out"), Some(&json!(3)));
        assert_eq!(*calls.borrow(), vec![a, b, c]);
        let mut report = drive(None, true).unwrap();
        assert_eq!(report.paused_at(), Some(b));
        report.output_bytes = MAX_RESULT_BYTES;
        assert!(
            drive(Some(report), true)
                .unwrap_err()
                .to_string()
                .contains("4 MiB")
        );
        let mut report = drive(None, true).unwrap();
        report.elapsed = RUN_TIMEOUT;
        assert!(
            drive(Some(report), true)
                .unwrap_err()
                .to_string()
                .contains("30 seconds")
        );
    }

    #[test]
    fn profile_substitution_is_whole_literal_only_and_never_promotes_a_feed() {
        let mut graph = Graph::new();
        let id = node(
            &mut graph,
            "variable",
            &[("feed", "${source}")],
            "input.feed",
        );
        let label = node(
            &mut graph,
            "literal",
            &[("x", "prefix ${source}")],
            "input.x",
        );
        let before = graph.clone();
        let report = debug_run(&graph, Request::default());
        assert!(
            matches!(&report.nodes[&id],Outcome::Failed(message) if !message.contains("source"))
        );
        for (value, expected) in [
            ("@today/hacker-news", json!("@today/hacker-news")),
            ("42", json!(42)),
            ("${nested}", json!("${nested}")),
        ] {
            let report = debug_run(
                &graph,
                Request {
                    variables: BTreeMap::from([("source".to_owned(), value.to_owned())]),
                    allow_feeds: true,
                    ..Default::default()
                },
            );
            assert_eq!(report.nodes[&id].output("out"), Some(&expected));
            assert_eq!(
                report.nodes[&label].output("out"),
                Some(&json!("prefix ${source}"))
            );
        }
        assert_eq!(graph, before);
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

#[cfg(test)]
mod starter_tests {
    use super::*;
    use crate::reading::{Brief, starter::*};
    use serde_json::json;
    fn run_seed((node, fields): &Seed, values: &[(&str, Value)]) -> Values {
        node.check_source().unwrap();
        let mut inputs: Values = fields
            .iter()
            .map(|(k, v)| (k.clone(), literal(v).unwrap()))
            .collect();
        for (key, value) in values {
            inputs.insert(key.to_string(), value.clone());
        }
        lua::evaluate(&node.blueprint, &inputs).unwrap()
    }

    #[test]
    fn clean_and_estimate_samples() {
        for seed in catalog() {
            run_seed(&seed, &[]);
        }
        let [split, unique, join] = clean();
        let items = run_seed(&split, &[]);
        let result = run_seed(&unique, &[("items", items["items"].clone())]);
        assert_eq!(result["removed"], 2);
        assert_eq!(
            run_seed(&join, &[("items", result["unique"].clone())])["text"],
            "Apples, Milk, Bread"
        );
        assert_eq!(
            run_seed(&split, &[("text", json!(" \n\t"))])["items"],
            json!([])
        );
        let [_, duration, compare] = estimate();
        assert_eq!(run_seed(&duration, &[])["minutes"], 3);
        assert_eq!(
            run_seed(&compare, &[("left", json!(3)), ("right", json!(3))])["passes"],
            true
        );
    }

    #[test]
    fn learning_sample_runs_offline_and_rejects_bad_citations() {
        let nodes = learn();
        let collection = run_seed(&nodes[0], &[])["collection"].clone();
        let lists = [1, 2, 3]
            .map(|i| run_seed(&nodes[i], &[("collection", collection.clone())])["items"].clone());
        let combined = run_seed(
            &nodes[4],
            &[
                ("a", lists[0].clone()),
                ("b", lists[1].clone()),
                ("c", lists[2].clone()),
            ],
        );
        let ranked = run_seed(&nodes[5], &[("items", combined["items"].clone())]);
        let mut result = run_seed(&nodes[6], &[("sources", ranked["sources"].clone())]);
        let brief = Brief::from_outputs(&result).unwrap();
        assert_eq!(brief.citations.len(), 4);
        assert!(brief.text().contains("Offline sample"));
        result.get_mut("citations").unwrap()[0]["url"] = json!("file:///tmp/file");
        assert!(Brief::from_outputs(&result).is_none());
    }
}
