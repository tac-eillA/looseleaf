//! Selection gestures and document edits. The node clipboard is private to
//! this Looseleaf process so copying a workflow never publishes code or images to
//! a desktop clipboard manager.
use super::geometry::{WorldBounds, WorldRect};
use super::*;
use crate::graph::NodeClipboard;
use std::collections::HashSet;

struct Clipboard {
    fragment: NodeClipboard,
    offset: f32,
}
impl gpui::Global for Clipboard {}

pub(super) fn translated(
    graph: &Graph,
    ids: &[NodeId],
    dx: f32,
    dy: f32,
) -> Vec<(NodeId, f32, f32)> {
    let set: HashSet<_> = ids.iter().copied().collect();
    graph
        .nodes()
        .iter()
        .filter(|n| set.contains(&n.id))
        .map(|n| (n.id, n.x + dx, n.y + dy))
        .collect()
}

fn frame_bounds(graph: &Graph) -> Vec<WorldBounds> {
    let mut bounds = vec![WorldBounds::default(); graph.frames().len()];
    let mut membership = HashMap::new();
    for (i, frame) in graph.frames().iter().enumerate() {
        for &id in &frame.nodes {
            membership.insert(id, i);
        }
    }
    for node in graph.nodes() {
        if let Some(&i) = membership.get(&node.id) {
            bounds[i].include(&model::node_rect(node));
        }
    }
    bounds
}

// Coincident frames are distinct. An edge crossing between them should
// remain visible even if both headers happen to occupy the same rectangle.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct FoldedFrame {
    member: NodeId,
    pub(super) rect: WorldRect,
}

pub(super) fn folded_rects(graph: &Graph) -> HashMap<NodeId, FoldedFrame> {
    let mut folded = HashMap::new();
    if graph.frames().iter().any(|f| f.collapsed) {
        for (frame, b) in graph.frames().iter().zip(frame_bounds(graph)) {
            if frame.collapsed {
                let rect = WorldRect {
                    x: b.min_x,
                    y: b.min_y,
                    w: NODE_W,
                    h: 64.,
                };
                for &id in &frame.nodes {
                    folded.insert(
                        id,
                        FoldedFrame {
                            member: frame.nodes[0],
                            rect,
                        },
                    );
                }
            }
        }
    }
    folded
}

fn box_members(graph: &Graph, from: (f32, f32), to: (f32, f32)) -> Vec<NodeId> {
    let folded = folded_rects(graph);
    graph
        .nodes()
        .iter()
        .filter_map(|node| {
            let r = folded
                .get(&node.id)
                .map(|frame| frame.rect)
                .unwrap_or_else(|| model::node_rect(node));
            (r.x <= from.0.max(to.0)
                && r.right() >= from.0.min(to.0)
                && r.y <= from.1.max(to.1)
                && r.bottom() >= from.1.min(to.1))
            .then_some(node.id)
        })
        .collect()
}

impl Editor {
    fn select_nodes(&mut self, ids: Vec<NodeId>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_selection(
            ids.first()
                .copied()
                .map_or(Selection::None, Selection::Node),
            window,
            cx,
        );
        self.selected = ids;
        self.history.break_coalescing();
        self.floating_inspector_open = false;
        self.compact_inspector_open = false;
        self.lesson_selected();
        cx.notify();
    }

    pub(super) fn toggle_selected(
        &mut self,
        id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ids = self.selected.clone();
        if let Some(i) = ids.iter().position(|n| *n == id) {
            ids.remove(i);
        } else {
            ids.push(id);
        }
        self.select_nodes(ids, window, cx);
    }

    pub(super) fn select_box(
        &mut self,
        start: (f32, f32),
        end: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dist(start, end) < 3. {
            return;
        }
        let world = |(x, y)| self.viewport.screen_to_world(x, y);
        let mut ids = self.selected.clone();
        let existing: HashSet<_> = ids.iter().copied().collect();
        ids.extend(
            box_members(&self.graph, world(start), world(end))
                .into_iter()
                .filter(|id| !existing.contains(id)),
        );
        self.select_nodes(ids, window, cx);
    }

    pub(super) fn command_tip(&self, label: &str, command: EditorCommand) -> String {
        let hint = self.shortcuts.hint(command);
        if hint.is_empty() {
            label.to_owned()
        } else {
            format!("{label}  ·  {hint}")
        }
    }

    pub(crate) fn command(
        &mut self,
        command: EditorCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use EditorCommand::*;
        if self.drag.is_some()
            || self.ink_gesture.is_some()
            || self.region_state.precise_drag().is_some()
            || self.wiring.is_some()
        {
            return;
        }
        if self.tool == Tool::Draw && !matches!(command, Fit | Focus | Tutorial) {
            cx.emit(EditorEvent::Message(
                "Press V to return to Select first.".into(),
            ));
            return;
        }
        window.focus(&self.focus_handle);
        self.wheel.dismiss();
        self.add_menu = false;
        match command {
            Fit => self.fit_view(cx),
            Focus => self.toggle_focus_mode(window, cx),
            Tutorial => self.start_tutorial(window, cx),
            SelectAll => self.select_nodes(
                self.graph.nodes().iter().map(|n| n.id).collect(),
                window,
                cx,
            ),
            Delete if self.selected.len() <= 1 => self.delete_selection(window, cx),
            Grid | Guides | Minimap => {
                let (name, flag) = match command {
                    Grid => ("Grid snapping", &mut self.grid),
                    Guides => ("Alignment guides", &mut self.guides),
                    _ => ("Minimap", &mut self.minimap),
                };
                *flag = !*flag;
                cx.emit(EditorEvent::Message(format!(
                    "{name} {}.",
                    if *flag { "on" } else { "off" }
                )));
                if command == Minimap && self.minimap {
                    self.floating_inspector_open = false;
                    self.compact_inspector_open = false;
                    self.lesson_map();
                }
            }
            PreviousBookmark | NextBookmark => self.visit_bookmark(command == NextBookmark, cx),
            Copy => match self.graph.copy_nodes(&self.selected) {
                Ok(fragment) => {
                    cx.set_global(Clipboard {
                        fragment,
                        offset: 36.,
                    });
                    let count = self.selected.len();
                    cx.emit(EditorEvent::Message(format!(
                        "Copied {count} {} within Looseleaf.",
                        if count == 1 { "node" } else { "nodes" }
                    )));
                }
                Err(e) => cx.emit(EditorEvent::Message(e.to_string())),
            },
            _ => {
                if let Err(error) = self.edit(command, window, cx) {
                    cx.emit(EditorEvent::Message(error.to_string()));
                }
            }
        }
        cx.notify();
    }

    fn edit(
        &mut self,
        command: EditorCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        use EditorCommand::*;
        use arrange::Arrange as A;
        let before = self.graph.clone();
        let mut selection = None;
        let mut fit = self.auto_fit && matches!(command, Group | Ungroup | Collapse);
        match command {
            Delete => {
                self.graph.delete_nodes(&self.selected)?;
                selection = Some(Vec::new());
            }
            Duplicate => {
                let fragment = self.graph.copy_nodes(&self.selected)?;
                selection = Some(self.graph.paste_nodes(&fragment, 36., 36.)?);
            }
            Paste => {
                let clip = cx
                    .try_global::<Clipboard>()
                    .ok_or_else(|| anyhow::anyhow!("Copy nodes in Looseleaf first."))?;
                selection = Some(self.graph.paste_nodes(
                    &clip.fragment,
                    clip.offset,
                    clip.offset,
                )?);
                cx.global_mut::<Clipboard>().offset += 36.;
                let pasted = &self.graph.nodes()[before.node_count()..];
                if let Some(first) = pasted.first()
                    && !pasted.iter().any(|node| {
                        let (x, y, w, h) = self.viewport.rect_screen(&model::node_rect(node));
                        x + w > 0. && y + h > 0. && x < self.canvas_size.0 && y < self.canvas_size.1
                    })
                {
                    let r = model::node_rect(first);
                    self.center_view(r.x + r.w * 0.5, r.y + r.h * 0.5, self.viewport.zoom);
                }
            }
            Group => self.graph.group_nodes(&self.selected)?,
            Ungroup => self.graph.ungroup_nodes(&self.selected)?,
            Collapse => {
                let frame = self
                    .graph
                    .frames()
                    .iter()
                    .find(|f| self.selected.first().is_some_and(|id| f.nodes.contains(id)))
                    .ok_or_else(|| anyhow::anyhow!("Select a frame or one of its nodes first."))?;
                selection = Some(frame.nodes.clone());
                self.graph.toggle_frame(frame.nodes[0])?;
            }
            Bookmark => {
                let (x, y) = self
                    .viewport
                    .screen_to_world(self.canvas_size.0 / 2., self.canvas_size.1 / 2.);
                self.graph.add_bookmark(crate::graph::Bookmark {
                    x,
                    y,
                    zoom: self.viewport.zoom,
                })?;
                self.bookmark = Some(self.graph.bookmarks().len() - 1);
                cx.emit(EditorEvent::Message(format!(
                    "Saved bookmark {}.",
                    self.graph.bookmarks().len()
                )));
            }
            RemoveBookmark => {
                let i = self
                    .bookmark
                    .ok_or_else(|| anyhow::anyhow!("Visit a bookmark to remove it."))?;
                self.graph.remove_bookmark(i)?;
                self.bookmark = None;
                cx.emit(EditorEvent::Message(format!("Removed bookmark {}.", i + 1)));
            }
            _ => {
                let mode = match command {
                    Left => A::Left,
                    Right => A::Right,
                    Top => A::Top,
                    Bottom => A::Bottom,
                    CenterX => A::CenterX,
                    CenterY => A::CenterY,
                    DistributeX => A::DistributeX,
                    DistributeY => A::DistributeY,
                    Auto => A::Auto,
                    _ => unreachable!("non-edit handled by command"),
                };
                let ids = if command == Auto && self.selected.len() < 2 {
                    &[][..]
                } else {
                    &self.selected
                };
                fit = command == Auto;
                if !arrange::apply(&mut self.graph, ids, mode).map_err(anyhow::Error::msg)? {
                    return Ok(());
                }
            }
        }
        if self.graph == before {
            return Ok(());
        }
        let change = self.graph.change_from(&before);
        self.history.record_with_fit(before, None, fit);
        if let Some(ids) = selection {
            if matches!(command, Duplicate | Paste | Delete) {
                self.run.clear();
                self.node_displays = NodeDisplayCache::default();
                self.prune_thumbnails();
                self.invalidate_thumbnail_discovery();
            }
            self.select_nodes(ids, window, cx);
        }
        if fit {
            self.fit_view(cx);
        }
        self.hovered_port = None;
        self.hovered_edge = None;
        cx.emit(EditorEvent::Changed(change));
        Ok(())
    }

    pub(super) fn prefix_titles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefix = self.prefix_input.read(cx).value();
        if self.selected.len() < 2 || prefix.is_empty() {
            return;
        }
        let mut next = self.graph.clone();
        for &id in &self.selected {
            let Some(node) = self.graph.node(id) else {
                return;
            };
            let edit = NodeEdit {
                title: Some(format!("{prefix}{}", node.title)),
                ..Default::default()
            };
            if let Err(e) = next.edit_node(id, edit) {
                cx.emit(EditorEvent::Message(e.to_string()));
                return;
            }
        }
        self.history.record(self.graph.clone(), None);
        self.replace_graph(next);
        self.prefix_input
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.sync_inputs(window, cx);
        window.focus(&self.focus_handle);
        cx.emit(EditorEvent::Changed(GraphChange::Inputs));
        cx.notify();
    }

    pub(super) fn guide_lines(&self) -> Vec<Div> {
        let mut lines = Vec::new();
        if matches!(self.drag, Some(Drag::Node { moved: true, .. })) {
            let line = || div().absolute().bg(alpha(d::ACCENT, 0.85));
            if let Some(x) = self.axes[0] {
                lines.push(
                    line()
                        .left(px(self.viewport.world_to_screen(x, 0.).0))
                        .top_0()
                        .bottom_0()
                        .w(px(1.)),
                );
            }
            if let Some(y) = self.axes[1] {
                lines.push(
                    line()
                        .top(px(self.viewport.world_to_screen(0., y).1))
                        .left_0()
                        .right_0()
                        .h(px(1.)),
                );
            }
        }
        lines
    }

    pub(super) fn render_frames(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut items = Vec::new();
        if self.graph.frames().is_empty() {
            return items;
        }
        let selected: HashSet<_> = self.selected.iter().copied().collect();
        for (i, (frame, b)) in self
            .graph
            .frames()
            .iter()
            .zip(frame_bounds(&self.graph))
            .enumerate()
        {
            let member = frame.nodes[0];
            let folded = frame.collapsed;
            let (mut x, mut y) = self.viewport.world_to_screen(b.min_x, b.min_y);
            let (w, h) = if folded {
                (NODE_W * self.viewport.zoom, 64. * self.viewport.zoom)
            } else {
                x -= 18.;
                y -= 40.;
                (
                    b.width() * self.viewport.zoom + 36.,
                    b.height() * self.viewport.zoom + 58.,
                )
            };
            if x + w < 0. || y + h < 0. || x > self.canvas_size.0 || y > self.canvas_size.1 {
                continue;
            }
            let active = selected.contains(&member);
            let mut panel = div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .rounded(px(10.))
                .border_1()
                .border_color(if active { rgb(d::ACCENT) } else { rgb(d::LINE) })
                .bg(if folded {
                    rgb(d::OVERLAY).into()
                } else {
                    alpha(d::ACCENT, 0.045)
                });
            let mut header = div()
                .id(("frame-head", i))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(4.))
                .w_full()
                .h(px(if folded { h - 2. } else { 32. }))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(d::TEXT));
            let mut arrow = div()
                .id(("frame-fold", i))
                .size(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .child(inherited_icon(
                    if folded {
                        UiIcon::ChevronRight
                    } else {
                        UiIcon::ChevronDown
                    },
                    14.,
                ));
            if self.tool == Tool::Select {
                arrow = arrow
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(d::HOVER)))
                    .tooltip(tip(self.command_tip(
                        "Collapse or expand frame",
                        EditorCommand::Collapse,
                    )))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.wiring.is_some() {
                                this.cancel_wiring(cx);
                                return;
                            }
                            this.set_selection(Selection::Node(member), window, cx);
                            this.command(EditorCommand::Collapse, window, cx);
                        }),
                    );
                header = header
                    .occlude()
                    .cursor_grab()
                    .tooltip(tip(
                        "Drag to move the frame · Shift-click to add or remove it",
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus_handle);
                            let Some(frame) = this.graph.frames().get(i) else {
                                return;
                            };
                            let mut ids = this.selected.clone();
                            let selected: HashSet<_> = ids.iter().copied().collect();
                            let all = frame.nodes.iter().all(|id| selected.contains(id));
                            if ev.modifiers.shift {
                                if all {
                                    let members: HashSet<_> = frame.nodes.iter().copied().collect();
                                    ids.retain(|id| !members.contains(id));
                                } else {
                                    ids.extend(
                                        frame
                                            .nodes
                                            .iter()
                                            .filter(|id| !selected.contains(id))
                                            .copied(),
                                    );
                                }
                                this.select_nodes(ids, window, cx);
                            } else {
                                if !all {
                                    this.select_nodes(frame.nodes.clone(), window, cx);
                                }
                                this.begin_node_press(member, ev, window, cx);
                            }
                        }),
                    );
            }
            let label = if w < 145. {
                format!("{} nodes", frame.nodes.len())
            } else {
                format!("Frame {}  ·  {} nodes", i + 1, frame.nodes.len())
            };
            panel = panel.child(header.child(arrow).child(div().truncate().child(label)));
            items.push(panel.into_any_element());
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_box_adds_whole_folded_frame_but_ignores_its_hidden_positions() {
        let mut g = Graph::new();
        let a = g.add_node(NodeKind::System, "A", "", 10., 10.).unwrap();
        let b = g.add_node(NodeKind::Function, "B", "", 700., 900.).unwrap();
        assert_eq!(box_members(&g, (800., 960.), (790., 950.)), vec![b]);
        g.group_nodes(&[a, b]).unwrap();
        g.toggle_frame(a).unwrap();
        assert!(box_members(&g, (800., 960.), (790., 950.)).is_empty());
        assert_eq!(box_members(&g, (21., 31.), (20., 30.)), vec![a, b]);
        assert_eq!(model::visible_bounds(&g).height(), 64.);
        assert!(model::graph_bounds(&g).height() > 900.);
    }

    #[test]
    fn group_drag_is_rigid_at_any_zoom_and_escape_preserves_redo() {
        let mut graph = Graph::starter();
        let original = graph.clone();
        let ids: Vec<_> = graph.nodes().iter().take(2).map(|n| n.id).collect();
        let anchor = &graph.nodes()[1];
        let start = Drag::Node {
            id: anchor.id,
            start_local: (40., 50.),
            orig_x: anchor.x,
            orig_y: anchor.y,
            moved: false,
            notified: false,
            notified_at: None,
        };
        let mut history = History::new();
        history.record(original.clone(), None);
        history.step_undo(Graph::new());
        for cancel in [true, false] {
            let mut drag = Some(start);
            for local in [(40.35, 45.3), (55., 40.)] {
                let step = advance_node_drag(
                    &mut drag,
                    &mut graph,
                    &mut history,
                    local,
                    0.5,
                    Instant::now(),
                    &ids,
                );
                assert!(step.error.is_none() && step.position_changed);
            }
            for i in 0..2 {
                let from = &original.nodes()[i];
                let to = &graph.nodes()[i];
                assert_eq!((to.x - from.x, to.y - from.y), (30., -20.));
            }
            assert_eq!(&graph.nodes()[2..], &original.nodes()[2..]);
            if cancel {
                cancel_node_drag_state(&mut drag, &mut graph, &mut history);
                assert_eq!(graph, original);
                assert_eq!(history.redo.len(), 1);
                assert!(history.undo.is_empty());
            } else {
                finish_node_drag_state(&mut drag, &mut history);
                assert_eq!(history.undo.len(), 1);
                assert!(history.redo.is_empty());
                assert_eq!(history.step_undo(graph.clone()).unwrap().0, original);
            }
        }
    }
}
