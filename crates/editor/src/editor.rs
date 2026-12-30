//! Native GPUI visual graph editor for Looseleaf.
//!
//! [`Editor`] is a standalone entity that owns the graph view, its floating
//! toolbar and the context-sensitive inspector. The parent
//! application embeds it, listens for [`EditorEvent`]s (to auto-save on
//! `Changed` and surface `Message` feedback), and swaps the entity when a
//! different graph document is loaded.
//!
//! Interaction summary:
//! * drag a card to move it · drag empty surface to pan · wheel to zoom
//! * drag an output (right side) to an input (left side), or click each in turn
//! * click a wire to select it, then `Cut wire` or `Delete` to disconnect
//! * `Draw` (or `B`/`E`/`R` while the canvas has focus) switches to stylus
//!   drawing: pen on the primary pointer, eraser on the `E` tool or right
//!   button / tablet eraser, precise `Capture` region drag on `R`, `Whole
//!   stroke` / `Cut segment` erase modes, colour swatches, three widths,
//!   undoable clear, `Done` (`V`) back to Select
//! * a near-rectangular pen stroke drawn around content shows a transient
//!   marquee; double-tapping the pen/primary pointer inside emits exactly one
//!   [`EditorEvent::Capture`] with the graph-space region and removes the box
//!   stroke from saved ink. `Keep as ink` / `Cancel` / `Esc` dismiss the
//!   marquee while keeping the drawn rectangle as ordinary ink
//! * `Esc` cancels an active stroke/drag/marquee first, then exits Draw, then
//!   cancels a pending wire, an active drag, or clears the selection
//! * `Ctrl/Cmd+Z` / `Ctrl/Cmd+Shift+Z` (or `Ctrl+Y`) undo and redo (one step
//!   per committed stroke, erase gesture or clear)
//! * Shift-click toggles cards, Shift-drag adds cards intersecting the box
//! * arrow keys nudge the selection (`Shift` for single world units)

mod arrange;
mod canvas;
mod editing;
mod floating;
mod geometry;
mod ink;
mod inspector;
mod model;
mod navigation;
mod nodes;
mod reading_example;
mod region;
mod run;
mod shortcuts;
mod theme;
mod wheel;

pub use shortcuts::{EditorCommand, Shortcuts};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::{self as d, rgb};
use gpui::prelude::{FluentBuilder as _, *};
use gpui::{
    AnyElement, AnyView, App, Bounds, BoxShadow, ClickEvent, Context, DispatchPhase, Div,
    ElementId, Entity, EventEmitter, FocusHandle, Focusable as _, FontWeight, Hsla, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollDelta,
    ScrollHandle, ScrollWheelEvent, SharedString, Stateful, StyleRefinement, Subscription, Window,
    canvas, div, point, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::tooltip::Tooltip;

use crate::EscapeShortcut;
use crate::editor::geometry::{
    NODE_W, PortSide, Viewport, WIRE_HIT_PX, clamp_world_pos, dist, dist_to_polyline,
    point_at_fraction, port_hit_radius, wire_points,
};
use crate::editor::ink::{EraseMode, InkBaseCache, InkCacheKey, InkDraftCache};
use crate::editor::inspector::InspectorControlsCache;
use crate::editor::model::{NodeDisplayCache, ThumbnailCache, ThumbnailDiscovery};
use crate::editor::region::{CapturedRegion, ContactEnd, ContactStart, RegionState};
use crate::graph::{
    Edge, EdgeId, Graph, GraphChange, ImageId, InkPoint, NodeEdit, NodeId, NodeKind, Stroke,
};
use crate::icons::{UiIcon, icon, inherited_icon};
use crate::skin::{self, Tone};

/// The inspector floats near the selection and becomes a sheet on small windows.
pub const INSPECTOR_WIDTH: f32 = 288.;
pub const COMPACT_INSPECTOR_WIDTH: f32 = 296.;
const SHEET_SCRIM: u32 = 0x101014;

/// `hex` at `alpha` (state-bearing borders/overlays only).
pub(super) fn alpha(hex: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(hex)).alpha(alpha)
}

/// Tooltip builder shared by every icon/icon+text control in the editor.
pub(super) fn tip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// Every interactive editor-owned control that can hold keyboard focus. A
/// stable key maps to one persistent [`FocusHandle`] so tabbing/activation
/// survives re-renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ControlKey {
    Run,
    InspectorRun,
    Edit(EditorCommand),
    Prefix,
    DismissTutorial,
    SelectionDetails,
    ShowPlan,
    ShowBrief,
    ToggleInspector,
    ToggleFocus,
    ToggleAdd,
    OpenWheel,
    ShelfSide,
    ShelfColor,
    ShelfWidth(usize),
    SheetClose,
    Library,
    ConfigureNode,
    AddFunction,
    AddSystem,
    AddNote,
    ToolSelect,
    ToolDraw,
    ToolErase,
    ToolCapture,
    Undo,
    Redo,
    ZoomOut,
    ZoomIn,
    Fit,
    MarqueeKeep,
    MarqueeCancel,
    WireCancel,
    CutWire,
    EmptyLibrary,
    EmptyAddFunction,
    EmptyAddSystem,
    EmptyAddNote,
    AttachImage,
    DeleteNode,
    DisconnectWire,
    DetachImage(ImageId),
    InkPen,
    InkEraser,
    InkCapture,
    EraseWhole,
    EraseSegment,
    Swatch(usize),
    Width(usize),
    ClearInk,
    InkDone,
}

/// 2px focus focus ring (zero blur, matching the shared skin).
pub(super) fn focus_style(style: StyleRefinement) -> StyleRefinement {
    style.border_color(rgb(d::FOCUS)).shadow(vec![BoxShadow {
        color: Hsla::from(rgb(d::FOCUS)),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
    }])
}

/// Foreground (text/icon) colour for a button role in its rest state.
pub(super) fn tone_fg(tone: Tone, enabled: bool) -> u32 {
    if !enabled {
        return d::DISABLED;
    }
    match tone.canonical() {
        Tone::Primary => d::ON_ACCENT,
        Tone::Destructive => d::ON_DANGER,
        Tone::Selected => d::ACCENT_TEXT,
        Tone::DangerOutline => d::DANGER,
        Tone::Secondary => d::TEXT,
        _ => d::SECONDARY,
    }
}

/// Shared flat button with an explicit disabled recipe. Enabled controls use
/// [`skin::button`] directly (same rest/hover/pressed/selected/focus roles) and
/// append composed children (icon + label or kind dot + label) after the
/// empty label slot; disabled controls render a non-interactive element with
/// disabled tokens and no cursor/hover/click handler.
pub(super) fn flat_button(id: impl Into<ElementId>, tone: Tone, enabled: bool) -> Stateful<Div> {
    if enabled {
        return skin::button(id, "", tone);
    }
    div()
        .id(id)
        .flex()
        .flex_row()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(d::BUTTON_HEIGHT))
        .px(px(d::SPACE_3))
        .rounded(px(d::RADIUS_CONTROL))
        .border_1()
        .border_color(rgb(d::DISABLED_BORDER))
        .bg(rgb(d::DISABLED_FILL))
        .text_color(rgb(d::DISABLED))
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(12.))
        .line_height(px(16.))
        .whitespace_nowrap()
}

/// Icon + label row used inside buttons. Text inherits the button's tone
/// colour/weight; the icon is tinted explicitly.
pub(super) fn button_body(
    _tone: Tone,
    _enabled: bool,
    glyph: Option<UiIcon>,
    label: impl Into<SharedString>,
) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.));
    if let Some(glyph) = glyph {
        // Inherit the button's text colour so hover/pressed roles tint the
        // glyph with its label instead of pinning a stale rest colour.
        row = row.child(inherited_icon(glyph, 14.));
    }
    row.child(
        div()
            .whitespace_nowrap()
            .text_size(px(d::FONT_LABEL))
            .line_height(px(16.0))
            .child(label.into()),
    )
}

/// A single label line at the design's minimum informative size, inheriting
/// the parent's text colour and weight.
pub(super) fn label_line(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .whitespace_nowrap()
        .text_size(px(size))
        .line_height(px((size * 1.45).round()))
        .text_color(rgb(color))
        .child(text.into())
}

/// Multiplicative zoom step used by the toolbar `-` / `+` buttons and keys.
const ZOOM_STEP: f32 = 1.2;
/// Undo depth.
const HISTORY_LIMIT: usize = 80;
/// While a node is dragged continuously, refresh the parent's dirty state at
/// most this often (well below the 650 ms autosave debounce) so a close or
/// transition mid-drag never sees a clean document with newer live positions.
const NODE_DRAG_DIRTY_REFRESH: Duration = Duration::from_millis(300);
/// Node cards this far outside the canvas are not painted and therefore do
/// not demand thumbnail decoding.
const CARD_CULL_MARGIN: f32 = 48.0;

/// Events the editor emits to its parent.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorEvent {
    /// Parent-owned canvas controls follow focus mode and pointer contact.
    ChromeChanged,
    ShowPlan,
    ShowBrief,
    /// The graph contents or layout changed; parents should schedule a save.
    Changed(GraphChange),
    NodeLibrary(Option<NodeId>),
    /// Human-readable feedback to surface in the status area / toast.
    Message(String),
    /// The user double-tapped a stylus/pen inside a transient marquee (or
    /// dragged one with the precise Capture tool). Emitted once per completed
    /// double tap, with the region in graph world coordinates. The marquee is
    /// already cleared and any recognized box stroke has been removed from ink.
    Capture(crate::gesture::Region),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selection {
    None,
    Node(NodeId),
    Edge(EdgeId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wiring {
    from: NodeId,
    pin: usize,
    held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Box {
        start_local: (f32, f32),
    },
    Pan {
        start_local: (f32, f32),
        start_pan: (f32, f32),
        moved: bool,
    },
    Node {
        id: NodeId,
        start_local: (f32, f32),
        orig_x: f32,
        orig_y: f32,
        /// Snapshot recorded and drag left its start position.
        moved: bool,
        /// Parent already received a `Changed` for this drag.
        notified: bool,
        /// When that last parent notification was sent (for throttled refresh).
        notified_at: Option<Instant>,
    },
}

/// Outcome of one pointer step for an active node drag. `emit_changed`
/// requests a parent `Changed`: once immediately on the first real position
/// edit, then at most one throttled refresh per [`NODE_DRAG_DIRTY_REFRESH`],
/// while the committed final `Changed` happens only when the drag ends.
#[derive(Debug, Default, PartialEq, Eq)]
struct NodeDragOutcome {
    emit_changed: bool,
    position_changed: bool,
    error: Option<String>,
}

/// Outcome of committing or cancelling an active node drag.
#[derive(Debug, PartialEq, Eq)]
struct NodeDragFinish {
    id: NodeId,
    moved: bool,
    emit_changed: bool,
}

/// Cheap per-move node drag tracking: records the undo snapshot once, edits
/// the live graph coordinates in place, and reports only the first dirty
/// notification. No parent `Changed` is emitted for intermediate moves.
fn advance_node_drag(
    drag: &mut Option<Drag>,
    graph: &mut Graph,
    history: &mut History,
    local: (f32, f32),
    zoom: f32,
    now: Instant,
    selected: &[NodeId],
) -> NodeDragOutcome {
    let Some(Drag::Node {
        id,
        start_local,
        orig_x,
        orig_y,
        moved,
        notified,
        notified_at,
    }) = *drag
    else {
        return NodeDragOutcome::default();
    };
    let zoom = zoom.max(0.01);
    let dx = (local.0 - start_local.0) / zoom;
    let dy = (local.1 - start_local.1) / zoom;
    let (nx, ny) = (orig_x + dx, orig_y + dy);
    let Some(node) = graph.node(id) else {
        *drag = None;
        history.cancel_drag_snapshot();
        return NodeDragOutcome::default();
    };
    let position_changed = (node.x - nx).abs() > 0.01 || (node.y - ny).abs() > 0.01;
    let beyond_slop = (dx * dx + dy * dy).sqrt() * zoom > 2.0;
    let mut moved = moved;
    if !moved && (position_changed || beyond_slop) {
        // First real movement: hold the pre-drag snapshot outside the
        // undo/redo stacks until release so Escape can cancel without
        // destroying an existing redo branch or evicting old history.
        history.begin_drag_snapshot(graph.clone());
        moved = true;
    }
    let mut outcome = NodeDragOutcome::default();
    if position_changed {
        let result = if selected == [id] {
            // The anchor already has its absolute target. Avoid building two
            // hash tables and scanning the whole graph on every pointer move.
            graph.edit_node(
                id,
                NodeEdit {
                    x: Some(nx),
                    y: Some(ny),
                    ..Default::default()
                },
            )
        } else {
            // Derive every position from the press snapshot. Repeated
            // snapped moves must not accumulate rounding error or shear a group.
            let source = history.pending_drag.as_ref().expect("movement started");
            let positions = editing::translated(source, selected, nx - orig_x, ny - orig_y);
            graph.move_nodes(&positions)
        };
        match result {
            Ok(()) => {
                let emit_changed = !notified
                    || notified_at.is_none_or(|at| {
                        now.saturating_duration_since(at) >= NODE_DRAG_DIRTY_REFRESH
                    });
                let notified_at = if emit_changed { Some(now) } else { notified_at };
                *drag = Some(Drag::Node {
                    id,
                    start_local,
                    orig_x,
                    orig_y,
                    moved,
                    notified: true,
                    notified_at,
                });
                outcome.emit_changed = emit_changed;
                outcome.position_changed = true;
            }
            Err(err) => {
                *drag = None;
                history.commit_drag_snapshot();
                outcome.error = Some(err.to_string());
            }
        }
    } else {
        *drag = Some(Drag::Node {
            id,
            start_local,
            orig_x,
            orig_y,
            moved,
            notified,
            notified_at,
        });
    }
    outcome
}

/// Commit the last tracked position of an active node drag on release, focus
/// loss, missed release, or a mode transition. The live graph already holds
/// the final coordinates; this breaks history coalescing once and asks the
/// parent for one final committed `Changed` when the drag edited the node.
fn finish_node_drag_state(
    drag: &mut Option<Drag>,
    history: &mut History,
) -> Option<NodeDragFinish> {
    if !matches!(drag, Some(Drag::Node { .. })) {
        return None;
    }
    let Some(Drag::Node {
        id,
        moved,
        notified,
        ..
    }) = drag.take()
    else {
        unreachable!("checked node drag above");
    };
    if moved {
        // Commit the single deferred undo snapshot once, on release.
        history.commit_drag_snapshot();
    }
    Some(NodeDragFinish {
        id,
        moved,
        emit_changed: moved && notified,
    })
}

/// Escape cancels an active node drag, restoring its pre-drag position and
/// dropping the snapshot recorded at drag start.
fn cancel_node_drag_state(
    drag: &mut Option<Drag>,
    graph: &mut Graph,
    history: &mut History,
) -> Option<NodeDragFinish> {
    let Some(Drag::Node { id, moved, .. }) = *drag else {
        return None;
    };
    *drag = None;
    if moved {
        if let Some(before) = history.pending_drag.take() {
            *graph = before;
        }
        // Drop only the deferred pre-drag snapshot: undo, redo, and any
        // capacity eviction they underwent stay exactly as before the drag.
        history.cancel_drag_snapshot();
    }
    Some(NodeDragFinish {
        id,
        moved,
        emit_changed: moved,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coalesce {
    Title(NodeId),
    Body(NodeId),
    Input(NodeId, usize),
    Nudge(NodeId),
}

/// Top-level pointer mode for the graph canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    /// Normal graph editing: move cards, pan, wire, select.
    Select,
    /// Stylus/pen drawing over the whole graph surface.
    Draw,
}

/// The active drawing instrument while [`Tool::Draw`] is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DrawTool {
    Pen,
    Eraser,
    /// Drag out a capture region directly, without leaving an ink stroke.
    Capture,
}

/// One in-progress pen gesture. The stroke lives outside the graph until the
/// pointer is released so cancelling (Esc, lost focus) leaves no trace and the
/// whole gesture commits as one history entry.
struct PenGesture {
    stroke: Stroke,
    button: MouseButton,
}

/// One in-progress eraser gesture, working on a private copy of the ink layer
/// so the preview is live and the commit/undo happen once on release.
struct EraseGesture {
    button: MouseButton,
    mode: EraseMode,
    last_world: (f32, f32),
    scratch: Vec<Stroke>,
    changed: bool,
}

enum InkGesture {
    Pen(PenGesture),
    Erase(EraseGesture),
}

impl InkGesture {
    fn button(&self) -> MouseButton {
        match self {
            InkGesture::Pen(g) => g.button,
            InkGesture::Erase(g) => g.button,
        }
    }
}

/// One whole-graph snapshot on the undo/redo stack. `fit_view` asks undo/redo
/// to re-fit the viewport when this state is restored (set for whole-document
/// replacements such as `apply_proposal`, whose fit differs from the previous
/// document's view).
struct HistoryEntry {
    graph: Graph,
    fit_view: bool,
}

/// Undo/redo stack of whole-graph snapshots. `Graph` is cheap to clone (its
/// image/stroke layers sit behind `Arc`s), and snapshots are bounded.
struct History {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    coalesce: Option<Coalesce>,
    /// Pre-drag snapshot held outside the undo/redo stacks until the drag is
    /// committed. Keeping it pending means cancelling with Escape cannot
    /// disturb an existing redo branch or evict the oldest undo entry.
    pending_drag: Option<Graph>,
}

impl History {
    fn new() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            coalesce: None,
            pending_drag: None,
        }
    }

    /// Record `snapshot` (the graph state *before* a mutation) and optionally
    /// request a viewport re-fit when undo/redo restores it. Consecutive edits
    /// sharing the same `coalesce` key fold into one undo step so typing a
    /// sentence is a single undo.
    fn record_with_fit(&mut self, snapshot: Graph, coalesce: Option<Coalesce>, fit_view: bool) {
        self.pending_drag = None;
        if coalesce.is_some() && self.coalesce == coalesce {
            self.redo.clear();
            return;
        }
        self.undo.push(HistoryEntry {
            graph: snapshot,
            fit_view,
        });
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.coalesce = coalesce;
    }

    /// Remember the pre-drag graph without touching undo/redo yet. Only the
    /// first movement of a drag snapshots; the live graph already reflects
    /// subsequent pointer positions.
    fn begin_drag_snapshot(&mut self, snapshot: Graph) {
        self.pending_drag = Some(snapshot);
    }

    /// Commit a pending drag snapshot as one undo step (clearing redo now
    /// that the edit actually happened), or finalize a no-op press.
    fn commit_drag_snapshot(&mut self) {
        if let Some(snapshot) = self.pending_drag.take() {
            self.record_with_fit(snapshot, None, false);
        }
        self.break_coalescing();
    }

    /// Discard a pending drag snapshot without mutating undo/redo (including
    /// their capacity-bounded eviction history and redo branch).
    fn cancel_drag_snapshot(&mut self) {
        self.pending_drag = None;
        self.break_coalescing();
    }

    fn record(&mut self, snapshot: Graph, coalesce: Option<Coalesce>) {
        self.record_with_fit(snapshot, coalesce, false);
    }

    /// `true` when an edit with `coalesce` would fold into the current undo
    /// entry, so callers can skip cloning a snapshot that would be discarded.
    fn coalesces_with(&self, coalesce: Option<Coalesce>) -> bool {
        coalesce.is_some() && self.coalesce == coalesce
    }

    /// Record a snapshot that may have been skipped when `coalesce` folded
    /// into the existing undo entry (`None` is only valid in that case).
    fn record_optional(&mut self, snapshot: Option<Graph>, coalesce: Option<Coalesce>) {
        if self.coalesces_with(coalesce) {
            self.redo.clear();
            return;
        }
        let snapshot = snapshot.expect("snapshot is required for a new undo entry");
        self.record_with_fit(snapshot, coalesce, false);
    }

    /// Pop the previous state and push `current` onto the redo stack. The
    /// fit request travels with the transition, so redoing a proposal
    /// replacement re-fits the viewport to the proposal as well.
    fn step_undo(&mut self, current: Graph) -> Option<(Graph, bool)> {
        let entry = self.undo.pop()?;
        self.pending_drag = None;
        let fit = entry.fit_view;
        self.redo.push(HistoryEntry {
            graph: current,
            fit_view: fit,
        });
        Some((entry.graph, fit))
    }

    /// Pop the next state and push `current` onto the undo stack, carrying
    /// the same fit request in the opposite direction.
    fn step_redo(&mut self, current: Graph) -> Option<(Graph, bool)> {
        let entry = self.redo.pop()?;
        self.pending_drag = None;
        let fit = entry.fit_view;
        self.undo.push(HistoryEntry {
            graph: current,
            fit_view: fit,
        });
        Some((entry.graph, fit))
    }

    fn break_coalescing(&mut self) {
        self.coalesce = None;
    }
}

/// Shared origin of wire and port painting, refreshed in surface prepaint.
type CanvasBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The visual graph editor entity.
pub struct Editor {
    function_draft: bool,
    graph: Graph,
    viewport: Viewport,
    /// Fit the graph when the canvas first learns its size.
    needs_fit: bool,
    /// Keep the viewport fitted across canvas resizes until the user pans or
    /// zooms manually. Pressing Fit restores this automatic behaviour.
    auto_fit: bool,
    /// Canvas bounds in window coordinates, written during prepaint/paint.
    canvas_bounds: CanvasBounds,
    canvas_size: (f32, f32),
    focus_handle: FocusHandle,

    // The primary item drives the single-card inspector. Keep the full
    // ordered membership for group operations and Shift toggling.
    selection: Selection,
    selected: Vec<NodeId>,
    pub shortcuts: Shortcuts,
    prefix_input: Entity<InputState>,
    grid: bool,
    guides: bool,
    axes: [Option<f32>; 2],
    folded: HashMap<NodeId, editing::FoldedFrame>,
    minimap: bool,
    bookmark: Option<usize>,
    tutorial: Option<navigation::Lesson>,
    hovered_edge: Option<EdgeId>,
    hovered_port: Option<(NodeId, PortSide, usize)>,
    wiring: Option<Wiring>,
    pointer_local: Option<(f32, f32)>,
    wheel: wheel::ToolWheel,
    focus_mode: bool,
    add_menu: bool,
    shelf_right: bool,
    drag: Option<Drag>,

    title_input: Entity<InputState>,
    body_input: Entity<InputState>,
    value_inputs: [Entity<InputState>; crate::graph::Blueprint::MAX_PINS + 1],
    run: run::CanvasRun,
    inspector_error: Option<String>,
    syncing_inputs: bool,
    inspector_scroll: ScrollHandle,
    inspector_scroll_overflow: bool,
    /// Cached measured wrapping for the fixed overview controls guide,
    /// keyed by width, theme fonts, scale and text system.
    inspector_controls: InspectorControlsCache,

    // -- Presentation state (never persisted) --------------------------------
    floating_inspector_open: bool,
    compact_inspector_open: bool,
    /// Persistent focus handles for editor-owned toolbar/palette controls.
    control_focus: HashMap<ControlKey, FocusHandle>,

    history: History,
    thumbnails: ThumbnailCache,
    /// Cached per-node title/preview/body metrics, validated by node content.
    node_displays: NodeDisplayCache,
    /// Thumbnail discovery cache + revision bumped only on real image changes.
    thumbnail_discovery: ThumbnailDiscovery,
    image_rev: u64,
    /// Monotonic id for picker dialogs; `Some(id)` while one is open.
    pending_pick: Option<u64>,
    pick_seq: u64,

    // -- Freehand drawing ---------------------------------------------------
    tool: Tool,
    draw_tool: DrawTool,
    pen_color: u32,
    pen_width: f32,
    eraser_mode: EraseMode,
    /// In-progress stylus gesture (never persisted until committed).
    ink_gesture: Option<InkGesture>,
    /// Transient capture marquee, precise drag and explicit-timestamp tap
    /// tracking for the rectangle + double-tap gesture (never persisted).
    region_state: RegionState,
    /// Monotonic origin for explicit down/up tap timestamps (never `click_count`).
    gesture_clock: Instant,
    /// Bumped whenever the visible committed/scratch ink layer changes; keys
    /// the tessellated path cache so unchanged strokes are never re-tessellated.
    ink_rev: u64,
    ink_cache: InkBaseCache,
    ink_draft: InkDraftCache,

    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Editor {
    /// Create an editor for `graph`. The initial view is fitted to the graph
    /// as soon as the canvas is laid out, so a starter graph is fully visible
    /// on first launch.
    pub fn new(graph: Graph, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_session(graph, false, window, cx)
    }

    /// An isolated editor with its own inputs, undo history and focus scope.
    pub fn function_draft(graph: Graph, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_session(graph, true, window, cx)
    }

    pub fn draft_focus(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn selected_nodes(&self) -> &[NodeId] {
        &self.selected
    }

    pub fn selected_node(&self) -> Option<NodeId> {
        match self.selection {
            Selection::Node(id) if self.graph.node(id).is_some() => Some(id),
            _ => None,
        }
    }

    fn with_session(
        graph: Graph,
        function_draft: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Untitled"));
        let body_input = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .placeholder("Describe this node…")
        });

        let focus_handle = cx.focus_handle();
        let blur_sub = cx.on_blur(&focus_handle, window, |this, window, cx| {
            this.on_editor_blur(window, cx);
        });
        // The workspace controls live in the app. Only invalidate that layer
        // when its visibility changes, including overlays opened by keyboard.
        let mut previous = (false, false);
        let mut subscriptions = vec![
            Self::popup_tab_scope(cx),
            cx.on_focus_out(&focus_handle, window, |this, _, _, cx| {
                if this.add_menu {
                    this.add_menu = false;
                    cx.notify();
                }
            }),
            cx.observe_self(move |this, cx| {
                let state = (this.hide_app_controls(), this.in_focus_mode());
                if state != previous {
                    previous = state;
                    cx.emit(EditorEvent::ChromeChanged);
                }
            }),
            cx.subscribe(&title_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_title_changed(cx);
                }
            }),
            cx.subscribe(&body_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_body_changed(cx);
                }
            }),
            blur_sub,
        ];
        let value_inputs = Self::create_value_inputs(window, cx, &mut subscriptions);

        Self {
            graph,
            viewport: Viewport::default(),
            function_draft,
            needs_fit: true,
            auto_fit: true,
            canvas_bounds: Rc::new(Cell::new(None)),
            canvas_size: (0.0, 0.0),
            focus_handle,
            selection: Selection::None,
            selected: Vec::new(),
            shortcuts: Shortcuts::default(),
            prefix_input: cx.new(|cx| InputState::new(window, cx).placeholder("Title prefix")),
            grid: false,
            guides: false,
            axes: [None; 2],
            folded: HashMap::new(),
            minimap: false,
            bookmark: None,
            tutorial: None,
            hovered_edge: None,
            hovered_port: None,
            wiring: None,
            pointer_local: None,
            wheel: wheel::ToolWheel::default(),
            focus_mode: false,
            add_menu: false,
            shelf_right: false,
            drag: None,
            title_input,
            body_input,
            value_inputs,
            run: run::CanvasRun::default(),
            inspector_error: None,
            syncing_inputs: false,
            inspector_scroll: ScrollHandle::new(),
            inspector_scroll_overflow: false,
            inspector_controls: InspectorControlsCache::default(),
            floating_inspector_open: false,
            compact_inspector_open: false,
            control_focus: HashMap::new(),
            history: History::new(),
            thumbnails: ThumbnailCache::default(),
            node_displays: NodeDisplayCache::default(),
            thumbnail_discovery: ThumbnailDiscovery::default(),
            image_rev: 0,
            pending_pick: None,
            pick_seq: 0,
            tool: Tool::Select,
            draw_tool: DrawTool::Pen,
            pen_color: ink::DEFAULT_COLOR,
            pen_width: ink::DEFAULT_WIDTH,
            eraser_mode: EraseMode::WholeStroke,
            ink_gesture: None,
            region_state: RegionState::default(),
            gesture_clock: Instant::now(),
            ink_rev: 0,
            ink_cache: InkBaseCache::default(),
            ink_draft: InkDraftCache::default(),
            _subscriptions: subscriptions,
        }
    }

    /// Borrow the current graph document.
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Jump from the sidebar to a node without changing the saved graph.
    pub fn reveal_node(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rect) = self
            .folded
            .get(&id)
            .map(|frame| frame.rect)
            .or_else(|| self.graph.node(id).map(model::node_rect))
        else {
            return;
        };
        self.exit_draw(window, cx);
        self.commit_active_node_drag(cx);
        self.wiring = None;
        self.drag = None;
        self.set_selection(Selection::Node(id), window, cx);
        self.auto_fit = false;
        self.needs_fit = false;
        self.viewport.zoom = self.viewport.zoom.max(1.);
        self.viewport.pan_x =
            self.canvas_size.0 * 0.5 - (rect.x + rect.w * 0.5) * self.viewport.zoom;
        self.viewport.pan_y =
            self.canvas_size.1 * 0.5 - (rect.y + rect.h * 0.5) * self.viewport.zoom;
        self.show_inspector(window);
        cx.notify();
    }

    /// Current viewport zoom, captured alongside graph regions so PNG rendering
    /// mirrors the editor's visible card presentation at capture time.
    pub fn viewport_zoom(&self) -> f32 {
        self.viewport.zoom
    }

    // ---------------------------------------------------------------------
    // Control focus, keyboard activation and compact inspector sheet
    // ---------------------------------------------------------------------

    /// Persistent focus handle for one editor-owned control.
    fn control_focus(&mut self, key: ControlKey, cx: &mut Context<Self>) -> FocusHandle {
        self.control_focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// Drop dynamic focus handles that no longer name a control on screen.
    /// Static controls keep their persistent handle; detached/removed images
    /// do not accumulate in the focus map forever.
    fn prune_control_focus(&mut self) {
        let graph = &self.graph;
        self.control_focus.retain(|key, _| match key {
            ControlKey::DetachImage(image_id) => graph.image(*image_id).is_some(),
            _ => true,
        });
    }

    /// Make a toolbar/palette button focusable and activate it on click.
    /// GPUI dispatches focused stateful-div clicks for Enter/Space key-up too,
    /// so keyboard and pointer share the same click listener. Disabled controls
    /// get no focus handle, cursor, hover, or click handler at all.
    fn bind_control(
        &mut self,
        button: Stateful<Div>,
        key: ControlKey,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !enabled {
            return button;
        }
        let handle = self.control_focus(key, cx);
        button.track_focus(&handle).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                this.control_action(key, window, cx);
            },
        ))
    }

    /// Single activation path for click and keyboard (Enter/Space) on every
    /// editor-owned control. Behaviour mirrors the original click handlers.
    fn control_action(&mut self, key: ControlKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_menu && key != ControlKey::ToggleAdd {
            self.add_menu = false;
            cx.notify();
        }
        match key {
            ControlKey::Edit(command) => self.command(command, window, cx),
            ControlKey::Prefix => self.prefix_titles(window, cx),
            ControlKey::DismissTutorial => {
                self.tutorial = None;
                window.focus(&self.focus_handle);
                cx.notify();
            }
            ControlKey::ToggleFocus => self.toggle_focus_mode(window, cx),
            ControlKey::ToggleAdd => {
                self.add_menu = !self.add_menu;
                if self.add_menu {
                    self.control_focus(ControlKey::AddFunction, cx)
                        .focus(window);
                } else {
                    window.focus(&self.focus_handle);
                }
                cx.notify();
            }
            ControlKey::OpenWheel => self.toggle_tool_wheel(window, cx),
            ControlKey::ShelfSide => {
                self.shelf_right = !self.shelf_right;
                window.focus(&self.focus_handle);
                cx.notify();
            }
            ControlKey::ShelfColor => {
                let i = ink::SWATCHES
                    .iter()
                    .position(|&(color, _)| color == self.pen_color);
                let next = i.map_or(0, |i| (i + 1) % ink::SWATCHES.len());
                self.set_pen_color(ink::SWATCHES[next].0, window, cx);
            }
            ControlKey::ShowBrief => cx.emit(EditorEvent::ShowBrief),
            ControlKey::ShowPlan => {
                if !self.function_draft {
                    cx.emit(EditorEvent::ShowPlan);
                }
            }
            ControlKey::Run | ControlKey::InspectorRun => self.toggle_run(window, cx),
            ControlKey::ToggleInspector | ControlKey::SelectionDetails => {
                self.toggle_inspector(window, cx)
            }
            ControlKey::SheetClose => self.close_inspector(window, cx),
            ControlKey::Library | ControlKey::EmptyLibrary | ControlKey::ConfigureNode => {
                self.exit_draw(window, cx);
                self.cancel_wiring(cx);
                self.commit_active_node_drag(cx);
                let selected = match (key, self.selection) {
                    (ControlKey::ConfigureNode, Selection::Node(id)) => Some(id),
                    _ => None,
                };
                cx.emit(EditorEvent::NodeLibrary(selected));
            }
            ControlKey::AddFunction => {
                window.focus(&self.focus_handle);
                self.add_node(NodeKind::Function, window, cx);
            }
            ControlKey::AddSystem => {
                window.focus(&self.focus_handle);
                self.add_node(NodeKind::System, window, cx);
            }
            ControlKey::AddNote => {
                window.focus(&self.focus_handle);
                self.add_node(NodeKind::Note, window, cx);
            }
            ControlKey::ToolSelect => self.exit_draw(window, cx),
            ControlKey::ToolDraw => self.select_palette_tool(DrawTool::Pen, window, cx),
            ControlKey::ToolErase => self.select_palette_tool(DrawTool::Eraser, window, cx),
            ControlKey::ToolCapture => self.select_palette_tool(DrawTool::Capture, window, cx),
            ControlKey::Undo => {
                window.focus(&self.focus_handle);
                self.undo(window, cx);
            }
            ControlKey::Redo => {
                window.focus(&self.focus_handle);
                self.redo(window, cx);
            }
            ControlKey::ZoomOut => {
                window.focus(&self.focus_handle);
                self.zoom_by(1.0 / ZOOM_STEP, cx);
            }
            ControlKey::ZoomIn => {
                window.focus(&self.focus_handle);
                self.zoom_by(ZOOM_STEP, cx);
            }
            ControlKey::Fit => {
                window.focus(&self.focus_handle);
                self.fit_view(cx);
            }
            ControlKey::MarqueeKeep => {
                window.focus(&self.focus_handle);
                self.keep_region_as_ink(cx);
            }
            ControlKey::MarqueeCancel => {
                window.focus(&self.focus_handle);
                self.cancel_region_marquee(cx);
            }
            ControlKey::WireCancel => {
                window.focus(&self.focus_handle);
                self.cancel_wiring(cx);
            }
            ControlKey::CutWire => {
                if let Selection::Edge(edge_id) = self.selection {
                    self.disconnect_edge(edge_id, window, cx);
                }
            }
            ControlKey::EmptyAddFunction => self.add_node(NodeKind::Function, window, cx),
            ControlKey::EmptyAddSystem => self.add_node(NodeKind::System, window, cx),
            ControlKey::EmptyAddNote => self.add_node(NodeKind::Note, window, cx),
            ControlKey::AttachImage => self.pick_and_attach_images(cx),
            ControlKey::DeleteNode => {
                if let Selection::Node(node_id) = self.selection {
                    self.delete_node(node_id, window, cx);
                }
            }
            ControlKey::DisconnectWire => {
                if let Selection::Edge(edge_id) = self.selection {
                    window.focus(&self.focus_handle);
                    self.disconnect_edge(edge_id, window, cx);
                }
            }
            ControlKey::DetachImage(image_id) => {
                if let Selection::Node(node_id) = self.selection {
                    self.detach_image(node_id, image_id, window, cx);
                }
            }
            ControlKey::InkPen => self.select_palette_tool(DrawTool::Pen, window, cx),
            ControlKey::InkEraser => self.select_palette_tool(DrawTool::Eraser, window, cx),
            ControlKey::InkCapture => self.select_palette_tool(DrawTool::Capture, window, cx),
            ControlKey::EraseWhole => self.set_eraser_mode(EraseMode::WholeStroke, window, cx),
            ControlKey::EraseSegment => self.set_eraser_mode(EraseMode::Segment, window, cx),
            ControlKey::Swatch(index) => {
                if let Some((color, _)) = ink::SWATCHES.get(index) {
                    self.set_pen_color(*color, window, cx);
                }
            }
            ControlKey::Width(index) | ControlKey::ShelfWidth(index) => {
                if let Some((width, _)) = ink::WIDTHS.get(index) {
                    self.set_pen_width(*width, window, cx);
                }
            }
            ControlKey::ClearInk => self.clear_ink(window, cx),
            ControlKey::InkDone => {
                window.focus(&self.focus_handle);
                self.exit_draw(window, cx);
            }
        }
    }

    /// True when keyboard focus is on the canvas handle or on one of the
    /// editor-owned toolbar/palette controls (never on inspector text inputs).
    fn editor_control_focused(&self, window: &Window) -> bool {
        self.control_focus
            .values()
            .any(|handle| handle.is_focused(window))
    }

    /// Drop a pending marquee tap/press and any precise drag when the compact
    /// overlay or its controls interrupt the stage. The armed marquee and its
    /// ink survive so capture still requires two fresh deliberate taps.
    fn reset_sheet_gesture_consent(&mut self) -> bool {
        let pending = self.region_state.cancel_pending_tap();
        let precise = self.region_state.cancel_precise_drag();
        pending || precise
    }

    // A draft may occupy only part of a wide window inside the library.
    fn compact_inspector(&self, window: &Window) -> bool {
        let width = if self.function_draft && self.canvas_size.0 > 1. {
            self.canvas_size.0
        } else {
            f32::from(window.viewport_size().width)
        };
        width < d::COMPACT_WIDTH
    }

    fn show_inspector(&mut self, window: &Window) {
        if self.focus_mode {
            return;
        }
        self.compact_inspector_open = self.compact_inspector(window);
        self.floating_inspector_open = !self.compact_inspector_open;
    }

    /// Toggle the inspector from the view controls.
    fn toggle_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compact_inspector_open || self.floating_inspector_open {
            self.close_inspector(window, cx);
            return;
        }
        let _ = self.reset_sheet_gesture_consent();
        self.show_inspector(window);
        self.inspector_scroll.set_offset(point(px(0.0), px(0.0)));
        let toggle = self.control_focus(ControlKey::ToggleInspector, cx);
        window.focus(&toggle);
        cx.notify();
    }

    /// Close the inspector and return focus to its toolbar
    /// toggle. A no-op when the sheet is already closed.
    fn close_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compact_inspector_open && !self.floating_inspector_open {
            return;
        }
        self.floating_inspector_open = false;
        let _ = self.reset_sheet_gesture_consent();
        self.compact_inspector_open = false;
        let toggle = self.control_focus(ControlKey::ToggleInspector, cx);
        window.focus(&toggle);
        cx.notify();
    }

    /// Dismiss the compact sheet after a scrim press, Escape, palette tool
    /// gesture or Draw exit and hand keyboard focus back to the clear canvas so
    /// direct drawing/capture shortcuts keep working without another click.
    fn close_compact_inspector_to_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gesture_changed = self.reset_sheet_gesture_consent();
        let had_sheet = self.compact_inspector_open;
        if had_sheet {
            self.compact_inspector_open = false;
        }
        if had_sheet || gesture_changed {
            cx.notify();
        }
        window.focus(&self.focus_handle);
    }

    /// Replace the document with a proposed graph as ONE undoable action.
    ///
    /// Used when the user accepts a dictated graph proposal: the previous graph
    /// becomes the next Undo entry, transient state (selection, drag, wiring,
    /// in-progress ink and Draw mode) is cleared, the viewport is fitted to the
    /// new content, the inspector fields and thumbnail cache are refreshed for
    /// the new document, and a single `Changed` is emitted so autosave persists
    /// the accepted proposal.
    pub fn apply_proposal(&mut self, graph: Graph, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = self.graph.clone();
        // `fit_view = true`: undoing/redoing this replacement re-fits the
        // viewport for whichever document becomes current.
        self.history.record_with_fit(snapshot, None, true);
        self.replace_graph(graph);
        self.prune_thumbnails();
        self.invalidate_thumbnail_discovery();

        // Drop every transient interaction so nothing references the old graph.
        self.selection = Selection::None;
        self.drag = None;
        self.wiring = None;
        self.hovered_edge = None;
        self.hovered_port = None;
        self.inspector_error = None;
        self.wheel.dismiss();
        self.add_menu = false;
        self.ink_gesture = None;
        self.ink_draft.clear();
        self.region_state.cancel();
        self.tool = Tool::Select;
        self.floating_inspector_open = false;
        self.draw_tool = DrawTool::Pen;
        self.compact_inspector_open = false;
        self.inspector_scroll.set_offset(point(px(0.0), px(0.0)));
        self.history.break_coalescing();

        // Refresh thumbnails (keep previews whose exact content still belongs
        // to the new graph, forget removed/replaced images; missing ones decode
        // on next render) and re-sync the inspector inputs.
        self.ink_rev = self.ink_rev.wrapping_add(1);
        self.ink_cache.clear();
        self.sync_inputs(window, cx);

        // Fit the viewport to the accepted graph (nodes + any freehand ink).
        self.auto_fit = true;
        if self.canvas_size.0 > 1.0 && self.canvas_size.1 > 1.0 {
            self.viewport = Viewport::fit(
                &model::visible_bounds(&self.graph),
                self.canvas_size.0,
                self.canvas_size.1,
            );
            self.needs_fit = false;
        } else {
            self.needs_fit = true;
        }

        window.focus(&self.focus_handle);
        cx.emit(EditorEvent::Changed(GraphChange::Inputs));
        cx.emit(EditorEvent::Message(
            "Applied the proposed graph — Undo restores the previous graph.".to_string(),
        ));
        cx.notify();
    }

    // ---------------------------------------------------------------------
    // Coordinate helpers and hit testing
    // ---------------------------------------------------------------------

    fn to_local(&self, window_pos: gpui::Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.canvas_bounds.get()?;
        Some((
            f32::from(window_pos.x - bounds.origin.x),
            f32::from(window_pos.y - bounds.origin.y),
        ))
    }

    fn point_in_canvas(&self, local: (f32, f32)) -> bool {
        self.canvas_size.0 > 1.0
            && self.canvas_size.1 > 1.0
            && local.0 >= 0.0
            && local.1 >= 0.0
            && local.0 <= self.canvas_size.0
            && local.1 <= self.canvas_size.1
    }

    /// True when `local` lies over the real interactive compact inspector
    /// sheet (not the scrim). Mouse moves there must keep propagating so GPUI
    /// can schedule control tooltips.
    fn pointer_over_compact_sheet(&self, local: (f32, f32)) -> bool {
        self.compact_inspector_open
            && matches!(
                compact_stage_hit(self.canvas_size, true, local),
                CompactStageHit::Sheet
            )
    }

    /// Topmost port under a canvas-local point (canvas-local screen pixels).
    fn port_at(&self, local: (f32, f32)) -> Option<(NodeId, PortSide, usize)> {
        let zoom = self.viewport.zoom;
        let reach = port_hit_radius(zoom) + 1.0;
        let mut best: Option<(f32, NodeId, PortSide, usize)> = None;
        for node in self.graph.nodes() {
            if self.folded.contains_key(&node.id) || !model::visual_kind(node.kind).has_ports() {
                continue;
            }
            for side in [PortSide::Input, PortSide::Output] {
                for pin in 0..model::pins(node, side).map_or(1, <[String]>::len) {
                    let w = model::pin_position(node, side, pin);
                    let s = self.viewport.world_to_screen(w.0, w.1);
                    let d = dist(local, s);
                    if d <= reach && best.is_none_or(|(bd, _, _, _)| d < bd) {
                        best = Some((d, node.id, side, pin));
                    }
                }
            }
        }
        best.map(|(_, id, side, pin)| (id, side, pin))
    }

    /// Topmost node card under a canvas-local point.
    fn node_at(&self, local: (f32, f32)) -> Option<NodeId> {
        let (wx, wy) = self.viewport.screen_to_world(local.0, local.1);
        self.graph
            .nodes()
            .iter()
            .rev()
            .find(|node| {
                self.folded
                    .get(&node.id)
                    .map(|frame| frame.rect)
                    .unwrap_or_else(|| model::node_rect(node))
                    .contains(wx, wy)
            })
            .map(|node| node.id)
    }

    // Graph::node is a linear scan. Index once per pass, without retaining
    // references or indices across edits, undo, or document replacement.
    fn wire_nodes(&self) -> HashMap<NodeId, &crate::graph::Node> {
        if self.graph.edges().is_empty() {
            return HashMap::new();
        }
        self.graph.nodes().iter().map(|n| (n.id, n)).collect()
    }

    fn wire_points_for(
        &self,
        edge: &Edge,
        from: &crate::graph::Node,
        to: &crate::graph::Node,
        clip: Option<(f32, f32, f32, f32)>,
    ) -> Option<Vec<(f32, f32)>> {
        let a = self.folded.get(&edge.from);
        let b = self.folded.get(&edge.to);
        if a.is_some() && a == b {
            return None;
        }
        let start = a.map_or_else(
            || model::edge_position(from, PortSide::Output, edge.output.as_deref()),
            |frame| frame.rect.port(PortSide::Output),
        );
        let end = b.map_or_else(
            || model::edge_position(to, PortSide::Input, edge.input.as_deref()),
            |frame| frame.rect.port(PortSide::Input),
        );
        if clip.is_some_and(|bounds| !geometry::wire_intersects(start, end, &self.viewport, bounds))
        {
            return None;
        }
        Some(wire_points(start, end, &self.viewport))
    }

    /// Nearest wire within [`WIRE_HIT_PX`] of a canvas-local point.
    fn edge_at(&self, local: (f32, f32)) -> Option<EdgeId> {
        let mut best: Option<(f32, EdgeId)> = None;
        let nodes = self.wire_nodes();
        let (x, y) = local;
        let r = WIRE_HIT_PX;
        let clip = Some((x - r, y - r, x + r, y + r));
        for edge in self.graph.edges() {
            let (Some(from), Some(to)) = (nodes.get(&edge.from), nodes.get(&edge.to)) else {
                continue;
            };
            let Some(points) = self.wire_points_for(edge, from, to, clip) else {
                continue;
            };
            let (d, _) = dist_to_polyline(local, &points);
            if d <= WIRE_HIT_PX && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, edge.id));
            }
        }
        best.map(|(_, id)| id)
    }

    // ---------------------------------------------------------------------
    // Measurement, history and selection
    // ---------------------------------------------------------------------

    /// Called once per prepaint with the canvas bounds. Fits the view the
    /// first time we learn the real canvas size and keeps it fitted across
    /// resizes until the user pans or zooms manually. Returns true when the
    /// canvas size changed so the caller can schedule a follow-up frame
    /// (entity notifications fired during prepaint are otherwise dropped).
    fn on_canvas_measured(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) -> bool {
        let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if size.0 <= 1.0 || size.1 <= 1.0 {
            return false;
        }
        let changed =
            (size.0 - self.canvas_size.0).abs() > 0.5 || (size.1 - self.canvas_size.1).abs() > 0.5;
        if !changed {
            return false;
        }
        // A resize changes stage/overlay geometry: never let a pre-resize
        // press or first tap pair with a later one. The marquee/ink stay.
        self.region_state.cancel_pending_tap();
        if !self.auto_fit && !self.needs_fit && self.canvas_size.0 > 1. {
            self.viewport.pan_x += (size.0 - self.canvas_size.0) * 0.5;
            self.viewport.pan_y += (size.1 - self.canvas_size.1) * 0.5;
        }
        self.canvas_size = size;
        if self.needs_fit || self.auto_fit {
            self.viewport = Viewport::fit(&model::visible_bounds(&self.graph), size.0, size.1);
            self.needs_fit = false;
            cx.notify();
            return true;
        }
        true
    }

    fn set_selection(&mut self, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection == selection && self.selected.len() <= 1 {
            return;
        }
        // Selecting a node/wire or clearing the selection dismisses any
        // pending capture marquee/taps.
        self.region_state.cancel();
        self.selection = selection;
        self.selected.clear();
        if let Selection::Node(id) = selection {
            self.selected.push(id);
        }
        if selection == Selection::None {
            self.floating_inspector_open = false;
        }
        self.inspector_error = None;
        self.inspector_scroll.set_offset(point(px(0.0), px(0.0)));
        self.history.break_coalescing();
        self.sync_inputs(window, cx);
        cx.notify();
    }

    fn valid_selection(&self) -> Selection {
        match self.selection {
            Selection::Node(id) if self.graph.node(id).is_some() => Selection::Node(id),
            Selection::Edge(id) if self.graph.edge(id).is_some() => Selection::Edge(id),
            _ => Selection::None,
        }
    }

    /// After undo/redo or another whole-graph replacement, drop references
    /// that may no longer exist and re-sync the inspector fields.
    fn after_graph_replaced(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wiring = None;
        self.hovered_port = None;
        self.hovered_edge = None;
        self.drag = None;
        self.wheel.dismiss();
        self.add_menu = false;
        self.ink_gesture = None;
        self.ink_draft.clear();
        self.region_state.cancel();
        self.ink_rev = self.ink_rev.wrapping_add(1);
        self.inspector_error = None;
        self.selection = self.valid_selection();
        let present: std::collections::HashSet<_> =
            self.graph.nodes().iter().map(|n| n.id).collect();
        self.selected.retain(|id| present.contains(id));
        if self.selection == Selection::None {
            self.selected.clear();
        }
        if self.selection == Selection::None && self.tool == Tool::Select {
            self.floating_inspector_open = false;
            self.compact_inspector_open = false;
        }
        self.bookmark = self.bookmark.filter(|i| *i < self.graph.bookmarks().len());
        self.prune_thumbnails();
        self.invalidate_thumbnail_discovery();
        self.sync_inputs(window, cx);
        cx.notify();
    }

    /// Replace the whole document and drop every cached card display.
    ///
    /// Whole-graph replacement can reuse node ids with different kind, title,
    /// or body (undo/redo, proposal, or another document), so no entry from
    /// the previous graph may survive.
    fn replace_graph(&mut self, graph: Graph) {
        self.run.clear();
        self.node_displays.replace_graph(&mut self.graph, graph);
    }

    /// Apply one node edit and invalidate its cached card display when any
    /// display-affecting field was supplied. Coordinate-only edits keep the
    /// entry hot.
    fn apply_node_edit(&mut self, node_id: NodeId, edit: NodeEdit) -> anyhow::Result<()> {
        self.node_displays
            .apply_node_edit(&mut self.graph, node_id, edit)
    }

    /// Tell the thumbnail discovery cache that the graph's image store or
    /// attachments changed, so the next render rescans once.
    fn invalidate_thumbnail_discovery(&mut self) {
        self.image_rev = self.image_rev.wrapping_add(1);
    }

    /// Drop cached/pending thumbnails whose exact immutable content is no
    /// longer present in the graph (detach, delete, undo/redo, replacement).
    fn prune_thumbnails(&mut self) {
        self.thumbnails.retain_images(self.graph.images());
    }

    /// Commit the live position of an active node drag and emit at most one
    /// final `Changed` (plus the usual release message) so the parent persists
    /// the final layout. Shared by release, focus loss, missed release and mode
    /// transitions; Escape uses [`Self::cancel_drag`] instead.
    fn commit_active_node_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(finished) = finish_node_drag_state(&mut self.drag, &mut self.history) else {
            return false;
        };
        if finished.emit_changed {
            self.lesson_moved();
            cx.emit(EditorEvent::Changed(self.graph.position_change()));
        }
        cx.notify();
        true
    }

    /// Fit the viewport to the current document (nodes + ink). Returns `false`
    /// when the canvas has not been measured yet (the caller then defers the
    /// fit via `needs_fit`).
    fn fit_viewport_to_content(&mut self) -> bool {
        if self.canvas_size.0 <= 1.0 || self.canvas_size.1 <= 1.0 {
            return false;
        }
        self.viewport = Viewport::fit(
            &model::visible_bounds(&self.graph),
            self.canvas_size.0,
            self.canvas_size.1,
        );
        true
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (title, body) = match self.selection {
            Selection::Node(id) => self
                .graph
                .node(id)
                .map(|node| (node.title.clone(), node.body.clone()))
                .unwrap_or_default(),
            _ => (String::new(), String::new()),
        };
        let title_differs = self.title_input.read(cx).value().as_ref() != title;
        let body_differs = self.body_input.read(cx).value().as_ref() != body;
        self.syncing_inputs = true;
        self.sync_values(window, cx);
        if title_differs {
            self.title_input
                .update(cx, |state, cx| state.set_value(title, window, cx));
        }
        if body_differs {
            self.body_input
                .update(cx, |state, cx| state.set_value(body, window, cx));
        }
        self.syncing_inputs = false;
    }

    // ---------------------------------------------------------------------
    // Inspector text editing
    // ---------------------------------------------------------------------

    fn on_title_changed(&mut self, cx: &mut Context<Self>) {
        if self.syncing_inputs {
            return;
        }
        let Selection::Node(id) = self.selection else {
            return;
        };
        let value: SharedString = self.title_input.read(cx).value();
        let Some(node) = self.graph.node(id) else {
            return;
        };
        if node.title == value.as_ref() {
            return;
        }
        self.region_state.cancel();
        let coalesce = Some(Coalesce::Title(id));
        let snapshot = (!self.history.coalesces_with(coalesce)).then(|| self.graph.clone());
        let edit = NodeEdit {
            title: Some(value.to_string()),
            ..Default::default()
        };
        match self.apply_node_edit(id, edit) {
            Ok(()) => {
                self.history.record_optional(snapshot, coalesce);
                self.inspector_error = None;
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                cx.notify();
            }
            Err(err) => {
                self.inspector_error = Some(err.to_string());
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't update the title: {err}"
                )));
                cx.notify();
            }
        }
    }

    fn on_body_changed(&mut self, cx: &mut Context<Self>) {
        if self.syncing_inputs {
            return;
        }
        let Selection::Node(id) = self.selection else {
            return;
        };
        let value: SharedString = self.body_input.read(cx).value();
        let Some(node) = self.graph.node(id) else {
            return;
        };
        if node.body == value.as_ref() {
            return;
        }
        self.region_state.cancel();
        let coalesce = Some(Coalesce::Body(id));
        let snapshot = (!self.history.coalesces_with(coalesce)).then(|| self.graph.clone());
        let edit = NodeEdit {
            body: Some(value.to_string()),
            ..Default::default()
        };
        match self.apply_node_edit(id, edit) {
            Ok(()) => {
                self.history.record_optional(snapshot, coalesce);
                self.inspector_error = None;
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                cx.notify();
            }
            Err(err) => {
                self.inspector_error = Some(err.to_string());
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't update the description: {err}"
                )));
                cx.notify();
            }
        }
    }

    // ---------------------------------------------------------------------
    // Stylus / freehand drawing
    // ---------------------------------------------------------------------

    /// Switch into Draw mode (idempotent) with the requested instrument.
    /// Shortcuts and palette property changes never auto-open the compact
    /// palette sheet, so the very first stroke starts on the clear stage.
    fn enter_draw(&mut self, draw_tool: DrawTool, window: &mut Window, cx: &mut Context<Self>) {
        // Choosing a tool/mode is an explicit editor switch: drop any pending
        // marquee/tap/drag (a recognized rectangle stays as ordinary ink).
        self.region_state.cancel();
        let entered = self.tool != Tool::Draw;
        if entered {
            // Cancel every editing interaction so the primary pointer can only
            // draw: no node drags, pans, wiring or stale selection/badge.
            self.commit_active_node_drag(cx);
            self.drag = None;
            self.ink_gesture = None;
            self.wiring = None;
            self.hovered_edge = None;
            self.hovered_port = None;
            self.inspector_error = None;
            self.inspector_scroll.set_offset(point(px(0.0), px(0.0)));
            self.tool = Tool::Draw;
            self.set_selection(Selection::None, window, cx);
        }
        self.draw_tool = draw_tool;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    /// Leave Draw mode and restore normal Select/Move graph editing. In the
    /// compact layout, leaving Draw closes the inspector sheet when Draw
    /// opened it and returns focus to the canvas (never the toggle, so a
    /// trailing Enter/Space cannot pop the sheet back open).
    fn exit_draw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != Tool::Draw {
            window.focus(&self.focus_handle);
            return;
        }
        self.region_state.cancel();
        if self.ink_gesture.take().is_some() {
            self.ink_draft.clear();
            self.ink_rev = self.ink_rev.wrapping_add(1);
        }
        self.tool = Tool::Select;
        self.floating_inspector_open = false;
        self.draw_tool = DrawTool::Pen;
        self.hovered_edge = None;
        self.hovered_port = None;
        self.drag = None;
        self.inspector_scroll.set_offset(point(px(0.0), px(0.0)));
        self.compact_inspector_open = false;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    fn set_draw_tool(&mut self, draw_tool: DrawTool, window: &mut Window, cx: &mut Context<Self>) {
        if self.function_draft {
            return;
        }
        if self.tool != Tool::Draw {
            self.enter_draw(draw_tool, window, cx);
            return;
        }
        window.focus(&self.focus_handle);
        self.region_state.cancel();
        self.draw_tool = draw_tool;
        cx.notify();
    }

    /// Explicit palette tool choice (Pen/Eraser/Capture): select the tool,
    /// dismiss the compact sheet and put focus on the clear stage so the next
    /// press starts the gesture instead of landing on the palette/scrim.
    fn select_palette_tool(
        &mut self,
        draw_tool: DrawTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_draw_tool(draw_tool, window, cx);
        self.close_compact_inspector_to_canvas(window, cx);
    }

    fn set_eraser_mode(&mut self, mode: EraseMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != Tool::Draw {
            self.eraser_mode = mode;
            self.enter_draw(DrawTool::Eraser, window, cx);
            return;
        }
        window.focus(&self.focus_handle);
        self.region_state.cancel();
        if self.eraser_mode != mode || self.draw_tool != DrawTool::Eraser {
            self.eraser_mode = mode;
            self.draw_tool = DrawTool::Eraser;
            cx.notify();
        }
    }

    fn set_pen_color(&mut self, color: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != Tool::Draw {
            self.enter_draw(DrawTool::Pen, window, cx);
        }
        self.region_state.cancel();
        self.draw_tool = DrawTool::Pen;
        self.pen_color = color;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    fn set_pen_width(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != Tool::Draw {
            self.enter_draw(self.draw_tool, window, cx);
        }
        self.region_state.cancel();
        self.pen_width = width;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    /// Remove every stroke as one undoable action (single `Changed`).
    fn clear_ink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        self.region_state.cancel();
        if self.graph.strokes().is_empty() {
            cx.notify();
            return;
        }
        // A Clear click cannot land mid-stroke (the pen owns the pointer), but
        // drop any gesture defensively so the snapshot is unambiguous.
        if self.ink_gesture.take().is_some() {
            self.ink_rev = self.ink_rev.wrapping_add(1);
        }
        let snapshot = self.graph.clone();
        self.graph.clear_strokes();
        self.history.record(snapshot, None);
        self.history.break_coalescing();
        self.ink_rev = self.ink_rev.wrapping_add(1);
        cx.emit(EditorEvent::Changed(GraphChange::Inputs));
        cx.notify();
    }

    fn begin_pen_gesture(
        &mut self,
        local: (f32, f32),
        button: MouseButton,
        cx: &mut Context<Self>,
    ) {
        if self.tool != Tool::Draw || self.ink_gesture.is_some() {
            return;
        }
        self.region_state.cancel();
        let (wx, wy) = self.viewport.screen_to_world(local.0, local.1);
        if !wx.is_finite() || !wy.is_finite() {
            return;
        }
        let pressure = ink::pointer_pressure().clamp(0.0, 1.0);
        self.ink_draft.clear();
        let mut stroke = Stroke {
            points: Vec::with_capacity(64),
            color: self.pen_color,
            width: self.pen_width,
        };
        // The press itself is the first sample, so a tap without movement
        // becomes a single-point round dot.
        stroke.points.push(InkPoint {
            x: wx,
            y: wy,
            pressure,
        });
        self.ink_gesture = Some(InkGesture::Pen(PenGesture { stroke, button }));
        self.pointer_local = Some(local);
        self.hovered_edge = None;
        self.hovered_port = None;
        cx.notify();
    }

    fn begin_erase_gesture(
        &mut self,
        local: (f32, f32),
        button: MouseButton,
        mode: EraseMode,
        cx: &mut Context<Self>,
    ) {
        if self.tool != Tool::Draw || self.ink_gesture.is_some() {
            return;
        }
        self.region_state.cancel();
        let (wx, wy) = self.viewport.screen_to_world(local.0, local.1);
        if !wx.is_finite() || !wy.is_finite() {
            return;
        }
        // Work on a private copy of the stroke list for live preview; the graph
        // itself is only touched once, when the gesture commits.
        let mut scratch = self.graph.strokes().to_vec();
        let zoom = self.viewport.zoom.max(0.01);
        let radius = ink::ERASER_RADIUS_PX / zoom;
        let changed = match mode {
            EraseMode::WholeStroke => {
                ink::erase_whole_strokes(&mut scratch, (wx, wy), (wx, wy), radius)
            }
            EraseMode::Segment => {
                ink::erase_segment_strokes(&mut scratch, (wx, wy), (wx, wy), radius)
            }
        };
        self.ink_gesture = Some(InkGesture::Erase(EraseGesture {
            button,
            mode,
            last_world: (wx, wy),
            scratch,
            changed,
        }));
        self.pointer_local = Some(local);
        self.hovered_edge = None;
        self.hovered_port = None;
        // The visible base ink source switches from graph strokes to scratch.
        self.ink_rev = self.ink_rev.wrapping_add(1);
        cx.notify();
    }

    fn extend_ink_gesture(&mut self, raw_local: (f32, f32), cx: &mut Context<Self>) {
        let local = ink::clamp_to_surface(raw_local, self.canvas_size);
        let zoom = self.viewport.zoom.max(0.01);
        let (wx, wy) = self.viewport.screen_to_world(local.0, local.1);
        if !wx.is_finite() || !wy.is_finite() {
            return;
        }
        let pressure = ink::pointer_pressure().clamp(0.0, 1.0);
        let mut preview_changed = false;
        let mut scratch_changed = false;
        if let Some(gesture) = self.ink_gesture.as_mut() {
            match gesture {
                InkGesture::Pen(g) => {
                    let point = InkPoint {
                        x: wx,
                        y: wy,
                        pressure,
                    };
                    preview_changed = ink::append_ink_sample(
                        &mut g.stroke,
                        point,
                        ink::MIN_POINT_SPACING_PX / zoom,
                    );
                }
                InkGesture::Erase(g) => {
                    let radius = ink::ERASER_RADIUS_PX / zoom;
                    let from = g.last_world;
                    let changed = match g.mode {
                        EraseMode::WholeStroke => {
                            ink::erase_whole_strokes(&mut g.scratch, from, (wx, wy), radius)
                        }
                        EraseMode::Segment => {
                            ink::erase_segment_strokes(&mut g.scratch, from, (wx, wy), radius)
                        }
                    };
                    g.last_world = (wx, wy);
                    if changed {
                        g.changed = true;
                        scratch_changed = true;
                    }
                }
            }
        }
        if scratch_changed {
            self.ink_rev = self.ink_rev.wrapping_add(1);
            preview_changed = true;
        }
        if preview_changed {
            cx.notify();
        }
    }

    /// Commit or discard the active pen/erase gesture. A commit records one
    /// whole-graph snapshot (one undo step), applies the change atomically and
    /// emits exactly one `Changed` for autosave. Routine ink commits stay
    /// quiet on the `Message` channel: the inline palette status already
    /// reports the sketch and the join to the model brief, and per-stroke
    /// banners would cover the bottom of the canvas while drawing. Only
    /// failures surface a `Message`.
    fn finish_ink_gesture(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(gesture) = self.ink_gesture.take() else {
            return;
        };
        self.ink_draft.clear();
        match gesture {
            InkGesture::Pen(g) => {
                if commit && !g.stroke.points.is_empty() {
                    // Recognize a near-rectangle on pen tip up, but commit the
                    // stroke first as ordinary ink so nothing is ever lost if
                    // the user keeps it or cancels the marquee. The stroke is
                    // still committed even when the transient marquee is armed.
                    let stroke_index = self.graph.strokes().len();
                    let recognized = if self.tool == Tool::Draw && self.draw_tool == DrawTool::Pen {
                        let zoom = self.viewport.zoom.max(0.01);
                        crate::gesture::recognize_rectangle(&g.stroke.points, zoom)
                    } else {
                        None
                    };
                    let snapshot = self.graph.clone();
                    match self.graph.add_stroke(g.stroke) {
                        Ok(()) => {
                            self.history.record(snapshot, None);
                            self.history.break_coalescing();
                            self.ink_rev = self.ink_rev.wrapping_add(1);
                            cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                            if let Some(region) = recognized
                                && stroke_index < self.graph.strokes().len()
                            {
                                self.region_state.arm_recognized(region, stroke_index);
                            }
                        }
                        Err(err) => {
                            cx.emit(EditorEvent::Message(format!(
                                "Couldn't add the ink stroke: {err}"
                            )));
                        }
                    }
                }
            }
            InkGesture::Erase(g) => {
                if commit && g.changed {
                    let snapshot = self.graph.clone();
                    match self.graph.replace_strokes(g.scratch) {
                        Ok(()) => {
                            self.history.record(snapshot, None);
                            self.history.break_coalescing();
                            self.ink_rev = self.ink_rev.wrapping_add(1);
                            cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                        }
                        Err(err) => {
                            self.ink_rev = self.ink_rev.wrapping_add(1);
                            cx.emit(EditorEvent::Message(format!(
                                "Couldn't erase the ink: {err}"
                            )));
                        }
                    }
                } else {
                    // Preview ends; the visible base switches back to graph ink.
                    self.ink_rev = self.ink_rev.wrapping_add(1);
                }
            }
        }
        cx.notify();
    }

    /// Discard an in-progress pen/erase gesture without touching the graph.
    /// Returns `true` when a gesture was active.
    fn cancel_ink_gesture(&mut self, cx: &mut Context<Self>) -> bool {
        if self.ink_gesture.take().is_none() {
            return false;
        }
        self.ink_draft.clear();
        self.ink_rev = self.ink_rev.wrapping_add(1);
        self.history.break_coalescing();
        cx.notify();
        true
    }

    /// Canvas focus was lost: finish any active stroke instead of leaving a
    /// stuck gesture (e.g. window deactivated while the pen was down). Moving
    /// focus to an editor-owned toolbar/palette control or inspector input
    /// keeps an armed marquee (only an in-progress precise drag is dropped);
    /// real window focus loss cancels all pending capture state.
    fn on_editor_blur(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.wheel.dismiss() {
            cx.notify();
        }
        if self.ink_gesture.is_some() {
            self.finish_ink_gesture(true, cx);
        }
        if matches!(self.drag, Some(Drag::Box { .. })) {
            self.drag = None;
            cx.notify();
        }
        // A drag whose release was lost while focus was elsewhere must keep
        // its tracked position and commit once rather than stay half-open.
        self.commit_active_node_drag(cx);
        let internal_focus = window.is_window_active()
            && (self.editor_control_focused(window) || self.editing_inspector(window, cx));
        if internal_focus {
            if self.reset_sheet_gesture_consent() {
                cx.notify();
            }
        } else if self.region_state.cancel() {
            cx.notify();
        }
    }

    // ---------------------------------------------------------------------
    // Rectangle capture marquee + precise drag
    // ---------------------------------------------------------------------

    /// Monotonic timestamp used for explicit pen/mouse down/up timing.
    fn gesture_now(&self) -> Duration {
        self.gesture_clock.elapsed()
    }

    /// Drop any pending capture marquee/tap/precise drag and refresh.
    fn cancel_region_pending(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.region_state.cancel();
        if changed {
            cx.notify();
        }
        changed
    }

    fn begin_precise_region_drag(
        &mut self,
        local: (f32, f32),
        world: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        if self.tool != Tool::Draw || self.draw_tool != DrawTool::Capture {
            return;
        }
        if self.region_state.begin_precise_drag(local, world) {
            self.pointer_local = Some(local);
            self.hovered_edge = None;
            self.hovered_port = None;
            cx.notify();
        }
    }

    fn extend_precise_region_drag(&mut self, raw_local: (f32, f32), cx: &mut Context<Self>) {
        if self.region_state.precise_drag().is_none() {
            return;
        }
        let local = ink::clamp_to_surface(raw_local, self.canvas_size);
        let (wx, wy) = self.viewport.screen_to_world(local.0, local.1);
        if !wx.is_finite() || !wy.is_finite() {
            return;
        }
        if self.region_state.update_precise_drag(local, (wx, wy)) {
            self.pointer_local = Some(local);
            cx.notify();
        }
    }

    /// Finish the Capture tool's precise drag. Arms a transient marquee (no
    /// ink stroke) when the dragged rectangle meets the minimum screen size.
    fn finish_precise_region_drag(
        &mut self,
        up_local: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.region_state.precise_drag().is_none() {
            return false;
        }
        let zoom = self.viewport.zoom.max(0.01);
        let (local, world) = match up_local {
            Some(raw) => {
                let clamped = ink::clamp_to_surface(raw, self.canvas_size);
                let world = self.viewport.screen_to_world(clamped.0, clamped.1);
                let world = (world.0.is_finite() && world.1.is_finite()).then_some(world);
                (Some(clamped), world)
            }
            None => (None, None),
        };
        // A tiny/invalid drag simply vanishes (no marquee, no message spam).
        let _ = self.region_state.finish_precise_drag(local, world, zoom);
        if let Some(local) = local {
            self.pointer_local = Some(local);
        }
        cx.notify();
        true
    }

    /// Explicit "Keep as ink": dismiss the marquee, leaving the recognized
    /// rectangle stroke in the graph as ordinary ink.
    fn keep_region_as_ink(&mut self, cx: &mut Context<Self>) {
        let had_marquee = self.region_state.marquee().is_some();
        if self.region_state.cancel() {
            if had_marquee {
                cx.emit(EditorEvent::Message(
                    "Rectangle kept as regular ink.".to_string(),
                ));
            }
            cx.notify();
        }
    }

    /// Cancel/dismiss the marquee (button, Esc, outside contact, etc.) while
    /// keeping the drawn rectangle as ordinary ink. Never emits Capture.
    fn cancel_region_marquee(&mut self, cx: &mut Context<Self>) {
        let _ = self.cancel_region_pending(cx);
    }

    /// Complete a double-tapped capture: remove the recognized box stroke from
    /// saved ink (precise drags have none), clear the marquee and emit exactly
    /// one `EditorEvent::Capture(region)`.
    fn finish_region_capture(&mut self, captured: CapturedRegion, cx: &mut Context<Self>) {
        if let Some(index) = captured.stroke_index
            && index < self.graph.strokes().len()
        {
            let snapshot = self.graph.clone();
            let mut strokes = self.graph.strokes().to_vec();
            strokes.remove(index);
            match self.graph.replace_strokes(strokes) {
                Ok(()) => {
                    self.history.record(snapshot, None);
                    self.history.break_coalescing();
                    self.ink_rev = self.ink_rev.wrapping_add(1);
                    cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                }
                Err(err) => {
                    self.region_state.cancel();
                    self.ink_rev = self.ink_rev.wrapping_add(1);
                    cx.emit(EditorEvent::Message(format!(
                        "Couldn't clear the captured rectangle from ink: {err}"
                    )));
                    cx.notify();
                    return;
                }
            }
        }
        // end_contact already cleared the marquee; cancel also drops any
        // pending tap / duplicate state so no second Capture can fire.
        self.region_state.cancel();
        let pointer_local = self
            .pointer_local
            .filter(|local| self.point_in_canvas(*local));
        self.pointer_local = pointer_local;
        cx.emit(EditorEvent::Capture(captured.region));
        cx.notify();
    }

    // ---------------------------------------------------------------------
    // Graph mutations
    // ---------------------------------------------------------------------

    fn spawn_position(&self, kind: NodeKind) -> (f32, f32) {
        let (w, h) = if self.canvas_size.0 > 1.0 {
            self.canvas_size
        } else {
            (640.0, 440.0)
        };
        let (centre_x, centre_y) = self.viewport.screen_to_world(w * 0.5, h * 0.5);
        let vkind = model::visual_kind(kind);
        let mut x = centre_x - NODE_W * 0.5;
        let mut y = centre_y - vkind.card_height() * 0.5;
        // Cascade away from occupied spots so repeated adds do not pile up.
        for _ in 0..48 {
            let crowded = self
                .graph
                .nodes()
                .iter()
                .any(|node| (node.x - x).abs() < 36.0 && (node.y - y).abs() < 30.0);
            if !crowded {
                break;
            }
            x += 34.0;
            y += 30.0;
        }
        clamp_world_pos(x, y)
    }

    fn add_node(&mut self, kind: NodeKind, window: &mut Window, cx: &mut Context<Self>) {
        self.region_state.cancel();
        self.exit_draw(window, cx);
        let (x, y) = self.spawn_position(kind);
        let snapshot = self.graph.clone();
        match self.graph.add_node(kind, "", "", x, y) {
            Ok(id) => {
                self.node_displays.remove(id);
                self.history.record(snapshot, None);
                self.wiring = None;
                self.hovered_port = None;
                self.hovered_edge = None;
                self.drag = None;
                self.set_selection(Selection::Node(id), window, cx);
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                self.show_inspector(window);
                // Let the user start typing the title immediately.
                self.title_input
                    .update(cx, |state, cx| state.focus(window, cx));
                cx.notify();
            }
            Err(err) => {
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't add a {} node: {err}",
                    kind.label()
                )));
                cx.notify();
            }
        }
    }

    /// Validate and remap the complete saved workflow before changing history.
    pub fn place_function(
        &mut self,
        function: &Graph,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let next = self.graph.insert_function(function)?;
        self.commit_placement(next, window, cx);
        Ok(())
    }

    /// A multi-node placement is one edit, including the automatic re-fit
    /// when undoing or redoing it. Never run the newly placed nodes.
    pub fn commit_placement(&mut self, next: Graph, window: &mut Window, cx: &mut Context<Self>) {
        self.history.record_with_fit(self.graph.clone(), None, true);
        self.replace_graph(next);
        self.selection = Selection::None;
        self.after_graph_replaced(window, cx);
        self.fit_view(cx);
        self.close_inspector(window, cx);
        window.focus(&self.focus_handle);
        cx.emit(EditorEvent::Changed(GraphChange::Inputs));
        cx.notify();
    }

    /// Commit the whole definition in one undo step. An invalid pin change
    /// leaves both the document and history untouched.
    pub fn place_template(
        &mut self,
        template: &crate::store::NodeTemplate,
        target: Option<NodeId>,
        input_values: Option<std::collections::BTreeMap<String, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let mut next = self.graph.clone();
        let id = if let Some(id) = target {
            id
        } else {
            let (mut x, mut y) = self.spawn_position(NodeKind::Function);
            let h = d::card::FUNCTION_BODY
                + d::card::pin_rows(&template.blueprint) as f32 * d::card::PIN_ROW;
            y -= (h - d::card::FUNCTION_BODY) * 0.5;
            // Prefer an open slot near the current view, even in a dense graph.
            let origin = (x, y);
            for (dx, dy) in [
                (0., 0.),
                (1., 0.),
                (-1., 0.),
                (0., 1.),
                (0., -1.),
                (1., 1.),
                (-1., 1.),
                (1., -1.),
                (-1., -1.),
            ] {
                (x, y) = clamp_world_pos(origin.0 + dx * (NODE_W + 60.), origin.1 + dy * (h + 36.));
                if !self.graph.nodes().iter().any(|n| {
                    let r = model::node_rect(n);
                    x < r.right() + 18.
                        && x + NODE_W + 18. > r.x
                        && y < r.bottom() + 18.
                        && y + h + 18. > r.y
                }) {
                    break;
                }
            }
            next.add_node(NodeKind::Function, "", "", x, y)?
        };
        next.edit_node(
            id,
            NodeEdit {
                title: Some(template.title.clone()),
                body: Some(template.description.clone()),
                blueprint: Some(Some(template.blueprint.clone())),
                input_values,
                ..Default::default()
            },
        )?;
        if next != self.graph {
            self.history.record(self.graph.clone(), None);
            self.replace_graph(next);
            self.after_graph_replaced(window, cx);
            cx.emit(EditorEvent::Changed(GraphChange::Inputs));
        }
        self.set_selection(Selection::Node(id), window, cx);
        if target.is_none() {
            self.close_inspector(window, cx);
            self.fit_view(cx);
        }
        window.focus(&self.focus_handle);
        cx.notify();
        Ok(())
    }

    fn delete_node(&mut self, node_id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        self.region_state.cancel();
        let snapshot = self.graph.clone();
        match self.graph.remove_node(node_id) {
            Ok(removed) => {
                self.run.clear();
                self.node_displays.remove(node_id);
                self.prune_thumbnails();
                self.invalidate_thumbnail_discovery();
                self.history.record(snapshot, None);
                let kind = removed.node.kind.label();
                let name = model::display_title(&removed.node);
                let wires = removed.removed_edges.len();
                if self.selection == Selection::Node(node_id) {
                    self.selection = Selection::None;
                    self.selected.clear();
                }
                self.selection = self.valid_selection();
                if self.wiring.is_some_and(|w| w.from == node_id) {
                    self.wiring = None;
                }
                self.hovered_port = None;
                self.hovered_edge = None;
                self.drag = None;
                self.inspector_error = None;
                self.sync_inputs(window, cx);
                window.focus(&self.focus_handle);
                let detail = if wires > 0 {
                    format!(
                        " and {wires} attached wire{}",
                        if wires == 1 { "" } else { "s" }
                    )
                } else {
                    String::new()
                };
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                cx.emit(EditorEvent::Message(format!(
                    "Removed {kind} “{name}”{detail}."
                )));
                cx.notify();
            }
            Err(err) => {
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't remove the node: {err}"
                )));
                cx.notify();
            }
        }
    }

    fn disconnect_edge(&mut self, edge_id: EdgeId, window: &mut Window, cx: &mut Context<Self>) {
        self.region_state.cancel();
        let snapshot = self.graph.clone();
        match self.graph.disconnect(edge_id) {
            Ok(removed) => {
                self.run.clear();
                self.history.record(snapshot, None);
                let from_name = model::node_name(&self.graph, removed.from);
                let to_name = model::node_name(&self.graph, removed.to);
                if self.selection == Selection::Edge(edge_id) {
                    self.selection = Selection::None;
                }
                self.selection = self.valid_selection();
                if self.hovered_edge == Some(edge_id) {
                    self.hovered_edge = None;
                }
                window.focus(&self.focus_handle);
                self.sync_inputs(window, cx);
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                cx.emit(EditorEvent::Message(format!(
                    "Disconnected “{from_name}” → “{to_name}”. Both nodes are untouched."
                )));
                cx.notify();
            }
            Err(err) => {
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't disconnect the wire: {err}"
                )));
                cx.notify();
            }
        }
    }

    fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.selection {
            Selection::Node(id) => self.delete_node(id, window, cx),
            Selection::Edge(id) => self.disconnect_edge(id, window, cx),
            Selection::None => {}
        }
    }

    fn nudge_selection(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let Selection::Node(id) = self.selection else {
            return;
        };
        if self.drag.is_some() {
            return;
        }
        self.region_state.cancel();
        let coalesce = Some(Coalesce::Nudge(id));
        let snapshot = (!self.history.coalesces_with(coalesce)).then(|| self.graph.clone());
        let positions = editing::translated(&self.graph, &self.selected, dx, dy);
        match self.graph.move_nodes(&positions) {
            Ok(()) => {
                self.history.record_optional(snapshot, coalesce);
                self.lesson_moved();
                cx.emit(EditorEvent::Changed(self.graph.position_change()));
                cx.notify();
            }
            Err(err) => {
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't move the node: {err}"
                )));
                cx.notify();
            }
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.cancel_drag(window, cx);
            return;
        }
        let Some((previous, fit)) = self.history.step_undo(self.graph.clone()) else {
            cx.emit(EditorEvent::Message("Nothing to undo.".to_string()));
            return;
        };
        let change = previous.change_from(&self.graph);
        self.replace_graph(previous);
        self.history.break_coalescing();
        self.after_graph_replaced(window, cx);
        if fit {
            // Undoing a whole-document replacement (accepting a proposal):
            // bring the previous document back fully framed in one step.
            self.auto_fit = true;
            self.needs_fit = !self.fit_viewport_to_content();
            cx.notify();
        }
        cx.emit(EditorEvent::Changed(change));
        cx.emit(EditorEvent::Message("Undid the last change.".to_string()));
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        let Some((next, fit)) = self.history.step_redo(self.graph.clone()) else {
            cx.emit(EditorEvent::Message("Nothing to redo.".to_string()));
            return;
        };
        let change = next.change_from(&self.graph);
        self.replace_graph(next);
        self.history.break_coalescing();
        self.after_graph_replaced(window, cx);
        if fit {
            self.auto_fit = true;
            self.needs_fit = !self.fit_viewport_to_content();
            cx.notify();
        }
        cx.emit(EditorEvent::Changed(change));
        cx.emit(EditorEvent::Message("Redid the change.".to_string()));
    }

    // ---------------------------------------------------------------------
    // Viewport controls
    // ---------------------------------------------------------------------

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let (w, h) = self.canvas_size;
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        self.region_state.cancel();
        self.viewport
            .zoom_towards((w * 0.5, h * 0.5), self.viewport.zoom * factor);
        self.auto_fit = false;
        cx.notify();
    }

    pub fn can_leave_canvas(&self) -> bool {
        self.drag.is_none()
            && self.ink_gesture.is_none()
            && !self.wheel.is_open()
            && !self.add_menu
            && self.pending_pick.is_none()
            && self.region_state.precise_drag().is_none()
            && self.wiring.is_none()
    }

    pub fn fit_view(&mut self, cx: &mut Context<Self>) {
        self.region_state.cancel();
        if self.canvas_size.0 <= 1.0 || self.canvas_size.1 <= 1.0 {
            self.needs_fit = true;
            self.auto_fit = true;
            cx.notify();
            return;
        }
        self.viewport = Viewport::fit(
            &model::visible_bounds(&self.graph),
            self.canvas_size.0,
            self.canvas_size.1,
        );
        self.needs_fit = false;
        self.auto_fit = true;
        cx.notify();
    }

    fn on_scroll(
        &mut self,
        event: &ScrollWheelEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.wheel.is_open() || self.drag.is_some() {
            cx.stop_propagation();
            return;
        }
        self.wheel.cancel_pending();
        let (w, h) = self.canvas_size;
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        // While the compact sheet is open the stage is covered by the scrim:
        // wheel over it is inert (the sheet body scrolls itself separately).
        if self.compact_inspector_open {
            cx.stop_propagation();
            return;
        }
        let local = self
            .to_local(event.position)
            .filter(|local| self.point_in_canvas(*local))
            .unwrap_or((w * 0.5, h * 0.5));
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / 24.0,
        };
        if lines.abs() < 1e-4 {
            return;
        }
        // Pan/zoom dismisses a pending marquee/tap/precise drag.
        let cancelled = self.region_state.cancel();
        // Scroll up (positive) zooms in. Exponential response keeps trackpad
        // precision scrolling smooth.
        let factor = (lines * 0.085).exp();
        let old = self.viewport.zoom;
        let z = self.viewport.zoom_towards(local, old * factor);
        if (z - old).abs() > 1e-5 || cancelled {
            self.auto_fit = false;
            cx.notify();
        }
        cx.stop_propagation();
    }

    // ---------------------------------------------------------------------
    // Wiring
    // ---------------------------------------------------------------------

    fn cancel_wiring(&mut self, cx: &mut Context<Self>) {
        if self.wiring.take().is_some() {
            self.hovered_port = None;
            cx.notify();
        }
    }

    fn on_output_port_pressed(
        &mut self,
        node_id: NodeId,
        pin: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        if self.tool == Tool::Draw || self.graph.node(node_id).is_none() {
            return;
        }
        let local = self.to_local(event.position).unwrap_or((0.0, 0.0));
        self.pointer_local = Some(local);
        self.drag = None;
        self.hovered_edge = None;
        // Clicking the source jack again cancels the pending wire.
        if self
            .wiring
            .is_some_and(|w| w.from == node_id && w.pin == pin)
        {
            self.cancel_wiring(cx);
            return;
        }
        self.wiring = Some(Wiring {
            from: node_id,
            pin,
            held: true,
        });
        self.set_selection(Selection::Node(node_id), window, cx);
        self.hovered_port = self.port_at(local);
        cx.notify();
    }

    fn connect_input(
        &mut self,
        node_id: NodeId,
        pin: usize,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        if self.tool == Tool::Draw {
            return;
        }
        let local = self.to_local(position).unwrap_or((0.0, 0.0));
        self.pointer_local = Some(local);
        let Some(wiring) = self.wiring else {
            self.set_selection(Selection::Node(node_id), window, cx);
            cx.emit(EditorEvent::Message(
                "To wire nodes, click an output jack (right side) first, then click an input jack (left side)."
                    .to_string(),
            ));
            cx.notify();
            return;
        };
        let from = wiring.from;
        if let Err(reason) = model::pin_precheck(&self.graph, from, wiring.pin, node_id, pin) {
            self.hovered_port = Some((node_id, PortSide::Input, pin));
            cx.emit(EditorEvent::Message(format!(
                "Can't connect those nodes: {reason}."
            )));
            cx.notify();
            return;
        }
        let snapshot = self.graph.clone();
        let output = self
            .graph
            .node(from)
            .and_then(|n| model::pin_name(n, PortSide::Output, wiring.pin))
            .map(str::to_owned);
        let input = self
            .graph
            .node(node_id)
            .and_then(|n| model::pin_name(n, PortSide::Input, pin))
            .map(str::to_owned);
        match self.graph.connect_ports(from, output, node_id, input) {
            Ok(edge_id) => {
                self.run.clear();
                self.history.record(snapshot, None);
                self.wiring = None;
                self.hovered_port = None;
                self.hovered_edge = None;
                self.set_selection(Selection::Edge(edge_id), window, cx);
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                cx.notify();
            }
            Err(err) => {
                self.hovered_port = Some((node_id, PortSide::Input, pin));
                cx.emit(EditorEvent::Message(format!(
                    "Can't connect those nodes: {err}"
                )));
                cx.notify();
            }
        }
    }

    fn pending_wire_visual(&self) -> Option<canvas::PendingWire> {
        let wiring = self.wiring?;
        let source = self.graph.node(wiring.from)?;
        let local = self.pointer_local.unwrap_or((0.0, 0.0));
        let start_world = model::pin_position(source, PortSide::Output, wiring.pin);
        let pointer_world = self.viewport.screen_to_world(local.0, local.1);

        let (state, end_world) = match self.hovered_port {
            Some((target_id, PortSide::Input, pin)) => match self.graph.node(target_id) {
                Some(target) => {
                    let end = model::pin_position(target, PortSide::Input, pin);
                    let state = if model::pin_precheck(
                        &self.graph,
                        wiring.from,
                        wiring.pin,
                        target_id,
                        pin,
                    )
                    .is_ok()
                    {
                        canvas::PendingState::Snapped
                    } else {
                        canvas::PendingState::Invalid
                    };
                    (state, end)
                }
                None => (canvas::PendingState::Free, pointer_world),
            },
            _ => (canvas::PendingState::Free, pointer_world),
        };
        Some(canvas::PendingWire {
            points: wire_points(start_world, end_world, &self.viewport),
            state,
        })
    }

    // ---------------------------------------------------------------------
    // Images
    // ---------------------------------------------------------------------

    /// Open the native image picker asynchronously. The picker, file reads,
    /// deep image validation, and thumbnail decoding all run off the UI
    /// thread; the target node is pinned by id when the dialog opens, and the
    /// weak entity handle makes a completion for a replaced/closed editor a
    /// harmless no-op.
    fn pick_and_attach_images(&mut self, cx: &mut Context<Self>) {
        let Selection::Node(node_id) = self.selection else {
            return;
        };
        if self.graph.node(node_id).is_none() {
            return;
        }
        if self.pending_pick.is_some() {
            cx.emit(EditorEvent::Message(
                "The image picker is already open — finish or cancel it first.".to_string(),
            ));
            cx.notify();
            return;
        }
        self.pick_seq = self.pick_seq.wrapping_add(1);
        let generation = self.pick_seq;
        self.pending_pick = Some(generation);
        let target_name = model::quoted_name(&self.graph, node_id);
        cx.emit(EditorEvent::Message(format!(
            "Choose PNG, JPEG or WebP images for {target_name}…"
        )));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let picked = rfd::AsyncFileDialog::new()
                .set_title("Attach images")
                .add_filter("Images (PNG, JPEG, WebP)", &["png", "jpg", "jpeg", "webp"])
                .pick_files()
                .await;
            let paths: Vec<PathBuf> = picked
                .map(|handles| {
                    handles
                        .into_iter()
                        .map(|handle| handle.path().to_path_buf())
                        .collect()
                })
                .unwrap_or_default();
            // Reading files, deeply validating image payloads, and decoding
            // downsampled previews all happen on the background executor,
            // never on the UI thread.
            let prepared = if paths.is_empty() {
                Vec::new()
            } else {
                cx.background_executor()
                    .spawn(async move { model::read_and_preview_all(&paths) })
                    .await
            };
            // If the editor entity was replaced or dropped while the dialog
            // was open, `update` fails silently and the stale result is lost.
            let _ = this.update(cx, |this, cx| {
                this.finish_pick(generation, node_id, prepared, cx);
            });
        })
        .detach();
    }

    /// Apply the files returned by the picker on the UI thread. Runs only if
    /// the editor still exists and `generation` is the latest pick.
    fn finish_pick(
        &mut self,
        generation: u64,
        node_id: NodeId,
        prepared: Vec<model::PreparedImage>,
        cx: &mut Context<Self>,
    ) {
        if self.pending_pick != Some(generation) {
            return;
        }
        self.pending_pick = None;
        if prepared.is_empty() {
            cx.emit(EditorEvent::Message(
                "Image picker closed — nothing selected.".to_string(),
            ));
            cx.notify();
            return;
        }
        if self.graph.node(node_id).is_none() {
            cx.emit(EditorEvent::Message(
                "The target node was removed before the images finished loading — nothing was attached."
                    .to_string(),
            ));
            cx.notify();
            return;
        }

        self.region_state.cancel();
        let snapshot = self.graph.clone();
        let outcome = model::attach_prepared(&mut self.graph, node_id, prepared);
        // Seed the cache with previews decoded on the background thread —
        // including for files whose bytes were deduplicated against an
        // existing image — bound to the current graph content identity.
        self.prune_thumbnails();
        for (image_id, preview) in outcome.previews {
            if let Some(image) = self.graph.image(image_id) {
                self.thumbnails.store(image, preview);
            }
        }
        if outcome.attached > 0 {
            self.invalidate_thumbnail_discovery();
            self.history.record(snapshot, None);
            cx.emit(EditorEvent::Changed(GraphChange::Inputs));
        }
        let still_selected = self.selection == Selection::Node(node_id);
        if outcome.errors.is_empty() {
            if still_selected {
                self.inspector_error = None;
            }
        } else if still_selected {
            self.inspector_error = Some(outcome.errors.join("\n"));
        }

        let mut parts: Vec<String> = Vec::new();
        if outcome.attached > 0 {
            parts.push(format!(
                "Attached {} image{} to {}",
                outcome.attached,
                if outcome.attached == 1 { "" } else { "s" },
                model::quoted_name(&self.graph, node_id)
            ));
        }
        if outcome.already_attached > 0 {
            parts.push(format!(
                "{} image{} already attached",
                outcome.already_attached,
                if outcome.already_attached == 1 {
                    " was"
                } else {
                    "s were"
                }
            ));
        }
        if !outcome.errors.is_empty() {
            parts.push(format!(
                "{} file{} rejected",
                outcome.errors.len(),
                if outcome.errors.len() == 1 { "" } else { "s" }
            ));
        }
        if parts.is_empty() {
            parts.push("No images were attached".to_string());
        }
        cx.emit(EditorEvent::Message(format!("{}.", parts.join(" · "))));
        cx.notify();
    }

    /// Kick off bounded background decoding for thumbnails currently on screen
    /// (visible cards' first image + every image in the selected inspector),
    /// refilling entries that were evicted by pan/zoom/selection changes.
    /// Called while rendering; the cache (including failures) guarantees each
    /// demanded image is decoded at most once and never on the UI thread. The
    /// render pass itself only reads cached thumbnails.
    fn ensure_thumbnails(&mut self, cx: &mut Context<Self>) {
        fn push_demanded<'a>(
            demanded: &mut Vec<&'a crate::graph::StoredImage>,
            image: &'a crate::graph::StoredImage,
        ) {
            if !demanded.iter().any(|existing| existing.id == image.id) {
                demanded.push(image);
            }
        }

        let jobs = {
            let Self {
                graph,
                viewport,
                canvas_size,
                selection,
                thumbnails,
                thumbnail_discovery,
                image_rev,
                ..
            } = self;
            let images = graph.images();
            let mut demanded: Vec<&crate::graph::StoredImage> = Vec::new();
            // Selected inspector images have priority when demand exceeds the
            // cache bound; every attachment row can be scrolled into view.
            if let Selection::Node(node_id) = *selection
                && let Some(node) = graph.node(node_id)
            {
                for image_id in &node.image_ids {
                    if let Some(image) = graph.image(*image_id) {
                        push_demanded(&mut demanded, image);
                    }
                }
            }
            // Node cards paint their first attached image; only cards inside
            // the same cull margin as render_canvas can actually show one.
            for node in graph.nodes() {
                let Some(image_id) = node.image_ids.first() else {
                    continue;
                };
                let rect = model::node_rect(node);
                let (sx, sy, sw, sh) = viewport.rect_screen(&rect);
                if sx + sw < -CARD_CULL_MARGIN
                    || sy + sh < -CARD_CULL_MARGIN
                    || sx > canvas_size.0 + CARD_CULL_MARGIN
                    || sy > canvas_size.1 + CARD_CULL_MARGIN
                {
                    continue;
                }
                if let Some(image) = graph.image(*image_id) {
                    push_demanded(&mut demanded, image);
                }
            }
            thumbnail_discovery.claim_for_demand(*image_rev, images, &demanded, thumbnails)
        };
        for job in jobs {
            let bytes = Arc::clone(job.bytes());
            cx.spawn(async move |this, cx| {
                let decoded = cx
                    .background_executor()
                    .spawn(async move { model::decode_thumbnail(bytes.as_ref()) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.thumbnails.complete(&job, decoded) {
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    pub fn detach_image(
        &mut self,
        node_id: NodeId,
        image_id: ImageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .graph
            .image(image_id)
            .map(model::image_name)
            .unwrap_or_else(|| "image".to_string());
        self.region_state.cancel();
        let snapshot = self.graph.clone();
        match self.graph.detach_image(node_id, image_id) {
            Ok(()) => {
                self.prune_thumbnails();
                self.invalidate_thumbnail_discovery();
                self.history.record(snapshot, None);
                self.inspector_error = None;
                window.focus(&self.focus_handle);
                cx.emit(EditorEvent::Changed(GraphChange::Inputs));
                cx.emit(EditorEvent::Message(format!(
                    "Removed “{name}” from {}.",
                    model::quoted_name(&self.graph, node_id)
                )));
                cx.notify();
            }
            Err(err) => {
                self.inspector_error = Some(err.to_string());
                cx.emit(EditorEvent::Message(format!(
                    "Couldn't remove the image: {err}"
                )));
                cx.notify();
            }
        }
    }

    // ---------------------------------------------------------------------
    // Mouse handling
    // ---------------------------------------------------------------------

    fn on_surface_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        // Draw mode owns the primary pointer; the capture-phase window handler
        // in `on_window_mouse_down` starts strokes and stops this handler.
        if self.tool == Tool::Draw {
            return;
        }
        let Some(local) = self.to_local(event.position) else {
            return;
        };
        self.pointer_local = Some(local);
        if self.wiring.is_some() {
            // Clicking empty surface cancels the pending wire.
            self.cancel_wiring(cx);
            return;
        }
        if event.modifiers.shift {
            self.hovered_edge = None;
            self.floating_inspector_open = false;
            self.drag = Some(Drag::Box { start_local: local });
            cx.notify();
            return;
        }
        if let Some(edge_id) = self.edge_at(local) {
            self.drag = None;
            self.hovered_edge = Some(edge_id);
            self.set_selection(Selection::Edge(edge_id), window, cx);
            self.show_inspector(window);
            cx.notify();
            return;
        }
        self.hovered_edge = None;
        self.drag = Some(Drag::Pan {
            start_local: local,
            start_pan: (self.viewport.pan_x, self.viewport.pan_y),
            moved: false,
        });
        if self.selection != Selection::None {
            self.set_selection(Selection::None, window, cx);
        }
        self.arm_wheel_hold(local, window, cx);
        cx.notify();
    }

    fn on_surface_middle_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        let Some(local) = self.to_local(event.position) else {
            return;
        };
        self.pointer_local = Some(local);
        self.hovered_edge = None;
        self.drag = Some(Drag::Pan {
            start_local: local,
            start_pan: (self.viewport.pan_x, self.viewport.pan_y),
            moved: false,
        });
        cx.notify();
    }

    fn on_surface_right_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        // In Draw mode the right button (and a tablet eraser mapped to it)
        // erases instead of deselecting.
        if self.tool == Tool::Draw {
            return;
        }
        if self.wiring.is_some() {
            self.cancel_wiring(cx);
            return;
        }
        self.drag = None;
        if self.selection != Selection::None {
            self.set_selection(Selection::None, window, cx);
        }
        if let Some(local) = self.to_local(event.position)
            && self.wheel_empty_at(local)
        {
            self.open_tool_wheel(local, window, cx);
        }
        cx.notify();
    }

    fn begin_node_press(
        &mut self,
        node_id: NodeId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        if self.tool == Tool::Draw {
            return;
        }
        if self.wiring.take().is_some() {
            self.hovered_port = None;
        }
        let Some(node) = self.graph.node(node_id) else {
            return;
        };
        let (orig_x, orig_y) = (node.x, node.y);
        let local = self.to_local(event.position).unwrap_or((0.0, 0.0));
        self.pointer_local = Some(local);
        self.hovered_edge = None;
        self.hovered_port = None;
        if event.modifiers.shift {
            self.toggle_selected(node_id, window, cx);
            return;
        }
        if !self.selected.contains(&node_id)
            || event.click_count >= 2 && !self.folded.contains_key(&node_id)
        {
            self.set_selection(Selection::Node(node_id), window, cx);
        }
        self.axes = [None; 2];
        self.drag = Some(Drag::Node {
            id: node_id,
            start_local: local,
            orig_x,
            orig_y,
            moved: false,
            notified: false,
            notified_at: None,
        });
        cx.notify();
    }

    /// Window-wide mouse move (registered per frame from the canvas painter)
    /// so drags and the pending wire keep tracking outside any individual
    /// element, including outside the canvas itself.
    fn on_window_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.to_local(event.position) else {
            return;
        };
        if self.wheel.track(local, event.pressed_button) {
            return;
        }
        let inside = self.point_in_canvas(local);
        self.pointer_local = Some(local);

        // Precise Capture drag owns the pointer and shows a live marquee
        // preview without creating ink.
        if self.region_state.precise_drag().is_some() {
            if event.pressed_button != Some(MouseButton::Left) {
                let _ = self.finish_precise_region_drag(Some(local), cx);
                return;
            }
            self.extend_precise_region_drag(local, cx);
            cx.stop_propagation();
            return;
        }
        // A contact tracking a double-tap inside the marquee never draws ink.
        if self.region_state.is_tracking_tap() {
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // An active pen/erase gesture owns the pointer, wherever it moves.
        if self.ink_gesture.is_some() {
            let expected = self.ink_gesture.as_ref().map(InkGesture::button);
            if expected.is_some() && event.pressed_button != expected {
                // The release was lost (e.g. window lost focus mid-stroke):
                // commit what has been drawn instead of leaving a stuck gesture.
                self.finish_ink_gesture(true, cx);
                return;
            }
            self.extend_ink_gesture(local, cx);
            cx.stop_propagation();
            return;
        }

        // A node drag whose primary release was lost (window switch, missed
        // up event) must not keep following later pointer moves: commit the
        // last tracked position and leave the drag idle.
        if matches!(self.drag, Some(Drag::Node { .. }))
            && event.pressed_button != Some(MouseButton::Left)
        {
            self.commit_active_node_drag(cx);
            return;
        }

        if let Some(drag) = self.drag {
            let draw_mode_pan = self.tool == Tool::Draw && matches!(drag, Drag::Pan { .. });
            match drag {
                Drag::Box { .. } => {
                    if event.pressed_button != Some(MouseButton::Left) {
                        self.drag = None;
                    }
                    cx.notify();
                }
                Drag::Pan {
                    start_local,
                    start_pan,
                    moved,
                } => {
                    let nx = start_pan.0 + (local.0 - start_local.0);
                    let ny = start_pan.1 + (local.1 - start_local.1);
                    let moved =
                        moved || (nx - start_pan.0).abs() > 2.0 || (ny - start_pan.1).abs() > 2.0;
                    if (nx - self.viewport.pan_x).abs() > 0.01
                        || (ny - self.viewport.pan_y).abs() > 0.01
                        || moved
                            != self
                                .drag
                                .as_ref()
                                .is_some_and(|d| matches!(d, Drag::Pan { moved: true, .. }))
                    {
                        if (nx - start_pan.0).abs() > 0.01 || (ny - start_pan.1).abs() > 0.01 {
                            self.auto_fit = false;
                        }
                        self.viewport.pan_x = nx;
                        self.viewport.pan_y = ny;
                        self.drag = Some(Drag::Pan {
                            start_local,
                            start_pan,
                            moved,
                        });
                        cx.notify();
                    }
                }
                Drag::Node {
                    id,
                    start_local,
                    orig_x,
                    orig_y,
                    moved,
                    ..
                } => {
                    if !moved && dist(start_local, local) < 2. {
                        return;
                    }
                    let zoom = self.viewport.zoom;
                    let target = (
                        orig_x + (local.0 - start_local.0) / zoom,
                        orig_y + (local.1 - start_local.1) / zoom,
                    );
                    let (snapped, axes) = arrange::snap(
                        &self.graph,
                        &self.selected,
                        id,
                        target,
                        zoom,
                        self.grid,
                        self.guides,
                    );
                    if self.axes != axes {
                        self.axes = axes;
                        cx.notify();
                    }
                    let local = (
                        start_local.0 + (snapped.0 - orig_x) * zoom,
                        start_local.1 + (snapped.1 - orig_y) * zoom,
                    );
                    let outcome = advance_node_drag(
                        &mut self.drag,
                        &mut self.graph,
                        &mut self.history,
                        local,
                        self.viewport.zoom,
                        Instant::now(),
                        &self.selected,
                    );
                    if let Some(err) = outcome.error {
                        cx.emit(EditorEvent::Message(format!(
                            "Couldn't move the node: {err}"
                        )));
                        cx.notify();
                    } else if outcome.position_changed {
                        // Notify the parent once on the first edit, then only
                        // throttled dirty refreshes while dragging; the final
                        // committed `Changed` is emitted when the drag ends.
                        if outcome.emit_changed {
                            cx.emit(EditorEvent::Changed(self.graph.position_change()));
                        }
                        cx.notify();
                    }
                }
            }
            if draw_mode_pan {
                cx.stop_propagation();
            }
            return;
        }

        // Draw mode never paints while merely hovering: only the cursor preview
        // follows the pointer, and graph hover affordances stay cleared.
        if self.tool == Tool::Draw {
            let mut changed = false;
            if self.hovered_edge.take().is_some() {
                changed = true;
            }
            if self.hovered_port.take().is_some() {
                changed = true;
            }
            if inside || changed {
                cx.notify();
            }
            // Let hover moves over the real compact sheet bubble so GPUI can
            // dispatch Close/Pen/swatch tooltips. The scrim and clear stage
            // still consume moves so no canvas hover leaks through the overlay.
            if inside && !self.pointer_over_compact_sheet(local) {
                cx.stop_propagation();
            }
            return;
        }

        if !inside {
            let mut changed = false;
            if self.hovered_edge.take().is_some() {
                changed = true;
            }
            if self.hovered_port.take().is_some() {
                changed = true;
            }
            if changed {
                cx.notify();
            }
            return;
        }

        if self.wiring.is_some() {
            // The pending wire follows every move; hovered jack drives the
            // snap / invalid feedback.
            let new_port = self.port_at(local);
            if new_port != self.hovered_port {
                self.hovered_port = new_port;
            }
            cx.notify();
            return;
        }

        let new_port = self.port_at(local);
        let new_edge = if new_port.is_some() || self.node_at(local).is_some() {
            None
        } else {
            self.edge_at(local)
        };
        let mut changed = false;
        if new_port != self.hovered_port {
            self.hovered_port = new_port;
            changed = true;
        }
        if new_edge != self.hovered_edge {
            self.hovered_edge = new_edge;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn on_window_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Finish the precise Capture drag on primary release.
        if event.button == MouseButton::Left && self.region_state.precise_drag().is_some() {
            let local = self.to_local(event.position);
            let _ = self.finish_precise_region_drag(local, cx);
            cx.stop_propagation();
            return;
        }
        // Physical pen/mouse tap stream for the marquee: use explicit down/up
        // timestamps (never the OS click_count), require both ends inside the
        // region, and never commit a dot/stroke for a tap.
        if event.button == MouseButton::Left && self.region_state.is_tracking_tap() {
            let up_local = self.to_local(event.position);
            let up_world = up_local.and_then(|local| {
                let world = self.viewport.screen_to_world(local.0, local.1);
                (world.0.is_finite() && world.1.is_finite()).then_some(world)
            });
            let at = self.gesture_now();
            match self.region_state.end_contact(up_local, up_world, at) {
                ContactEnd::Captured(captured) => self.finish_region_capture(captured, cx),
                ContactEnd::TapPending | ContactEnd::Invalid | ContactEnd::None => {
                    cx.notify();
                }
            }
            cx.stop_propagation();
            return;
        }
        // A pen or eraser gesture is committed by releasing the button that
        // started it, even if the pointer is now outside the canvas/window.
        if let Some(active_button) = self.ink_gesture.as_ref().map(InkGesture::button)
            && event.button == active_button
        {
            if let Some(local) = self.to_local(event.position) {
                self.pointer_local = Some(local);
                self.extend_ink_gesture(local, cx);
            }
            self.finish_ink_gesture(true, cx);
            cx.stop_propagation();
            return;
        }
        if event.button != MouseButton::Left && event.button != MouseButton::Middle {
            return;
        }
        if let Some(Drag::Box { start_local }) = self.drag {
            self.drag = None;
            if let Some(end) = self.to_local(event.position) {
                self.select_box(start_local, end, window, cx);
            }
            cx.notify();
            return;
        }
        if let Some(Drag::Node { moved, .. }) = self.drag {
            // A drag must never resize the stage under the pointer.
            if !moved && self.selected.len() <= 1 && self.tutorial.is_none() {
                self.show_inspector(window);
            }
            self.commit_active_node_drag(cx);
            return;
        }
        if let Some(Drag::Pan { .. }) = self.drag.take() {
            cx.notify();
        }
    }

    /// Window-wide mouse-down handler (capture phase, registered from the
    /// canvas painter before node/port/button handlers run).
    ///
    /// In Draw mode it claims every press that lands on the graph surface:
    /// primary button draws with the pen (or erases when the Eraser tool is
    /// active), the right button / tablet eraser erases, and the middle button
    /// pans. Stopping propagation guarantees no node drag, wire selection,
    /// port click or floating badge click can fire from that press.
    fn on_window_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A fresh press while a node drag is still active means its release
        // was lost: commit the tracked position before handling the new press.
        self.commit_active_node_drag(cx);
        // Compact overlay owns every stage press while open, in both Select
        // and Draw mode. True sheet controls/fields (including the Input)
        // receive the event normally; a scrim press dismisses the sheet and is
        // fully consumed so it can never draw ink, erase, select, pan, start a
        // marquee or count as a marquee tap. This window capture path also
        // covers native Wayland/X11 tablet events dispatched as GPUI mouse
        // input.
        if self.compact_inspector_open
            && let Some(local) = self.to_local(event.position)
        {
            match compact_stage_hit(self.canvas_size, true, local) {
                CompactStageHit::Sheet => return,
                CompactStageHit::Scrim => {
                    cx.stop_propagation();
                    self.close_compact_inspector_to_canvas(window, cx);
                    return;
                }
                CompactStageHit::None => {}
            }
        }
        if self.tool == Tool::Draw {
            let Some(local) = self.to_local(event.position) else {
                return;
            };
            if !self.point_in_canvas(local) {
                return;
            }
            // The marquee action bar floats inside the canvas; let its Keep as
            // ink / Cancel buttons handle clicks in the bubble phase.
            if event.button == MouseButton::Left && self.marquee_bar_contains(local) {
                return;
            }
            match event.button {
                MouseButton::Left => {
                    window.focus(&self.focus_handle);
                    cx.stop_propagation();
                    // A fresh press while a gesture is still open means its
                    // release was lost (e.g. window switched mid-stroke):
                    // commit that stroke first so it can neither swallow this
                    // press nor get connected to the new stroke.
                    if self.ink_gesture.is_some() {
                        self.finish_ink_gesture(true, cx);
                    }
                    if self.region_state.precise_drag().is_some() {
                        return;
                    }
                    self.pointer_local = Some(local);
                    // X11/Windows/macOS may deliver an eraser tip as a primary
                    // (Left) press with native eraser state; it must erase and
                    // must never become a marquee tap or region drag.
                    if crate::tablet::is_eraser() {
                        let _ = self.cancel_region_pending(cx);
                        let mode = self.eraser_mode;
                        self.begin_erase_gesture(local, MouseButton::Left, mode, cx);
                        return;
                    }
                    let world = self.viewport.screen_to_world(local.0, local.1);
                    if self.region_state.marquee().is_some() {
                        let now = self.gesture_now();
                        match self.region_state.begin_contact(local, world, now) {
                            ContactStart::Inside => {
                                // Tap candidate: swallow the press so no dot or
                                // stroke is created while waiting for tap two.
                                cx.notify();
                                return;
                            }
                            ContactStart::CancelledOutside => {
                                cx.notify();
                                // The Capture tool can immediately start a new
                                // precise drag from this outside press. Pen and
                                // eraser consume the press as a dismissal (no
                                // stray dot on a canceling outside click).
                                if self.draw_tool == DrawTool::Capture {
                                    self.begin_precise_region_drag(local, world, cx);
                                }
                                return;
                            }
                            ContactStart::NoMarquee => {}
                        }
                    }
                    match self.draw_tool {
                        DrawTool::Pen => {
                            self.begin_pen_gesture(local, MouseButton::Left, cx);
                            self.arm_wheel_hold(local, window, cx);
                        }
                        DrawTool::Eraser => {
                            let mode = self.eraser_mode;
                            self.begin_erase_gesture(local, MouseButton::Left, mode, cx);
                            self.arm_wheel_hold(local, window, cx);
                        }
                        DrawTool::Capture => {
                            self.begin_precise_region_drag(local, world, cx);
                        }
                    }
                }
                MouseButton::Right => {
                    // Right button and stylus eraser tips erase regardless of
                    // the selected instrument, using the chosen eraser mode.
                    window.focus(&self.focus_handle);
                    cx.stop_propagation();
                    if self.ink_gesture.is_some() {
                        self.finish_ink_gesture(true, cx);
                    }
                    let cancelled_region = self.cancel_region_pending(cx);
                    self.pointer_local = Some(local);
                    let mode = self.eraser_mode;
                    self.begin_erase_gesture(local, MouseButton::Right, mode, cx);
                    if !cancelled_region {
                        self.arm_wheel_right(local);
                    }
                }
                MouseButton::Middle => {
                    window.focus(&self.focus_handle);
                    cx.stop_propagation();
                    if self.ink_gesture.is_some() {
                        self.finish_ink_gesture(true, cx);
                    }
                    let _ = self.cancel_region_pending(cx);
                    self.pointer_local = Some(local);
                    self.hovered_edge = None;
                    self.hovered_port = None;
                    self.drag = Some(Drag::Pan {
                        start_local: local,
                        start_pan: (self.viewport.pan_x, self.viewport.pan_y),
                        moved: false,
                    });
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        // Select mode: any pending capture state is dismissed, and clicking
        // outside the canvas cancels a pending wire.
        let _ = self.region_state.cancel();
        if self.wiring.is_none() || event.button != MouseButton::Left {
            return;
        }
        let Some(local) = self.to_local(event.position) else {
            return;
        };
        if !self.point_in_canvas(local) {
            self.cancel_wiring(cx);
        }
    }

    // ---------------------------------------------------------------------
    // Keyboard handling
    // ---------------------------------------------------------------------

    fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cancelled) =
            cancel_node_drag_state(&mut self.drag, &mut self.graph, &mut self.history)
        {
            if cancelled.moved {
                self.sync_inputs(window, cx);
                cx.emit(EditorEvent::Changed(self.graph.position_change()));
                cx.emit(EditorEvent::Message("Move cancelled.".to_string()));
            }
            cx.notify();
            return;
        }
        if matches!(self.drag, Some(Drag::Box { .. })) {
            self.drag = None;
            cx.notify();
            return;
        }
        let Some(Drag::Pan {
            start_pan, moved, ..
        }) = self.drag.take()
        else {
            return;
        };
        self.viewport.pan_x = start_pan.0;
        self.viewport.pan_y = start_pan.1;
        if moved {
            cx.emit(EditorEvent::Message("Panning cancelled.".to_string()));
        }
        cx.notify();
    }

    /// Escape priority: cancel a precise region drag or an active ink
    /// stroke/erase first, then a drag, then a pending marquee (keeping the
    /// drawn rectangle as ink), then a pending wire, then exit Draw mode, then
    /// clear the selection.
    fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wheel.is_open() {
            self.wheel.dismiss();
            cx.notify();
            return;
        }
        self.wheel.cancel_pending();
        if self.add_menu {
            self.add_menu = false;
            window.focus(&self.focus_handle);
            cx.notify();
        } else if self.region_state.precise_drag().is_some() {
            if self.region_state.cancel_precise_drag() {
                cx.notify();
            }
        } else if self.ink_gesture.is_some() {
            self.cancel_ink_gesture(cx);
        } else if self.drag.is_some() {
            self.cancel_drag(window, cx);
        } else if self.region_state.marquee().is_some() || self.region_state.is_tracking_tap() {
            self.cancel_region_marquee(cx);
        } else if self.wiring.is_some() {
            self.cancel_wiring(cx);
        } else if self.compact_inspector_open {
            // The compact sheet is the topmost overlay: after cancelling any
            // active stroke/drag/marquee/wire above, Esc closes the sheet
            // first and hands focus safely to the clear canvas.
            self.close_compact_inspector_to_canvas(window, cx);
        } else if self.tutorial.take().is_some() {
            cx.notify();
        } else if self.focus_mode {
            self.toggle_focus_mode(window, cx);
        } else if self.tool == Tool::Draw {
            self.exit_draw(window, cx);
        } else if self.selection != Selection::None {
            self.set_selection(Selection::None, window, cx);
            window.focus(&self.focus_handle);
        } else if self.floating_inspector_open {
            self.floating_inspector_open = false;
            cx.notify();
        }
    }

    /// Escape is bound to the app-level `EscapeShortcut` action, which runs
    /// before `on_key_down`; handle it here while the editor owns focus so
    /// Esc can cancel a stroke, exit Draw, cancel a drag, a pending wire, or a
    /// selection.
    fn on_escape_action(
        &mut self,
        _: &EscapeShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let canvas_focused = self.focus_handle.is_focused(window);
        let inspector_input_focused = self.editing_inspector(window, cx);
        // Escape dismisses the focused editor, including its fields.
        if !canvas_focused && !self.editor_control_focused(window) && !inspector_input_focused {
            cx.propagate();
            return;
        }
        cx.stop_propagation();
        self.handle_escape(window, cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Act when the canvas or an editor-owned control owns keyboard focus;
        // typing in the inspector inputs must never trigger canvas shortcuts.
        if !self.focus_handle.is_focused(window) && !self.editor_control_focused(window) {
            return;
        }
        if self.add_menu {
            self.handle_add_key(event, window, cx);
            return;
        }
        if !self.function_draft && self.handle_wheel_key(event, window, cx) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let secondary = modifiers.secondary();

        if self.function_draft && !secondary && matches!(key, "b" | "e" | "r" | "B" | "E" | "R") {
            return;
        }
        if let Some(command) = self.shortcuts.resolve(&event.keystroke) {
            if self.wheel.is_open() && command != EditorCommand::Focus {
                cx.stop_propagation();
                return;
            }
            cx.stop_propagation();
            if !event.is_held {
                self.command(command, window, cx);
            }
        } else if secondary && key.eq_ignore_ascii_case("z") {
            cx.stop_propagation();
            if modifiers.shift {
                self.redo(window, cx);
            } else {
                self.undo(window, cx);
            }
        } else if secondary && key.eq_ignore_ascii_case("y") {
            cx.stop_propagation();
            self.redo(window, cx);
        } else if secondary {
            // Leave other Ctrl/Cmd chords for the parent application.
        } else if !modifiers.alt && key.eq_ignore_ascii_case("b") {
            // Brush → clear compact overlay (if any) and draw immediately.
            cx.stop_propagation();
            self.close_compact_inspector_to_canvas(window, cx);
            self.set_draw_tool(DrawTool::Pen, window, cx);
        } else if !modifiers.alt && key.eq_ignore_ascii_case("e") {
            // Eraser → clear compact overlay (if any) and erase immediately.
            cx.stop_propagation();
            self.close_compact_inspector_to_canvas(window, cx);
            self.set_draw_tool(DrawTool::Eraser, window, cx);
        } else if !modifiers.alt && key.eq_ignore_ascii_case("r") {
            // Region → clear compact overlay (if any) and drag a capture now.
            cx.stop_propagation();
            self.close_compact_inspector_to_canvas(window, cx);
            self.set_draw_tool(DrawTool::Capture, window, cx);
        } else if !modifiers.alt && key.eq_ignore_ascii_case("v") {
            // Select/Move → leave Draw mode.
            cx.stop_propagation();
            self.exit_draw(window, cx);
        } else if key == "escape" {
            cx.stop_propagation();
            self.handle_escape(window, cx);
        } else if key == "=" || key == "+" || key == "plus" {
            cx.stop_propagation();
            self.zoom_by(ZOOM_STEP, cx);
        } else if key == "-" || key == "_" || key == "minus" {
            cx.stop_propagation();
            self.zoom_by(1.0 / ZOOM_STEP, cx);
        } else if matches!(key, "left" | "right" | "up" | "down") {
            let step = if modifiers.shift { 1.0 } else { 8.0 };
            cx.stop_propagation();
            match key {
                "left" => self.nudge_selection(-step, 0.0, cx),
                "right" => self.nudge_selection(step, 0.0, cx),
                "up" => self.nudge_selection(0.0, -step, cx),
                _ => self.nudge_selection(0.0, step, cx),
            }
        }
    }

    // ---------------------------------------------------------------------
    // Toolbar
    // ---------------------------------------------------------------------

    fn toolbar_divider() -> Div {
        div()
            .flex_none()
            .w(px(1.))
            .h(px(20.))
            .mx(px(5.))
            .bg(rgb(d::LINE))
    }

    /// A toolbar is an opaque hit target, including gaps between buttons.
    /// The surface hitbox below it also protects the global pen listener.
    fn floating_bar() -> Div {
        div()
            .occlude()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(5.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(d::LINE))
            .bg(rgb(d::OVERLAY))
            .shadow(vec![BoxShadow {
                color: alpha(0, if d::is_dark() { 0.24 } else { 0.11 }),
                offset: point(px(0.), px(3.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
            }])
    }

    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        let button_size = if self.canvas_size.0 < 340. { 29. } else { 36. };
        let mut tools = Self::floating_bar().id("looseleaf-toolbar");
        for (id, key, glyph, help, mode) in [
            (
                "looseleaf-tool-select",
                ControlKey::ToolSelect,
                UiIcon::Select,
                "Select and move  ·  V",
                None,
            ),
            (
                "looseleaf-tool-draw",
                ControlKey::ToolDraw,
                UiIcon::Pen,
                "Draw  ·  B",
                Some(DrawTool::Pen),
            ),
            (
                "looseleaf-tool-erase",
                ControlKey::ToolErase,
                UiIcon::Eraser,
                "Erase  ·  E",
                Some(DrawTool::Eraser),
            ),
            (
                "looseleaf-tool-capture",
                ControlKey::ToolCapture,
                UiIcon::Capture,
                "Capture a region  ·  R",
                Some(DrawTool::Capture),
            ),
        ] {
            if self.function_draft && mode.is_some() {
                continue;
            }
            let active = mode == (self.tool == Tool::Draw).then_some(self.draw_tool);
            let button = div()
                .id(id)
                .size(px(button_size))
                .rounded(px(8.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(rgb(d::SECONDARY))
                .tooltip(tip(help))
                .when(active, |b| {
                    b.bg(rgb(d::SELECTED)).text_color(rgb(d::ACCENT))
                })
                .when(!active, |b| {
                    b.hover(|s| s.bg(rgb(d::HOVER)).text_color(rgb(d::TEXT)))
                })
                .focus(focus_style)
                .child(inherited_icon(glyph, 18.));
            tools = tools.child(self.bind_control(button, key, true, cx));
        }
        let add = skin::icon_button("looseleaf-add", UiIcon::Plus, Tone::Quiet, true)
            .size(px(button_size))
            .when(self.add_menu, |s| s.bg(rgb(d::SELECTED)))
            .tooltip(tip("Add a node or open the library"));
        tools = tools
            .child(Self::toolbar_divider())
            .child(self.bind_control(add, ControlKey::ToggleAdd, true, cx));
        div()
            .absolute()
            .top(px(self.tools_top()))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(tools)
    }

    fn render_view_controls(&mut self, cx: &mut Context<Self>) -> Div {
        let (width, height) = self.canvas_size;
        let short = self.function_draft && height < 320.;
        let tiny = width < 370.;
        // The run control shares one row with history and zoom on a small
        // laptop. Hide just the percentage to leave space for View plan.
        let single_row = (500. ..680.).contains(&width)
            && !self.function_draft
            && self.graph.nodes().iter().any(|n| n.blueprint.is_some());
        let bottom = if short { 4. } else { 16. };
        let mut history = Self::floating_bar().when(self.show_shelf(), |b| b.flex_col());
        let mut zoom = Self::floating_bar();
        let modifier = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        for (id, glyph, key, enabled, help) in [
            (
                "looseleaf-undo",
                UiIcon::Undo,
                ControlKey::Undo,
                !self.history.undo.is_empty(),
                format!("Undo  ·  {modifier}+Z"),
            ),
            (
                "looseleaf-redo",
                UiIcon::Redo,
                ControlKey::Redo,
                !self.history.redo.is_empty(),
                format!("Redo  ·  {modifier}+Shift+Z"),
            ),
        ] {
            let button = skin::icon_button(id, glyph, Tone::Quiet, enabled)
                .when(!enabled, |b| {
                    b.bg(rgb(d::OVERLAY))
                        .border_color(rgb(d::OVERLAY))
                        .opacity(0.55)
                })
                .tooltip(tip(help));
            history = history.child(self.bind_control(button, key, enabled, cx));
        }
        for (id, glyph, key, help) in [
            (
                "looseleaf-zoom-out",
                UiIcon::Minus,
                ControlKey::ZoomOut,
                "Zoom out  ·  −",
            ),
            (
                "looseleaf-zoom-in",
                UiIcon::Plus,
                ControlKey::ZoomIn,
                "Zoom in  ·  +",
            ),
            (
                "looseleaf-fit-view",
                UiIcon::Fit,
                ControlKey::Fit,
                "Fit canvas",
            ),
        ] {
            if key == ControlKey::ZoomIn && !tiny && !single_row {
                zoom = zoom.child(
                    div()
                        .w(px(44.))
                        .text_center()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(d::TEXT))
                        .child(format!("{:.0}%", self.viewport.zoom * 100.)),
                );
            }
            let help = if key == ControlKey::Fit {
                self.command_tip("Fit canvas", EditorCommand::Fit)
            } else {
                help.to_string()
            };
            let button = skin::icon_button(id, glyph, Tone::Quiet, true).tooltip(tip(help));
            zoom = zoom.child(self.bind_control(button, key, true, cx));
        }
        let open = self.floating_inspector_open || self.compact_inspector_open;
        let toggle = skin::icon_button(
            "looseleaf-inspector-toggle",
            UiIcon::PanelRight,
            Tone::Quiet,
            true,
        )
        .when(open, |b| b.bg(rgb(d::SELECTED)).text_color(rgb(d::ACCENT)))
        .tooltip(tip(if open {
            "Hide inspector"
        } else if self.tool == Tool::Draw {
            "Drawing settings"
        } else {
            "Inspector and keyboard shortcuts"
        }));
        zoom = zoom.child(Self::toolbar_divider()).child(self.bind_control(
            toggle,
            ControlKey::ToggleInspector,
            true,
            cx,
        ));
        zoom = zoom.child(self.focus_button(cx));
        let inset = if tiny { 8. } else { 16. };
        let mut layer = div().absolute().inset_0();
        if self.show_shelf() {
            layer = layer.child(self.render_shelf(history, cx));
        } else {
            layer = layer.child(history.absolute().left(px(inset)).bottom(px(if tiny {
                72.
            } else {
                bottom
            })));
        }
        let run_bottom = if width < 500. { 74. } else { 16. };
        layer
            .child(
                div()
                    .absolute()
                    .bottom(px(run_bottom))
                    .left(px(if single_row { 92. } else { 0. }))
                    .right(px(if single_row { 198. } else { 0. }))
                    .flex()
                    .justify_center()
                    .children(self.run_bar(cx)),
            )
            .child(zoom.absolute().right(px(inset)).bottom(px(bottom)))
    }

    // ---------------------------------------------------------------------
    // Canvas
    // ---------------------------------------------------------------------

    /// Floating pending-wire strip: bottom-center overlay banner with a
    /// source-kind left rule, icon, exact explanation and a 28px Cancel.
    fn render_wiring_banner(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let wiring = self.wiring?;
        let source = self.graph.node(wiring.from)?;
        let accent = d::kind_color(source.kind);
        // Keep the banner to one predictable width: long titles or long
        // cycle explanations are shortened with an ellipsis.
        let mut source_name = model::ellipsize(&model::display_title(source), 34);
        if let Some(name) = model::pin_name(source, PortSide::Output, wiring.pin) {
            source_name.push_str(" · ");
            source_name.push_str(name);
        }

        let (detail, detail_color, detail_icon) = match self.hovered_port {
            Some((target, PortSide::Input, pin)) => {
                match model::pin_precheck(&self.graph, wiring.from, wiring.pin, target, pin) {
                    Ok(()) => (
                        format!(
                            "{} to connect to “{}”.",
                            if wiring.held { "Release" } else { "Click" },
                            model::node_name(&self.graph, target)
                        ),
                        d::SUCCESS,
                        UiIcon::Link,
                    ),
                    Err(reason) => (
                        format!("Can't connect: {reason}."),
                        d::DANGER,
                        UiIcon::Warning,
                    ),
                }
            }
            _ => (
                "Choose an input on another node. Esc cancels.".to_string(),
                d::SECONDARY,
                UiIcon::Info,
            ),
        };
        let detail = model::ellipsize(&detail, 96);

        let overlay_open = self.compact_inspector_open;
        let mut cancel = flat_button("looseleaf-cancel-wire", Tone::Secondary, !overlay_open)
            .h(px(28.0))
            .px(px(8.0))
            .when(!overlay_open, |button| {
                button.child(button_body(Tone::Secondary, true, None, "Cancel"))
            })
            .when(overlay_open, |button| {
                button.child(button_body(Tone::Secondary, false, None, "Cancel"))
            });
        cancel = self.bind_control(cancel, ControlKey::WireCancel, !overlay_open, cx);

        let banner = div()
            .w_full()
            .max_w(px(720.0))
            .flex()
            .flex_row()
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(rgb(d::OVERLAY))
            .border_1()
            .border_color(rgb(d::LINE))
            .shadow(vec![BoxShadow {
                color: alpha(0x000000, 0.38),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
            }])
            .child(div().flex_none().w(px(3.0)).bg(rgb(accent)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .child(icon(
                        detail_icon,
                        14.0,
                        rgb(if detail_color == d::DANGER {
                            d::DANGER
                        } else {
                            d::ACCENT
                        }),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .line_height(px(17.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(d::TEXT))
                                    .truncate()
                                    .child(format!("Wiring from “{source_name}”")),
                            )
                            .child(
                                div()
                                    .text_size(px(d::FONT_LABEL))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(detail_color))
                                    .truncate()
                                    .child(detail),
                            ),
                    )
                    .child(cancel),
            );

        Some(
            div()
                .absolute()
                .bottom(px(12.0))
                .left(px(0.0))
                .right(px(0.0))
                .px(px(12.0))
                .flex()
                .flex_row()
                .justify_center()
                .child(banner)
                .into_any_element(),
        )
    }

    /// Floating instruction bar shown while a transient marquee is armed.
    /// Geometry (`marquee_bar_rect`) is shared with the Draw-mode capture
    /// exemption so its 28px buttons click normally without starting ink.
    fn render_marquee_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let marquee = self.region_state.marquee()?;
        let (left, top, width, height) = marquee_bar_rect(self.canvas_size);
        let keep_as_ink = marquee.stroke_index.is_some();
        let mut bar = div()
            .w_full()
            .h(px(height))
            .px(px(10.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded(px(6.0))
            .bg(rgb(d::OVERLAY))
            .border_1()
            .border_color(rgb(d::ACCENT_BORDER))
            .shadow(vec![BoxShadow {
                color: alpha(0x000000, 0.34),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(18.0),
                spread_radius: px(0.0),
            }])
            .child(icon(UiIcon::Capture, 14.0, rgb(d::ACCENT)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(d::FONT_LABEL))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(d::TEXT))
                    .whitespace_nowrap()
                    .child(if keep_as_ink && width < 340. {
                        "2 taps to send"
                    } else {
                        region::MARQUEE_INSTRUCTION
                    }),
            );
        let overlay_open = self.compact_inspector_open;
        if keep_as_ink {
            let mut keep = flat_button("looseleaf-marquee-keep", Tone::Selected, !overlay_open)
                .h(px(28.0))
                .px(px(8.0))
                .child(button_body(
                    Tone::Selected,
                    !overlay_open,
                    None,
                    "Keep as ink",
                ));
            keep = self.bind_control(keep, ControlKey::MarqueeKeep, !overlay_open, cx);
            bar = bar.child(keep);
        }
        let mut cancel = flat_button("looseleaf-marquee-cancel", Tone::Secondary, !overlay_open)
            .h(px(28.0))
            .px(px(8.0))
            .when(!overlay_open, |button| {
                button.child(button_body(Tone::Secondary, true, None, "Cancel"))
            })
            .when(overlay_open, |button| {
                button.child(button_body(Tone::Secondary, false, None, "Cancel"))
            });
        cancel = self.bind_control(cancel, ControlKey::MarqueeCancel, !overlay_open, cx);
        bar = bar.child(cancel);
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .child(bar)
                .into_any_element(),
        )
    }

    /// True when `local` lies over the visible marquee instruction bar; the
    /// Draw-mode capture handler leaves these presses for the buttons.
    fn marquee_bar_contains(&self, local: (f32, f32)) -> bool {
        if self.region_state.marquee().is_none() {
            return false;
        }
        let (left, top, width, height) = marquee_bar_rect(self.canvas_size);
        local.0 >= left && local.0 <= left + width && local.1 >= top && local.1 <= top + height
    }

    fn render_empty_state(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The onboarding card would sit on top of the ink and its buttons
        // would be accidental click targets in Draw mode, so it only appears
        // for a truly blank graph in Select mode.
        if self.focus_mode
            || !self.graph.is_empty()
            || self.tool == Tool::Draw
            || !self.graph.strokes().is_empty()
        {
            return None;
        }
        let enabled = !self.compact_inspector_open;
        let draft = self.function_draft;
        let short = draft && self.canvas_size.1 < 320.;
        let mut choices = div().flex().flex_wrap().justify_center().gap(px(6.));
        if draft {
            let library = flat_button("draft-library", Tone::Primary, enabled)
                .gap(px(6.))
                .px(px(10.))
                .child(inherited_icon(UiIcon::Graph, 16.))
                .child("Open library");
            choices =
                choices.child(self.bind_control(library, ControlKey::EmptyLibrary, enabled, cx));
        }
        for (key, glyph, kind) in [
            (
                ControlKey::EmptyAddFunction,
                UiIcon::Code,
                NodeKind::Function,
            ),
            (ControlKey::EmptyAddSystem, UiIcon::Box, NodeKind::System),
            (ControlKey::EmptyAddNote, UiIcon::Note, NodeKind::Note),
        ] {
            let button = flat_button(("empty-node", kind as usize), Tone::Secondary, enabled)
                .gap(px(6.))
                .px(px(10.))
                .child(icon(glyph, 16., rgb(d::kind_color(kind))))
                .child(kind.label());
            choices = choices.child(self.bind_control(button, key, enabled, cx));
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(12.))
                .gap(px(12.))
                .when(!short, |s| {
                    s.child(icon(UiIcon::Graph, 32., rgb(d::ACCENT)))
                })
                .child(
                    div()
                        .text_size(px(22.))
                        .line_height(px(28.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if draft {
                            "Build a function"
                        } else {
                            "Start a canvas"
                        }),
                )
                .when(!short, |s| {
                    s.child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(d::SECONDARY))
                            .text_center()
                            .child(if draft {
                                "Add nodes, then connect their inputs and outputs."
                            } else {
                                "Add a node or use the pen to sketch an idea."
                            }),
                    )
                })
                .child(choices)
                .into_any_element(),
        )
    }

    fn render_canvas(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // If the canvas was measured before this render, fit eagerly so the
        // very first painted frame already shows the whole graph.
        if self.needs_fit && self.canvas_size.0 > 1.0 {
            self.viewport = Viewport::fit(
                &model::visible_bounds(&self.graph),
                self.canvas_size.0,
                self.canvas_size.1,
            );
            self.needs_fit = false;
        }

        // Decode missing thumbnails off the UI thread; this render only reads
        // whatever is already cached (`ThumbnailCache::peek`).
        self.ensure_thumbnails(cx);

        let viewport = self.viewport;
        let zoom = viewport.zoom;
        let canvas_size = self.canvas_size;
        let selected: std::collections::HashSet<_> = self.selected.iter().copied().collect();
        self.folded = editing::folded_rects(&self.graph);
        let selected_edge = match self.selection {
            Selection::Edge(id) => Some(id),
            _ => None,
        };
        let wiring = self.wiring;
        let hovered_port = self.hovered_port;
        let dragging_node = match self.drag {
            Some(Drag::Node { id, .. }) => Some(id),
            _ => None,
        };
        let panning = matches!(self.drag, Some(Drag::Pan { .. }));
        let in_draw = self.tool == Tool::Draw;
        // In Draw mode node cards and jacks stay visible but lose their
        // hitboxes, hover styles, grab cursors and press handlers so the pen
        // draws straight across them without moving or selecting anything.
        let interactive = !in_draw;

        // Wires for the low-level painter.
        let mut wire_visuals: Vec<canvas::WireVisual> = Vec::with_capacity(self.graph.edge_count());
        let mut links = HashMap::<NodeId, nodes::CardLinks>::new();
        let mut selected_midpoint = None;
        let wire_nodes = self.wire_nodes();
        let margin = CARD_CULL_MARGIN;
        let clip = (
            -margin,
            -margin,
            canvas_size.0 + margin,
            canvas_size.1 + margin,
        );
        for edge in self.graph.edges() {
            links.entry(edge.from).or_default().outgoing += 1;
            let target = links.entry(edge.to).or_default();
            target.incoming += 1;
            let (Some(from), Some(to)) = (wire_nodes.get(&edge.from), wire_nodes.get(&edge.to))
            else {
                continue;
            };
            if let Some(name) = &edge.input
                && let Some(input) = to
                    .blueprint
                    .as_ref()
                    .and_then(|bp| bp.inputs.iter().position(|n| n == name))
            {
                target.wired |= 1 << input;
            }
            // Keep the selected wire's clamped Cut control even when offscreen.
            let is_selected = selected_edge == Some(edge.id);
            let bounds = (!is_selected && canvas_size.0 > 0. && canvas_size.1 > 0.).then_some(clip);
            let Some(points) = self.wire_points_for(edge, from, to, bounds) else {
                continue;
            };
            if is_selected {
                selected_midpoint = Some(point_at_fraction(&points, 0.5));
            }
            let is_hovered = self.hovered_edge == Some(edge.id) && !is_selected;
            wire_visuals.push(canvas::WireVisual {
                points,
                accent: if edge.input.is_some()
                    && edge.output.is_some()
                    && self.run.previews(edge.from).is_some()
                {
                    d::SUCCESS
                } else {
                    model::kind_accent(from.kind)
                },
                selected: is_selected,
                hovered: is_hovered,
            });
        }
        let pending = self.pending_wire_visual();

        // Node cards + their jack ports, in graph order so later nodes cover
        // earlier ones when cards overlap.
        let mut layer_elements = self.render_frames(cx);
        {
            let Self {
                graph,
                thumbnails,
                node_displays,
                run,
                ..
            } = self;
            for (index, node) in graph.nodes().iter().enumerate() {
                if self.folded.contains_key(&node.id) {
                    continue;
                }
                let rect = model::node_rect(node);
                let (sx, sy, sw, sh) = viewport.rect_screen(&rect);
                // Skip cards comfortably outside the visible surface.
                let margin = CARD_CULL_MARGIN;
                if sx + sw < -margin
                    || sy + sh < -margin
                    || sx > canvas_size.0 + margin
                    || sy > canvas_size.1 + margin
                {
                    continue;
                }
                let display = node_displays.get_or_update(node);
                // Look up by the immutable payload identity so a replacement
                // with the same image id can never display stale pixels.
                let thumbnail = node
                    .image_ids
                    .first()
                    .and_then(|id| graph.image(*id))
                    .and_then(|image| thumbnails.peek_image(image));
                let is_selected = selected.contains(&node.id);
                let is_dragging = dragging_node == Some(node.id);
                layer_elements.push(nodes::render_node_card(
                    nodes::CardSpec {
                        index,
                        outcome: run.outcome(node.id),
                        previews: run.previews(node.id),
                        title: &display.title,
                        title_empty: display.title_empty,
                        node,
                        running: run.busy(),
                        links: links.get(&node.id).copied().unwrap_or_default(),
                        source: crate::reading::Source::for_node(graph, node),
                        list_items: display.list_items,
                        preview: if display.caption.is_empty() {
                            &display.preview
                        } else {
                            &display.caption
                        },
                        hover: &display.preview,
                        image_count: node.image_ids.len(),
                        thumbnail,
                        screen: (sx, sy, sw, sh),
                        zoom,
                        selected: is_selected,
                        dragging: is_dragging,
                        interactive,
                    },
                    cx,
                ));

                if !model::visual_kind(node.kind).has_ports() {
                    continue;
                }
                let accent = model::kind_accent(node.kind);
                for side in [PortSide::Input, PortSide::Output] {
                    for pin in 0..model::pins(node, side).map_or(1, <[String]>::len) {
                        let world = model::pin_position(node, side, pin);
                        let centre = viewport.world_to_screen(world.0, world.1);
                        let is_hovered = hovered_port == Some((node.id, side, pin));
                        let mut flags = nodes::PortFlags {
                            hovered: is_hovered,
                            ..Default::default()
                        };
                        match side {
                            PortSide::Output => {
                                flags.source =
                                    wiring.is_some_and(|w| w.from == node.id && w.pin == pin);
                            }
                            PortSide::Input => {
                                if let Some(w) = wiring {
                                    match model::pin_precheck(graph, w.from, w.pin, node.id, pin) {
                                        Ok(()) => flags.ready = true,
                                        Err(_) => {
                                            if is_hovered {
                                                flags.invalid = true;
                                            } else {
                                                flags.dimmed = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        layer_elements.push(nodes::render_port(
                            nodes::PortSpec {
                                index: index * crate::graph::Blueprint::MAX_PINS + pin,
                                pin,
                                named: node.blueprint.is_some(),
                                node_id: node.id,
                                side,
                                center: centre,
                                canvas_bounds: self.canvas_bounds.clone(),
                                zoom,
                                accent,
                                flags,
                                interactive,
                            },
                            cx,
                        ));
                    }
                }
            }
        }

        // ---- Ink overlay --------------------------------------------------
        // Committed (or eraser-preview) strokes come from the cached path
        // list; only the stroke currently under the pen is tessellated per
        // frame. The overlay canvas paints above nodes/wires but registers no
        // pointer handlers, so ink never interferes with graph editing.
        let origin = self
            .canvas_bounds
            .get()
            .map(|bounds| (f32::from(bounds.origin.x), f32::from(bounds.origin.y)))
            .unwrap_or((0.0, 0.0));
        let cache_key = InkCacheKey::new(self.ink_rev, &viewport, origin, canvas_size);
        let (base_paths, draft_paths) = {
            let Self {
                ink_cache,
                ink_draft,
                ink_gesture,
                graph,
                ..
            } = self;
            let base = match ink_gesture {
                Some(InkGesture::Erase(g)) => {
                    ink_cache.paths(cache_key, &g.scratch, &viewport, origin)
                }
                _ => ink_cache.paths(cache_key, graph.strokes(), &viewport, origin),
            };
            let draft = match ink_gesture {
                Some(InkGesture::Pen(g)) => {
                    ink_draft.paths(&g.stroke, &viewport, origin, canvas_size)
                }
                _ => ink::empty_ink_paths(),
            };
            (base, draft)
        };
        let marquee_visual = if let Some(Drag::Box {
            start_local: (x, y),
        }) = self.drag
        {
            self.pointer_local.map(|(u, v)| canvas::MarqueeVisual {
                left: x.min(u),
                top: y.min(v),
                right: x.max(u),
                bottom: y.max(v),
                active: false,
            })
        } else if let Some(marquee) = self.region_state.marquee() {
            let (left, top) = viewport.world_to_screen(marquee.region.left, marquee.region.top);
            let (right, bottom) =
                viewport.world_to_screen(marquee.region.right, marquee.region.bottom);
            Some(canvas::MarqueeVisual {
                left,
                top,
                right,
                bottom,
                active: true,
            })
        } else if let Some(region) = self.region_state.precise_preview(zoom) {
            let (left, top) = viewport.world_to_screen(region.left, region.top);
            let (right, bottom) = viewport.world_to_screen(region.right, region.bottom);
            Some(canvas::MarqueeVisual {
                left,
                top,
                right,
                bottom,
                active: false,
            })
        } else {
            None
        };
        let ink_cursor = if in_draw && !panning && self.draw_tool != DrawTool::Capture {
            self.pointer_local
                .filter(|local| self.point_in_canvas(*local))
                .map(|local| {
                    let erasing = match &self.ink_gesture {
                        Some(InkGesture::Erase(_)) => true,
                        _ => self.draw_tool == DrawTool::Eraser,
                    };
                    if erasing {
                        canvas::InkCursor {
                            local,
                            radius: ink::ERASER_RADIUS_PX,
                            eraser: true,
                            color: d::TEXT,
                        }
                    } else {
                        canvas::InkCursor {
                            local,
                            radius: ink::pen_cursor_radius_px(self.pen_width, zoom),
                            eraser: false,
                            color: self.pen_color,
                        }
                    }
                })
        } else {
            None
        };
        let ink_scene = canvas::InkScene {
            base: base_paths,
            draft: draft_paths,
            cursor: ink_cursor,
            marquee: marquee_visual,
        };
        let ink_overlay = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _state, window, _cx| {
                canvas::paint_ink(bounds, &ink_scene, window);
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        // Floating "Cut wire" control above the midpoint of the selected wire.
        let mut cut_badge: Option<AnyElement> = None;
        if let Some(mid) = selected_midpoint {
            let left = (mid.0 - 52.0).clamp(8.0, (canvas_size.0 - 116.0).max(8.0));
            let top = (mid.1 - 46.0).clamp(8.0, (canvas_size.1 - 44.0).max(8.0));
            let overlay_open = self.compact_inspector_open;
            let mut cut = flat_button("looseleaf-cut-edge", Tone::DangerOutline, !overlay_open)
                .h(px(28.0))
                .px(px(8.0))
                .child(button_body(
                    Tone::DangerOutline,
                    !overlay_open,
                    Some(UiIcon::Unlink),
                    "Cut wire",
                ));
            cut = self.bind_control(cut, ControlKey::CutWire, !overlay_open, cx);
            cut_badge = Some(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .child(cut)
                    .into_any_element(),
            );
        }

        // Painter closure: paints the surface and registers the per-frame
        // window mouse listeners that keep drags / wiring tracking smooth.
        let bounds_cell = self.canvas_bounds.clone();
        let mouse_entity = cx.entity();
        let surface = div()
            .id("looseleaf-graph-surface")
            .absolute()
            .inset_0()
            .size_full()
            .when(in_draw, |s| s.cursor_crosshair())
            .when(panning, |s| s.cursor_grabbing())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_surface_mouse_down))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(Self::on_surface_middle_down),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_surface_right_down))
            .child(
                canvas(
                    move |bounds, window, _cx| {
                        bounds_cell.set(Some(bounds));
                        window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
                    },
                    move |bounds, surface_hitbox, window, _cx| {
                        let scene = canvas::Scene {
                            viewport: &viewport,
                            wires: &wire_visuals,
                            pending,
                            panning,
                        };
                        canvas::paint(bounds, &scene, window);
                        register_mouse_tracking(window, &mouse_entity, surface_hitbox.id);
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            );

        let measure_entity = cx.entity();
        let container = div()
            .on_children_prepainted(move |bounds, window, cx| {
                if let Some(first) = bounds.first().copied() {
                    let resized =
                        measure_entity.update(cx, |this, cx| this.on_canvas_measured(first, cx));
                    if resized {
                        // Notify/refresh after the current paint pass so the
                        // re-fitted viewport is drawn without waiting for input.
                        window.defer(cx, |window, cx| {
                            window.refresh();
                            cx.refresh_windows();
                        });
                    }
                }
            })
            .id("looseleaf-graph-canvas")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(d::GRAPH))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(surface)
            .children(layer_elements)
            .child(ink_overlay)
            .children(self.guide_lines())
            .children(self.render_marquee_bar(cx))
            .children(cut_badge)
            .children(self.render_wiring_banner(cx))
            .children(self.render_empty_state(cx));

        container.into_any_element()
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.compact_inspector(window);
        let was_sheet = self.compact_inspector_open;
        if !compact && self.compact_inspector_open {
            self.compact_inspector_open = false;
            self.floating_inspector_open = true;
            self.reset_sheet_gesture_consent();
        } else if compact && self.floating_inspector_open {
            self.floating_inspector_open = false;
            // Don't take the canvas away during a resize unless a field is
            // being edited. The inspector remains available in the view bar.
            self.compact_inspector_open = self.editing_inspector(window, cx);
        }

        if was_sheet != self.compact_inspector_open {
            cx.emit(EditorEvent::ChromeChanged);
        }
        let stage = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .overflow_hidden()
            .child(self.render_canvas(cx))
            .when(!self.chrome_hidden(), |s| {
                s.children(self.render_navigation(cx))
                    .child(self.render_toolbar(cx))
                    .when(self.wiring.is_none(), |s| {
                        s.child(self.render_view_controls(cx))
                    })
                    .when(self.show_floating_inspector(), |s| {
                        s.child(self.floating_inspector(window, cx))
                    })
                    .when(self.add_menu, |s| s.child(self.render_add_menu(cx)))
            })
            .when(self.focus_mode && self.ink_gesture.is_none(), |s| {
                s.child(self.render_focus_controls(cx))
            })
            .children(self.render_tool_wheel(cx));
        let mut root = div()
            .id(if self.function_draft {
                "looseleaf-function-editor-root"
            } else {
                "looseleaf-editor-root"
            })
            .key_context("LooseleafEditor")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_escape_action))
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .bg(rgb(d::GRAPH))
            .text_color(rgb(d::TEXT))
            .child(stage);

        if self.compact_inspector_open && !self.focus_mode {
            let scrim = div()
                .id("looseleaf-inspector-scrim")
                .occlude()
                .absolute()
                .inset_0()
                .bg(alpha(SHEET_SCRIM, 0.42))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.close_compact_inspector_to_canvas(window, cx);
                    }),
                )
                .on_scroll_wheel(|_, _, cx| cx.stop_propagation());
            let sheet = div()
                .id("looseleaf-inspector-sheet")
                .occlude()
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(COMPACT_INSPECTOR_WIDTH))
                .child(self.render_inspector(COMPACT_INSPECTOR_WIDTH, true, window, cx));
            root = root.child(scrim).child(sheet);
        }
        root
    }
}

// -------------------------------------------------------------------------
// Small free helpers
// -------------------------------------------------------------------------

const MARQUEE_BAR_HEIGHT: f32 = 42.0;
const MARQUEE_BAR_WIDTH: f32 = 380.0;

/// Left edge of the compact inspector in canvas-local coordinates.
fn compact_sheet_left(canvas_width: f32) -> f32 {
    (canvas_width - COMPACT_INSPECTOR_WIDTH).max(0.0)
}

/// Region of the compact stage covered by the open overlay, in canvas-local
/// coordinates. `Sheet` is the interactive inspector surface; `Scrim` is the
/// dimmed canvas that dismisses the sheet and consumes the press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CompactStageHit {
    None,
    Scrim,
    Sheet,
}

fn compact_stage_hit(
    canvas_size: (f32, f32),
    sheet_open: bool,
    local: (f32, f32),
) -> CompactStageHit {
    if !sheet_open
        || canvas_size.0 <= 1.0
        || canvas_size.1 <= 1.0
        || local.0 < 0.0
        || local.1 < 0.0
        || local.0 > canvas_size.0
        || local.1 > canvas_size.1
    {
        return CompactStageHit::None;
    }
    if local.0 >= compact_sheet_left(canvas_size.0) {
        CompactStageHit::Sheet
    } else {
        CompactStageHit::Scrim
    }
}

/// True when a press at canvas-local `local` lands over the real compact
/// inspector sheet (controls/fields interact normally).
#[cfg(test)]
fn press_over_compact_sheet(canvas_size: (f32, f32), sheet_open: bool, local: (f32, f32)) -> bool {
    matches!(
        compact_stage_hit(canvas_size, sheet_open, local),
        CompactStageHit::Sheet
    )
}

/// True when a press at canvas-local `local` lands on the dimmed stage scrim.
#[cfg(test)]
fn press_over_compact_scrim(canvas_size: (f32, f32), sheet_open: bool, local: (f32, f32)) -> bool {
    matches!(
        compact_stage_hit(canvas_size, sheet_open, local),
        CompactStageHit::Scrim
    )
}

/// Canvas-local bounds of the floating marquee instruction bar. Shared by the
/// renderer and the capture-phase click exemption so buttons stay clickable
/// without letting the press start ink/capture.
fn marquee_bar_rect(canvas_size: (f32, f32)) -> (f32, f32, f32, f32) {
    let width = MARQUEE_BAR_WIDTH.min((canvas_size.0 - 16.0).max(260.0));
    let left = ((canvas_size.0 - width) * 0.5).max(8.0);
    let top = floating::toolbar_top(canvas_size.0) + 60.;
    (left, top, width, MARQUEE_BAR_HEIGHT)
}

/// Measure guide text in the actual UI or mono font.
fn toolbar_text_width(
    window: &Window,
    cx: &App,
    text: &str,
    font_size: f32,
    weight: gpui::FontWeight,
    mono: bool,
) -> f32 {
    let theme = cx.theme();
    let family = if mono {
        theme.mono_font_family.clone()
    } else {
        theme.font_family.clone()
    };
    let mut measured_font = gpui::font(family);
    measured_font.weight = weight;
    let run = gpui::TextRun {
        len: text.len(),
        font: measured_font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        window
            .text_system()
            .layout_line(text, px(font_size), &[run], None)
            .width,
    )
}

/// Register window-wide mouse listeners for the next frame. GPUI's
/// `window.on_mouse_event` listeners live for one frame, so the canvas painter
/// calls this on every paint.
///
/// All three run in the **capture** phase, which is dispatched in registration
/// order: these listeners are registered while the surface canvas paints,
/// before node cards, ports, badges and buttons register their bubble-phase
/// handlers. That lets a Draw-mode press claim the pointer first and stop
/// propagation so no graph-edit handler can react to the same press. Outside
/// Draw mode the handlers leave Select-mode editing untouched.
fn register_mouse_tracking(window: &mut Window, entity: &Entity<Editor>, surface: gpui::HitboxId) {
    let move_entity = entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        move_entity.update(cx, |this, cx| {
            if !surface.is_hovered(window)
                && this.drag.is_none()
                && this.ink_gesture.is_none()
                && this.region_state.precise_drag().is_none()
                && !this.region_state.is_tracking_tap()
            {
                if this.pointer_local.take().is_some() {
                    this.hovered_edge = None;
                    this.hovered_port = None;
                    cx.notify();
                }
                return;
            }
            this.on_window_mouse_move(event, window, cx);
        });
    });

    let up_entity = entity.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        up_entity.update(cx, |this, cx| {
            if this.release_wheel_press(event, window, cx) {
                cx.stop_propagation();
                return;
            }
            // A release on a visible input completes a drag. Releasing at
            // the source keeps the wire armed for click-to-click wiring.
            if event.button == MouseButton::Left
                && let Some(wire) = this.wiring.as_mut()
                && std::mem::take(&mut wire.held)
                && surface.is_hovered(window)
                && let Some(local) = this.to_local(event.position)
                && let Some((target, PortSide::Input, pin)) = this.port_at(local)
            {
                this.connect_input(target, pin, event.position, window, cx);
                cx.stop_propagation();
                return;
            }
            this.on_window_mouse_up(event, window, cx);
        });
    });

    let down_entity = entity.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        down_entity.update(cx, |this, cx| {
            // A modal can contain another Editor. Its stage and fields must
            // not trigger a covered canvas's window-level scrim handlers.
            if this.compact_inspector_open
                && !surface.is_hovered(window)
                && !this.focus_handle.contains_focused(window, cx)
            {
                return;
            }
            this.wheel.cancel_pending();
            if this.wheel.is_open() {
                if !this
                    .to_local(event.position)
                    .is_some_and(|p| this.point_in_canvas(p))
                {
                    this.wheel.dismiss();
                    cx.notify();
                }
                return;
            }
            if this.tool == Tool::Draw
                && !surface.is_hovered(window)
                && !this.compact_inspector_open
            {
                return;
            }
            this.on_window_mouse_down(event, window, cx);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_graph(title: &str) -> Graph {
        let mut graph = Graph::new();
        graph
            .add_node(NodeKind::Function, title, "body", 0.0, 0.0)
            .unwrap();
        graph
    }

    #[test]
    fn thumbnail_cache_follows_delete_detach_undo_and_redo() {
        use crate::editor::model::{ThumbnailCache, ThumbnailDiscovery};

        let mut graph = Graph::new();
        let node = graph
            .add_node(NodeKind::Function, "doc", "", 0.0, 0.0)
            .unwrap();
        let png = {
            let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 10, 20, 255]));
            let mut cursor = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(image)
                .write_to(&mut cursor, image::ImageFormat::Png)
                .unwrap();
            cursor.into_inner()
        };
        let info = graph
            .attach_image_bytes(node, Some("a.png".into()), &png)
            .unwrap();
        let image = graph.image(info.image_id).unwrap().clone();

        let mut history = History::new();
        let snapshot = graph.clone();
        graph.detach_image(node, info.image_id).unwrap();
        history.record(snapshot, None);

        let mut cache = ThumbnailCache::default();
        let mut discovery = ThumbnailDiscovery::default();
        let jobs =
            discovery.claim_for_demand(1, std::slice::from_ref(&image), &[&image], &mut cache);
        let old_job = &jobs[0];
        let decoded = model::decode_thumbnail(image.bytes()).unwrap();

        // Detaching prunes the image content and invalidates its pending job.
        cache.retain_images(graph.images());
        assert!(cache.is_empty());

        // Undo restores the image snapshot (same immutable content Arc).
        let (restored, _) = history.step_undo(graph).unwrap();
        cache.retain_images(restored.images());
        assert!(
            cache
                .peek_image(restored.image(info.image_id).unwrap())
                .is_none()
        );
        assert!(
            !cache.complete(old_job, Some(decoded.clone())),
            "pre-undo completion is stale after pruning"
        );

        // The restored graph rescans once and decodes into a fresh entry.
        let restored_images: Vec<_> = restored.images().to_vec();
        let jobs =
            discovery.claim_for_demand(2, &restored_images, &[&restored_images[0]], &mut cache);
        assert_eq!(jobs.len(), 1);
        assert!(cache.complete(&jobs[0], Some(decoded)));

        // Redo removes the image again; cache prunes the restored preview.
        let (redone, _) = history.step_redo(restored.clone()).unwrap();
        cache.retain_images(redone.images());
        assert!(redone.images().is_empty());
        assert!(
            cache
                .peek_image(restored.image(info.image_id).unwrap())
                .is_none()
        );
        assert!(cache.is_empty());
    }

    #[test]
    fn history_fit_request_travels_through_proposal_undo_redo() {
        let original = tiny_graph("original");
        let proposal = tiny_graph("proposal");
        let mut history = History::new();

        // Accepting a proposal records the pre-proposal graph with fit_view.
        history.record_with_fit(original.clone(), None, true);
        history.break_coalescing();

        // Undo restores the original and asks for a re-fit; the redo entry
        // carries the same fit request so redoing the proposal re-fits again.
        let (restored, fit) = history.step_undo(proposal.clone()).unwrap();
        assert!(fit);
        assert_eq!(restored, original);
        assert!(history.undo.is_empty());
        assert_eq!(history.redo.len(), 1);

        let (redone, fit) = history.step_redo(original.clone()).unwrap();
        assert!(fit);
        assert_eq!(redone, proposal);
        assert!(history.redo.is_empty());
        assert_eq!(history.undo.len(), 1);

        // Undoing again still carries the fit request.
        let (back, fit) = history.step_undo(proposal).unwrap();
        assert!(fit);
        assert_eq!(back, original);
    }

    #[test]
    fn layout_history_round_trips_without_changing_the_brief() {
        let original = tiny_graph("move me");
        let id = original.nodes()[0].id;
        let mut history = History::new();
        history.record(original.clone(), Some(Coalesce::Nudge(id)));
        let mut moved = original.clone();
        moved.move_nodes(&[(id, 42., -18.)]).unwrap();
        assert_eq!(moved.change_from(&original), GraphChange::Layout);
        assert_eq!(original.change_from(&moved), GraphChange::Layout);
        assert_ne!(original.to_json().unwrap(), moved.to_json().unwrap());
        assert_eq!(original.compile().unwrap(), moved.compile().unwrap());
        let saved = Graph::from_json(&moved.to_json().unwrap()).unwrap();
        assert_eq!(saved, moved);
        let (back, _) = history.step_undo(moved.clone()).unwrap();
        assert_eq!(back, original);
        assert_eq!(history.step_redo(back).unwrap().0, saved);
    }

    #[test]
    fn history_regular_edits_do_not_request_fit_and_coalesce() {
        let a = tiny_graph("a");
        let b = tiny_graph("b");
        let id = a.nodes()[0].id;
        let mut history = History::new();

        // Typing in one field folds into a single non-fitting undo step.
        history.record(a.clone(), Some(Coalesce::Title(id)));
        history.record(b.clone(), Some(Coalesce::Title(id)));
        history.record(b.clone(), Some(Coalesce::Title(id)));
        assert_eq!(history.undo.len(), 1);
        assert!(!history.undo[0].fit_view);

        // A discrete ink/erase-style edit records its own snapshot, no fit.
        history.break_coalescing();
        history.record(b.clone(), None);
        assert_eq!(history.undo.len(), 2);
        assert!(!history.undo[1].fit_view);

        let c = tiny_graph("c");
        // Undo from the current state "c" restores snapshot b; a second undo
        // restores the first snapshot a; redo walks forward without any fit.
        let (back, fit) = history.step_undo(c.clone()).unwrap();
        assert!(!fit, "ordinary undo must not re-frame the canvas");
        assert_eq!(back, b);
        assert_eq!(history.redo.len(), 1);

        let (back2, fit2) = history.step_undo(back).unwrap();
        assert!(!fit2);
        assert_eq!(back2, a);
        assert_eq!(history.redo.len(), 2);

        let (redone, fit3) = history.step_redo(a.clone()).unwrap();
        assert!(!fit3);
        assert_eq!(redone, b);
        assert_eq!(history.redo.len(), 1);

        // Recording a new edit clears the redo stack.
        history.record(a, None);
        assert!(history.redo.is_empty());
    }

    #[test]
    fn history_empty_stacks_and_limit() {
        let mut history = History::new();
        assert!(history.step_undo(Graph::new()).is_none());
        assert!(history.step_redo(Graph::new()).is_none());
        for _ in 0..(HISTORY_LIMIT + 5) {
            history.record(tiny_graph("x"), None);
            history.break_coalescing();
        }
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
    }

    #[test]
    fn history_coalescing_can_skip_the_discarded_snapshot() {
        let a = tiny_graph("a");
        let b = tiny_graph("b");
        let id = a.nodes()[0].id;
        let title = Some(Coalesce::Title(id));
        let mut history = History::new();

        history.record(a.clone(), title);
        assert!(history.coalesces_with(title));
        // Caller skips cloning because this folds into the first undo entry.
        history.record_optional(None, title);
        assert_eq!(history.undo.len(), 1);
        assert_eq!(history.undo[0].graph, a);

        // A different coalesce key needs a snapshot and creates a new entry.
        let body = Some(Coalesce::Body(id));
        assert!(!history.coalesces_with(body));
        history.record_optional(Some(b.clone()), body);
        assert_eq!(history.undo.len(), 2);
        assert_eq!(history.undo[1].graph, b);

        // Folding still clears any redo entries like the full record path.
        history.coalesce = body;
        history.redo.push(HistoryEntry {
            graph: a.clone(),
            fit_view: false,
        });
        history.record_optional(None, body);
        assert!(history.redo.is_empty());
        assert_eq!(history.undo.len(), 2);
    }

    #[test]
    fn compact_sheet_geometry_matches_draw_press_exclusion() {
        let canvas = (902.0, 424.0);
        assert_eq!(compact_sheet_left(canvas.0), 606.0);
        // Inside the 296px sheet -> true sheet controls handle the press.
        assert!(press_over_compact_sheet(canvas, true, (606.0, 0.0)));
        assert!(press_over_compact_sheet(canvas, true, (901.9, 423.0)));
        assert!(!press_over_compact_scrim(canvas, true, (700.0, 100.0)));
        // Left of the sheet over the stage -> scrim dismisses and consumes.
        assert!(press_over_compact_scrim(canvas, true, (605.9, 100.0)));
        assert!(press_over_compact_scrim(canvas, true, (0.0, 0.0)));
        assert!(!press_over_compact_sheet(canvas, true, (605.9, 100.0)));
        // Outside the stage (toolbar / beyond canvas) belongs to neither.
        assert_eq!(
            compact_stage_hit((902.0, 424.0), true, (700.0, -1.0)),
            CompactStageHit::None
        );
        assert_eq!(
            compact_stage_hit((902.0, 424.0), true, (700.0, 424.5)),
            CompactStageHit::None
        );
        // A closed sheet never classifies stage presses as overlay hits.
        assert!(!press_over_compact_sheet(canvas, false, (700.0, 100.0)));
        assert!(!press_over_compact_scrim(canvas, false, (300.0, 100.0)));
        // Narrow canvases clamp the sheet edge to x=0 (whole stage excluded
        // from drawing; taps left of the clamp still belong to the sheet).
        assert_eq!(compact_sheet_left(240.0), 0.0);
        assert!(press_over_compact_sheet((240.0, 300.0), true, (0.5, 10.0)));
        // An unmeasured canvas never captures a press.
        assert!(!press_over_compact_sheet((0.0, 0.0), true, (0.0, 0.0)));
        assert!(!press_over_compact_scrim((0.0, 0.0), true, (0.0, 0.0)));
    }

    #[test]
    fn compact_sheet_fits_rail_expanded_and_short_widths() {
        // 980px window with the 184px rail expanded leaves ~761px for the
        // editor: the 296px sheet still starts inside the stage and the
        // toolbar above stays uncovered (sheet top == canvas top).
        let canvas = (761.0, 400.0);
        assert_eq!(compact_sheet_left(canvas.0), 465.0);
        assert!(press_over_compact_sheet(canvas, true, (465.0, 0.0)));
        assert!(press_over_compact_scrim(canvas, true, (464.9, 0.0)));
        assert_eq!(COMPACT_INSPECTOR_WIDTH, 296.0);
    }

    #[test]
    fn ink_palette_uses_graphite_swatches_for_new_strokes_only() {
        assert_eq!(crate::editor::ink::SWATCHES, d::INK_SWATCHES);
        assert_eq!(crate::editor::ink::DEFAULT_COLOR, d::INK_GRAPHITE);
        let labels: Vec<&str> = crate::editor::ink::SWATCHES
            .iter()
            .map(|(_, name)| *name)
            .collect();
        assert_eq!(labels, ["Graphite", "Jade", "Blue", "Amber", "Rose"]);
        assert_eq!(d::INK_SWATCHES[0], (0x7B7B7B, "Graphite"));
        assert_eq!(d::INK_SWATCHES[4], (0xCB4D65, "Rose"));
    }

    #[test]
    fn node_drag_emits_only_first_and_final_changed_over_many_moves() {
        let mut graph = tiny_graph("drag me");
        let id = graph.nodes()[0].id;
        let mut history = History::new();
        let mut drag = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: 0.0,
            orig_y: 0.0,
            moved: false,
            notified: false,
            notified_at: None,
        });
        let mut emitted_changed = 0usize;
        let now = Instant::now();

        for step in 1..=125 {
            let local = (step as f32 * 2.0, step as f32 * 0.5);
            let outcome =
                advance_node_drag(&mut drag, &mut graph, &mut history, local, 1.0, now, &[id]);
            assert!(outcome.error.is_none());
            assert!(outcome.position_changed);
            assert_eq!(
                outcome.emit_changed,
                step == 1,
                "rapid moves only notify the parent immediately on the first one"
            );
            if outcome.emit_changed {
                emitted_changed += 1;
            }
        }
        assert_eq!(emitted_changed, 1);
        // The drag snapshot is deferred (not pushed/redo-cleared) until the
        // drag actually finishes.
        assert!(history.undo.is_empty());
        assert!(history.pending_drag.is_some());
        assert_eq!(history.pending_drag.as_ref().unwrap().nodes()[0].x, 0.0);
        assert_eq!(history.pending_drag.as_ref().unwrap().nodes()[0].y, 0.0);
        let final_x = graph.node(id).unwrap().x;
        let final_y = graph.node(id).unwrap().y;
        assert!(final_x > 2.0 && final_y > 0.0);

        // Release / focus loss / missed release / view transition finalize
        // through the same commit: one final Changed, drag cleared, coalescing
        // broken so the next edit starts a fresh undo step.
        let finish = finish_node_drag_state(&mut drag, &mut history).unwrap();
        assert_eq!(finish.id, id);
        assert!(finish.moved);
        assert!(finish.emit_changed);
        if finish.emit_changed {
            emitted_changed += 1;
        }
        assert_eq!(emitted_changed, 2);
        assert!(drag.is_none());
        assert!(history.coalesce.is_none());
        assert!(history.pending_drag.is_none());
        assert_eq!(history.undo.len(), 1);
        // Undo snapshot is the pre-drag graph, not an intermediate position.
        assert_eq!(history.undo[0].graph.nodes()[0].x, 0.0);
        assert_eq!(history.undo[0].graph.nodes()[0].y, 0.0);
        assert_eq!(graph.node(id).unwrap().x, final_x);
        assert_eq!(graph.node(id).unwrap().y, final_y);

        let (previous, fit) = history.step_undo(graph.clone()).unwrap();
        assert!(!fit);
        assert_eq!(previous.nodes()[0].x, 0.0);
        assert_eq!(previous.nodes()[0].y, 0.0);

        // A second finalize is a no-op, and a press that never moved is silent.
        assert!(finish_node_drag_state(&mut drag, &mut history).is_none());
        let mut quiet = History::new();
        let mut press = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: final_x,
            orig_y: final_y,
            moved: false,
            notified: false,
            notified_at: None,
        });
        let finish = finish_node_drag_state(&mut press, &mut quiet).unwrap();
        assert!(!finish.moved);
        assert!(!finish.emit_changed);
        assert!(quiet.undo.is_empty());
        assert!(press.is_none());
    }

    #[test]
    fn long_node_drag_throttles_dirty_refreshes_while_keeping_history_once() {
        let mut graph = tiny_graph("long drag");
        let id = graph.nodes()[0].id;
        let mut history = History::new();
        let mut drag = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: 0.0,
            orig_y: 0.0,
            moved: false,
            notified: false,
            notified_at: None,
        });
        let start = Instant::now();
        let mut emissions = Vec::new();
        for step in 1..=125 {
            let now = start + Duration::from_millis(step * 16);
            let outcome = advance_node_drag(
                &mut drag,
                &mut graph,
                &mut history,
                (step as f32 * 2.0, 0.0),
                1.0,
                now,
                &[id],
            );
            if outcome.emit_changed {
                emissions.push(step);
            }
        }
        // First move notifies immediately, then at most once per refresh
        // interval (well below the autosave debounce) instead of per move.
        assert_eq!(emissions.first().copied(), Some(1));
        assert!(
            emissions.len() >= 2 && emissions.len() <= 8,
            "{emissions:?}"
        );
        for pair in emissions.windows(2) {
            assert!(
                (pair[1] - pair[0]) * 16 >= NODE_DRAG_DIRTY_REFRESH.as_millis() as u64 - 1,
                "dirty refreshes too frequent: {emissions:?}"
            );
        }
        assert!(history.undo.is_empty());
        assert!(history.pending_drag.is_some());

        let finish = finish_node_drag_state(&mut drag, &mut history).unwrap();
        assert!(finish.moved && finish.emit_changed);
        assert!(drag.is_none());
        assert_eq!(history.undo.len(), 1);
        assert!(history.pending_drag.is_none());
        assert_eq!(graph.node(id).unwrap().x, 250.0);
    }

    #[test]
    fn escape_cancel_restores_position_and_drops_drag_snapshot() {
        let mut graph = tiny_graph("cancel me");
        let id = graph.nodes()[0].id;
        let mut history = History::new();
        let mut drag = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: 0.0,
            orig_y: 0.0,
            moved: false,
            notified: false,
            notified_at: None,
        });
        let now = Instant::now();
        for step in 1..=20 {
            let outcome = advance_node_drag(
                &mut drag,
                &mut graph,
                &mut history,
                (step as f32, 0.0),
                1.0,
                now,
                &[id],
            );
            assert!(outcome.position_changed);
        }
        assert!(graph.node(id).unwrap().x > 0.0);
        assert!(history.undo.is_empty());
        assert!(history.pending_drag.is_some());

        let cancelled = cancel_node_drag_state(&mut drag, &mut graph, &mut history).unwrap();
        assert_eq!(cancelled.id, id);
        assert!(cancelled.moved);
        assert!(drag.is_none());
        assert!(history.undo.is_empty());
        assert!(history.pending_drag.is_none());
        assert!(history.coalesce.is_none());
        assert_eq!(graph.node(id).unwrap().x, 0.0);
        assert_eq!(graph.node(id).unwrap().y, 0.0);
        assert!(cancel_node_drag_state(&mut drag, &mut graph, &mut history).is_none());
    }

    #[test]
    fn escape_after_undo_during_drag_preserves_redo_branch() {
        // Edit A -> B, edit B -> C, then Undo leaves C on the redo stack.
        let mut graph = tiny_graph("A");
        let id = graph.nodes()[0].id;
        let mut history = History::new();
        let edit_title = |graph: &mut Graph, history: &mut History, title: &str| {
            let snapshot = graph.clone();
            graph
                .edit_node(
                    id,
                    NodeEdit {
                        title: Some(title.to_string()),
                        ..Default::default()
                    },
                )
                .unwrap();
            history.record(snapshot, None);
            history.break_coalescing();
        };
        edit_title(&mut graph, &mut history, "B");
        edit_title(&mut graph, &mut history, "C");
        let (undone, _) = history.step_undo(graph.clone()).unwrap();
        graph = undone;
        history.break_coalescing();
        assert_eq!(graph.node(id).unwrap().title, "B");
        assert_eq!(history.undo.len(), 1);
        assert_eq!(history.redo.len(), 1);

        // Drag B, then cancel with Escape.
        let mut drag = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: 0.0,
            orig_y: 0.0,
            moved: false,
            notified: false,
            notified_at: None,
        });
        let now = Instant::now();
        for step in 1..=10 {
            let outcome = advance_node_drag(
                &mut drag,
                &mut graph,
                &mut history,
                (step as f32 * 3.0, 0.0),
                1.0,
                now,
                &[id],
            );
            assert!(outcome.position_changed);
        }
        assert!(graph.node(id).unwrap().x > 0.0);
        assert_eq!(history.undo.len(), 1);
        assert_eq!(history.redo.len(), 1);
        assert!(history.pending_drag.is_some());

        let cancelled = cancel_node_drag_state(&mut drag, &mut graph, &mut history).unwrap();
        assert!(cancelled.moved);
        assert_eq!(graph.node(id).unwrap().x, 0.0);
        assert_eq!(game_title(&graph, id), "B");
        assert_eq!(history.undo.len(), 1);
        assert_eq!(history.redo.len(), 1, "Escape must not clear redo branch");

        // Redo still restores the post-undo state instead of being lost.
        let (redone, _) = history.step_redo(graph.clone()).unwrap();
        graph = redone;
        assert_eq!(game_title(&graph, id), "C");
        assert!(history.redo.is_empty());
    }

    fn game_title(graph: &Graph, id: NodeId) -> String {
        graph.node(id).unwrap().title.clone()
    }

    #[test]
    fn escape_drag_cancel_preserves_full_undo_capacity_eviction() {
        // Undo is exactly at HISTORY_LIMIT before the drag. Recording
        // destructively at drag start would evict the oldest entry; Escape
        // cancellation must leave every existing entry and the bound intact.
        let mut graph = tiny_graph("current");
        let id = graph.nodes()[0].id;
        let mut history = History::new();
        for index in 0..HISTORY_LIMIT {
            history.record(tiny_graph(&format!("state-{index}")), None);
            history.break_coalescing();
        }
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
        let oldest_title = history.undo[0].graph.nodes()[0].title.clone();

        let mut drag = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: graph.node(id).unwrap().x,
            orig_y: graph.node(id).unwrap().y,
            moved: false,
            notified: false,
            notified_at: None,
        });
        let now = Instant::now();
        for step in 1..=8 {
            let outcome = advance_node_drag(
                &mut drag,
                &mut graph,
                &mut history,
                (step as f32 * 4.0, 0.0),
                1.0,
                now,
                &[id],
            );
            assert!(outcome.position_changed);
        }
        // Deferred: the full capacity-bounded undo stack is untouched.
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
        assert!(history.redo.is_empty());

        let cancelled = cancel_node_drag_state(&mut drag, &mut graph, &mut history).unwrap();
        assert!(cancelled.moved);
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
        assert_eq!(history.undo[0].graph.nodes()[0].title, oldest_title);
        assert_eq!(graph.node(id).unwrap().x, 0.0);

        // Now commit a real drag: exactly one new undo step at the bound, and
        // the pre-drag state is recorded.
        let mut drag = Some(Drag::Node {
            id,
            start_local: (0.0, 0.0),
            orig_x: graph.node(id).unwrap().x,
            orig_y: graph.node(id).unwrap().y,
            moved: false,
            notified: false,
            notified_at: None,
        });
        for step in 1..=4 {
            advance_node_drag(
                &mut drag,
                &mut graph,
                &mut history,
                (step as f32 * 5.0, 0.0),
                1.0,
                now,
                &[id],
            );
        }
        let finish = finish_node_drag_state(&mut drag, &mut history).unwrap();
        assert!(finish.moved);
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
        assert_eq!(history.undo.last().unwrap().graph.node(id).unwrap().x, 0.0);
        assert!(graph.node(id).unwrap().x > 0.0);
    }
}
