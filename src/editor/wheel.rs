//! Transient tool wheel. Pointer presses keep their ordinary pan or ink
//! gesture until a stationary hold or a clean secondary click wins.
use super::*;
use looseleaf::design::rgb;
fn stationary(x0: f32, y0: f32, x: f32, y: f32) -> bool {
    (x - x0).hypot(y - y0) <= 5.
}

const HOLD: Duration = Duration::from_millis(480);

// Clockwise from the top. The arrow keys follow the same order.
const ACTIONS: [(ControlKey, UiIcon, &str, &str); 6] = [
    (ControlKey::ToolDraw, UiIcon::Pen, "Pen", "b"),
    (ControlKey::ToolErase, UiIcon::Eraser, "Erase", "e"),
    (ControlKey::ToolCapture, UiIcon::Capture, "Capture", "r"),
    (ControlKey::Fit, UiIcon::Fit, "Fit", "0"),
    (ControlKey::AddNote, UiIcon::Note, "Note", "n"),
    (ControlKey::ToolSelect, UiIcon::Select, "Select", "v"),
];

enum Press {
    Hold {
        origin: (f32, f32),
        pan: bool,
        // Dropping the task cancels it, even if the next press is at the same point.
        _timer: gpui::Task<()>,
    },
    Right((f32, f32)),
}

#[derive(Default)]
pub(super) struct ToolWheel {
    anchor: Option<(f32, f32)>,
    cursor: Option<usize>,
    pending: Option<Press>,
}

impl ToolWheel {
    pub(super) fn is_open(&self) -> bool {
        self.anchor.is_some()
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn cancel_pending(&mut self) {
        self.pending = None;
    }

    pub(super) fn dismiss(&mut self) -> bool {
        let active = self.is_open() || self.is_pending();
        *self = Self::default();
        active
    }

    /// Suppress jitter during a possible pan. Ink keeps every input sample.
    pub(super) fn track(&mut self, p: (f32, f32), button: Option<MouseButton>) -> bool {
        let (origin, expected, pan) = match &self.pending {
            Some(Press::Hold { origin, pan, .. }) => (*origin, MouseButton::Left, *pan),
            Some(Press::Right(origin)) => (*origin, MouseButton::Right, false),
            None => return self.is_open(),
        };
        if button != Some(expected) || !stationary(origin.0, origin.1, p.0, p.1) {
            self.cancel_pending();
            return false;
        }
        pan
    }
}

impl Editor {
    pub(super) fn wheel_empty_at(&self, local: (f32, f32)) -> bool {
        if !self.point_in_canvas(local)
            || self.node_at(local).is_some()
            || self.port_at(local).is_some()
            || self.edge_at(local).is_some()
        {
            return false;
        }
        let world = self.viewport.screen_to_world(local.0, local.1);
        let tolerance = 3.0 / self.viewport.zoom.max(0.01);
        !self.graph.strokes().iter().any(|stroke| {
            ink::stroke_touched_by(stroke, world, world, tolerance + stroke.width * 0.5)
        })
    }

    fn wheel_available(&self) -> bool {
        !self.function_draft
            && !self.compact_inspector_open
            && self.wiring.is_none()
            && self.region_state.marquee().is_none()
            && self.region_state.precise_drag().is_none()
            && !self.region_state.is_tracking_tap()
    }

    fn clean_eraser(&self, button: MouseButton) -> bool {
        matches!(&self.ink_gesture, Some(InkGesture::Erase(g)) if g.button == button && !g.changed)
    }

    pub(super) fn arm_wheel_hold(
        &mut self,
        origin: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pan = self.tool == Tool::Select;
        // Preserve deliberate pressure-sensitive dots and eraser contacts.
        if !self.wheel_available()
            || crate::tablet::is_eraser()
            || (!pan && crate::tablet::current_pressure().is_some())
        {
            return;
        }
        let timer = cx.spawn_in(window, async move |weak, cx| {
            cx.background_executor().timer(HOLD).await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.wheel.cancel_pending();
                if !window.is_window_active()
                    || !this.focus_handle.is_focused(window)
                    || !this.wheel_available()
                    || !this.wheel_empty_at(origin)
                {
                    return;
                }
                if pan && matches!(this.drag, Some(Drag::Pan { moved: false, .. })) {
                    this.drag = None;
                } else if !pan
                    && (matches!(this.ink_gesture, Some(InkGesture::Pen(_)))
                        || this.clean_eraser(MouseButton::Left))
                {
                    this.cancel_ink_gesture(cx);
                } else {
                    return;
                }
                this.open_tool_wheel(origin, window, cx);
            });
        });
        self.wheel.pending = Some(Press::Hold {
            origin,
            pan,
            _timer: timer,
        });
    }

    pub(super) fn arm_wheel_right(&mut self, origin: (f32, f32)) {
        if !crate::tablet::is_eraser()
            && crate::tablet::current_pressure().is_none()
            && self.clean_eraser(MouseButton::Right)
            && self.wheel_empty_at(origin)
        {
            self.wheel.pending = Some(Press::Right(origin));
        }
    }

    pub(super) fn release_wheel_press(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Press::Right(origin)) = self.wheel.pending.take() else {
            return false;
        };
        if event.button == MouseButton::Right
            && let Some(p) = self.to_local(event.position)
            && stationary(origin.0, origin.1, p.0, p.1)
            && self.point_in_canvas(p)
            && self.wheel_available()
            && self.clean_eraser(MouseButton::Right)
        {
            // Include the final sample before deciding whether this was a click.
            self.extend_ink_gesture(p, cx);
            if self.clean_eraser(MouseButton::Right) {
                self.cancel_ink_gesture(cx);
                self.open_tool_wheel(origin, window, cx);
            } else {
                self.finish_ink_gesture(true, cx);
            }
            return true;
        }
        false
    }

    pub(super) fn open_tool_wheel(
        &mut self,
        anchor: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.wheel_available() || self.drag.is_some() || self.ink_gesture.is_some() {
            return;
        }
        window.focus(&self.focus_handle);
        self.wheel.dismiss();
        self.wheel.anchor = Some(anchor);
        self.add_menu = false;
        self.pointer_local = None;
        self.hovered_edge = None;
        self.hovered_port = None;
        cx.notify();
    }

    pub(super) fn toggle_tool_wheel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wheel.dismiss() {
            cx.notify();
            return;
        }
        let (w, h) = self.canvas_size;
        let anchor = self
            .pointer_local
            .filter(|&p| self.point_in_canvas(p))
            .unwrap_or((w * 0.5, h * 0.5));
        self.open_tool_wheel(anchor, window, cx);
    }

    fn apply_wheel_action(
        &mut self,
        action: ControlKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wheel.dismiss();
        // Creating a note gives its title field focus. Reveal the inspector
        // first so keystrokes cannot end up in a hidden text input.
        if action == ControlKey::AddNote && self.focus_mode {
            self.toggle_focus_mode(window, cx);
        }
        self.control_action(action, window, cx);
        cx.notify();
    }

    fn current_wheel_action(&self) -> ControlKey {
        match (self.tool, self.draw_tool) {
            (Tool::Select, _) => ControlKey::ToolSelect,
            (Tool::Draw, DrawTool::Pen) => ControlKey::ToolDraw,
            (Tool::Draw, DrawTool::Eraser) => ControlKey::ToolErase,
            (Tool::Draw, DrawTool::Capture) => ControlKey::ToolCapture,
        }
    }

    pub(super) fn handle_wheel_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.alt {
            return false;
        }
        if key == "space" && self.focus_handle.is_focused(window) {
            if !event.is_held {
                self.toggle_tool_wheel(window, cx);
            }
        } else if !self.wheel.is_open()
            || self.shortcuts.resolve(&event.keystroke) == Some(EditorCommand::Focus)
        {
            return false;
        } else if matches!(key, "left" | "up" | "right" | "down" | "tab") {
            let current = self.wheel.cursor.unwrap_or_else(|| {
                ACTIONS
                    .iter()
                    .position(|a| a.0 == self.current_wheel_action())
                    .unwrap_or_default()
            });
            let back = matches!(key, "left" | "up") || (key == "tab" && modifiers.shift);
            let step = if back { ACTIONS.len() - 1 } else { 1 };
            self.wheel.cursor = Some((current + step) % ACTIONS.len());
            cx.notify();
        } else if key == "escape" {
            self.wheel.dismiss();
            cx.notify();
        } else if !event.is_held {
            let action = if key == "enter" {
                self.wheel.cursor.map(|i| ACTIONS[i].0)
            } else {
                ACTIONS
                    .iter()
                    .find(|a| a.3.eq_ignore_ascii_case(key))
                    .map(|a| a.0)
            };
            if let Some(action) = action {
                self.apply_wheel_action(action, window, cx);
            }
        }
        cx.stop_propagation();
        true
    }

    fn dismiss_wheel_press(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.wheel.dismiss();
        cx.notify();
    }

    pub(super) fn render_tool_wheel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (x, y) = self.wheel.anchor?;
        let (w, h) = self.canvas_size;
        if w <= 1. || h <= 1. {
            return None;
        }
        let margin = (w.min(h) * 0.05).min(8.);
        let side = (w.min(h) - 2. * margin).min(224.);
        let offset =
            |pos: f32, limit: f32| (pos - side / 2.).max(margin).min(limit - side - margin);
        let scale = side / 224.;
        let labels = side >= 202.;
        let mut ring = div()
            .id("tool-wheel")
            .absolute()
            .left(px(offset(x, w)))
            .top(px(offset(y, h)))
            .size(px(side))
            .rounded_full()
            .bg(rgb(d::OVERLAY))
            .border_1()
            .border_color(rgb(d::LINE))
            .shadow_lg();
        for (i, &(action, glyph, label, _)) in ACTIONS.iter().enumerate() {
            let angle = i as f32 * std::f32::consts::TAU / ACTIONS.len() as f32;
            let selected = action == self.current_wheel_action();
            let focused = self.wheel.cursor == Some(i);
            let width = if labels { 56. } else { 50. } * scale;
            let height = if labels { 46. } else { 50. } * scale;
            let button = div()
                .id(("tool-wheel-option", i))
                .absolute()
                .left(px(side * (0.5 + angle.sin() / 3.) - width * 0.5))
                .top(px(side * (0.5 - angle.cos() / 3.) - height * 0.5))
                .w(px(width))
                .h(px(height))
                .rounded(px(16. * scale))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.))
                .text_size(px(10.5 * scale))
                .line_height(px(13. * scale))
                .text_color(rgb(if selected { d::ON_ACCENT } else { d::TEXT }))
                .when(selected, |b| b.bg(rgb(d::ACCENT_FILL)))
                .when(!selected, |b| b.hover(|s| s.bg(rgb(d::HOVER))))
                .when(focused, |b| {
                    b.border_2()
                        .border_color(rgb(if selected { d::ON_ACCENT } else { d::FOCUS }))
                })
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.apply_wheel_action(action, window, cx);
                    }),
                )
                .child(inherited_icon(glyph, 18. * scale))
                .when(labels, |b| b.child(label));
            ring = ring.child(button);
        }
        let close = div()
            .id("tool-wheel-close")
            .absolute()
            .left(px(side * 0.5 - 19. * scale))
            .top(px(side * 0.5 - 19. * scale))
            .size(px(38. * scale))
            .flex()
            .justify_center()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(d::LINE))
            .text_color(rgb(d::SECONDARY))
            .hover(|s| s.bg(rgb(d::HOVER)).text_color(rgb(d::TEXT)))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::dismiss_wheel_press))
            .child(inherited_icon(UiIcon::Close, 16. * scale));
        Some(
            div()
                .id("tool-wheel-layer")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(Self::dismiss_wheel_press))
                .on_mouse_down(MouseButton::Right, cx.listener(Self::dismiss_wheel_press))
                .on_mouse_down(MouseButton::Middle, cx.listener(Self::dismiss_wheel_press))
                .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                .child(ring.child(close))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_drag_never_rearms_when_it_returns_to_the_start() {
        let mut wheel = ToolWheel {
            pending: Some(Press::Right((40., 40.))),
            ..Default::default()
        };
        assert!(!wheel.track((43., 44.), Some(MouseButton::Right)));
        assert!(wheel.is_pending());
        assert!(!wheel.track((46., 40.), Some(MouseButton::Right)));
        assert!(!wheel.track((40., 40.), Some(MouseButton::Right)));
        assert!(!wheel.is_pending());
    }

    #[test]
    fn a_lost_button_and_dismissal_clear_transient_state() {
        let mut wheel = ToolWheel {
            pending: Some(Press::Right((40., 40.))),
            ..Default::default()
        };
        assert!(!wheel.track((40., 40.), None));
        assert!(!wheel.dismiss());
        wheel.anchor = Some((50., 50.));
        wheel.cursor = Some(0);
        assert!(wheel.dismiss());
        assert!(!wheel.is_open());
        assert_eq!(wheel.cursor, None);
    }
}
