//! Canvas navigation and a lightweight, action-driven practice strip.
use super::*;
use crate::editor::geometry::{MAX_ZOOM, MIN_ZOOM, WorldBounds, WorldRect};
use gpui::{fill, size};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lesson {
    Select,
    Move,
    Map,
    Explore,
    Done,
}

fn map_transform(
    mut bounds: WorldBounds,
    view: Viewport,
    canvas: (f32, f32),
    size: (f32, f32),
) -> Viewport {
    for (x, y) in [(0., 0.), canvas] {
        let (x, y) = view.screen_to_world(x, y);
        bounds.include_spot(x, y, 0.);
    }
    let zoom =
        ((size.0 - 12.) / bounds.width().max(1.)).min((size.1 - 12.) / bounds.height().max(1.));
    Viewport {
        zoom,
        pan_x: size.0 * 0.5 - (bounds.min_x + bounds.width() * 0.5) * zoom,
        pan_y: size.1 * 0.5 - (bounds.min_y + bounds.height() * 0.5) * zoom,
    }
}

impl Editor {
    pub(super) fn center_view(&mut self, x: f32, y: f32, zoom: f32) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.viewport = Viewport {
            zoom,
            pan_x: self.canvas_size.0 * 0.5 - x * zoom,
            pan_y: self.canvas_size.1 * 0.5 - y * zoom,
        };
        self.needs_fit = false;
        self.auto_fit = false;
    }

    pub(super) fn visit_bookmark(&mut self, next: bool, cx: &mut Context<Self>) {
        let n = self.graph.bookmarks().len();
        if n == 0 {
            cx.emit(EditorEvent::Message(
                "Add a bookmark to save this view first.".into(),
            ));
            return;
        }
        let i = match (self.bookmark, next) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        let b = self.graph.bookmarks()[i];
        self.bookmark = Some(i);
        self.center_view(b.x, b.y, b.zoom);
        cx.emit(EditorEvent::Message(format!("Bookmark {} of {n}", i + 1)));
    }

    pub(super) fn start_tutorial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.exit_draw(window, cx);
        self.focus_mode = false;
        self.minimap = false;
        self.floating_inspector_open = false;
        self.compact_inspector_open = false;
        self.set_selection(Selection::None, window, cx);
        self.tutorial = Some(Lesson::Select);
        self.fit_view(cx);
    }

    pub(super) fn lesson_selected(&mut self) {
        if self.tutorial == Some(Lesson::Select) && self.selected.len() >= 2 {
            self.tutorial = Some(Lesson::Move);
        }
    }

    pub(super) fn lesson_moved(&mut self) {
        if self.tutorial == Some(Lesson::Move) && self.selected.len() >= 2 {
            self.tutorial = Some(if self.minimap {
                Lesson::Explore
            } else {
                Lesson::Map
            });
        }
    }

    pub(super) fn lesson_map(&mut self) {
        if self.tutorial == Some(Lesson::Map) {
            self.tutorial = Some(Lesson::Explore);
        }
    }

    fn render_minimap(&self, cx: &mut Context<Self>) -> AnyElement {
        let (cw, ch) = self.canvas_size;
        let (w, h) = if cw < 660. || ch < 500. {
            (132., 84.)
        } else {
            (192., 120.)
        };
        let (left, top) = (cw - w - 16., ch - h - if cw < 500. { 124. } else { 74. });
        let map = map_transform(
            model::visible_bounds(&self.graph),
            self.viewport,
            self.canvas_size,
            (w, h),
        );
        let (x, y) = self.viewport.screen_to_world(0., 0.);
        let view = map.rect_screen(&WorldRect {
            x,
            y,
            w: cw / self.viewport.zoom,
            h: ch / self.viewport.zoom,
        });
        let cards: Vec<_> = self
            .graph
            .nodes()
            .iter()
            .map(|node| {
                let rect = self
                    .folded
                    .get(&node.id)
                    .map(|frame| frame.rect)
                    .unwrap_or_else(|| model::node_rect(node));
                (map.rect_screen(&rect), model::kind_accent(node.kind))
            })
            .collect();
        let draws = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let paint = |x: f32, y: f32, w: f32, h: f32, color: Hsla, window: &mut Window| {
                    let origin = bounds.origin + point(px(x), px(y));
                    window.paint_quad(fill(
                        Bounds::new(origin, size(px(w.max(1.)), px(h.max(1.)))),
                        color,
                    ));
                };
                for ((x, y, w, h), tint) in cards {
                    paint(x, y, w, h, alpha(tint, 0.75), window);
                }
                let (x, y, w, h) = view;
                paint(x, y, w, h, alpha(d::ACCENT, 0.12), window);
                for (x, y, w, h) in [
                    (x, y, w, 1.),
                    (x, y + h, w, 1.),
                    (x, y, 1., h),
                    (x + w, y, 1., h),
                ] {
                    paint(x, y, w, h, alpha(d::ACCENT, 0.9), window);
                }
            },
        )
        .size_full();
        div()
            .id("editor-map")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(d::LINE))
            .bg(rgb(d::OVERLAY))
            .shadow_md()
            .occlude()
            .overflow_hidden()
            .cursor_crosshair()
            .child(draws)
            .tooltip(tip(self.command_tip(
                "Click to center · Toggle minimap",
                EditorCommand::Minimap,
            )))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if let Some((x, y)) = this.to_local(event.position) {
                        let (x, y) = map.screen_to_world(x - left - 1., y - top - 1.);
                        this.center_view(x, y, this.viewport.zoom);
                        if this.tutorial == Some(Lesson::Explore) {
                            this.tutorial = Some(Lesson::Done);
                        }
                        window.focus(&this.focus_handle);
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }

    pub(super) fn render_navigation(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut items = Vec::new();
        if self.tool != Tool::Select
            || self.wiring.is_some()
            || self.add_menu
            || self.wheel.is_open()
            || self.show_floating_inspector()
            || self.compact_inspector_open
        {
            return items;
        }
        let (width, height) = self.canvas_size;
        if self.minimap && width >= 250. && height >= 300. {
            items.push(self.render_minimap(cx));
        }
        let count = self.selected.len();
        let strip = if let Some(lesson) = self.tutorial {
            let text = match lesson {
                Lesson::Select if self.graph.node_count() < 2 => {
                    "1/4   Add two nodes with + to practice.".to_owned()
                }
                Lesson::Select => "1/4   Shift-click two cards or Shift-drag a box.".to_owned(),
                Lesson::Move if count < 2 => {
                    "2/4   Shift-click at least two cards to move them.".to_owned()
                }
                Lesson::Move => {
                    "2/4   Move both cards with an arrow key. Undo works here.".to_owned()
                }
                Lesson::Map => format!(
                    "3/4   Press {} to show the minimap.",
                    self.shortcuts.hint(EditorCommand::Minimap)
                ),
                Lesson::Explore if !self.minimap => format!(
                    "4/4   Press {} to bring the minimap back.",
                    self.shortcuts.hint(EditorCommand::Minimap)
                ),
                Lesson::Explore => "4/4   Click a spot on the minimap to center it.".to_owned(),
                Lesson::Done => "Complete! Find more editor actions in Commands.".to_owned(),
            };
            let close = skin::icon_button("end-lesson", UiIcon::Close, Tone::Quiet, true)
                .tooltip(tip("End tutorial"));
            Self::floating_bar()
                .w(px((width - 24.).clamp(120., 416.)))
                .px(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .child(text),
                )
                .child(self.bind_control(close, ControlKey::DismissTutorial, true, cx))
        } else if count > 1 && self.drag.is_none() {
            let button = skin::button("edit-selected", format!("{count} selected"), Tone::Selected)
                .occlude()
                .child(inherited_icon(UiIcon::ChevronDown, 14.))
                .tooltip(tip("Edit and arrange selected nodes"));
            div().child(self.bind_control(button, ControlKey::SelectionDetails, true, cx))
        } else {
            return items;
        };
        // Keep the small-window count clear of the centered run bar, the
        // minimap and the last row of a fitted graph.
        let placement = if self.tutorial.is_none() && width < 620. {
            div()
                .left(px(16.))
                .bottom(px(if width < 500. { 128. } else { 68. }))
        } else {
            div()
                .top(px(self.tools_top() + 54.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
        };
        items.push(placement.absolute().child(strip).into_any_element());
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_jump_inverts_projection_with_distant_view_and_negative_nodes() {
        let mut bounds = WorldBounds::default();
        bounds.include_spot(-2300., -820., 20.);
        let view = Viewport {
            pan_x: -1900.,
            pan_y: 140.,
            zoom: 0.65,
        };
        let map = map_transform(bounds, view, (520., 420.), (132., 84.));
        for (x, y) in [
            (-2300., -820.),
            view.screen_to_world(0., 0.),
            view.screen_to_world(520., 420.),
        ] {
            let (mx, my) = map.world_to_screen(x, y);
            assert!((5.9..126.1).contains(&mx) && (5.9..78.1).contains(&my));
            assert!(dist((x, y), map.screen_to_world(mx, my)) < 0.01);
        }
    }
}
