//! Canvas execution is explicit and local. Persist the inspector's raw input
//! text through ordinary graph edits; never serialize runtime results.
mod debug;

use crate::lifecycle::{Lifecycle, RunId, Terminal, Worker};
use std::collections::BTreeMap;

use crate::execution::{self, Outcome, Report, Scope};
use crate::graph::{Blueprint, Node};

use super::*;

#[derive(Default)]
pub(super) struct CanvasRun {
    job: Option<Lifecycle<&'static str>>,
    debug: debug::Debugger,
    variables: BTreeMap<String, String>,
    report: Option<Report>,
    brief: Option<Arc<crate::reading::Brief>>,
    plan: Option<Arc<crate::reading::Plan>>,
    previews: HashMap<NodeId, PinPreviews>,
}

// Cache short labels once per run. Panning or zooming a graph with large,
// fanned-out JSON values must not repeatedly serialize those values.
#[derive(Default)]
pub(super) struct PinPreviews {
    pub inputs: HashMap<String, String>,
    pub outputs: HashMap<String, String>,
}

fn output_preview(value: &serde_json::Value) -> String {
    if let Some(items) = value
        .as_array()
        .or_else(|| value.get("items").and_then(|i| i.as_array()))
    {
        return format!("{} items", items.len());
    }
    if let Some(minutes) = value.get("minutes").and_then(|v| v.as_u64())
        && value.get("slots").is_some_and(|v| v.is_array())
    {
        return format!("{minutes} min");
    }
    model::bounded_inline_prefix(&value.to_string(), 14, 56, true)
}

impl PinPreviews {
    fn collect(graph: &Graph, report: &Report) -> HashMap<NodeId, Self> {
        let mut previews = HashMap::new();
        for node in graph.nodes() {
            if let Some(Outcome::Done(outputs)) = report.nodes.get(&node.id) {
                previews.insert(
                    node.id,
                    Self {
                        inputs: node
                            .input_values
                            .iter()
                            .map(|(k, v)| {
                                (k.clone(), model::bounded_inline_prefix(v, 14, 56, true))
                            })
                            .collect(),
                        outputs: outputs
                            .iter()
                            .map(|(k, v)| (k.clone(), output_preview(v)))
                            .collect(),
                    },
                );
            }
        }
        for edge in graph.edges() {
            if let (Some(input), Some(output)) = (&edge.input, &edge.output)
                && let Some(value) = previews
                    .get(&edge.from)
                    .and_then(|pins| pins.outputs.get(output))
                    .cloned()
                && let Some(pins) = previews.get_mut(&edge.to)
            {
                pins.inputs.insert(input.clone(), value);
            }
        }
        previews
    }
}

impl CanvasRun {
    fn begin(&mut self, progress: &'static str) -> (RunId, Worker) {
        let job = Lifecycle::new(progress);
        let work = (job.id, job.worker());
        self.job = Some(job);
        work
    }

    fn finish(&mut self, id: RunId, result: Terminal) -> bool {
        let Some(outcome) = self.job.as_mut().and_then(|job| job.finish(id, result)) else {
            return false;
        };
        self.job = None;
        outcome != Terminal::Cancelled
    }

    pub(super) fn clear(&mut self) {
        if let Some(mut job) = self.job.take() {
            job.cancel();
            job.finish(job.id, Terminal::Cancelled);
        }
        self.debug.test_result = None;
        self.debug.feedback = None;
        self.report = None;
        self.brief = None;
        self.plan = None;
        self.previews.clear();
    }

    pub(super) fn outcome(&self, id: NodeId) -> Option<&Outcome> {
        self.report.as_ref()?.nodes.get(&id)
    }

    pub(super) fn previews(&self, id: NodeId) -> Option<&PinPreviews> {
        self.previews.get(&id)
    }

    fn paused_at(&self) -> Option<NodeId> {
        self.report.as_ref().and_then(Report::paused_at)
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
}

impl Drop for CanvasRun {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Editor {
    pub fn set_run_variables(&mut self, vars: BTreeMap<String, String>) {
        if self.run.variables != vars {
            self.run.clear();
            self.run.variables = vars;
        }
    }

    pub fn learning_brief(&self) -> Option<Arc<crate::reading::Brief>> {
        self.run.brief.clone()
    }

    pub fn reading_plan(&self) -> Option<Arc<crate::reading::Plan>> {
        self.run.plan.clone()
    }

    pub(super) fn create_value_inputs(
        window: &mut Window,
        cx: &mut Context<Self>,
        subscriptions: &mut Vec<Subscription>,
    ) -> [Entity<InputState>; Blueprint::MAX_PINS + 1] {
        std::array::from_fn(|index| {
            let field = cx.new(|cx| {
                let field = InputState::new(window, cx);
                if index == Blueprint::MAX_PINS {
                    field.multi_line(true).placeholder("Paste text here")
                } else {
                    field
                        .placeholder("Number, text or JSON")
                        .validate(|s, _| s.len() <= Node::MAX_INPUT_VALUE_BYTES)
                }
            });
            subscriptions.push(
                cx.subscribe(&field, move |this, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.change_input(index, cx);
                    }
                }),
            );
            field
        })
    }

    pub(super) fn sync_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let node = match self.selection {
            Selection::Node(id) => self.graph.node(id),
            _ => None,
        };
        for (field_index, field) in self.value_inputs.iter().enumerate() {
            let index = if field_index == Blueprint::MAX_PINS {
                0
            } else {
                field_index
            };
            let text = node
                .and_then(|n| {
                    n.blueprint
                        .as_ref()?
                        .inputs
                        .get(index)
                        .and_then(|key| n.input_values.get(key))
                })
                .map_or("", String::as_str);
            if field.read(cx).value().as_ref() != text {
                field.update(cx, |state, cx| state.set_value(text.to_owned(), window, cx));
            }
        }
    }

    pub(super) fn editing_inspector(&self, window: &Window, cx: &App) -> bool {
        self.title_input.focus_handle(cx).is_focused(window)
            || self.prefix_input.focus_handle(cx).is_focused(window)
            || self.body_input.focus_handle(cx).is_focused(window)
            || self
                .value_inputs
                .iter()
                .any(|field| field.focus_handle(cx).is_focused(window))
    }

    fn change_input(&mut self, field_index: usize, cx: &mut Context<Self>) {
        let index = if field_index == Blueprint::MAX_PINS {
            0
        } else {
            field_index
        };
        if self.syncing_inputs {
            return;
        }
        let Selection::Node(id) = self.selection else {
            return;
        };
        let Some(node) = self.graph.node(id) else {
            return;
        };
        let Some(name) = node.blueprint.as_ref().and_then(|bp| bp.inputs.get(index)) else {
            return;
        };
        let text = self.value_inputs[field_index].read(cx).value();
        if node.input_values.get(name).map_or("", String::as_str) == text.as_ref()
            || self
                .graph
                .edges()
                .iter()
                .any(|edge| edge.to == id && edge.input.as_ref() == Some(name))
        {
            return;
        }
        let mut values = node.input_values.clone();
        if text.is_empty() {
            values.remove(name);
        } else {
            values.insert(name.clone(), text.to_string());
        }
        let coalesce = Some(Coalesce::Input(id, index));
        let snapshot = (!self.history.coalesces_with(coalesce)).then(|| self.graph.clone());
        self.run.clear();
        match self.graph.edit_node(
            id,
            NodeEdit {
                input_values: Some(values),
                ..Default::default()
            },
        ) {
            Ok(()) => {
                self.history.record_optional(snapshot, coalesce);
                self.inspector_error = None;
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
            }
            Err(e) => {
                self.inspector_error = Some(e.to_string());
                cx.emit(EditorEvent::Message(e.to_string()));
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.function_draft {
            return;
        }
        if self.run.busy() {
            self.run.clear();
            cx.notify();
            return;
        }
        self.start_run(
            Scope::Canvas,
            false,
            self.run.paused_at().is_some(),
            window,
            cx,
        );
    }

    fn start_run(
        &mut self,
        scope: Scope,
        step: bool,
        resume: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.function_draft || self.run.busy() {
            return;
        }
        let previous = if resume || matches!(scope, Scope::Node(_)) {
            self.run.report.take()
        } else {
            None
        };
        self.run.clear();
        let request = execution::Request {
            scope,
            previous,
            step,
            resume,
            breakpoints: self.run.debug.breakpoints.clone(),
            variables: self.run.variables.clone(),
            allow_feeds: true,
        };
        cx.notify();
        self.commit_active_node_drag(cx);
        self.cancel_wiring(cx);
        self.history.break_coalescing();
        let graph = self.graph.clone();
        let (token, cancel) = self.run.begin("Stop execution");
        let initial_selection = self.selection;
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_spawn(async move {
                    execution::run(&graph, &cancel, request).map(|report| {
                        let previews = PinPreviews::collect(&graph, &report);
                        (report, previews)
                    })
                })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                let terminal = match &result {
                    Err(_) => Terminal::Failed,
                    Ok((report, _)) if report.first_failure.is_some() => Terminal::Failed,
                    Ok((report, _)) if report.paused_at().is_some() => Terminal::Paused,
                    Ok(_) => Terminal::Completed,
                };
                if !this.run.finish(token, terminal) {
                    return;
                }
                match result {
                    Err(error) => cx.emit(EditorEvent::Message(format!("Run stopped: {error}"))),
                    Ok((report, previews)) => {
                        this.run.previews = previews;
                        let paused = report.paused_at();
                        let failure = report.first_failure;
                        this.run.debug.history.record(&report);
                        this.run.plan = this.graph.nodes().iter().find_map(|node| {
                            let Outcome::Done(outputs) = report.nodes.get(&node.id)? else {
                                return None;
                            };
                            crate::reading::Plan::from_outputs(outputs).map(Arc::new)
                        });
                        this.run.brief = this.graph.nodes().iter().find_map(|node| {
                            let Outcome::Done(outputs) = report.nodes.get(&node.id)? else {
                                return None;
                            };
                            crate::reading::Brief::from_outputs(outputs).map(Arc::new)
                        });
                        this.run.report = Some(report);
                        if (this.run.plan.is_some() || this.run.brief.is_some())
                            && paused.is_none()
                            && failure.is_none()
                            && this.selection == initial_selection
                            && this.tool == Tool::Select
                            && this.drag.is_none()
                            && !this.editing_inspector(window, cx)
                        {
                            cx.emit(if this.run.brief.is_some() {
                                EditorEvent::ShowBrief
                            } else {
                                EditorEvent::ShowPlan
                            });
                        }
                        if paused.is_some() {
                            this.run.debug.expanded = true;
                        }
                        if let Some(id) = paused.or(failure)
                            && this.selection == initial_selection
                            && this.tool == Tool::Select
                            && this.drag.is_none()
                        {
                            this.set_selection(Selection::Node(id), window, cx);
                            this.show_inspector(window);
                            this.inspector_scroll.set_offset(point(px(0.), px(0.)));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn run_button(&mut self, inspector: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.run.busy();
        let online = crate::reading::needs_feeds(&self.graph);
        let search = self
            .graph
            .nodes()
            .iter()
            .any(|n| crate::reading::live_topic(&self.graph, n).is_some());
        let paused = self.run.paused_at().is_some();
        let tiny = !inspector && !online && self.canvas_size.0 < 430.;
        let (id, key) = if inspector {
            ("inspector-run", ControlKey::InspectorRun)
        } else {
            ("canvas-run", ControlKey::Run)
        };
        let (glyph, label) = if busy {
            (UiIcon::Stop, "Stop")
        } else if paused {
            (
                UiIcon::Play,
                if online { "Fetch & resume" } else { "Continue" },
            )
        } else if search {
            (UiIcon::Refresh, "Search & run")
        } else if online {
            (UiIcon::Refresh, "Fetch & run")
        } else {
            (UiIcon::Play, "Run canvas")
        };
        let button = div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(32.))
            .px(px(if tiny { 7. } else { 12. }))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(rgb(if busy { d::DANGER } else { d::SUCCESS }))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(12.5))
            .bg(rgb(if busy {
                d::DANGER_SOFT
            } else {
                d::SUCCESS_SOFT
            }))
            .hover(|s| s.bg(rgb(d::HOVER)))
            .focus(focus_style)
            .tooltip(tip(if busy {
                self.run.job.as_ref().unwrap().progress
            } else if search {
                "Send literal topic text to Wikipedia, Crossref and DataCite, then run locally"
            } else if paused {
                "Continue the paused workflow"
            } else if online {
                "Fetch public Hacker News and arXiv feeds, then run the canvas locally"
            } else {
                "Run all LuaJIT nodes locally in dependency order"
            }))
            .child(inherited_icon(glyph, 15.))
            .when(!tiny, |b| b.child(label));
        self.bind_control(button, key, true, cx)
    }

    pub(super) fn run_bar(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        if self.function_draft
            || self.tool == Tool::Draw
            || !self
                .graph
                .nodes()
                .iter()
                .any(|node| node.blueprint.is_some())
        {
            return None;
        }
        let mut bar = Self::floating_bar().child(self.run_button(false, cx));
        if self.run.paused_at().is_some() {
            let step = flat_button("debug-bar-step", Tone::Quiet, true)
                .child("Step")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.start_run(Scope::Canvas, true, true, window, cx)
                }));
            bar = bar.child(step);
        } else if self.run.brief.is_some() || self.run.plan.is_some() {
            if self.run.brief.is_some() {
                let show = flat_button("show-brief", Tone::Quiet, true).child("View brief");
                bar = bar.child(self.bind_control(show, ControlKey::ShowBrief, true, cx));
            }
            if self.run.plan.is_some() {
                let show = flat_button("show-plan", Tone::Quiet, true)
                    .child("View plan")
                    .tooltip(tip("Open the reading plan"));
                bar = bar.child(self.bind_control(show, ControlKey::ShowPlan, true, cx));
            }
        } else if self.canvas_size.0 >= 610.
            && let Some(report) = &self.run.report
        {
            let total = report.nodes.len();
            let (text, color) = if report.completed == total {
                (format!("{total} completed"), d::SUCCESS)
            } else {
                (
                    format!("{} of {total} completed", report.completed),
                    d::WARNING,
                )
            };
            bar = bar.child(label_line(text, 12., color).px(px(8.)));
        }
        Some(bar)
    }

    pub(super) fn run_fields(
        &self,
        node: &Node,
        definition: &Blueprint,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut rows = div()
            .flex_none()
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(10.));
        let outcome = self.run.outcome(node.id);
        if !definition.inputs.is_empty() {
            rows = rows.child(label_line("Inputs", 13., d::TEXT).font_weight(FontWeight::SEMIBOLD));
        }
        for (index, name) in definition.inputs.iter().enumerate() {
            let mut field = div()
                .w_full()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(label_line(name.clone(), 12., d::SECONDARY));
            if let Some(edge) = self
                .graph
                .edges()
                .iter()
                .find(|edge| edge.to == node.id && edge.input.as_ref() == Some(name))
            {
                let output = edge.output.as_deref().unwrap_or("No output");
                let source = model::node_name(&self.graph, edge.from);
                let value = self
                    .run
                    .report
                    .as_ref()
                    .and_then(|report| report.inputs.get(&node.id))
                    .and_then(|inputs| inputs.get(name))
                    .or_else(|| self.run.outcome(edge.from).and_then(|o| o.output(output)));
                field = field.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon(UiIcon::Link, 14., rgb(d::ACCENT)))
                        .child(
                            label_line(format!("{source} · {output}"), 12., d::ACCENT_TEXT)
                                .min_w_0()
                                .truncate(),
                        ),
                );
                if let Some(value) = value {
                    field = field.child(
                        label_line(model::ellipsize(&value.to_string(), 100), 13., d::TEXT)
                            .truncate(),
                    );
                }
            } else {
                if name == "mode" && definition == &crate::reading::starter::topic().0.blueprint {
                    let mut options = div().flex().gap(px(6.));
                    for (mode, label) in [("sample", "Offline sample"), ("live", "Live search")] {
                        let active = node.input_values.get(name).is_some_and(|v| v == mode);
                        let tone = if active {
                            Tone::Primary
                        } else {
                            Tone::Secondary
                        };
                        options = options.child(
                            flat_button(mode, tone, true)
                                .flex_1()
                                .child(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.value_inputs[index]
                                        .update(cx, |state, cx| state.set_value(mode, window, cx));
                                    this.change_input(index, cx);
                                })),
                        );
                    }
                    rows=rows.child(field.child(options).child(div().text_size(px(12.)).line_height(px(17.)).whitespace_normal().text_color(rgb(d::SECONDARY))
                        .child("Live search sends the topic to Wikipedia, Crossref and DataCite when you run.")));
                    continue;
                }
                let multiline = index == 0 && name == "text";
                let field_index = if multiline {
                    Blueprint::MAX_PINS
                } else {
                    index
                };
                field = field.child(
                    gpui_component::input::Input::new(&self.value_inputs[field_index])
                        .w(px(width))
                        .h(px(if multiline { 110. } else { 32. }))
                        .text_size(px(13.))
                        .px(px(8.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(rgb(d::LINE))
                        .bg(rgb(d::SUNKEN)),
                );
            }
            rows = rows.child(field);
        }
        if let Some(Outcome::Failed(message) | Outcome::Blocked(message)) = outcome {
            rows = rows.child(
                div()
                    .w_full()
                    .p(px(9.))
                    .rounded(px(7.))
                    .bg(rgb(d::DANGER_SOFT))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(rgb(d::DANGER))
                    .child(message.clone()),
            );
        }
        if !definition.outputs.is_empty() {
            rows = rows.child(
                label_line("Outputs", 13., d::TEXT)
                    .mt(px(4.))
                    .font_weight(FontWeight::SEMIBOLD),
            );
        }
        for (index, name) in definition.outputs.iter().enumerate() {
            let value = outcome
                .and_then(|o| o.output(name))
                .map(ToString::to_string);
            let mut row = div()
                .flex_none()
                .flex()
                .w_full()
                .gap(px(6.))
                .items_center()
                .child(
                    label_line(name.clone(), 12., d::SECONDARY)
                        .max_w(px(width * 0.45))
                        .truncate(),
                );
            if let Some(value) = value {
                row = row
                    .child(
                        label_line(model::ellipsize(&value, 100), 13., d::SUCCESS)
                            .flex_1()
                            .min_w_0()
                            .text_right()
                            .truncate(),
                    )
                    .child(
                        skin::icon_button(
                            ("copy-node-result", index),
                            UiIcon::Copy,
                            Tone::Quiet,
                            true,
                        )
                        .tooltip(tip("Copy full JSON value"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()))
                        }),
                    );
            } else {
                row = row
                    .child(div().flex_1())
                    .child(label_line("—", 13., d::TERTIARY));
            }
            rows = rows.child(row);
        }
        if !self.function_draft {
            rows = rows.child(self.debug_panel(node.id, cx));
        }
        rows
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn stale_fixture_completion_cannot_clear_replacement_canvas_run() {
        let mut canvas = CanvasRun::default();
        let (old, worker) = canvas.begin("Stop test");
        canvas.clear();
        let (new, current) = canvas.begin("Stop execution");
        assert!(worker.load(std::sync::atomic::Ordering::Acquire));
        assert!(!canvas.finish(old, Terminal::Completed));
        assert!(canvas.busy());
        assert!(!current.load(std::sync::atomic::Ordering::Acquire));
        assert!(canvas.finish(new, Terminal::Paused));
        assert!(!canvas.finish(new, Terminal::Completed));
    }
}
