//! Canvas-local controls share the editor's focus and undo paths. The
//! inspector is positioned after projection so toggling it never refits a graph.
use super::*;

const ADD_ITEMS: [(&str, ControlKey, UiIcon, &str); 4] = [
    (
        "add-function",
        ControlKey::AddFunction,
        UiIcon::Code,
        "Function",
    ),
    ("add-system", ControlKey::AddSystem, UiIcon::Box, "System"),
    ("add-note", ControlKey::AddNote, UiIcon::Note, "Note"),
    (
        "open-library",
        ControlKey::Library,
        UiIcon::Graph,
        "Library",
    ),
];

pub(super) fn toolbar_top(width: f32) -> f32 {
    if width < 492. { 72. } else { 16. }
}

fn add_target(index: usize, key: &str, shift: bool) -> Option<usize> {
    let count = ADD_ITEMS.len();
    match key {
        "home" => Some(0),
        "end" => Some(count - 1),
        "up" | "down" | "tab" => {
            let backward = key == "up" || (key == "tab" && shift);
            Some((index + if backward { count - 1 } else { 1 }) % count)
        }
        _ => None,
    }
}

impl Editor {
    pub(crate) fn focus_canvas(&self, window: &mut Window) {
        window.focus(&self.focus_handle);
    }

    pub(super) fn chrome_hidden(&self) -> bool {
        self.focus_mode || self.ink_gesture.is_some()
    }

    pub(crate) fn hide_app_controls(&self) -> bool {
        self.chrome_hidden() || self.compact_inspector_open || self.wheel.is_open() || self.add_menu
    }

    pub(crate) fn in_focus_mode(&self) -> bool {
        self.focus_mode
    }

    pub(crate) fn toggle_focus_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_menu = false;
        self.wheel.dismiss();
        self.compact_inspector_open = false;
        self.focus_mode = !self.focus_mode;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub(super) fn tools_top(&self) -> f32 {
        if self.function_draft {
            if self.canvas_size.1 < 320. { 4. } else { 16. }
        } else {
            toolbar_top(self.canvas_size.0)
        }
    }

    fn focused_add_item(&self, window: &Window) -> Option<usize> {
        ADD_ITEMS.iter().position(|(_, key, _, _)| {
            self.control_focus
                .get(key)
                .is_some_and(|handle| handle.is_focused(window))
        })
    }

    // GPUI Component binds Tab as an action before ordinary key listeners.
    // Intercept it only while the active popup itself owns keyboard focus.
    pub(super) fn popup_tab_scope(cx: &mut Context<Self>) -> Subscription {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let key = &event.keystroke;
            if key.key != "tab"
                || key.modifiers.control
                || key.modifiers.alt
                || key.modifiers.platform
            {
                return;
            }
            let Some(editor) = weak.upgrade() else { return };
            let state = editor.read(cx);
            if !(state.add_menu && state.focused_add_item(window).is_some()
                || state.wheel.is_open() && state.focus_handle.is_focused(window))
            {
                return;
            }
            let tab = KeyDownEvent {
                keystroke: key.clone(),
                is_held: false,
            };
            editor.update(cx, |this, cx| this.on_key_down(&tab, window, cx));
        })
    }

    pub(super) fn handle_add_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Enter and Space activate the focused row through GPUI's guarded
        // key-up click. Other keys must not mutate the graph behind the menu.
        let key = &event.keystroke;
        if key.key == "escape" {
            self.handle_escape(window, cx);
        } else if let Some(index) = self.focused_add_item(window)
            && let Some(next) = add_target(index, &key.key, key.modifiers.shift)
        {
            self.control_focus(ADD_ITEMS[next].1, cx).focus(window);
        }
        cx.stop_propagation();
    }

    pub(super) fn focus_button(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let help = if self.focus_mode {
            "Show controls"
        } else {
            "Focus mode"
        };
        let button = skin::icon_button("canvas-focus", UiIcon::Eye, Tone::Quiet, true)
            .tooltip(tip(self.command_tip(help, EditorCommand::Focus)));
        self.bind_control(button, ControlKey::ToggleFocus, true, cx)
    }

    pub(super) fn render_focus_controls(&mut self, cx: &mut Context<Self>) -> Div {
        let wheel = skin::icon_button("open-tool-wheel", UiIcon::Graph, Tone::Quiet, true)
            .tooltip(tip("Tool wheel  ·  Space"));
        Self::floating_bar()
            .absolute()
            .bottom(px(16.))
            .right(px(16.))
            .when(!self.function_draft, |bar| {
                bar.child(self.bind_control(wheel, ControlKey::OpenWheel, true, cx))
            })
            .child(self.focus_button(cx))
    }

    pub(super) fn render_add_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let mut menu = Self::floating_bar().flex_col().items_start().w(px(192.));
        for (id, key, glyph, label) in ADD_ITEMS {
            if key == ControlKey::Library {
                menu = menu.child(div().w_full().h(px(1.)).my(px(3.)).bg(rgb(d::LINE)));
            }
            let item = div()
                .id(id)
                .flex()
                .w_full()
                .items_center()
                .h(px(36.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(rgb(d::TEXT))
                .hover(|s| s.bg(rgb(d::HOVER)))
                .focus(focus_style)
                .child(inherited_icon(glyph, 17.))
                .child(label);
            menu = menu.child(self.bind_control(item, key, true, cx));
        }
        let close = || {
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                this.add_menu = false;
                window.focus(&this.focus_handle);
                cx.stop_propagation();
                cx.notify();
            })
        };
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, close())
                    .on_mouse_down(MouseButton::Right, close()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(
                        (self.tools_top() + 56.).min((self.canvas_size.1 - 174.).max(0.))
                    ))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(menu),
            )
    }

    pub(super) fn show_shelf(&self) -> bool {
        self.tool == Tool::Draw && self.draw_tool == DrawTool::Pen
            && self.canvas_size.1 >= 450. && !self.floating_inspector_open
            // Keep and Cancel take priority over a shelf on either edge.
            && (self.canvas_size.0 >= 520. || self.region_state.marquee().is_none())
    }

    pub(super) fn render_shelf(&mut self, history: Div, cx: &mut Context<Self>) -> Div {
        let color = div()
            .id("brush-color")
            .size(px(34.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .focus(focus_style)
            .hover(|s| s.bg(rgb(d::HOVER)))
            .tooltip(tip("Next pen color"))
            .child(
                div()
                    .size(px(22.))
                    .rounded_full()
                    .bg(gpui::rgb(self.pen_color))
                    .border_1()
                    .border_color(alpha(d::TEXT, 0.2)),
            );
        let mut shelf = Self::floating_bar().flex_col().child(self.bind_control(
            color,
            ControlKey::ShelfColor,
            true,
            cx,
        ));
        for (i, (width, label)) in ink::WIDTHS.iter().copied().enumerate() {
            let size = div()
                .id(("brush-size", i))
                .size(px(34.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .focus(focus_style)
                .when(self.pen_width == width, |s| s.bg(rgb(d::SELECTED)))
                .when(self.pen_width != width, |s| {
                    s.hover(|s| s.bg(rgb(d::HOVER)))
                })
                .tooltip(tip(format!("{label}  ·  {width} px")))
                .child(
                    div()
                        .size(px(width * 1.75 + 1.))
                        .rounded_full()
                        .bg(rgb(d::TEXT)),
                );
            shelf = shelf.child(self.bind_control(size, ControlKey::ShelfWidth(i), true, cx));
        }
        let (glyph, help) = if self.shelf_right {
            (UiIcon::ArrowLeft, "Move brush controls to the left")
        } else {
            (UiIcon::ArrowRight, "Move brush controls to the right")
        };
        let swap = skin::icon_button("brush-side", glyph, Tone::Quiet, true).tooltip(tip(help));
        shelf = shelf
            .child(div().w(px(22.)).h(px(1.)).my(px(3.)).bg(rgb(d::LINE)))
            .child(self.bind_control(swap, ControlKey::ShelfSide, true, cx));
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(self.shelf_right, |s| s.right(px(16.)))
            .when(!self.shelf_right, |s| s.left(px(16.)))
            .child(shelf)
            .child(history)
    }

    pub(super) fn show_floating_inspector(&self) -> bool {
        self.floating_inspector_open && self.wiring.is_none() && self.drag.is_none()
    }

    pub(super) fn floating_inspector(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let anchor = match self.selection {
            Selection::Node(id) => self.graph.node(id).map(|node| {
                let (x, y, w, h) = self.viewport.rect_screen(&model::node_rect(node));
                [x, y, w, h]
            }),
            _ => None,
        };
        let (w, h) = self.canvas_size;
        let width = INSPECTOR_WIDTH.min((w - 32.).max(1.));
        let edge = (w - width - 16.).max(16.);
        let height = (h - 152.).clamp(1., if anchor.is_some() { 506. } else { 472. });
        let (left, top) = if let Some([x, y, card_width, _]) = anchor {
            let after = x + card_width + 28.;
            let before = x - width - 28.;
            let left = if after <= edge {
                after.max(16.)
            } else if before >= 16. || x + card_width * 0.5 > w * 0.5 {
                before.clamp(16., edge)
            } else {
                edge
            };
            (left, y.clamp(76., (h - 76. - height).max(76.)))
        } else {
            (edge, 76.)
        };
        div()
            .absolute()
            .occlude()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(d::LINE))
            .shadow_md()
            .child(self.render_inspector(width - 2., false, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_navigation_wraps_and_does_not_activate_items_on_key_down() {
        let last = ADD_ITEMS.len() - 1;
        assert_eq!(add_target(0, "up", false), Some(last));
        assert_eq!(add_target(last, "down", false), Some(0));
        assert_eq!(add_target(0, "tab", true), Some(last));
        assert_eq!(add_target(last, "tab", false), Some(0));
        assert_eq!(add_target(1, "home", false), Some(0));
        assert_eq!(add_target(1, "end", false), Some(last));
        for key in ["enter", "space", "delete", "backspace"] {
            assert_eq!(add_target(1, key, false), None);
        }
    }

    #[test]
    fn capture_actions_clear_the_toolbar_even_with_the_sidebar_open() {
        for width in [
            d::MIN_WIDTH - crate::rail::EXPANDED_WIDTH,
            491.,
            492.,
            1320.,
        ] {
            let (x, y, w, h) = marquee_bar_rect((width, d::MIN_HEIGHT));
            assert!(y >= toolbar_top(width) + 48.);
            assert!(x >= 0. && x + w <= width && y + h <= d::MIN_HEIGHT);
        }
    }
}
