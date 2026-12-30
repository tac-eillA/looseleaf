//! Workspace canvas rail: compact vertical tabs for named graph canvases and
//! a workspace-wide list of pinned, reusable actions.
//!
//! The parent supplies the workspace book and editor on install and sync.
//! Only a weak reference to the editor is retained for the visible rows of
//! the node outline. All user intent goes back through RailEvent. The
//! parent controls when the sidebar is mounted and how it opens on small
//! screens. The rail handles its own scrolling, menus and modal forms.
//!
//! Parent contract:
//!
//! * Handle every [`RailEvent`] (persist, switch canvas, run the action, show
//!   run results) and then call [`Rail::sync`] so the rail reflects the new
//!   state.
//! * [`RailEvent::Run`] and [`RailEvent::Unpin`] carry the `SavedAction::id`.
//! * [`RailEvent::Pin`] applies to the active canvas at the time it is
//!   emitted; `node_id: None` pins the whole workflow and `Some(id)` pins one
//!   Function node.
//! * Give the rail full height in a flex row. It owns its 222px width.
//!
//! Dialogs are real, focusable overlays (create/rename/duplicate canvas, pin
//! an action, confirm delete) rendered as deferred window-level surfaces, so
//! they are never clipped by the narrow rail or by ancestor overflow. The
//! name field is a gpui-component [`Input`].

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AnyView, App, AppContext as _, BoxShadow, ClickEvent, Context, Corner,
    DismissEvent, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable as _, FontWeight,
    Hsla, InteractiveElement as _, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton,
    ParentElement as _, Pixels, Point, Render, ScrollHandle, SharedString, Size, Stateful,
    StatefulInteractiveElement as _, Styled, Subscription, WeakEntity, Window, anchored, deferred,
    div, point, px, relative, transparent_black, uniform_list,
};
use gpui_component::input::{Escape as InputEscape, Input, InputEvent, InputState};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use gpui_component::tooltip::Tooltip;
use gpui_component::{ActiveTheme as _, Icon};
use uuid::Uuid;

use crate::editor::Editor;
use crate::graph::{Graph, NodeId, NodeKind};
use crate::icons::{UiIcon, icon, inherited_icon};
use crate::skin::{self, Tone};
use looseleaf::canvases::CanvasBook;
use looseleaf::design::{self as d, rgb};

// ---------------------------------------------------------------------------
// Metrics
// ---------------------------------------------------------------------------

/// Sidebar width is shared with local drafts and the app shell.
pub const EXPANDED_WIDTH: f32 = 222.;
const HEADER_HEIGHT: f32 = 32.;
const TAB_HEIGHT: f32 = 36.;
const TAB_GAP: f32 = 2.;
const NODE_HEIGHT: f32 = 34.;
const ACTION_ROW_HEIGHT: f32 = 48.;
const ACTION_ROW_GAP: f32 = 2.;
const BODY_PAD: f32 = 10.;
const LIST_PR: f32 = 2.;
const ROW_WIDTH: f32 = EXPANDED_WIDTH - 1. - 2. * BODY_PAD - LIST_PR;
const TAB_PAD_X: f32 = 10.;
const TAB_ICON: f32 = 16.;
const TAB_ICON_GAP: f32 = 9.;
const TAB_TEXT_WIDTH: f32 = ROW_WIDTH - 2. * TAB_PAD_X - TAB_ICON - TAB_ICON_GAP - 2.;
const ACTION_PAD_X: f32 = 4.;
const ACTION_GAP: f32 = 5.;
const RUN_KEY_WIDTH: f32 = 28.;
const UNPIN_WIDTH: f32 = 28.;
const ACTION_TEXT_WIDTH: f32 =
    ROW_WIDTH - 2. - 2. * ACTION_PAD_X - RUN_KEY_WIDTH - UNPIN_WIDTH - 2. * ACTION_GAP;
const ACTION_META_GAP: f32 = 6.;
// Limit the first two sections separately so the actions always get room.
// Short sections use only the height they need.
const CANVAS_BAY_MAX_FRACTION: f32 = 0.34;
const OUTLINE_MAX_FRACTION: f32 = 0.36;

/// Longest canvas or action name accepted by the canvas book. Validated here
/// too so over-long names produce an inline field error instead of a silently
/// rejected parent operation.
const MAX_NAME_CHARS: usize = 80;

// ---------------------------------------------------------------------------
// Public events
// ---------------------------------------------------------------------------

/// A modal canvas/action dialog the rail is asking its parent to open.
///
/// The rail never opens these dialogs on its own: the parent is the
/// authority on whether the app is busy (picker, preview, run, modal, ...),
/// so a click on a rail action while busy can never create a dialog over an
/// active workflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailDialogRequest {
    CreateCanvas,
    RenameCanvas,
    DuplicateCanvas,
    DeleteCanvas,
    PinAction,
}

/// Every user intent the rail can produce. The parent applies it (persist,
/// switch, run, report) and calls [`Rail::sync`] afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RailEvent {
    /// Switch the workspace to the canvas with this id.
    Select(Uuid),
    /// Navigate to a node on the currently open canvas without editing it.
    RevealNode(NodeId),
    /// Create a new canvas with this (trimmed, non-empty) name.
    Create(String),
    /// Rename the canvas `id` to the new (trimmed, non-empty) name.
    Rename(Uuid, String),
    /// Duplicate the canvas `id` into a new canvas with this name.
    Duplicate(Uuid, String),
    /// Delete the canvas `id`. Never emitted when it is the last canvas.
    Delete(Uuid),
    /// Pin a reusable action on the currently active canvas. `node_id: None`
    /// pins the whole workflow; `Some(id)` pins one Function node.
    Pin {
        name: String,
        node_id: Option<NodeId>,
        build: bool,
    },
    /// Remove the pinned action with this `SavedAction::id`.
    Unpin(Uuid),
    /// Run the pinned action with this `SavedAction::id`.
    Run(Uuid),
    /// The user asked to open a modal canvas/action dialog. The parent checks
    /// its busy locks and opens it via [`Rail::open_requested`] if allowed.
    DialogRequest(RailDialogRequest),
    /// The rail's dialog overlay opened (`true`) or closed (`false`). The
    /// parent mirrors this explicit state without reading a leased rail entity.
    DialogChanged(bool),
}

// ---------------------------------------------------------------------------
// Snapshots (never the whole graph)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct CanvasSummary {
    id: Uuid,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActionSummary {
    id: Uuid,
    canvas_id: Uuid,
    node_id: Option<NodeId>,
    name: String,
    build: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FunctionSummary {
    id: NodeId,
    title: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NodeCounts {
    functions: usize,
    systems: usize,
    notes: usize,
}

impl NodeCounts {
    fn total(self) -> usize {
        self.functions + self.systems + self.notes
    }
}

/// The minimal slice of `CanvasBook` + active `Graph` the rail renders.
struct Snapshot {
    canvases: Vec<CanvasSummary>,
    active_id: Uuid,
    actions: Vec<ActionSummary>,
    functions: Vec<FunctionSummary>,
    counts: NodeCounts,
}

impl Snapshot {
    fn take(book: &CanvasBook, graph: &Graph) -> Self {
        let active = book.active();
        let mut canvases: Vec<CanvasSummary> = book
            .canvases()
            .iter()
            .map(|canvas| CanvasSummary {
                id: canvas.id,
                name: canvas.name.clone(),
            })
            .collect();
        // Be defensive if a book ever reports an active canvas outside its
        // list: the active tab must always be renderable.
        if !canvases.iter().any(|canvas| canvas.id == active.id) {
            canvases.push(CanvasSummary {
                id: active.id,
                name: active.name.clone(),
            });
        }

        let actions = book
            .actions()
            .iter()
            .map(|action| ActionSummary {
                id: action.id,
                canvas_id: action.canvas_id,
                node_id: action.node_id,
                name: action.name.clone(),
                build: action.build,
            })
            .collect();

        let mut functions = Vec::new();
        let mut counts = NodeCounts::default();
        for node in graph.nodes() {
            match node.kind {
                NodeKind::Function => {
                    counts.functions += 1;
                    functions.push(FunctionSummary {
                        id: node.id,
                        title: node.title.clone(),
                    });
                }
                NodeKind::System => counts.systems += 1,
                NodeKind::Note => counts.notes += 1,
            }
        }

        Self {
            canvases,
            active_id: active.id,
            actions,
            functions,
            counts,
        }
    }
}

// ---------------------------------------------------------------------------
// Dialog state
// ---------------------------------------------------------------------------

/// Which graph slice a pinned action targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PinScope {
    /// Whole active canvas (`node_id = None`).
    Whole,
    /// One Function node plus its prerequisites (`node_id = Some(id)`).
    Function(NodeId),
}

struct PinState {
    /// Active canvas the dialog was opened for. The dialog closes if the
    /// parent switches canvases while it is open.
    canvas_id: Uuid,
    scope: PinScope,
    build: bool,
    /// Once the user edits the action name, switching scope no longer
    /// overwrites it with the default suggestion.
    name_touched: bool,
    error: Option<String>,
}

enum Dialog {
    CreateCanvas {
        error: Option<String>,
    },
    RenameCanvas {
        canvas_id: Uuid,
        error: Option<String>,
    },
    DuplicateCanvas {
        canvas_id: Uuid,
        error: Option<String>,
    },
    PinAction(PinState),
    ConfirmDelete {
        canvas_id: Uuid,
        /// Latest name from the book, kept fresh by [`Rail::sync`].
        name: String,
        error: Option<String>,
    },
}

impl Dialog {
    fn is_text_form(&self) -> bool {
        !matches!(self, Dialog::ConfirmDelete { .. })
    }
}

// ---------------------------------------------------------------------------
// Rail entity
// ---------------------------------------------------------------------------

/// Vertical workspace rail: canvas tabs on top, pinned actions below.
pub struct Rail {
    // Snapshot of parent state.
    canvases: Vec<CanvasSummary>,
    active_id: Option<Uuid>,
    actions: Vec<ActionSummary>,
    functions: Vec<FunctionSummary>,
    counts: NodeCounts,

    // UI-only state.
    editor: WeakEntity<Editor>,
    manage_focus: FocusHandle,
    manage_menu: Option<CanvasMenu>,
    /// Last viewport size seen by `render`, used to re-anchor both scroll
    /// lists on the active canvas after a window resize.
    last_viewport_size: Size<Pixels>,
    dialog: Option<Dialog>,
    dialog_input: Entity<InputState>,
    /// Fixed dialog focus handles: close/submit are the tab-order boundaries
    /// used by the scoped focus trap; Cancel receives initial focus for the
    /// destructive confirmation. All are explicit tab stops.
    dialog_focus: FocusHandle,
    dialog_close_focus: FocusHandle,
    dialog_cancel_focus: FocusHandle,
    dialog_submit_focus: FocusHandle,
    /// Focus before the modal opened, restored when the dialog is dismissed.
    restore_focus: Option<FocusHandle>,
    /// Text last written into the name field programmatically. GPUI delivers
    /// the resulting `InputEvent::Change` after the current update cycle, so
    /// the subscriber recognises (and ignores) that one echo instead of
    /// mistaking it for a user edit.
    programmatic_text: Option<String>,
    tabs_scroll: ScrollHandle,
    actions_scroll: ScrollHandle,
    dialog_scroll: ScrollHandle,
    function_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

struct CanvasMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<RailEvent> for Rail {}

impl Rail {
    /// Build a rail from the current book and active graph, expanded.
    pub fn new(
        book: &CanvasBook,
        editor: &Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dialog_input = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let dialog_focus = cx.focus_handle();
        let dialog_close_focus = cx.focus_handle().tab_stop(true);
        let dialog_cancel_focus = cx.focus_handle().tab_stop(true);
        let dialog_submit_focus = cx.focus_handle().tab_stop(true);

        let mut this = Self {
            canvases: Vec::new(),
            active_id: None,
            actions: Vec::new(),
            functions: Vec::new(),
            counts: NodeCounts::default(),
            editor: editor.downgrade(),
            manage_focus: cx.focus_handle().tab_stop(true),
            manage_menu: None,
            last_viewport_size: Size {
                width: px(0.),
                height: px(0.),
            },
            dialog: None,
            dialog_input: dialog_input.clone(),
            dialog_focus,
            dialog_close_focus,
            dialog_cancel_focus,
            dialog_submit_focus,
            restore_focus: None,
            programmatic_text: None,
            tabs_scroll: ScrollHandle::new(),
            actions_scroll: ScrollHandle::new(),
            dialog_scroll: ScrollHandle::new(),
            function_scroll: ScrollHandle::new(),
            _subscriptions: Vec::new(),
        };
        let snapshot = Snapshot::take(book, editor.read(cx).graph());
        this.apply_snapshot(snapshot);
        this.scroll_to_active();

        let subscription = cx.subscribe(&dialog_input, |this, _input, event: &InputEvent, cx| {
            this.on_dialog_input_event(event, cx);
        });
        this._subscriptions.push(subscription);
        this._subscriptions.push(dialog_tab_scope(cx));
        this
    }

    /// Refresh the rail after the parent handled an event, graph edit, or
    /// external book change. Reconciles any open dialog with the new state.
    pub fn sync(&mut self, book: &CanvasBook, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        self.editor = editor.downgrade();
        let snapshot = Snapshot::take(book, editor.read(cx).graph());
        let active_changed = self.active_id != Some(snapshot.active_id);
        self.apply_snapshot(snapshot);
        self.reconcile_dialog();
        if active_changed {
            self.manage_menu = None;
            self.scroll_to_active();
        }
        cx.notify();
    }

    // -- Snapshot helpers ---------------------------------------------------

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        self.canvases = snapshot.canvases;
        self.active_id = Some(snapshot.active_id);
        self.actions = snapshot.actions;
        self.functions = snapshot.functions;
        self.counts = snapshot.counts;
    }

    fn active_index(&self) -> Option<usize> {
        let active = self.active_id?;
        self.canvases.iter().position(|canvas| canvas.id == active)
    }

    fn active_canvas(&self) -> Option<&CanvasSummary> {
        let active = self.active_id?;
        self.canvases.iter().find(|canvas| canvas.id == active)
    }

    fn canvas_name(&self, id: Uuid) -> Option<&str> {
        self.canvases
            .iter()
            .find(|canvas| canvas.id == id)
            .map(|canvas| canvas.name.as_str())
    }

    /// Display label for the canvas an action belongs to (also for actions
    /// pinned on other canvases).
    fn action_canvas_label(&self, canvas_id: Uuid) -> String {
        match self.canvas_name(canvas_id) {
            Some(name) => display_canvas_name(name),
            None => "Unknown canvas".to_string(),
        }
    }

    fn action_count_for(&self, canvas_id: Uuid) -> usize {
        self.actions
            .iter()
            .filter(|action| action.canvas_id == canvas_id)
            .count()
    }

    /// True when an action targets a Function that no longer exists on the
    /// active canvas (the active graph is the only graph snapshot we hold).
    fn action_target_missing(&self, action: &ActionSummary) -> bool {
        match action.node_id {
            Some(node_id) if Some(action.canvas_id) == self.active_id => {
                !self.functions.iter().any(|function| function.id == node_id)
            }
            _ => false,
        }
    }

    fn scroll_to_active(&mut self) {
        if let Some(index) = self.active_index() {
            self.tabs_scroll.scroll_to_item(index);
        }
    }

    fn default_action_name_for(&self, scope: PinScope) -> String {
        match scope {
            PinScope::Whole => self
                .active_canvas()
                .map(|canvas| display_canvas_name(&canvas.name))
                .unwrap_or_else(|| "Workflow".to_string()),
            PinScope::Function(id) => self
                .functions
                .iter()
                .find(|function| function.id == id)
                .map(|function| display_function_title(&function.title))
                .unwrap_or_else(|| "Function".to_string()),
        }
    }

    /// Keep an open dialog consistent with the latest snapshot. Runs after
    /// every [`Rail::sync`].
    fn reconcile_dialog(&mut self) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        let canvases = &self.canvases;
        let functions = &self.functions;
        let active_id = self.active_id;
        let mut close = false;

        match dialog {
            Dialog::CreateCanvas { .. } => {}
            Dialog::RenameCanvas { canvas_id, .. } | Dialog::DuplicateCanvas { canvas_id, .. } => {
                if !canvases.iter().any(|canvas| canvas.id == *canvas_id) {
                    close = true;
                }
            }
            Dialog::ConfirmDelete {
                canvas_id, name, ..
            } => {
                // Never leave a delete confirmation open when deleting would
                // wipe the last canvas or the target already vanished.
                if canvases.len() <= 1 {
                    close = true;
                } else if let Some(canvas) = canvases.iter().find(|c| c.id == *canvas_id) {
                    *name = canvas.name.clone();
                } else {
                    close = true;
                }
            }
            Dialog::PinAction(pin) => {
                if Some(pin.canvas_id) != active_id {
                    // Pin targets the active canvas; a switch makes the form
                    // stale, so drop it rather than pinning the wrong graph.
                    close = true;
                } else if let PinScope::Function(id) = pin.scope
                    && !functions.iter().any(|function| function.id == id)
                {
                    pin.scope = PinScope::Whole;
                    pin.error = None;
                }
            }
        }

        if close {
            self.dialog = None;
        }
    }

    // -- Dialog plumbing ----------------------------------------------------

    fn on_dialog_input_event(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                let current = self.dialog_input.read(cx).value().to_string();
                if self.programmatic_text.as_deref() == Some(current.as_str()) {
                    self.programmatic_text = None;
                    return;
                }
                self.programmatic_text = None;
                match self.dialog.as_mut() {
                    Some(Dialog::PinAction(pin)) => {
                        pin.name_touched = true;
                        pin.error = None;
                    }
                    Some(Dialog::CreateCanvas { error })
                    | Some(Dialog::RenameCanvas { error, .. })
                    | Some(Dialog::DuplicateCanvas { error, .. })
                    | Some(Dialog::ConfirmDelete { error, .. }) => {
                        *error = None;
                    }
                    None => {}
                }
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            InputEvent::PressEnter { .. } => {
                // The visible name field submits on key-up while it still owns
                // focus, so closing the dialog can never let the same Enter
                // release activate a restored trigger underneath it.
            }
        }
    }

    fn set_input_text(
        &mut self,
        text: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.programmatic_text = Some(text.to_string());
        self.dialog_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder.to_string(), window, cx);
            input.set_value(text.to_string(), window, cx);
        });
    }

    fn begin_dialog(
        &mut self,
        dialog: Dialog,
        value: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manage_menu = None;
        let text_form = dialog.is_text_form();
        // Remember where focus came from before moving it into the modal. Skip
        // any stale dialog-owned handle so dismissing never lands on hidden
        // modal chrome.
        self.restore_focus = window.focused(cx).filter(|handle| {
            *handle != self.dialog_input.focus_handle(cx)
                && *handle != self.dialog_focus
                && *handle != self.dialog_close_focus
                && *handle != self.dialog_cancel_focus
                && *handle != self.dialog_submit_focus
        });
        self.set_input_text(value, placeholder, window, cx);
        self.dialog_scroll.set_offset(point(px(0.), px(0.)));
        self.function_scroll.set_offset(point(px(0.), px(0.)));
        self.dialog = Some(dialog);
        if text_form {
            // Text forms and Pin open on their name field, which is the only
            // intentional Enter-to-submit context.
            self.dialog_input
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            // The destructive confirmation starts on Cancel; the delete button
            // needs a deliberate Tab/click rather than a reflexive Enter.
            window.focus(&self.dialog_cancel_focus);
        }
        cx.notify();
    }

    /// True while the rail's modal dialog overlay is open.
    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Open the requested dialog on behalf of the parent after the parent has
    /// checked its busy locks. Does not emit `DialogChanged`; the parent
    /// mirrors [`Rail::dialog_open`] directly to avoid re-entering a leased
    /// parent entity from inside this update.
    pub fn open_requested(
        &mut self,
        request: RailDialogRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            RailDialogRequest::CreateCanvas => self.open_create(window, cx),
            RailDialogRequest::RenameCanvas => self.open_rename(window, cx),
            RailDialogRequest::DuplicateCanvas => self.open_duplicate(window, cx),
            RailDialogRequest::DeleteCanvas => self.open_delete(window, cx),
            RailDialogRequest::PinAction => self.open_pin(window, cx),
        }
    }

    /// Close the dialog on behalf of the parent without emitting an event.
    pub fn cancel_dialog_from_parent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            return;
        }
        self.finish_dialog(window, cx);
    }

    /// Drop the dialog during app exit/close without needing a Window.
    pub fn close_dialog_for_exit(&mut self, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            self.restore_focus = None;
            self.dialog_scroll.set_offset(point(px(0.), px(0.)));
            self.function_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    /// Close the dialog, restore the focus that opened it, and reset scroll.
    fn finish_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        let restore = self.restore_focus.take();
        self.dialog_scroll.set_offset(point(px(0.), px(0.)));
        self.function_scroll.set_offset(point(px(0.), px(0.)));
        match restore {
            Some(handle) if handle != self.dialog_input.focus_handle(cx) => {
                window.focus(&handle);
            }
            _ => window.blur(),
        }
        cx.notify();
    }

    /// Close a dialog and notify the parent while handling a rail-local key
    /// or button event (the parent entity is not leased in that path).
    fn cancel_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            return;
        }
        cx.stop_propagation();
        self.finish_dialog(window, cx);
        cx.emit(RailEvent::DialogChanged(false));
    }

    /// Close a dialog after a successful submit/no-op and tell the parent.
    fn finish_submitted_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_dialog(window, cx);
        cx.emit(RailEvent::DialogChanged(false));
    }

    fn request_dialog(&mut self, request: RailDialogRequest, cx: &mut Context<Self>) {
        cx.emit(RailEvent::DialogRequest(request));
    }

    fn refocus_after_error(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = Some(dialog);
        self.dialog_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn on_dialog_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_none() {
            return;
        }
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.cancel_dialog(window, cx);
        }
    }

    /// Enter submits only when it is released in the visible name field. The
    /// key-up boundary means the restored focus target cannot receive the
    /// same Enter release as a click.
    fn on_dialog_text_key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_none() {
            return;
        }
        if event.keystroke.key != "enter"
            || event.keystroke.modifiers.secondary()
            || event.keystroke.modifiers.alt
        {
            return;
        }
        if !self.dialog_input.focus_handle(cx).is_focused(window) {
            return;
        }
        cx.stop_propagation();
        self.submit_dialog(window, cx);
    }

    // -- Opened from the rail surface ---------------------------------------

    fn select_canvas(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.active_id == Some(id) || !self.canvases.iter().any(|canvas| canvas.id == id) {
            return;
        }
        cx.emit(RailEvent::Select(id));
    }

    fn run_action(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if !self.actions.iter().any(|action| action.id == id) {
            return;
        }
        cx.emit(RailEvent::Run(id));
    }

    fn unpin_action(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if !self.actions.iter().any(|action| action.id == id) {
            return;
        }
        cx.emit(RailEvent::Unpin(id));
    }

    /// Build the active canvas menu on demand. The existing parent guard
    /// remains the only way to open a modal, including from this menu.
    fn open_canvas_menu(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active_id else { return };
        if self.dialog.is_some() {
            return;
        }
        let item = |title: &'static str, glyph: UiIcon, request: RailDialogRequest| {
            PopupMenuItem::new(title)
                .icon(Icon::default().path(glyph.path()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.active_id == Some(active) && this.dialog.is_none() {
                        this.request_dialog(request, cx);
                    }
                }))
        };
        let rename = item("Rename", UiIcon::Pencil, RailDialogRequest::RenameCanvas);
        let duplicate = item(
            "Duplicate",
            UiIcon::Copy,
            RailDialogRequest::DuplicateCanvas,
        );
        let delete = item(
            "Delete canvas",
            UiIcon::Trash,
            RailDialogRequest::DeleteCanvas,
        )
        .disabled(self.canvases.len() <= 1);
        let menu = PopupMenu::build(window, cx, |menu, _, _| {
            menu.min_w(px(168.))
                .action_context(self.manage_focus.clone())
                .item(rename)
                .item(duplicate)
                .separator()
                .item(delete)
        });
        let focus = menu.focus_handle(cx);
        let dismiss = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.manage_menu = None;
            cx.notify();
        });
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.manage_menu = None;
            cx.notify();
        });
        self.manage_menu = Some(CanvasMenu {
            menu,
            position: point(px(EXPANDED_WIDTH - BODY_PAD), event.position().y + px(8.)),
            _subscriptions: [dismiss, blur],
        });
        focus.focus(window);
        cx.notify();
    }

    fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_dialog(
            Dialog::CreateCanvas { error: None },
            "",
            "e.g. Landing page",
            window,
            cx,
        );
    }

    fn open_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.active_canvas().cloned() else {
            return;
        };
        if !self.canvases.iter().any(|c| c.id == canvas.id) {
            return;
        }
        let value = display_canvas_name(&canvas.name);
        self.begin_dialog(
            Dialog::RenameCanvas {
                canvas_id: canvas.id,
                error: None,
            },
            &value,
            "Canvas name",
            window,
            cx,
        );
    }

    fn open_duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.active_canvas().cloned() else {
            return;
        };
        let suggested = duplicate_suggestion(&self.canvases, &canvas.name);
        self.begin_dialog(
            Dialog::DuplicateCanvas {
                canvas_id: canvas.id,
                error: None,
            },
            &suggested,
            "New canvas name",
            window,
            cx,
        );
    }

    fn open_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.active_canvas().cloned() else {
            return;
        };
        // Never wipe the last canvas: with one canvas left the key is
        // disabled and this is a no-op even if reached.
        if self.canvases.len() <= 1 {
            return;
        }
        self.begin_dialog(
            Dialog::ConfirmDelete {
                canvas_id: canvas.id,
                name: canvas.name.clone(),
                error: None,
            },
            "",
            "",
            window,
            cx,
        );
    }

    fn open_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.active_canvas().cloned() else {
            return;
        };
        let default_name = display_canvas_name(&canvas.name);
        let pin = PinState {
            canvas_id: canvas.id,
            scope: PinScope::Whole,
            build: false,
            name_touched: false,
            error: None,
        };
        self.begin_dialog(
            Dialog::PinAction(pin),
            &default_name,
            "Name this action",
            window,
            cx,
        );
    }

    // -- Pin dialog controls ------------------------------------------------

    fn set_pin_scope(&mut self, scope: PinScope, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.dialog, Some(Dialog::PinAction(_))) {
            return;
        }
        let default_name = self.default_action_name_for(scope);
        let Some(Dialog::PinAction(pin)) = self.dialog.as_mut() else {
            return;
        };
        if pin.scope == scope {
            return;
        }
        pin.scope = scope;
        pin.error = None;
        let rename = !pin.name_touched;
        if rename {
            self.programmatic_text = Some(default_name.clone());
            self.dialog_input.update(cx, |input, cx| {
                input.set_value(default_name, window, cx);
            });
        }
        cx.notify();
    }

    fn set_pin_build(&mut self, build: bool, cx: &mut Context<Self>) {
        if let Some(Dialog::PinAction(pin)) = self.dialog.as_mut()
            && pin.build != build
        {
            pin.build = build;
            pin.error = None;
            cx.notify();
        }
    }

    // -- Submit -------------------------------------------------------------

    fn submit_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let raw = self.dialog_input.read(cx).value().to_string();

        match dialog {
            Dialog::CreateCanvas { .. } => match clean_name(&raw) {
                Ok(name) => {
                    if canvas_name_taken(&self.canvases, &name, None) {
                        self.refocus_after_error(
                            Dialog::CreateCanvas {
                                error: Some(format!("A canvas named “{name}” already exists.")),
                            },
                            window,
                            cx,
                        );
                    } else {
                        self.finish_submitted_dialog(window, cx);
                        cx.emit(RailEvent::Create(name));
                    }
                }
                Err(message) => self.refocus_after_error(
                    Dialog::CreateCanvas {
                        error: Some(message),
                    },
                    window,
                    cx,
                ),
            },
            Dialog::RenameCanvas { canvas_id, .. } => {
                let Some(current) = self
                    .canvases
                    .iter()
                    .find(|canvas| canvas.id == canvas_id)
                    .cloned()
                else {
                    self.finish_submitted_dialog(window, cx);
                    return;
                };
                match clean_name(&raw) {
                    Ok(name) => {
                        // Submitting the unchanged name is a silent no-op.
                        if name == current.name.trim() {
                            self.finish_submitted_dialog(window, cx);
                        } else if canvas_name_taken(&self.canvases, &name, Some(canvas_id)) {
                            self.refocus_after_error(
                                Dialog::RenameCanvas {
                                    canvas_id,
                                    error: Some(format!(
                                        "Another canvas is already named “{name}”."
                                    )),
                                },
                                window,
                                cx,
                            );
                        } else {
                            self.finish_submitted_dialog(window, cx);
                            cx.emit(RailEvent::Rename(canvas_id, name));
                        }
                    }
                    Err(message) => self.refocus_after_error(
                        Dialog::RenameCanvas {
                            canvas_id,
                            error: Some(message),
                        },
                        window,
                        cx,
                    ),
                }
            }
            Dialog::DuplicateCanvas { canvas_id, .. } => {
                if !self.canvases.iter().any(|canvas| canvas.id == canvas_id) {
                    self.finish_submitted_dialog(window, cx);
                    return;
                }
                match clean_name(&raw) {
                    Ok(name) => {
                        if canvas_name_taken(&self.canvases, &name, None) {
                            self.refocus_after_error(
                                Dialog::DuplicateCanvas {
                                    canvas_id,
                                    error: Some(format!("A canvas named “{name}” already exists.")),
                                },
                                window,
                                cx,
                            );
                        } else {
                            self.finish_submitted_dialog(window, cx);
                            cx.emit(RailEvent::Duplicate(canvas_id, name));
                        }
                    }
                    Err(message) => self.refocus_after_error(
                        Dialog::DuplicateCanvas {
                            canvas_id,
                            error: Some(message),
                        },
                        window,
                        cx,
                    ),
                }
            }
            Dialog::PinAction(mut pin) => {
                if pin.scope == PinScope::Whole && self.counts.total() == 0 {
                    pin.error =
                        Some("This canvas has no nodes to pin yet. Add a node first.".to_string());
                    self.refocus_after_error(Dialog::PinAction(pin), window, cx);
                    return;
                }
                let node_id = match pin.scope {
                    PinScope::Whole => None,
                    PinScope::Function(id) => {
                        if self.functions.iter().any(|function| function.id == id) {
                            Some(id)
                        } else {
                            pin.scope = PinScope::Whole;
                            pin.error = Some(
                                "That Function is no longer on this canvas. Pick another, or pin the whole canvas."
                                    .to_string(),
                            );
                            self.refocus_after_error(Dialog::PinAction(pin), window, cx);
                            return;
                        }
                    }
                };
                match clean_name(&raw) {
                    Ok(name) => {
                        if action_name_taken(&self.actions, &name) {
                            pin.error = Some(format!(
                                "An action named “{name}” already exists. Unpin it or choose another name."
                            ));
                            self.refocus_after_error(Dialog::PinAction(pin), window, cx);
                        } else {
                            let build = pin.build;
                            self.finish_submitted_dialog(window, cx);
                            cx.emit(RailEvent::Pin {
                                name,
                                node_id,
                                build,
                            });
                        }
                    }
                    Err(message) => {
                        pin.error = Some(message);
                        self.refocus_after_error(Dialog::PinAction(pin), window, cx);
                    }
                }
            }
            Dialog::ConfirmDelete { canvas_id, .. } => {
                // Final guard: deleting is refused if it would remove the last
                // canvas or if the target already vanished.
                if self.canvases.len() <= 1
                    || !self.canvases.iter().any(|canvas| canvas.id == canvas_id)
                {
                    self.finish_submitted_dialog(window, cx);
                    return;
                }
                self.finish_submitted_dialog(window, cx);
                cx.emit(RailEvent::Delete(canvas_id));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------

    fn render_canvas_bay(&self, cx: &mut Context<Self>) -> Div {
        let keys_free = self.dialog.is_none();
        let add = skin::icon_button("looseleaf-rail-add", UiIcon::Plus, Tone::Quiet, true)
            .rail_focus(keys_free)
            .rail_tip(keys_free, tip("New canvas"))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.request_dialog(RailDialogRequest::CreateCanvas, cx)
            }));
        let mut list = div()
            .id("looseleaf-rail-canvas-list")
            .relative()
            .flex_auto()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(TAB_GAP))
            .pr(px(LIST_PR))
            .overflow_y_scroll()
            .track_scroll(&self.tabs_scroll);

        for (index, canvas) in self.canvases.iter().enumerate() {
            list = list.child(self.render_tab(index, canvas, cx));
        }
        list = list.child(scroll_overlay(&self.tabs_scroll, ScrollbarShow::Always));

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .overflow_hidden()
            .min_h(px(HEADER_HEIGHT + 4. + TAB_HEIGHT))
            .max_h(relative(CANVAS_BAY_MAX_FRACTION))
            .flex_initial()
            .child(section_header("Canvases", cx).child(add))
            .child(list)
    }

    fn render_tab(
        &self,
        index: usize,
        canvas: &CanvasSummary,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.active_id == Some(canvas.id);
        let keys_free = self.dialog.is_none();
        let name = display_canvas_name(&canvas.name);
        let activity = action_count_text(self.action_count_for(canvas.id));
        let id = canvas.id;
        let tab = canvas_row(&name, active, active, cx)
            .id(("looseleaf-rail-tab", index))
            .rail_focus(keys_free)
            .cursor_pointer()
            .focus(|style| style.border_color(rgb(d::FOCUS)))
            .hover(move |style| {
                if active {
                    style.bg(rgb(d::SELECTED_PRESSED))
                } else {
                    style.bg(rgb(d::HOVER))
                }
            })
            .rail_tip(keys_free, tip(format!("{name} · {activity}")))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_canvas(id, cx)));

        if !active {
            return tab.into_any_element();
        }
        // A sibling of the selection target so keyboard and pointer activation
        // cannot also switch the canvas or compete with the row tooltip.
        div()
            .relative()
            .flex_none()
            .w_full()
            .child(tab)
            .child(
                skin::icon_button("looseleaf-rail-manage", UiIcon::More, Tone::Quiet, true)
                    .absolute()
                    .right(px(4.))
                    .top(px(4.))
                    .when(keys_free, |button| button.track_focus(&self.manage_focus))
                    .rail_tip(keys_free, tip("Canvas options"))
                    .on_click(cx.listener(Self::open_canvas_menu)),
            )
            .into_any_element()
    }

    fn render_actions_bay(&self, cx: &mut Context<Self>) -> Div {
        let keys_free = self.dialog.is_none();
        let empty = self.actions.is_empty();
        let pin = skin::icon_button("looseleaf-rail-pin", UiIcon::Plus, Tone::Quiet, true)
            .rail_focus(keys_free)
            .rail_tip(
                keys_free,
                tip("Pin this canvas or one function as an action"),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.request_dialog(RailDialogRequest::PinAction, cx)
            }));
        let bay = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .min_h(px(0.))
            .overflow_hidden()
            .flex_1()
            .child(section_header("Pinned actions", cx).child(pin));

        if empty {
            return bay.child(
                div()
                    .px(px(TAB_PAD_X))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(rgb(d::TERTIARY))
                    .child("Pin a canvas or function to run it again from here."),
            );
        }

        let mut list = div()
            .id("looseleaf-rail-action-list")
            .relative()
            .flex_auto()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(ACTION_ROW_GAP))
            .pr(px(LIST_PR))
            .overflow_y_scroll()
            .track_scroll(&self.actions_scroll);
        for (index, action) in self.actions.iter().enumerate() {
            list = list.child(self.render_action_row(index, action, cx));
        }
        list = list.child(scroll_overlay(&self.actions_scroll, ScrollbarShow::Always));
        bay.child(list)
    }

    fn render_action_row(
        &self,
        index: usize,
        action: &ActionSummary,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = display_action_name(&action.name);
        let canvas_label = self.action_canvas_label(action.canvas_id);
        let missing = self.action_target_missing(action);
        let scope = if action.node_id.is_some() {
            "Function and inputs"
        } else {
            "Whole canvas"
        };
        let mode = if action.build { "Build" } else { "Ask" };
        let tint = if missing {
            d::DANGER
        } else if action.build {
            d::WARNING
        } else {
            d::ACCENT
        };
        let tooltip = if missing {
            format!("“{name}” points to a missing function. Unpin it or pin a new function.")
        } else {
            format!("Run “{name}” · {scope} on “{canvas_label}” · {mode}")
        };
        let keys_free = self.dialog.is_none();
        let id = action.id;
        let run = div()
            .id(("looseleaf-rail-run", index))
            .rail_focus(keys_free)
            .rail_tip(keys_free, tip(tooltip))
            .flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .items_center()
            .gap(px(ACTION_GAP))
            .font_family(cx.theme().font_family.clone())
            .rounded(px(d::RADIUS_CONTROL))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .focus(|s| s.border_color(rgb(d::FOCUS)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.run_action(id, cx)))
            .child(
                div()
                    .flex_none()
                    .size(px(RUN_KEY_WIDTH))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(
                        if missing {
                            UiIcon::Warning
                        } else {
                            UiIcon::Play
                        },
                        16.,
                        rgb(tint),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(fixed_truncate_line(
                        name.clone(),
                        ACTION_TEXT_WIDTH,
                        cx.theme().font_family.clone(),
                        13.,
                        FontWeight::MEDIUM,
                        18.,
                        rgb(if missing { d::DANGER } else { d::TEXT }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(px(ACTION_TEXT_WIDTH))
                            .text_size(px(11.5))
                            .line_height(px(15.))
                            .gap(px(ACTION_META_GAP))
                            .child(div().flex_none().text_color(rgb(tint)).child(mode))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_color(rgb(if missing { d::DANGER } else { d::TERTIARY }))
                                    .child(action_meta_label(missing, &canvas_label)),
                            ),
                    ),
            );
        let unpin = div()
            .id(("looseleaf-rail-unpin", index))
            .rail_focus(keys_free)
            .rail_tip(keys_free, tip(format!("Unpin “{name}”")))
            .flex_none()
            .flex()
            .size(px(UNPIN_WIDTH))
            .items_center()
            .justify_center()
            .rounded(px(d::RADIUS_CONTROL))
            .border_1()
            .border_color(transparent_black())
            .text_color(rgb(d::TERTIARY))
            .cursor_pointer()
            .opacity(0.)
            .group_hover("pinned-action", |s| s.opacity(1.))
            .focus(|s| s.opacity(1.).border_color(rgb(d::FOCUS)))
            .hover(|s| s.bg(rgb(d::DANGER_SOFT)).text_color(rgb(d::DANGER)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.unpin_action(id, cx)))
            .child(inherited_icon(UiIcon::Unpin, 15.));

        div()
            .id(("looseleaf-rail-action", index))
            .group("pinned-action")
            .flex_none()
            .w_full()
            .h(px(ACTION_ROW_HEIGHT))
            .px(px(ACTION_PAD_X))
            .flex()
            .items_center()
            .gap(px(ACTION_GAP))
            .rounded(px(d::RADIUS_CONTROL))
            .hover(|style| style.bg(rgb(d::HOVER)))
            .child(run)
            .child(unpin)
            .into_any_element()
    }

    // -----------------------------------------------------------------------
    // Dialog overlay
    // -----------------------------------------------------------------------

    /// Explicit card height per dialog so the body viewport is definite and
    /// the action footer never overlaps scrolling content. Taller content
    /// (long names, many Functions, Build's longer warning) gets extra room;
    /// shorter windows clamp via `max_h` and the body scrolls.
    fn dialog_card_height(&self, dialog: &Dialog) -> f32 {
        // Chrome outside the body: header (48) + footer (56).
        const CHROME: f32 = 104.0;
        let body = match dialog {
            Dialog::CreateCanvas { .. } => 116.0,
            Dialog::RenameCanvas { .. } => 148.0,
            Dialog::DuplicateCanvas { .. } => 184.0,
            Dialog::ConfirmDelete { .. } => 264.0,
            Dialog::PinAction(pin) => {
                let mut body = if pin.build { 508.0 } else { 480.0 };
                if let PinScope::Function(_) = pin.scope {
                    let count = self.functions.len();
                    let list_height = if count == 0 {
                        48.0
                    } else {
                        let rows = count.min(4) as f32;
                        (rows * 32.0 + (rows - 1.0) * 4.0).min(134.0)
                    };
                    body += 8.0 + list_height;
                }
                body
            }
        };
        CHROME + body
    }

    fn render_dialog(
        &self,
        viewport: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(dialog) = self.dialog.as_ref() else {
            return div().into_any_element();
        };
        let (title, dot_hex, width): (&'static str, u32, f32) = match dialog {
            Dialog::CreateCanvas { .. } => ("New canvas", d::ACCENT, 440.),
            Dialog::RenameCanvas { .. } => ("Rename canvas", d::ACCENT, 440.),
            Dialog::DuplicateCanvas { .. } => ("Duplicate canvas", d::ACCENT, 440.),
            Dialog::PinAction(_) => ("Pin action", d::ACCENT, 520.),
            Dialog::ConfirmDelete { .. } => ("Delete canvas?", d::DANGER, 480.),
        };
        let height = self.dialog_card_height(dialog);

        let scrim = div()
            .id("looseleaf-rail-dialog-scrim")
            .occlude()
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .p(px(12.))
            .bg(alpha(0x040608, 0.72))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation());

        let card = div()
            .track_focus(&self.dialog_focus)
            .relative()
            .flex()
            .flex_col()
            .w(px(width))
            .max_w(viewport.width - px(24.))
            .h(px(height))
            .max_h(viewport.height - px(48.))
            .rounded(px(d::RADIUS_MODAL))
            .bg(rgb(d::OVERLAY))
            .border_1()
            .border_color(rgb(d::LINE))
            .overflow_hidden()
            .shadow(vec![shade(alpha(0x000000, 0.48), 0., 18., 48., 0.)])
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_action(
                cx.listener(|this, _: &InputEscape, window, cx| this.cancel_dialog(window, cx)),
            )
            .on_key_down(cx.listener(Self::on_dialog_key_down))
            .child(self.render_dialog_header(title, dot_hex, cx))
            .child(self.render_dialog_body(dialog, window, cx))
            .child(self.render_dialog_footer(dialog, cx));

        scrim.child(card).into_any_element()
    }

    fn render_dialog_header(
        &self,
        title: &'static str,
        dot_hex: u32,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex_none()
            .h(px(48.))
            .w_full()
            .px(px(16.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(d::LINE_SUBTLE))
            .child(icon(
                if dot_hex == d::DANGER {
                    UiIcon::Trash
                } else {
                    UiIcon::Graph
                },
                17.,
                rgb(dot_hex),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_family(cx.theme().font_family.clone())
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(19.))
                    .text_color(rgb(d::TEXT))
                    .child(title),
            )
            .child(
                skin::icon_button(
                    "looseleaf-rail-dialog-close",
                    UiIcon::Close,
                    Tone::Quiet,
                    true,
                )
                .track_focus(&self.dialog_close_focus)
                .tooltip(tip("Close (Esc)"))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.cancel_dialog(window, cx)),
                ),
            )
    }

    fn render_dialog_body(
        &self,
        dialog: &Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inner: Div = match dialog {
            Dialog::CreateCanvas { error } => self.render_text_form(
                None,
                "Canvas name",
                "Start with a blank canvas in this workspace.",
                error.as_deref(),
                window,
                cx,
            ),
            Dialog::RenameCanvas { canvas_id, error } => {
                let name = self
                    .canvas_name(*canvas_id)
                    .map(display_canvas_name)
                    .unwrap_or_else(|| "Canvas".to_string());
                self.render_text_form(
                    Some(format!("Rename “{name}”.")),
                    "Canvas name",
                    "Your graph and pinned actions stay in place.",
                    error.as_deref(),
                    window,
                    cx,
                )
            }
            Dialog::DuplicateCanvas { canvas_id, error } => {
                let name = self
                    .canvas_name(*canvas_id)
                    .map(display_canvas_name)
                    .unwrap_or_else(|| "Canvas".to_string());
                self.render_text_form(
                    Some(format!("Copy “{name}” into a new canvas.")),
                    "New canvas name",
                    "Pinned actions stay with the original canvas.",
                    error.as_deref(),
                    window,
                    cx,
                )
            }
            Dialog::PinAction(pin) => self.render_pin_form(pin, window, cx),
            Dialog::ConfirmDelete {
                canvas_id, name, ..
            } => self.render_delete_form(*canvas_id, name, cx),
        };

        let content = div().flex().flex_col().gap(px(10.)).p(px(16.)).child(inner);

        // No hidden input is mounted for ConfirmDelete: Cancel owns initial
        // focus and the only tab stops in the card are its visible controls.
        div()
            .id("looseleaf-rail-dialog-body")
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.dialog_scroll)
            .child(content)
            .child(scroll_overlay(&self.dialog_scroll, ScrollbarShow::Always))
            .into_any_element()
    }

    fn render_text_form(
        &self,
        intro: Option<String>,
        label: &'static str,
        hint: &'static str,
        error: Option<&str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut form = div().flex().flex_col().gap(px(8.)).w_full();
        if let Some(intro) = intro {
            form = form.child(
                div()
                    .w_full()
                    .font_family(cx.theme().font_family.clone())
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(rgb(d::SECONDARY))
                    .child(intro),
            );
        }
        form = form
            .child(field_label(label, cx))
            .child(self.dialog_text_field(window, error.is_some(), cx));
        match error {
            Some(error) => form = form.child(error_line(error, cx)),
            None => form = form.child(hint_line(hint, cx)),
        }
        form
    }

    fn render_dialog_footer(&self, dialog: &Dialog, cx: &mut Context<Self>) -> Div {
        let (hint, hint_color, primary, tone): (&'static str, u32, &'static str, Tone) =
            match dialog {
                Dialog::CreateCanvas { .. } => (
                    "Enter creates · Esc cancels",
                    d::TERTIARY,
                    "Create canvas",
                    Tone::Primary,
                ),
                Dialog::RenameCanvas { .. } => (
                    "Enter saves · Esc cancels",
                    d::TERTIARY,
                    "Save name",
                    Tone::Primary,
                ),
                Dialog::DuplicateCanvas { .. } => (
                    "Enter duplicates · Esc cancels",
                    d::TERTIARY,
                    "Duplicate",
                    Tone::Primary,
                ),
                Dialog::PinAction(pin) => (
                    if pin.build {
                        "Enter pins with Build · Esc cancels"
                    } else {
                        "Enter pins with Ask · Esc cancels"
                    },
                    if pin.build { d::WARNING } else { d::TERTIARY },
                    "Pin action",
                    Tone::Primary,
                ),
                Dialog::ConfirmDelete { .. } => (
                    "This can't be undone.",
                    d::DANGER,
                    "Delete canvas",
                    Tone::Destructive,
                ),
            };
        let ui_font = cx.theme().font_family.clone();

        div()
            .flex_none()
            .w_full()
            .h(px(56.))
            .px(px(16.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(d::LINE_SUBTLE))
            .bg(rgb(d::PANEL))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_family(ui_font)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px(15.))
                    .text_color(rgb(hint_color))
                    .child(hint),
            )
            .child(
                skin::button("looseleaf-rail-dialog-cancel", "Cancel", Tone::Secondary)
                    .track_focus(&self.dialog_cancel_focus)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.cancel_dialog(window, cx)
                    })),
            )
            .child(
                skin::button("looseleaf-rail-dialog-submit", primary, tone)
                    .track_focus(&self.dialog_submit_focus)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.submit_dialog(window, cx)
                    })),
            )
    }

    fn dialog_text_field(&self, window: &Window, invalid: bool, cx: &mut Context<Self>) -> Div {
        let focused = self.dialog_input.focus_handle(cx).is_focused(window);
        let border = if invalid {
            d::DANGER
        } else if focused {
            d::ACCENT_FILL
        } else {
            d::LINE
        };
        let ui_font = cx.theme().font_family.clone();
        let mut field = div()
            .w_full()
            .h(px(32.))
            .flex()
            .items_center()
            .rounded(px(d::RADIUS_CONTROL))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(d::SUNKEN))
            .overflow_hidden()
            .hover(|style| {
                style.border_color(rgb(if invalid {
                    d::DANGER
                } else if focused {
                    d::ACCENT_FILL
                } else {
                    d::LINE_STRONG
                }))
            })
            .on_key_up(cx.listener(Self::on_dialog_text_key_up));
        if focused {
            field = field.shadow(vec![ring_shadow(d::FOCUS, 0.28, 2.)]);
        }
        field.child(
            Input::new(&self.dialog_input)
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .cleanable(false)
                .w_full()
                .h(px(30.))
                .px(px(10.))
                .text_size(px(13.))
                .font_family(ui_font)
                .text_color(rgb(d::TEXT)),
        )
    }

    fn render_pin_form(&self, pin: &PinState, window: &Window, cx: &mut Context<Self>) -> Div {
        let canvas_label = self
            .canvas_name(pin.canvas_id)
            .map(display_canvas_name)
            .unwrap_or_else(|| "this canvas".to_string());
        let has_functions = !self.functions.is_empty();
        let whole_selected = pin.scope == PinScope::Whole;

        // ---- Scope ---------------------------------------------------------
        let whole_card = radio_card(
            "looseleaf-rail-pin-whole",
            whole_selected,
            true,
            "Whole canvas",
            "Every node on the canvas",
            false,
        )
        .rail_focus(true)
        .tooltip(tip("Run every node on the active canvas"))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.set_pin_scope(PinScope::Whole, window, cx)
        }));
        let function_card = radio_card(
            "looseleaf-rail-pin-function",
            !whole_selected,
            has_functions,
            "One Function",
            "Function + its prerequisites",
            false,
        );
        let function_card = if has_functions {
            function_card
                .rail_focus(true)
                .tooltip(tip("Run one Function plus the nodes wired into it"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let target = match this.dialog.as_ref() {
                        Some(Dialog::PinAction(current)) => match current.scope {
                            PinScope::Function(id) => PinScope::Function(id),
                            PinScope::Whole => match this.functions.first() {
                                Some(function) => PinScope::Function(function.id),
                                None => return,
                            },
                        },
                        _ => return,
                    };
                    this.set_pin_scope(target, window, cx);
                }))
        } else {
            function_card.tooltip(tip("No Function nodes on the active canvas yet"))
        };
        let scope_keys = div()
            .flex()
            .flex_row()
            .gap(px(8.))
            .w_full()
            .child(whole_card)
            .child(function_card);

        let scope_note: AnyElement = if whole_selected && self.counts.total() == 0 {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(6.))
                .child(div().flex_none().mt(px(1.5)).child(icon(UiIcon::Warning, 14., rgb(d::WARNING))))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(rgb(d::WARNING))
                        .child("This canvas has no nodes yet. Add a node on the canvas before pinning it."),
                )
                .into_any_element()
        } else if whole_selected {
            div()
                .w_full()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(rgb(d::SECONDARY))
                .child(format!(
                    "Runs the whole canvas — {}.",
                    counts_summary(self.counts)
                ))
                .into_any_element()
        } else {
            div()
                .w_full()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(rgb(d::SECONDARY))
                .child("Runs the selected Function plus every prerequisite wired into it. Unrelated nodes stay out.")
                .into_any_element()
        };

        let mut scope_block = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .child(field_label(
                format!("Pin from “{canvas_label}” · active canvas"),
                cx,
            ))
            .child(scope_keys)
            .child(scope_note);
        if let PinScope::Function(selected) = pin.scope {
            scope_block = scope_block.child(self.render_function_list(selected, cx));
        }

        // ---- Action name ---------------------------------------------------
        let mut name_block = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .w_full()
            .child(field_label("Action name", cx))
            .child(self.dialog_text_field(window, pin.error.is_some(), cx));
        match pin.error.as_deref() {
            Some(error) => name_block = name_block.child(error_line(error, cx)),
            None => {
                name_block = name_block.child(hint_line(
                    "Shown on the Actions list for this workspace.",
                    cx,
                ))
            }
        }

        // ---- Access --------------------------------------------------------
        let ask_selected = !pin.build;
        let ask_card = radio_card(
            "looseleaf-rail-pin-ask",
            ask_selected,
            true,
            "Ask (default)",
            "Read-only · answers in chat",
            false,
        )
        .rail_focus(true)
        .tooltip(tip("Read-only run: answer in chat, no workspace edits"))
        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.set_pin_build(false, cx)));
        let build_card = radio_card(
            "looseleaf-rail-pin-build",
            pin.build,
            true,
            "Build",
            "Workspace edits · full tools",
            true,
        )
        .rail_focus(true)
        .tooltip(tip(
            "Explicitly authorize workspace edits when this action runs",
        ))
        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.set_pin_build(true, cx)));
        let access_block = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .child(field_label("Access when this action runs", cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .w_full()
                    .child(ask_card)
                    .child(build_card),
            )
            .child(permission_panel(pin.build, cx));

        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .w_full()
            .child(scope_block)
            .child(name_block)
            .child(access_block)
            .child(inputs_hint(cx))
    }

    fn render_function_list(&self, selected: NodeId, cx: &mut Context<Self>) -> AnyElement {
        let ui_font = cx.theme().font_family.clone();

        let mut list = div()
            .id("looseleaf-rail-function-list")
            .relative()
            .flex_none()
            .w_full()
            .max_h(px(130.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .pr(px(6.))
            .overflow_y_scroll()
            .track_scroll(&self.function_scroll);

        if self.functions.is_empty() {
            list = list.child(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(d::RADIUS_CONTROL))
                    .border_1()
                    .border_color(rgb(d::LINE_SUBTLE))
                    .bg(rgb(d::SUNKEN))
                    .text_size(px(11.5))
                    .line_height(px(17.))
                    .text_color(rgb(d::SECONDARY))
                    .child(
                        "No Function nodes on this canvas yet. Add one, or pin the whole canvas.",
                    ),
            );
        }

        for (index, function) in self.functions.iter().enumerate() {
            let is_selected = function.id == selected;
            let title = display_function_title(&function.title);
            let id = function.id;
            let row = div()
                .id(("looseleaf-rail-function", index))
                .rail_focus(true)
                .flex_none()
                .w_full()
                .h(px(32.))
                .px(px(8.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .rounded(px(d::RADIUS_CONTROL))
                .border_1()
                .cursor_pointer()
                .focus(|style| {
                    style
                        .border_color(rgb(d::FOCUS))
                        .shadow(vec![ring_shadow(d::FOCUS, 0.28, 2.)])
                })
                .tooltip(tip(format!("Pin “{title}” and its prerequisites")))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_pin_scope(PinScope::Function(id), window, cx)
                }))
                .when(is_selected, |this| {
                    this.border_color(rgb(d::ACCENT_BORDER))
                        .bg(rgb(d::SELECTED))
                        .hover(|style| style.border_color(rgb(d::ACCENT)))
                        .active(|style| style.bg(rgb(d::SELECTED_PRESSED)))
                })
                .when(!is_selected, |this| {
                    this.border_color(rgb(d::LINE_SUBTLE))
                        .bg(rgb(d::RAISED))
                        .hover(|style| style.border_color(rgb(d::LINE_STRONG)).bg(rgb(d::HOVER)))
                        .active(|style| style.bg(rgb(d::SECONDARY_PRESSED)))
                })
                .child(
                    div()
                        .flex_none()
                        .size(px(6.))
                        .rounded_full()
                        .bg(rgb(d::FUNCTION)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .font_family(ui_font.clone())
                        .text_size(px(12.))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .line_height(px(16.))
                        .text_color(rgb(if is_selected { d::ACCENT_TEXT } else { d::TEXT }))
                        .child(title),
                )
                .when(is_selected, |this| {
                    this.child(icon(UiIcon::Check, 14., rgb(d::ACCENT)))
                });
            list = list.child(row);
        }

        list.child(scroll_overlay(&self.function_scroll, ScrollbarShow::Always))
            .into_any_element()
    }

    fn render_delete_form(&self, canvas_id: Uuid, name: &str, cx: &App) -> Div {
        let display = display_canvas_name(name);
        let action_count = self.action_count_for(canvas_id);
        let is_active = self.active_id == Some(canvas_id);
        let ui_font = cx.theme().font_family.clone();

        let mut facts = div().flex().flex_col().gap(px(6.)).w_full();
        facts = facts.child(permanent_fact(
            "Deletes every node, wire, note and drawing on the canvas.",
            &ui_font,
        ));
        facts = facts.child(permanent_fact(
            &match action_count {
                0 => "No saved actions are pinned to this canvas.".to_string(),
                1 => "Also removes 1 pinned action saved on this canvas.".to_string(),
                n => format!("Also removes {n} pinned actions saved on this canvas."),
            },
            &ui_font,
        ));
        if is_active {
            facts = facts.child(permanent_fact(
                "Another canvas will open in its place.",
                &ui_font,
            ));
        }

        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .w_full()
            .child(
                div()
                    .w_full()
                    .font_family(ui_font.clone())
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(20.))
                    .text_color(rgb(d::TEXT))
                    .child(format!("Delete “{display}”?")),
            )
            .child(
                div()
                    .w_full()
                    .font_family(ui_font)
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(rgb(d::SECONDARY))
                    .child("Other canvases will stay in this workspace."),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .rounded(px(8.))
                    .bg(rgb(d::DANGER_SOFT))
                    .overflow_hidden()
                    .child(div().flex_none().w(px(3.)).bg(rgb(d::DANGER)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .px(px(12.))
                            .py(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(icon(UiIcon::Warning, 14., rgb(d::DANGER)))
                                    .child(
                                        div()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .line_height(px(15.))
                                            .text_color(rgb(d::DANGER))
                                            .child("This cannot be undone"),
                                    ),
                            )
                            .child(facts),
                    ),
            )
    }
}

impl Render for Rail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        if self.last_viewport_size != viewport {
            self.last_viewport_size = viewport;
            // A height change can leave a previously valid scroll offset with
            // the active row clipped below the new viewport. Request the
            // re-anchor after this frame measures the new viewport, so the
            // scroll handle compares against the new bounds.
            cx.defer_in(window, |rail, _window, cx| {
                rail.scroll_to_active();
                cx.notify();
            });
        }
        let mut root = sidebar()
            .id("looseleaf-rail-root")
            .child(self.render_canvas_bay(cx))
            .when_some(self.editor.upgrade(), |root, editor| {
                root.child(
                    node_outline(
                        &editor,
                        self.dialog.is_none(),
                        cx,
                        cx.listener(|_, id: &NodeId, _, cx| cx.emit(RailEvent::RevealNode(*id))),
                    )
                    .max_h(relative(OUTLINE_MAX_FRACTION)),
                )
            })
            .child(self.render_actions_bay(cx));

        if let Some(menu) = &self.manage_menu {
            root = root.child(deferred(
                anchored()
                    .anchor(Corner::TopRight)
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(div().occlude().child(menu.menu.clone())),
            ));
        }

        if self.dialog.is_some() {
            let viewport = window.viewport_size();
            let overlay = self.render_dialog(viewport, window, cx);
            // Deferred + anchored to the window origin: the modal covers the
            // whole app and paints above sibling panes, never clipped by the
            // narrow rail column or an ancestor's overflow.
            root = root.child(deferred(
                anchored().position(point(px(0.), px(0.))).child(overlay),
            ));
        }
        root
    }
}

// ---------------------------------------------------------------------------
// Small pure helpers
// ---------------------------------------------------------------------------

fn alpha(hex: u32, a: f32) -> Hsla {
    Hsla::from(rgb(hex)).opacity(a.clamp(0.0, 1.0))
}

fn shade(color: Hsla, x: f32, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(x), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
    }
}

/// Zero-blur 2px outer focus ring used on inputs and custom keys.
fn ring_shadow(hex: u32, a: f32, spread: f32) -> BoxShadow {
    shade(alpha(hex, a), 0., 0., 0., spread)
}

/// Shared shell for named canvases and the pre-workspace draft.
pub(crate) fn sidebar() -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(EXPANDED_WIDTH))
        .h_full()
        .min_h(px(0.))
        .flex()
        .flex_col()
        .px(px(BODY_PAD))
        .pt(px(14.))
        .pb(px(10.))
        .gap(px(18.))
        .bg(rgb(d::PANEL))
        .border_r_1()
        .border_color(rgb(d::LINE_SUBTLE))
        .text_color(rgb(d::TEXT))
        .overflow_hidden()
}

pub(crate) fn section_header(title: &'static str, cx: &App) -> Div {
    div()
        .flex_none()
        .w_full()
        .h(px(HEADER_HEIGHT))
        .flex()
        .items_center()
        .pl(px(TAB_PAD_X))
        .pr(px(4.))
        .font_family(cx.theme().font_family.clone())
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(16.))
        .text_color(rgb(d::TERTIARY))
        .child(title)
        .child(div().flex_1())
}

pub(crate) fn canvas_row(name: &str, active: bool, has_menu: bool, cx: &App) -> Div {
    let ink = if active { d::ACCENT_TEXT } else { d::SECONDARY };
    div()
        .flex_none()
        .w_full()
        .h(px(TAB_HEIGHT))
        .flex()
        .items_center()
        .px(px(TAB_PAD_X))
        .gap(px(TAB_ICON_GAP))
        .rounded(px(d::RADIUS_CONTROL))
        .border_1()
        .border_color(transparent_black())
        .when(active, |row| row.bg(rgb(d::SELECTED)))
        .child(icon(UiIcon::Graph, TAB_ICON, rgb(ink)))
        .child(fixed_truncate_line(
            name.to_owned(),
            TAB_TEXT_WIDTH - if has_menu { d::ICON_BUTTON } else { 0. },
            cx.theme().font_family.clone(),
            13.,
            FontWeight::MEDIUM,
            18.,
            rgb(ink),
        ))
}

/// Build only the visible rows, even when an imported graph holds thousands
/// of nodes. The per-editor key gives newly opened canvases a fresh offset.
pub(crate) fn node_outline(
    editor: &Entity<Editor>,
    keys_free: bool,
    cx: &App,
    on_reveal: impl Fn(&NodeId, &mut Window, &mut App) + 'static,
) -> Div {
    let count = editor.read(cx).graph().node_count();
    let section = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(4.))
        .h(px(HEADER_HEIGHT + 4. + NODE_HEIGHT * count.max(1) as f32))
        .min_h(px(HEADER_HEIGHT + 4. + NODE_HEIGHT))
        .overflow_hidden()
        .child(section_header("On this canvas", cx));
    if count == 0 {
        return section.child(
            div()
                .px(px(TAB_PAD_X))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(rgb(d::TERTIARY))
                .child("New nodes will appear here."),
        );
    }
    let on_reveal = Rc::new(on_reveal);
    let editor = editor.clone();
    let rows = uniform_list(
        ("rail-node-outline", editor.entity_id()),
        count,
        move |range, _, cx| {
            let nodes = editor.read(cx).graph().nodes();
            range
                .filter_map(|index| {
                    let node = nodes.get(index)?;
                    let id = node.id;
                    let (glyph, tint) = match node.kind {
                        NodeKind::Function => (UiIcon::Code, d::FUNCTION),
                        NodeKind::System => (UiIcon::Box, d::SYSTEM),
                        NodeKind::Note => (UiIcon::Note, d::NOTE),
                    };
                    let name = outline_title(&node.title, node.kind);
                    let on_reveal = on_reveal.clone();
                    Some(
                        div()
                            .id(("rail-node", index))
                            .rail_focus(keys_free)
                            .h(px(NODE_HEIGHT))
                            .w_full()
                            .flex()
                            .items_center()
                            .px(px(TAB_PAD_X))
                            .gap(px(TAB_ICON_GAP))
                            .rounded(px(d::RADIUS_CONTROL))
                            .border_1()
                            .border_color(transparent_black())
                            .text_color(rgb(d::SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(d::HOVER)).text_color(rgb(d::TEXT)))
                            .focus(|s| s.border_color(rgb(d::FOCUS)))
                            .rail_tip(keys_free, tip(format!("Go to {name}")))
                            .on_click(move |_, window, cx| on_reveal(&id, window, cx))
                            .child(icon(glyph, TAB_ICON, rgb(tint)))
                            .child(
                                div()
                                    .w(px(TAB_TEXT_WIDTH))
                                    .truncate()
                                    .font_family(cx.theme().font_family.clone())
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .child(name),
                            ),
                    )
                })
                .collect()
        },
    )
    .flex_1()
    .min_h(px(0.))
    .w_full();
    section.child(rows)
}

fn outline_title(title: &str, kind: NodeKind) -> String {
    let title = title.trim();
    if title.is_empty() {
        return format!("Untitled {}", kind.label());
    }
    let mut chars = title.chars();
    let mut label: String = chars
        .by_ref()
        .take(128)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

/// Keyboard focusability for stable-ID rail controls: only enabled, currently
/// interactive controls enter the tab order. GPUI's stateful div handles
/// Enter/Space activation on key-up through the same click listener as the
/// pointer, with no custom global hotkey.
trait RailFocusExt: Sized {
    fn rail_focus(self, focusable: bool) -> Self;
}

impl RailFocusExt for Stateful<Div> {
    fn rail_focus(self, focusable: bool) -> Self {
        if focusable { self.tab_index(0) } else { self }
    }
}

/// Keep Tab/Shift+Tab inside an open rail dialog. The fixed close/submit
/// handles are the tab-order boundaries; every enabled control between them
/// remains a normal GPUI tab stop. This only runs while this rail owns an open
/// dialog, so background rail and workspace controls can never receive focus.
fn dialog_tab_scope(cx: &mut Context<Rail>) -> Subscription {
    let weak = cx.weak_entity();
    cx.intercept_keystrokes(move |event, window, cx| {
        if event.keystroke.key != "tab" {
            return;
        }
        let modifiers = &event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let Some(entity) = weak.upgrade() else {
            return;
        };
        let (dialog_focus, close_focus, submit_focus) = {
            let rail = entity.read(cx);
            if rail.dialog.is_none() {
                return;
            }
            (
                rail.dialog_focus.clone(),
                rail.dialog_close_focus.clone(),
                rail.dialog_submit_focus.clone(),
            )
        };
        let focused = window.focused(cx);
        let within = focused
            .as_ref()
            .is_some_and(|handle| dialog_focus.contains(handle, window));
        let at_card = focused
            .as_ref()
            .is_some_and(|handle| *handle == dialog_focus);
        let at_start = focused
            .as_ref()
            .is_some_and(|handle| *handle == close_focus);
        let at_end = focused
            .as_ref()
            .is_some_and(|handle| *handle == submit_focus);

        if modifiers.shift {
            if !within || at_card || at_start {
                cx.stop_propagation();
                window.focus(&submit_focus);
            }
        } else if !within || at_card || at_end {
            cx.stop_propagation();
            window.focus(&close_focus);
        }
    })
}

/// 16px radio/check indicator used by the pin dialog's 44px option cards.
fn radio_dot(selected: bool, enabled: bool) -> Div {
    let dot = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded_full();
    if selected {
        dot.bg(rgb(if enabled { d::ACCENT_FILL } else { d::DISABLED }))
            .child(icon(
                UiIcon::Check,
                12.,
                rgb(if enabled {
                    d::ON_ACCENT
                } else {
                    d::DISABLED_FILL
                }),
            ))
    } else {
        dot.border_1().border_color(rgb(if enabled {
            d::LINE_STRONG
        } else {
            d::DISABLED_BORDER
        }))
    }
}

/// 44px radio card with a 16px check indicator, title, subtitle and optional
/// amber caution icon (Build access).
fn radio_card(
    id: impl Into<ElementId>,
    selected: bool,
    enabled: bool,
    title: &'static str,
    subtitle: &'static str,
    caution: bool,
) -> Stateful<Div> {
    let card = div()
        .id(id)
        .flex_1()
        .min_w(px(0.))
        .h(px(44.))
        .px(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .border_1();
    let title_color = if !enabled {
        d::DISABLED
    } else if selected {
        d::ACCENT_TEXT
    } else {
        d::TEXT
    };
    let subtitle_color = if !enabled {
        d::DISABLED
    } else if selected {
        d::SECONDARY
    } else {
        d::TERTIARY
    };
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .gap(px(1.))
        .child(
            div()
                .w_full()
                .truncate()
                .text_size(px(12.))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .line_height(px(16.))
                .text_color(rgb(title_color))
                .child(title),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_size(px(11.))
                .line_height(px(14.))
                .text_color(rgb(subtitle_color))
                .child(subtitle),
        );
    let caution_icon = caution.then(|| {
        icon(
            UiIcon::Warning,
            14.,
            rgb(if enabled { d::WARNING } else { d::DISABLED }),
        )
    });
    let card = if !enabled {
        card.bg(rgb(d::DISABLED_FILL))
            .border_color(rgb(d::DISABLED_BORDER))
    } else if selected {
        card.bg(rgb(d::SELECTED))
            .border_color(rgb(d::ACCENT_BORDER))
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(d::ACCENT)))
            .active(|style| style.bg(rgb(d::SELECTED_PRESSED)))
            .focus(|style| {
                style
                    .border_color(rgb(d::FOCUS))
                    .shadow(vec![ring_shadow(d::FOCUS, 0.28, 2.)])
            })
    } else {
        card.bg(rgb(d::RAISED))
            .border_color(rgb(d::LINE))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(d::HOVER)).border_color(rgb(d::LINE_STRONG)))
            .active(|style| style.bg(rgb(d::SECONDARY_PRESSED)))
            .focus(|style| {
                style
                    .border_color(rgb(d::FOCUS))
                    .shadow(vec![ring_shadow(d::FOCUS, 0.28, 2.)])
            })
    };
    card.child(radio_dot(selected, enabled))
        .child(text)
        .when_some(caution_icon, |this, caution_icon| this.child(caution_icon))
}

/// Short left meta label for a pinned action row. A stale target gets a
/// concise word that fits the narrow row (the row/run tooltips keep the full
/// explanation instead of truncating "Function missing" mid-word).
fn action_meta_label(missing: bool, canvas_label: &str) -> String {
    if missing {
        "Missing".to_string()
    } else {
        canvas_label.to_string()
    }
}

/// Attach a tooltip only while no rail modal is open. Beyond avoiding
/// visual noise, omitting the builder while the dialog overlay is shown lets
/// GPUI drop any pending/visible tooltip on the underlying rail controls
/// instead of painting it over the modal scrim.
trait RailTooltipExt: Sized {
    fn rail_tip(
        self,
        enabled: bool,
        build: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self;
}

impl RailTooltipExt for Stateful<Div> {
    fn rail_tip(
        self,
        enabled: bool,
        build: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        if enabled { self.tooltip(build) } else { self }
    }
}

fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

fn scroll_overlay(handle: &ScrollHandle, show: ScrollbarShow) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .child(Scrollbar::vertical(handle).scrollbar_show(show))
        .into_any_element()
}

/// Sentence-case field label: 12px semibold secondary UI type.
fn field_label(text: impl Into<SharedString>, cx: &App) -> Div {
    let text: SharedString = text.into();
    truncate_line(
        text,
        cx.theme().font_family.clone(),
        12.,
        FontWeight::SEMIBOLD,
        16.,
        rgb(d::SECONDARY),
    )
}

/// One truncated line with a definite pixel width. A `truncate()` div placed
/// straight into a flex column measures against an indefinite width in GPUI
/// 0.2.2 and clips (or collapses) instead of adding an ellipsis; an explicit
/// width keeps truncation deterministic on the fixed-width rail.
#[allow(clippy::too_many_arguments)]
fn fixed_truncate_line(
    text: impl Into<SharedString>,
    width: f32,
    font: SharedString,
    size: f32,
    weight: FontWeight,
    line_height: f32,
    text_color: impl Into<Hsla>,
) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .truncate()
        .font_family(font)
        .text_size(px(size))
        .font_weight(weight)
        .line_height(px(line_height))
        .text_color(text_color.into())
        .child(text.into())
}

/// Flexible-width truncated line for dialog labels: the truncating div is a
/// `flex_1` item inside a single-child flex row so it receives a definite
/// width from its parent row.
#[allow(clippy::too_many_arguments)]
fn truncate_line(
    text: impl Into<SharedString>,
    font: SharedString,
    size: f32,
    weight: FontWeight,
    line_height: f32,
    text_color: impl Into<Hsla>,
) -> Div {
    let text_color: Hsla = text_color.into();
    div().min_w(px(0.)).flex().flex_row().child(
        div()
            .flex_1()
            .min_w(px(0.))
            .truncate()
            .font_family(font)
            .text_size(px(size))
            .font_weight(weight)
            .line_height(px(line_height))
            .text_color(text_color)
            .child(text.into()),
    )
}

fn hint_line(text: &str, cx: &App) -> Div {
    div()
        .w_full()
        .font_family(cx.theme().font_family.clone())
        .text_size(px(11.5))
        .line_height(px(17.))
        .text_color(rgb(d::TERTIARY))
        .child(text.to_string())
}

fn error_line(text: &str, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(6.))
        .child(
            div()
                .flex_none()
                .mt(px(1.5))
                .child(icon(UiIcon::Warning, 14., rgb(d::DANGER))),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .font_family(cx.theme().font_family.clone())
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(px(17.))
                .text_color(rgb(d::DANGER))
                .child(text.to_string()),
        )
}

fn permanent_fact(text: &str, ui_font: &SharedString) -> Div {
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(8.))
        .w_full()
        .child(
            div()
                .flex_none()
                .mt(px(6.))
                .size(px(4.))
                .rounded_full()
                .bg(rgb(d::DANGER)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .font_family(ui_font.clone())
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(rgb(d::SECONDARY))
                .child(text.to_string()),
        )
}

/// Read-only vs. workspace-authorized explanation in the pin dialog.
fn permission_panel(build: bool, cx: &App) -> Div {
    let ui_font = cx.theme().font_family.clone();
    let mono = cx.theme().mono_font_family.clone();
    if build {
        div()
            .w_full()
            .flex()
            .flex_row()
            .rounded(px(8.))
            .bg(rgb(d::WARNING_SOFT))
            .overflow_hidden()
            .child(div().flex_none().w(px(3.)).bg(rgb(d::WARNING)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(icon(UiIcon::Warning, 14., rgb(d::WARNING)))
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(px(15.))
                                    .text_color(rgb(d::WARNING))
                                    .child("TOOL PERMISSION · BUILD · WORKSPACE WRITES"),
                            ),
                    )
                    .child(
                        div()
                            .font_family(ui_font.clone())
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(18.))
                            .text_color(rgb(d::TEXT))
                            .child("Build authorizes workspace edits."),
                    )
                    .child(
                        div()
                            .font_family(ui_font)
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(rgb(d::TEXT))
                            .child("When this action runs, the agent may create, edit, and delete files and run tools in the trusted workspace. Pin Build only for actions you trust."),
                    ),
            )
    } else {
        div()
            .w_full()
            .flex()
            .flex_row()
            .rounded(px(8.))
            .bg(rgb(d::RAISED))
            .overflow_hidden()
            .child(div().flex_none().w(px(3.)).bg(rgb(d::ACCENT)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(
                        div()
                            .font_family(mono)
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(15.))
                            .text_color(rgb(d::ACCENT_TEXT))
                            .child("Ask · Read-only"),
                    )
                    .child(
                        div()
                            .font_family(ui_font)
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(rgb(d::SECONDARY))
                            .child(
                                "The agent answers in chat without editing your workspace files.",
                            ),
                    ),
            )
    }
}

/// The `{{name}}` inputs hint shown at the bottom of the pin dialog.
fn inputs_hint(cx: &App) -> Div {
    let mono = cx.theme().mono_font_family.clone();
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(d::LINE_SUBTLE))
        .bg(rgb(d::SUNKEN))
        .child(
            div()
                .flex_none()
                .h(px(20.))
                .px(px(5.))
                .flex()
                .items_center()
                .rounded(px(d::RADIUS_TAG))
                .border_1()
                .border_color(rgb(d::LINE))
                .bg(rgb(d::RAISED))
                .font_family(mono)
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(px(14.))
                .text_color(rgb(d::ACCENT_TEXT))
                .child("{{name}}"),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .font_family(cx.theme().font_family.clone())
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(rgb(d::SECONDARY))
                .child("Add {{name}} to node text to enter a value each time the action runs."),
        )
}

// ---------------------------------------------------------------------------
// Pure naming / validation helpers (unit-tested below)
// ---------------------------------------------------------------------------

/// Trim and validate a canvas or action name typed into a dialog. Mirrors the
/// canvas book's rules exactly (non-empty, at most 80 characters, no control
/// characters, no path separators) so inline errors match what persistence
/// would accept.
fn clean_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a name.".to_string());
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Names can be at most {MAX_NAME_CHARS} characters."));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Names can't contain line breaks or control characters.".to_string());
    }
    if trimmed.contains(['/', '\\']) {
        return Err("Names can't contain / or \\.".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("That name is reserved; pick another.".to_string());
    }
    Ok(trimmed.to_string())
}

/// True when another canvas already uses `name` (trimmed, case-insensitive).
fn canvas_name_taken(canvases: &[CanvasSummary], name: &str, except: Option<Uuid>) -> bool {
    canvases
        .iter()
        .any(|canvas| Some(canvas.id) != except && same_name(&canvas.name, name))
}

/// True when any pinned action already uses `name` (unique across the whole
/// workspace, regardless of canvas).
fn action_name_taken(actions: &[ActionSummary], name: &str) -> bool {
    actions.iter().any(|action| same_name(&action.name, name))
}

fn display_canvas_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Untitled canvas".to_string()
    } else {
        trimmed.to_string()
    }
}

fn display_function_title(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        "Untitled function".to_string()
    } else {
        trimmed.to_string()
    }
}

fn display_action_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Untitled action".to_string()
    } else {
        trimmed.to_string()
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Suggest a non-colliding name for a duplicate, mirroring the canvas book's
/// `… copy`, `… copy 2`, … scheme and its 80-character ceiling.
fn duplicate_suggestion(canvases: &[CanvasSummary], source_name: &str) -> String {
    let base: String = display_canvas_name(source_name)
        .chars()
        .take(MAX_NAME_CHARS.saturating_sub(32))
        .collect();
    let base = base.trim_end();
    for number in 1..=9999usize {
        let suffix = if number == 1 {
            " copy".to_string()
        } else {
            format!(" copy {number}")
        };
        let max_base = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
        let mut shortened: String = base.chars().take(max_base).collect();
        while shortened.ends_with(' ') {
            shortened.pop();
        }
        if shortened.is_empty() {
            shortened.push_str("Canvas");
        }
        let candidate = format!("{shortened}{suffix}");
        if !canvas_name_taken(canvases, &candidate, None) {
            return candidate;
        }
    }
    format!("Canvas copy {}", canvases.len() + 1)
}

/// `"1 action"`, `"2 actions"`, `"No actions"`.
fn action_count_text(count: usize) -> String {
    match count {
        0 => "No actions".to_string(),
        1 => "1 action".to_string(),
        n => format!("{n} actions"),
    }
}

fn count_of(count: usize, singular: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {singular}s")
    }
}

/// `"4 nodes: 2 Functions · 1 System · 1 Note"`.
fn counts_summary(counts: NodeCounts) -> String {
    let mut parts = Vec::with_capacity(3);
    if counts.functions > 0 {
        parts.push(count_of(counts.functions, "Function"));
    }
    if counts.systems > 0 {
        parts.push(count_of(counts.systems, "System"));
    }
    if counts.notes > 0 {
        parts.push(count_of(counts.notes, "Note"));
    }
    format!(
        "{}: {}",
        count_of(counts.total(), "node"),
        parts.join(" · ")
    )
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Graph, NodeKind};

    fn canvas(id: Uuid, name: &str) -> CanvasSummary {
        CanvasSummary {
            id,
            name: name.to_string(),
        }
    }

    fn action(id: Uuid, canvas_id: Uuid, name: &str) -> ActionSummary {
        ActionSummary {
            id,
            canvas_id,
            node_id: None,
            name: name.to_string(),
            build: false,
        }
    }

    #[test]
    fn clean_name_trims_and_accepts_unicode() {
        assert_eq!(
            clean_name("  Landing page  "),
            Ok("Landing page".to_string())
        );
        assert_eq!(
            clean_name("ünïcode — canvas"),
            Ok("ünïcode — canvas".to_string())
        );
        // Surrounding whitespace is trimmed before the length check.
        let padded = format!("  {}  ", "a".repeat(MAX_NAME_CHARS));
        assert_eq!(clean_name(&padded).unwrap().chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn clean_name_rejects_empty_overlong_and_unsafe_names() {
        assert!(clean_name("").is_err());
        assert!(clean_name("   \t  ").is_err());
        assert!(clean_name("line\nbreak").is_err());
        assert!(clean_name("tab\tname").is_err());

        // 80 characters pass, 81 fail (counted as characters, not bytes).
        assert!(clean_name(&"a".repeat(MAX_NAME_CHARS)).is_ok());
        let over = "é".repeat(MAX_NAME_CHARS + 1);
        assert!(clean_name(&over).is_err());

        assert!(clean_name("a/b").is_err());
        assert!(clean_name("a\\b").is_err());
        assert!(clean_name(".").is_err());
        assert!(clean_name("..").is_err());
        // Ordinary dots inside a name are fine.
        assert_eq!(clean_name("v1.2 notes"), Ok("v1.2 notes".to_string()));
    }

    #[test]
    fn display_names_have_readable_fallbacks() {
        assert_eq!(display_canvas_name("  "), "Untitled canvas");
        assert_eq!(display_canvas_name(" Main "), "Main");
        assert_eq!(display_function_title(""), "Untitled function");
        assert_eq!(display_function_title(" Slug "), "Slug");
        assert_eq!(display_action_name("   "), "Untitled action");
        assert_eq!(display_action_name(" Summarize "), "Summarize");
    }

    #[test]
    fn canvas_name_taken_is_case_insensitive_and_can_exclude_self() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let canvases = vec![canvas(a, "Main graph"), canvas(b, "Landing page")];

        assert!(canvas_name_taken(&canvases, "main graph", None));
        assert!(canvas_name_taken(&canvases, "  LANDING PAGE ", None));
        assert!(!canvas_name_taken(&canvases, "Pricing", None));
        // Renaming a canvas to its own name (different case) is not a clash
        // with itself, only with other canvases.
        assert!(!canvas_name_taken(&canvases, "MAIN GRAPH", Some(a)));
        assert!(canvas_name_taken(&canvases, "Landing page", Some(a)));
    }

    #[test]
    fn action_name_taken_is_global_and_case_insensitive() {
        let c1 = Uuid::new_v4();
        let c2 = Uuid::new_v4();
        let a1 = Uuid::new_v4();
        let a2 = Uuid::new_v4();
        let actions = vec![
            action(a1, c1, "Summarize the release"),
            action(a2, c2, "Write slug tests"),
        ];
        // Unique across canvases, not just within the source canvas.
        assert!(action_name_taken(&actions, "write slug tests"));
        assert!(action_name_taken(&actions, "  SUMMARIZE THE RELEASE "));
        assert!(!action_name_taken(&actions, "Draft release notes"));
        assert!(!action_name_taken(&[], "Anything"));
    }

    #[test]
    fn duplicate_suggestion_avoids_collisions() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let empty: Vec<CanvasSummary> = Vec::new();
        assert_eq!(duplicate_suggestion(&empty, "Main"), "Main copy");

        let one = vec![canvas(a, "Main")];
        assert_eq!(duplicate_suggestion(&one, "Main"), "Main copy");

        let two = vec![canvas(a, "Main"), canvas(b, "Main copy")];
        assert_eq!(duplicate_suggestion(&two, "Main"), "Main copy 2");

        // Collision checks are trimmed and case-insensitive.
        let three = vec![
            canvas(a, "Main"),
            canvas(b, " main COPY "),
            canvas(c, "Main copy 2"),
        ];
        assert_eq!(duplicate_suggestion(&three, "Main"), "Main copy 3");

        // A blank source name falls back to the display name.
        let blank = vec![canvas(a, "")];
        assert_eq!(duplicate_suggestion(&blank, "  "), "Untitled canvas copy");
    }

    #[test]
    fn duplicate_suggestion_respects_the_name_ceiling() {
        let long = "A very long canvas name that keeps going and going to test the limit";
        assert!(long.chars().count() > 60);
        let canvases = vec![canvas(Uuid::new_v4(), long)];
        let suggestion = duplicate_suggestion(&canvases, long);
        assert!(suggestion.ends_with(" copy"));
        assert!(suggestion.chars().count() <= MAX_NAME_CHARS);
        assert!(clean_name(&suggestion).is_ok());

        let mut taken = canvases.clone();
        taken.push(canvas(Uuid::new_v4(), &suggestion));
        let second = duplicate_suggestion(&taken, long);
        assert!(second.ends_with(" copy 2"));
        assert!(second.chars().count() <= MAX_NAME_CHARS);
        assert!(!canvas_name_taken(&taken, &second, None));
        assert!(clean_name(&second).is_ok());
    }

    #[test]
    fn stale_action_meta_uses_concise_missing_label() {
        assert_eq!(action_meta_label(true, "Linkboard MVP"), "Missing");
        assert_eq!(action_meta_label(false, "Linkboard MVP"), "Linkboard MVP");
        assert!(
            action_meta_label(true, "Linkboard MVP").chars().count() <= "Missing".chars().count()
        );
    }

    #[test]
    fn action_and_node_count_labels() {
        assert_eq!(action_count_text(0), "No actions");
        assert_eq!(action_count_text(1), "1 action");
        assert_eq!(action_count_text(5), "5 actions");

        let counts = NodeCounts {
            functions: 2,
            systems: 1,
            notes: 0,
        };
        assert_eq!(counts.total(), 3);
        assert_eq!(counts_summary(counts), "3 nodes: 2 Functions · 1 System");
        assert_eq!(
            counts_summary(NodeCounts {
                functions: 1,
                systems: 0,
                notes: 0,
            }),
            "1 node: 1 Function"
        );
        assert_eq!(counts_summary(NodeCounts::default()), "0 nodes: ");
    }

    #[test]
    fn snapshot_keeps_only_function_ids_and_titles() {
        let mut graph = Graph::new();
        graph
            .add_node(NodeKind::Function, "Summarize notes", "Body one", 0.0, 0.0)
            .unwrap();
        graph
            .add_node(NodeKind::System, "Guardrails", "Rules", 10.0, 0.0)
            .unwrap();
        graph
            .add_node(NodeKind::Function, "  ", "Body two", 20.0, 0.0)
            .unwrap();
        graph
            .add_node(NodeKind::Note, "Remember", "Note body", 30.0, 0.0)
            .unwrap();

        let mut functions = Vec::new();
        let mut counts = NodeCounts::default();
        for node in graph.nodes() {
            match node.kind {
                NodeKind::Function => {
                    counts.functions += 1;
                    functions.push(FunctionSummary {
                        id: node.id,
                        title: node.title.clone(),
                    });
                }
                NodeKind::System => counts.systems += 1,
                NodeKind::Note => counts.notes += 1,
            }
        }

        assert_eq!(functions.len(), 2);
        assert_eq!(counts.total(), 4);
        assert_eq!(functions[0].title, "Summarize notes");
        assert_eq!(
            display_function_title(&functions[1].title),
            "Untitled function"
        );
        // Only non-Function kinds are missing from the function list.
        assert!(
            !functions
                .iter()
                .any(|function| function.title == "Guardrails")
        );
        assert!(
            !functions
                .iter()
                .any(|function| function.title == "Remember")
        );
        // FunctionSummary carries an id + title only, not the full node body.
        assert_eq!(
            std::mem::size_of::<FunctionSummary>(),
            std::mem::size_of::<(NodeId, String)>()
        );
    }

    #[test]
    fn sidebar_rows_leave_space_for_text_and_the_canvas_menu() {
        assert_eq!(EXPANDED_WIDTH, 222.);
        assert!(text_columns_fit_row());
    }

    #[test]
    fn outline_titles_are_bounded_and_single_line() {
        assert_eq!(outline_title(" \n", NodeKind::Note), "Untitled Note");
        assert_eq!(
            outline_title("  一\n二\u{2028}三 ", NodeKind::Function),
            "一 二 三"
        );
        let title = outline_title(&"🌿".repeat(200), NodeKind::System);
        assert_eq!(title.chars().count(), 129);
        assert!(title.ends_with('…'));
    }

    /// Runtime-checked column invariants keep the arithmetic test meaningful
    /// without asserting on compile-time constants in the test body.
    fn text_columns_fit_row() -> bool {
        TAB_TEXT_WIDTH - d::ICON_BUTTON > 100.0
            && ACTION_TEXT_WIDTH > 80.0
            && TAB_TEXT_WIDTH < ROW_WIDTH
            && ACTION_TEXT_WIDTH < ROW_WIDTH
    }
}
