//! Ephemeral debugger state. No runtime value is written to a graph or log.
//! The only portable artifact is a fixture the user explicitly copies.
use std::collections::{HashSet, VecDeque};
use std::hash::{BuildHasher, RandomState};

use crate::execution::{Scope, Values};
use serde::{Deserialize, Serialize};

use super::*;

#[derive(Default)]
pub(super) struct Debugger {
    pub(super) breakpoints: HashSet<NodeId>,
    pub(super) expanded: bool,
    pub(super) history: RunHistory,
    fixture: Option<(NodeId, Fixture)>,
    pub(super) test_result: Option<(NodeId, bool, String)>,
    pub(super) feedback: Option<(NodeId, String)>,
}

#[derive(Default)]
pub(super) struct RunHistory {
    retention: usize,
    entries: VecDeque<Summary>,
    compare: usize,
    // A new random key per editor. Store only session-local change indicators,
    // never the pin data, Lua errors, graph titles, variable names or source.
    key: RandomState,
}

struct Summary {
    scope: &'static str,
    elapsed: Duration,
    done: usize,
    nodes: HashMap<NodeId, (Status, Duration)>,
}

#[derive(PartialEq, Eq)]
enum Status {
    Done(u64),
    Failed,
    Blocked,
}

impl Status {
    fn label(&self) -> &'static str {
        match self {
            Self::Done(_) => "ok",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
        }
    }
}

impl RunHistory {
    fn set_retention(&mut self, count: usize) {
        self.retention = count;
        self.entries.truncate(count);
        self.compare = 1;
    }

    pub(super) fn record(&mut self, report: &Report) {
        if self.retention == 0 || report.paused_at().is_some() {
            return;
        }
        let nodes = report
            .nodes
            .iter()
            .map(|(&id, outcome)| {
                let status = match outcome {
                    Outcome::Done(outputs) => Status::Done(self.key.hash_one(outputs)),
                    Outcome::Failed(_) => Status::Failed,
                    Outcome::Blocked(_) => Status::Blocked,
                };
                (id, (status, report.timings[&id]))
            })
            .collect();
        self.entries.push_front(Summary {
            scope: match report.scope {
                Scope::Node(_) => "Node",
                Scope::Branch(_) => "Branch",
                Scope::Canvas => "Canvas",
            },
            elapsed: report.elapsed,
            done: report.completed,
            nodes,
        });
        self.entries.truncate(self.retention);
        self.compare = 1;
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    inputs: Values,
    expected: Values,
}

impl Fixture {
    fn read(text: &str, definition: &Blueprint) -> anyhow::Result<Self> {
        anyhow::ensure!(text.len() <= 160 * 1024, "Fixture exceeds 160 KiB.");
        let value: Self = serde_json::from_str(text).map_err(|_| {
            anyhow::anyhow!("Paste a fixture with inputs and expected JSON objects.")
        })?;
        value.check(definition)?;
        Ok(value)
    }

    fn check(&self, definition: &Blueprint) -> anyhow::Result<()> {
        for (names, values) in [
            (&definition.inputs, &self.inputs),
            (&definition.outputs, &self.expected),
        ] {
            anyhow::ensure!(
                names.len() == values.len() && names.iter().all(|name| values.contains_key(name)),
                "Fixture pins must match this node."
            );
            anyhow::ensure!(
                serde_json::to_vec(values)?.len() <= 65536,
                "Each fixture object must fit in 64 KiB."
            );
        }
        Ok(())
    }

    fn compare(&self, actual: &Values) -> (bool, String) {
        if actual == &self.expected {
            (true, "Passed · all outputs match".into())
        } else {
            let names = self
                .expected
                .iter()
                .filter(|(name, value)| actual.get(*name) != Some(*value))
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>();
            (false, format!("Mismatch on {}", names.join(", ")))
        }
    }
}

fn row() -> Div {
    div().flex_none().w_full().flex().items_center().gap(px(6.))
}

fn note(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .w_full()
        .flex_none()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(rgb(color))
        .child(text.into())
}

fn button(id: &'static str, label: impl Into<SharedString>, enabled: bool) -> Stateful<Div> {
    flat_button(id, Tone::Secondary, enabled)
        .flex_1()
        .min_w_0()
        .px(px(4.))
        .h(px(28.))
        .child(label.into())
}

impl Editor {
    pub(super) fn debug_panel(&self, id: NodeId, cx: &mut Context<Self>) -> Div {
        let debug = &self.run.debug;
        let report = self.run.report.as_ref();
        let paused = self.run.paused_at();
        let active = !self.run.busy();
        let has_breakpoint = debug.breakpoints.contains(&id);
        let online = crate::reading::needs_feeds(&self.graph);
        let mut panel = div().w_full().flex_none().flex().flex_col().gap(px(8.));
        let label = if debug.expanded {
            "Hide debugger"
        } else if has_breakpoint {
            "Debug & test · breakpoint"
        } else {
            "Debug & test"
        };
        if let Some(report) = report
            && let Some(time) = report.timings.get(&id)
        {
            panel = panel.child(label_line(
                format!(
                    "Node {:.1} ms · Run {:.1} ms",
                    time.as_secs_f64() * 1000.,
                    report.elapsed.as_secs_f64() * 1000.
                ),
                12.,
                d::SECONDARY,
            ));
        }
        panel = panel.child(
            flat_button("debug-toggle", Tone::Secondary, true)
                .child(label)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.run.debug.expanded = !this.run.debug.expanded;
                    cx.notify();
                })),
        );
        if !debug.expanded {
            return panel;
        }
        if online {
            panel = panel.child(note(
                if self.graph.nodes().iter().any(|n|crate::reading::live_topic(&self.graph,n).is_some()){
                    "Running or stepping live search sends the topic to Wikipedia, Crossref and DataCite."
                }else{"Running or stepping a feed node fetches public feeds."},
                d::WARNING,
            ));
        }
        if paused.is_none() {
            panel = panel.child(
                row()
                    .child(
                        button("debug-node", "Run node", active)
                            .tooltip(tip(
                                "Run only this node using the most recent upstream results",
                            ))
                            .when(active, |b| {
                                b.on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_run(Scope::Node(id), false, false, window, cx)
                                }))
                            }),
                    )
                    .child(
                        button("debug-branch", "Run branch", active)
                            .tooltip(tip("Run prerequisites and this node only"))
                            .when(active, |b| {
                                b.on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_run(Scope::Branch(id), false, false, window, cx)
                                }))
                            }),
                    ),
            );
        }
        panel = panel.child(
            row()
                .child(
                    button(
                        "debug-step",
                        if paused.is_some() {
                            "Step"
                        } else {
                            "Step canvas"
                        },
                        active,
                    )
                    .tooltip(tip("Execute one node in dependency order"))
                    .when(active, |b| {
                        b.on_click(cx.listener(move |this, _, window, cx| {
                            this.start_run(Scope::Canvas, true, paused.is_some(), window, cx)
                        }))
                    }),
                )
                .child(
                    button(
                        "debug-break",
                        if has_breakpoint {
                            "Remove break"
                        } else {
                            "Break here"
                        },
                        active,
                    )
                    .tooltip(tip(
                        "Pause before this node when running a canvas or branch",
                    ))
                    .when(active, |b| {
                        b.on_click(cx.listener(move |this, _, _, cx| {
                            if !this.run.debug.breakpoints.remove(&id) {
                                this.run.debug.breakpoints.insert(id);
                            }
                            cx.notify();
                        }))
                    }),
                ),
        );
        if let Some(next) = paused {
            panel = panel
                .child(
                    label_line(
                        format!("Paused before {}", model::node_name(&self.graph, next)),
                        12.,
                        d::WARNING,
                    )
                    .truncate(),
                )
                .child(
                    row()
                        .child(button("debug-resume", "Continue", true).on_click(
                            cx.listener(|this, _, window, cx| this.toggle_run(window, cx)),
                        ))
                        .child(button("debug-stop", "End run", true).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.run.clear();
                                cx.notify();
                            },
                        ))),
                );
        }
        if let Some(inputs) = report.and_then(|r| r.inputs.get(&id))
            && !inputs.is_empty()
        {
            panel = panel.child(label_line("Resolved inputs", 12., d::SECONDARY));
            for (index, (name, value)) in inputs.iter().enumerate() {
                let json = value.to_string();
                panel = panel.child(
                    row()
                        .child(
                            label_line(
                                format!("{name}  {}", model::ellipsize(&json, 100)),
                                12.,
                                d::TEXT,
                            )
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                        )
                        .child(
                            skin::icon_button(
                                ("debug-input", index),
                                UiIcon::Copy,
                                Tone::Quiet,
                                true,
                            )
                            .tooltip(tip("Copy full resolved input as JSON"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(json.clone()))
                            }),
                        ),
                );
            }
        }
        panel
            .child(self.history_panel(id, cx))
            .child(self.fixture_panel(id, cx))
    }

    fn history_panel(&self, id: NodeId, cx: &mut Context<Self>) -> Div {
        let history = &self.run.debug.history;
        let mut panel = div()
            .flex_none()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(6.))
            .child(label_line("Run history · this session", 12., d::SECONDARY))
            .child(
                row()
                    .child(
                        button(
                            "debug-retention",
                            if history.retention == 0 {
                                "History off".to_owned()
                            } else {
                                format!("Keep {}", history.retention)
                            },
                            true,
                        )
                        .tooltip(tip(
                            "Cycle history retention: off, 5 runs, 20 runs. Off clears history.",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let history = &mut this.run.debug.history;
                            history.set_retention(match history.retention {
                                0 => 5,
                                5 => 20,
                                _ => 0,
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        button("debug-clear", "Clear", !history.entries.is_empty()).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.run.debug.history.entries.clear();
                                cx.notify();
                            }),
                        ),
                    ),
            );
        if let Some(latest) = history.entries.front() {
            let describe = |entry: &Summary| {
                format!(
                    "{} · {}/{} ok · {} ms",
                    entry.scope,
                    entry.done,
                    entry.nodes.len(),
                    entry.elapsed.as_millis()
                )
            };
            panel = panel.child(note(format!("Latest  {}", describe(latest)), d::TEXT));
            if let Some(other) = history.entries.get(history.compare) {
                let comparison = match (other.nodes.get(&id), latest.nodes.get(&id)) {
                    (Some((a, before)), Some((b, after))) => {
                        let detail = match (a, b) {
                            (Status::Done(_), Status::Done(_)) if a == b => {
                                "Outputs unchanged".into()
                            }
                            (Status::Done(_), Status::Done(_)) => "Outputs changed".into(),
                            _ => format!("{} → {}", a.label(), b.label()),
                        };
                        format!(
                            "{detail} · {} → {} ms",
                            before.as_millis(),
                            after.as_millis()
                        )
                    }
                    _ => "This node wasn't in both runs.".into(),
                };
                panel = panel
                    .child(
                        flat_button("debug-compare", Tone::Secondary, true)
                            .child(format!("−{}  {}", history.compare, describe(other)))
                            .tooltip(tip("Cycle earlier runs to compare with the latest"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let history = &mut this.run.debug.history;
                                history.compare += 1;
                                if history.compare >= history.entries.len() {
                                    history.compare = 1;
                                }
                                cx.notify();
                            })),
                    )
                    .child(note(comparison, d::SECONDARY));
            }
        }
        panel
    }

    fn fixture_panel(&self, id: NodeId, cx: &mut Context<Self>) -> Div {
        let debug = &self.run.debug;
        let ready = !self.run.busy() && self.run.paused_at().is_none();
        let capture = ready
            && matches!(self.run.outcome(id), Some(Outcome::Done(_)))
            && self
                .run
                .report
                .as_ref()
                .is_some_and(|r| r.inputs.contains_key(&id));
        let capture_button = button("debug-capture", "Capture", capture)
            .tooltip(tip(
                "Use this node’s latest inputs and successful outputs as expectations",
            ))
            .when(capture, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(report) = &this.run.report
                        && let (Some(inputs), Some(Outcome::Done(outputs))) =
                            (report.inputs.get(&id), report.nodes.get(&id))
                    {
                        this.run.debug.fixture = Some((
                            id,
                            Fixture {
                                inputs: inputs.clone(),
                                expected: outputs.clone(),
                            },
                        ));
                        this.run.debug.test_result = None;
                        this.run.debug.feedback = None;
                        cx.notify();
                    }
                }))
            });
        let paste_button = button("debug-paste", "Paste JSON", ready).when(ready, |b| {
            b.on_click(cx.listener(move |this, _, _, cx| {
                let Some(definition) = this.graph.node(id).and_then(|n| n.blueprint.as_ref())
                else {
                    return;
                };
                let text = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                match Fixture::read(&text, definition) {
                    Ok(fixture) => {
                        this.run.debug.fixture = Some((id, fixture));
                        this.run.debug.test_result = None;
                        this.run.debug.feedback = None;
                    }
                    Err(error) => this.run.debug.feedback = Some((id, error.to_string())),
                }
                cx.notify();
            }))
        });
        let mut panel = div().w_full().flex_none().flex().flex_col().gap(px(6.))
            .child(label_line("Test fixture · this session",12.,d::SECONDARY))
            .child(note("Capture or paste replaces the fixture. Copied JSON includes input and expected values.", d::SECONDARY))
            .child(row().child(capture_button).child(paste_button));
        if let Some((target, fixture)) = &debug.fixture
            && *target == id
        {
            for (label, values) in [("Input", &fixture.inputs), ("Expect", &fixture.expected)] {
                for (key, value) in values {
                    panel = panel.child(
                        label_line(
                            format!(
                                "{label} {key}  {}",
                                model::ellipsize(&value.to_string(), 100)
                            ),
                            12.,
                            d::TEXT,
                        )
                        .truncate(),
                    );
                }
            }
            panel = panel
                .child(
                    row()
                        .child(
                            button("debug-test", "Test offline", ready).when(ready, |b| {
                                b.on_click(cx.listener(move |this, _, window, cx| {
                                    this.test_fixture(id, window, cx)
                                }))
                            }),
                        )
                        .child(
                            button("debug-copy", "Copy JSON", true).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some((target, fixture)) = &this.run.debug.fixture
                                        && *target == id
                                        && let Ok(text) = serde_json::to_string(fixture)
                                    {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            text,
                                        ));
                                        this.run.debug.feedback =
                                            Some((id, "Copied fixture JSON.".to_owned()));
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                )
                .child(
                    flat_button("debug-forget", Tone::Quiet, ready)
                        .child("Forget fixture")
                        .when(ready, |b| {
                            b.on_click(cx.listener(|this, _, _, cx| {
                                this.run.debug.fixture = None;
                                this.run.debug.test_result = None;
                                this.run.debug.feedback = None;
                                cx.notify();
                            }))
                        }),
                );
        }
        if let Some((target, pass, text)) = &debug.test_result
            && *target == id
        {
            panel = panel.child(note(
                text.clone(),
                if *pass { d::SUCCESS } else { d::DANGER },
            ));
        }
        if let Some((target, message)) = &debug.feedback
            && *target == id
        {
            panel = panel.child(note(message.clone(), d::SECONDARY));
        }
        panel
    }

    fn test_fixture(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        if self.function_draft || self.run.busy() || self.run.paused_at().is_some() {
            return;
        }
        let Some(definition) = self.graph.node(id).and_then(|node| node.blueprint.clone()) else {
            return;
        };
        let Some((target, fixture)) = self.run.debug.fixture.clone() else {
            return;
        };
        if target != id {
            return;
        }
        self.run.debug.feedback = None;
        self.run.debug.test_result = None;
        let (token, cancel) = self.run.begin("Stop test");
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let (pass, message) = cx
                .background_spawn(async move {
                    match fixture.check(&definition).and_then(|()| {
                        execution::test_blueprint(&definition, &fixture.inputs, &cancel)
                    }) {
                        Ok(outputs) => fixture.compare(&outputs),
                        Err(error) => (false, error.to_string()),
                    }
                })
                .await;
            let _ = weak.update_in(cx, |this, _, cx| {
                if this.run.finish(
                    token,
                    if pass {
                        Terminal::Completed
                    } else {
                        Terminal::Failed
                    },
                ) {
                    this.run.debug.test_result = Some((id, pass, message));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn history_is_opt_in_capped_value_free_and_cleared_on_disable() {
        let mut history = RunHistory::default();
        let id = NodeId::new_v4();
        let mut report = Report::default();
        report.timings.insert(id, Duration::from_millis(2));
        report.nodes.insert(
            id,
            Outcome::Done(Values::from([("out".into(), json!("private"))])),
        );
        history.record(&report);
        assert!(history.entries.is_empty());
        history.set_retention(5);
        for _ in 0..8 {
            history.record(&report);
        }
        assert_eq!(history.entries.len(), 5);
        assert!(history.entries[0].nodes[&id] == history.entries[1].nodes[&id]);
        report.nodes.insert(
            id,
            Outcome::Done(Values::from([("out".into(), json!("different"))])),
        );
        history.record(&report);
        assert!(history.entries[0].nodes[&id] != history.entries[1].nodes[&id]);
        report
            .nodes
            .insert(id, Outcome::Failed("do not record this".into()));
        history.record(&report);
        assert!(matches!(history.entries[0].nodes[&id].0, Status::Failed));
        history.set_retention(0);
        assert!(history.entries.is_empty());
    }

    #[test]
    fn fixture_import_checks_interface_size_and_types_without_executing_code() {
        let bp = Blueprint {
            inputs: vec!["x".to_owned()],
            outputs: vec!["result".to_owned()],
            code: "not valid Lua".into(),
        };
        let fixture = Fixture::read(r#"{"inputs":{"x":2},"expected":{"result":4}}"#, &bp).unwrap();
        assert!(
            fixture
                .compare(&Values::from([("result".to_owned(), json!(4))]))
                .0
        );
        let (pass, message) = fixture.compare(&Values::from([("result".to_owned(), json!("4"))]));
        assert!(!pass && message.contains("result"));
        let round_trip = Fixture::read(&serde_json::to_string(&fixture).unwrap(), &bp).unwrap();
        assert_eq!(round_trip.inputs, fixture.inputs);
        assert_eq!(round_trip.expected, fixture.expected);
        for invalid in [
            r#"{"inputs":{},"expected":{"result":4}}"#,
            r#"{"inputs":{"x":2},"expected":{"old":4}}"#,
            r#"{"inputs":{"x":2},"expected":{"result":4},"code":"intruder"}"#,
            &"a".repeat(165000),
        ] {
            assert!(Fixture::read(invalid, &bp).is_err());
        }
    }
}
