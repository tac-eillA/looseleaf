//! Top-level chrome: header, workspace menu, banner
//! and the local-storage error screen.

use std::time::{SystemTime, UNIX_EPOCH};

use aero::design::{self as d, rgb};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::ActiveTheme as _;
use gpui_component::input::{Input, InputState};

use crate::icons::{UiIcon, icon, inherited_icon};
use crate::skin::{self, Tone};

use super::persist;
use super::state::*;
use super::{AeroApp, Hub};

/// Overlay border shared by menus, banners and dialogs.
pub(super) const OVERLAY_BORDER: u32 = d::LINE;

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Compact relative time such as `just now`, `4m ago`, `2h ago`.
pub(crate) fn relative_time(timestamp_ms: u64) -> String {
    let now = now_ms();
    if timestamp_ms == 0 || timestamp_ms >= now {
        return "just now".to_string();
    }
    let secs = (now - timestamp_ms) / 1000;
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

fn primary_modifier() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

/// Make a stable element a keyboard tab stop with the shared crisp focus ring.
/// Callers pass an explicit app-owned handle created with `.tab_stop(true)`.
/// GPUI's native focused-control Enter/Space click activation then applies to
/// the element's existing `on_click`, with no global key binding.
pub(super) fn with_focus(element: Stateful<Div>, handle: &FocusHandle) -> Stateful<Div> {
    with_focus_when(element, handle, true)
}

/// Keep an element focus-tracked so it stays in the dispatch tree, but when
/// `enabled` is false remove it from the Tab order and omit the focus ring.
/// This keeps disabled header chips from trapping keyboard focus while leaving
/// enabled controls as ordinary tab stops.
fn with_focus_when(element: Stateful<Div>, handle: &FocusHandle, enabled: bool) -> Stateful<Div> {
    let tracked = handle.clone().tab_stop(enabled);
    let element = element.track_focus(&tracked);
    if enabled {
        element.focus(|style| style.border_color(col(d::FOCUS)).shadow(skin::focus_ring()))
    } else {
        element
    }
}

// ---------------------------------------------------------------------------
// Shared presentation primitives
// ---------------------------------------------------------------------------

/// Opaque color from an `0xRRGGBB` design token.
pub(super) fn col(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Translucent color from an `0xRRGGBB` literal.
pub(super) fn cola(hex: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(hex).into();
    color.a = alpha.clamp(0.0, 1.0);
    color
}

/// Flat 6px-style status dot: solid fill, no glow, no rim.
pub(super) fn dot(hex: u32, size: f32) -> Div {
    div().flex_none().size(px(size)).rounded_full().bg(col(hex))
}

/// 1px horizontal hairline.
pub(super) fn hairline() -> Div {
    div().flex_none().h(px(1.)).w_full().bg(col(d::LINE_SUBTLE))
}

/// Discovery may name a default "Pi default", while a saved pin only
/// retains "default". Keep the same provider label in both cases.
pub(super) fn model_description(source: &str, label: &str) -> String {
    if label.eq_ignore_ascii_case("default") || label.strip_prefix(source) == Some(" default") {
        format!("{source} default")
    } else {
        format!("{source} · {label}")
    }
}

/// Font-family helpers matching the platform UI and mono families.
pub(super) trait AeroFont: Styled + Sized {
    fn mono(self, cx: &App) -> Self {
        self.font_family(cx.theme().mono_font_family.clone())
    }

    fn ui_font(self, cx: &App) -> Self {
        self.font_family(cx.theme().font_family.clone())
    }
}

impl<T: Styled> AeroFont for T {}

struct FlatPalette {
    bg: Option<Hsla>,
    hover_bg: Option<Hsla>,
    press_bg: Option<Hsla>,
    border: Hsla,
    hover_border: Hsla,
    press_border: Hsla,
    fg: Hsla,
    hover_fg: Hsla,
    press_fg: Hsla,
    weight: FontWeight,
}

fn flat_palette(tone: Tone, enabled: bool) -> FlatPalette {
    if !enabled {
        return FlatPalette {
            bg: Some(col(d::DISABLED_FILL)),
            hover_bg: None,
            press_bg: None,
            border: col(d::DISABLED_BORDER),
            hover_border: col(d::DISABLED_BORDER),
            press_border: col(d::DISABLED_BORDER),
            fg: col(d::DISABLED),
            hover_fg: col(d::DISABLED),
            press_fg: col(d::DISABLED),
            weight: FontWeight::MEDIUM,
        };
    }
    // Resolve every canonical role through skin's single tone recipe so
    // chrome buttons, skin buttons, and icon buttons cannot drift apart.
    let spec = skin::tone_spec(tone);
    let border = |value: Option<u32>| value.map(col).unwrap_or_else(|| cola(0x000000, 0.0));
    FlatPalette {
        bg: spec.rest_bg.map(col),
        hover_bg: spec.hover_bg.map(col),
        press_bg: spec.press_bg.map(col),
        border: border(spec.rest_border),
        hover_border: border(spec.hover_border),
        press_border: border(spec.press_border),
        fg: col(spec.rest_text),
        hover_fg: col(spec.hover_text),
        press_fg: col(spec.press_text),
        weight: spec.weight,
    }
}

/// Flat text button with explicit enabled/disabled styling and an optional
/// leading or trailing line icon. Height is caller-controlled (28–34px).
pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    glyph: Option<(UiIcon, bool)>,
    tone: Tone,
    enabled: bool,
    height: f32,
) -> Stateful<Div> {
    let palette = flat_palette(tone, enabled);
    let label: SharedString = label.into();
    let mut element = div()
        .id(id)
        .flex_none()
        .h(px(height))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(d::RADIUS_CONTROL))
        .border_1()
        .border_color(palette.border)
        .text_color(palette.fg)
        .text_size(px(12.))
        .font_weight(palette.weight)
        .line_height(px(16.))
        .whitespace_nowrap();
    if let Some(bg) = palette.bg {
        element = element.bg(bg);
    }
    if enabled {
        let FlatPalette {
            hover_bg,
            press_bg,
            hover_border,
            press_border,
            hover_fg,
            press_fg,
            ..
        } = palette;
        element = element.cursor_pointer().hover(move |style| {
            let mut style = style.border_color(hover_border).text_color(hover_fg);
            if let Some(bg) = hover_bg {
                style = style.bg(bg);
            }
            style
        });
        element = element
            .active(move |style| {
                let mut style = style.border_color(press_border).text_color(press_fg);
                if let Some(bg) = press_bg {
                    style = style.bg(bg);
                }
                style
            })
            .focus(|style| style.border_color(col(d::FOCUS)).shadow(skin::focus_ring()));
    }
    match glyph {
        Some((glyph, true)) => element.child(label).child(inherited_icon(glyph, 14.)),
        Some((glyph, false)) => element.child(inherited_icon(glyph, 14.)).child(label),
        None => element.child(label),
    }
}

/// Styled gpui-component input bound to `state` without the component's own
/// chrome or inner padding; callers place it inside their own sunken field
/// frame that owns padding, border, and the focus ring.
pub(super) fn flat_input(state: &Entity<InputState>) -> Input {
    Input::new(state)
        .appearance(false)
        .bordered(false)
        .focus_bordered(false)
        .cleanable(false)
        .px(px(0.))
        .py(px(0.))
}

/// Card treatment shared by dialogs (overlay fill, overlay border, one shadow).
pub(super) fn modal_frame(width: f32, max_w: Pixels, max_h: Pixels) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .w(px(width))
        .max_w(max_w)
        .max_h(max_h)
        .rounded(px(d::RADIUS_MODAL))
        .border_1()
        .border_color(col(OVERLAY_BORDER))
        .bg(col(d::OVERLAY))
        .overflow_hidden()
        .text_color(col(d::TEXT))
        .shadow(vec![BoxShadow {
            color: cola(0x000000, 0.48),
            offset: point(px(0.), px(18.)),
            blur_radius: px(48.),
            spread_radius: px(0.),
        }])
}

/// Full-window scrim that centers a dialog and swallows clicks aimed behind it.
pub(super) fn dialog_overlay(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(px(12.))
        .bg(cola(0x040608, 0.72))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
}

/// 48px dialog header: status dot, 14px Semibold title, optional mono tag,
/// optional 28px close button; hairline below.
pub(super) fn modal_header(
    accent: u32,
    title: impl Into<SharedString>,
    tag: Option<&'static str>,
    close: Option<Stateful<Div>>,
    cx: &App,
) -> Div {
    div()
        .flex_none()
        .h(px(48.))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(10.))
        .border_b_1()
        .border_color(col(d::LINE_SUBTLE))
        .child(dot(accent, 6.))
        .child(
            div()
                .ui_font(cx)
                .text_size(px(14.))
                .line_height(px(19.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(col(d::TEXT))
                .truncate()
                .child(title.into()),
        )
        .when_some(tag, |this, tag| {
            this.child(
                div()
                    .flex_none()
                    .mono(cx)
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(col(d::TERTIARY))
                    .child(tag),
            )
        })
        .child(div().flex_1())
        .children(close)
}

/// The footer fill follows the inside of the frame's 1px border. GPUI clips
/// children to a rectangle even when the parent has rounded corners.
pub(super) fn modal_footer() -> Div {
    div()
        .flex_none()
        .h(px(56.))
        .px(px(16.))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .border_t_1()
        .border_color(col(d::LINE_SUBTLE))
        .rounded_b(px(d::RADIUS_MODAL - 1.))
        .bg(col(d::PANEL))
}

/// Footer note that fills remaining footer space and wraps on two lines.
pub(super) fn modal_note(text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(col(d::SECONDARY))
        .child(text.into())
}

// ---------------------------------------------------------------------------
// Workspace menu geometry
// ---------------------------------------------------------------------------

const WORKSPACE_MENU_TOP: f32 = 54.;
const WORKSPACE_MENU_WIDTH: f32 = 400.;
const WORKSPACE_MENU_HEADER_H: f32 = 36.;
const WORKSPACE_MENU_FOOTER_H: f32 = 80.;
const WORKSPACE_MENU_ROW_H: f32 = 52.;
const WORKSPACE_MENU_ROW_GAP: f32 = 2.;
const WORKSPACE_MENU_PAD_B: f32 = 6.;
const WORKSPACE_MENU_EMPTY_H: f32 = 42.;
const WORKSPACE_MENU_WARNING_H: f32 = 22.;
const WORKSPACE_MENU_BUTTON_H: f32 = 32.;
const WORKSPACE_MENU_FOOTER_PAD: f32 = 12.;
const WORKSPACE_MENU_NOTE_H: f32 = 16.;
const WORKSPACE_MENU_FOOTER_GAP: f32 = 8.;

fn workspace_menu_card_bounds(
    viewport: Size<Pixels>,
    recents_len: usize,
    running: bool,
) -> Bounds<Pixels> {
    let menu_max_h = (viewport.height - px(150.)).min(px(430.)).max(px(220.));
    let menu_max_w = (viewport.width - px(24.)).max(px(260.));
    let width = px(WORKSPACE_MENU_WIDTH).min(menu_max_w);
    let gap = px(WORKSPACE_MENU_ROW_GAP);
    let scroll_content = if recents_len == 0 {
        px(WORKSPACE_MENU_EMPTY_H + WORKSPACE_MENU_PAD_B)
            + if running {
                gap + px(WORKSPACE_MENU_WARNING_H)
            } else {
                px(0.)
            }
    } else {
        px(recents_len as f32 * WORKSPACE_MENU_ROW_H
            + (recents_len - 1) as f32 * WORKSPACE_MENU_ROW_GAP
            + WORKSPACE_MENU_PAD_B)
            + if running {
                gap + px(WORKSPACE_MENU_WARNING_H)
            } else {
                px(0.)
            }
    };
    let natural = px(WORKSPACE_MENU_HEADER_H + 1. + WORKSPACE_MENU_FOOTER_H) + scroll_content;
    let height = natural.min(menu_max_h);
    Bounds {
        origin: point(px(10.), px(WORKSPACE_MENU_TOP)),
        size: size(width, height),
    }
}

fn workspace_menu_controls_contain(bounds: &Bounds<Pixels>, position: Point<Pixels>) -> bool {
    if !bounds.contains(&position) {
        return false;
    }
    let rows_top = bounds.origin.y + px(WORKSPACE_MENU_HEADER_H);
    let rows_bottom = bounds.bottom() - px(1. + WORKSPACE_MENU_FOOTER_H);
    if position.y >= rows_top && position.y <= rows_bottom {
        return true;
    }
    let button_bottom = bounds.bottom()
        - px(WORKSPACE_MENU_FOOTER_PAD + WORKSPACE_MENU_NOTE_H + WORKSPACE_MENU_FOOTER_GAP);
    let button_top = button_bottom - px(WORKSPACE_MENU_BUTTON_H);
    let button_left = bounds.origin.x + px(WORKSPACE_MENU_FOOTER_PAD);
    let button_right = bounds.right() - px(WORKSPACE_MENU_FOOTER_PAD);
    position.y >= button_top
        && position.y <= button_bottom
        && position.x >= button_left
        && position.x <= button_right
}

impl AeroApp {
    pub(super) fn render_header(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let narrow = width < 900.;
        let active = match self.view {
            MainView::Tab(tab) => tab,
            _ => self.return_tab,
        };
        let modifier = primary_modifier();
        let tabs = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .flex_none()
            .child(with_focus(
                tab_button(
                    "tab-graph",
                    "Graph",
                    UiIcon::Graph,
                    active == Tab::Graph,
                    narrow,
                )
                .tooltip(hint(format!("Graph  ·  {modifier}+1")))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.request_tab(Tab::Graph, window, cx)
                })),
                &self.focus_graph_tab,
            ))
            .child(with_focus(
                tab_button(
                    "tab-chat",
                    "Chat",
                    UiIcon::Chat,
                    active == Tab::Chat,
                    narrow,
                )
                .tooltip(hint(format!("Chat  ·  {modifier}+2")))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.request_tab(Tab::Chat, window, cx)
                })),
                &self.focus_chat_tab,
            ));

        let left = div()
            .flex()
            .items_center()
            .flex_none()
            .gap(px(4.))
            .h_full()
            .px(px(if narrow { 4. } else { 12. }))
            .when(!narrow, |s| {
                s.w(px(crate::rail::EXPANDED_WIDTH))
                    .justify_between()
                    .border_r_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .bg(col(d::PANEL))
            })
            .child(self.workspace_chip(narrow, cx));
        div()
            .flex_none()
            .h(px(d::HEADER_HEIGHT))
            .pr(px(if narrow { 8. } else { 16. }))
            .flex()
            .items_center()
            .gap(px(if narrow { 4. } else { 10. }))
            .bg(col(d::SHELL))
            .border_b_1()
            .border_color(col(d::LINE_SUBTLE))
            // The editor captures pointer input at the window level for drawing.
            // Resolve the menu here first, including clicks on its margins.
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if !this.workspace_menu_open || this.modal.is_some() || this.rail_dialog_open(cx) {
                    return;
                }
                let bounds = workspace_menu_card_bounds(
                    window.viewport_size(),
                    this.recents.len(),
                    this.is_running(),
                );
                if !bounds.contains(&event.position) {
                    cx.stop_propagation();
                    this.workspace_menu_open = false;
                    this.focus_active_panel_in(window, cx);
                    cx.notify();
                    return;
                }
                if event.button == MouseButton::Left
                    && workspace_menu_controls_contain(&bounds, event.position)
                {
                    return;
                }
                cx.stop_propagation();
            }))
            .child(left)
            .child(tabs)
            .child(div().flex_1().min_w_0())
            .when(matches!(self.view, MainView::Tab(_)), |s| {
                s.child(self.hub_link(0, true, cx))
                    .child(self.hub_link(1, true, cx))
                    .child(self.hub_link(2, true, cx))
            })
            .child(self.model_chip(narrow, window, cx))
    }

    fn hub_link(&self, index: usize, compact: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (label, glyph, page) = [
            ("Home", UiIcon::Home, Hub::Home),
            ("Commands", UiIcon::Search, Hub::Commands),
            ("Settings", UiIcon::Settings, Hub::Settings),
        ][index];
        let id = ("hub-link", index);
        let link = if compact {
            skin::icon_button(id, glyph, Tone::Quiet, true)
        } else {
            button(id, label, None, Tone::Quiet, true, 30.).px(px(7.))
        };
        let tip = match index {
            1 => format!("Commands  ·  {}+K", primary_modifier()),
            2 => format!("Settings  ·  {}+,", primary_modifier()),
            _ => label.to_owned(),
        };
        with_focus(link.tooltip(hint(tip)), &self.focus_hub[index])
            .on_click(cx.listener(move |app, _, window, cx| app.open_hub(page, window, cx)))
    }

    fn workspace_chip(&self, narrow: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let workspace_name = self
            .workspace
            .as_ref()
            .map(|ws| ws.name.clone())
            .unwrap_or_else(|| "Local draft".to_string());
        let ws_locked = self.is_running()
            || self.is_dictating()
            || self.is_selecting()
            || self.is_action_busy();
        with_focus_when(
            div()
                .id("workspace-chip")
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(if narrow { 4. } else { 8. }))
                .h(px(36.))
                .rounded(px(8.))
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(col(if ws_locked { d::DISABLED } else { d::TEXT }))
                .when(self.workspace_menu_open, |s| s.bg(col(d::SELECTED)))
                .when(!ws_locked, |s| {
                    s.cursor_pointer().hover(|s| s.bg(col(d::HOVER))).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_workspace_menu(cx)),
                    )
                })
                .tooltip(hint(format!("Switch workspace  ·  {workspace_name}")))
                .child(brand_mark())
                .when(!narrow, |s| {
                    s.child(div().min_w_0().truncate().child(workspace_name))
                })
                .child(icon(UiIcon::ChevronDown, 13., col(d::TERTIARY))),
            &self.focus_workspace_chip,
            !ws_locked,
        )
    }

    fn model_chip_context(&self) -> (&'static str, &crate::agent::Model) {
        if let Some(run) = &self.run {
            ("Running", &run.model)
        } else {
            ("Picker default", &self.model)
        }
    }

    fn model_chip(&self, narrow: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let max_width = if narrow { 150. } else { 250. };
        let padding = if narrow { 6. } else { 10. };
        let gap = 7.;
        let glyph = 17.;
        let chevron = 13.;
        let (context, active) = self.model_chip_context();
        let model = if active.id.trim().is_empty() {
            if self.model_discovering {
                "Finding models…"
            } else {
                "Choose model"
            }
            .to_owned()
        } else {
            model_display_label(active)
        };
        let locked = self.is_running() || self.is_dictating() || self.is_action_busy();
        with_focus_when(
            div()
                .id("model-chip")
                .flex_none()
                .flex()
                .items_center()
                .gap(px(gap))
                .px(px(padding))
                .h(px(34.))
                .rounded(px(8.))
                .max_w(px(max_width))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(col(if locked { d::DISABLED } else { d::SECONDARY }))
                .when(self.view == MainView::Picker, |s| {
                    s.bg(col(d::SELECTED)).text_color(col(d::ACCENT_TEXT))
                })
                .when(!locked, |s| {
                    s.cursor_pointer()
                        .hover(|s| s.bg(col(d::HOVER)).text_color(col(d::TEXT)))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.activate_model_chip(window, cx)
                        }))
                })
                .tooltip(hint(if active.id.trim().is_empty() {
                    model.clone()
                } else {
                    format!(
                        "{context} · {}",
                        model_description(source_title(&active.source), &model)
                    )
                }))
                .child(icon(
                    UiIcon::Model,
                    glyph,
                    col(if self.model_attention {
                        d::WARNING
                    } else {
                        d::SECONDARY
                    }),
                ))
                .when(!narrow, |s| {
                    // Keep both icons, two gaps and the chip padding clear.
                    let label = super::ui::elide_text(
                        window,
                        cx,
                        &model,
                        px(max_width - glyph - chevron - 2. * (gap + padding)),
                        px(12.5),
                        FontWeight::MEDIUM,
                        false,
                    );
                    s.child(
                        div()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(label),
                    )
                })
                .child(inherited_icon(UiIcon::ChevronDown, chevron)),
            &self.focus_model_chip,
            !locked,
        )
    }

    pub(super) fn render_canvas_corners(
        &self,
        window: &Window,
        sidebar: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = f32::from(window.viewport_size().width)
            - if sidebar {
                crate::rail::EXPANDED_WIDTH
            } else {
                0.
            };
        let toggle = with_focus(
            skin::icon_button("toggle-canvas-list", UiIcon::PanelLeft, Tone::Quiet, true)
                .tooltip(hint(if self.rail_visible(window) {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                }))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    if this.rail_dialog_open(cx) {
                        return;
                    }
                    if window.viewport_size().width < px(d::SIDEBAR_BREAKPOINT) {
                        this.narrow_rail_open = !this.narrow_rail_open;
                    } else {
                        this.rail_hidden = !this.rail_hidden;
                    }
                    this.focus_active_panel_in(window, cx);
                    cx.notify();
                })),
            &self.focus_rail_toggle,
        );
        let bar = || {
            div()
                .absolute()
                .top(px(16.))
                .h(px(48.))
                .flex()
                .items_center()
                .occlude()
                .gap(px(2.))
                .p(px(5.))
                .rounded(px(12.))
                .border_1()
                .border_color(col(d::LINE))
                .bg(col(d::OVERLAY))
                .shadow_md()
        };
        let left = bar()
            .left(px(16.))
            .max_w(px(((width - 250.) / 2.).clamp(110., 252.)))
            .child(toggle)
            .child(self.workspace_chip(width < 720., cx));
        let chat = with_focus(
            skin::icon_button("canvas-chat", UiIcon::Chat, Tone::Quiet, true)
                .size(px(36.))
                .tooltip(hint(format!("Chat  ·  {}+2", primary_modifier())))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.request_tab(Tab::Chat, window, cx);
                })),
            &self.focus_chat_tab,
        );
        let more = with_focus(
            skin::icon_button("canvas-more", UiIcon::More, Tone::Quiet, true)
                .size(px(36.))
                .tooltip(hint("More  ·  Files, model, build and appearance"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.canvas_menu_open = true;
                    cx.notify();
                })),
            &self.focus_canvas_menu,
        );
        div()
            .absolute()
            .inset_0()
            .child(left)
            .child(bar().right(px(16.)).child(chat).child(more))
    }

    pub(super) fn canvas_menu_focus_handles(&self) -> Vec<FocusHandle> {
        let mut handles = vec![];
        if self.graph_doc.error.is_some() || self.workspace.is_none() {
            handles.push(self.focus_doc_save_status.clone());
        }
        handles.extend([
            self.focus_doc_new.clone(),
            self.focus_doc_open.clone(),
            self.focus_doc_save_as.clone(),
        ]);
        if !self.is_running() && !self.is_dictating() && !self.is_action_busy() {
            handles.push(self.focus_model_chip.clone());
        }
        if !self.is_running() && !self.build_preview_pending && !self.is_action_busy() {
            handles.extend([self.focus_doc_dictate.clone(), self.focus_doc_build.clone()]);
        }
        handles.extend(self.focus_hub.iter().cloned());
        handles.extend(self.focus_appearance.iter().cloned());
        handles
    }

    pub(super) fn close_canvas_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.canvas_menu_open = false;
        self.focus_active_panel_in(window, cx);
        cx.notify();
    }

    pub(super) fn render_canvas_menu(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        use skin::Appearance;
        let mut modes = div().flex().gap(px(4.)).w_full();
        for (i, (mode, label)) in [
            (Appearance::System, "System"),
            (Appearance::Light, "Light"),
            (Appearance::Dark, "Dark"),
        ]
        .into_iter()
        .enumerate()
        {
            let tone = if skin::appearance() == mode {
                Tone::Selected
            } else {
                Tone::Quiet
            };
            let option = button(("appearance", i), label, None, tone, true, 32.)
                .flex_1()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if let Err(err) = skin::set_appearance(mode, window, cx) {
                        this.error(format!("Could not save appearance. {err}"), cx);
                    }
                    this.close_canvas_menu(window, cx);
                }));
            modes = modes.child(with_focus(option, &self.focus_appearance[i]));
        }
        let heading = |label: SharedString| {
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(col(d::SECONDARY))
                .px(px(6.))
                .truncate()
                .child(label)
        };
        let (context, model) = self.model_chip_context();
        let card = div()
            .id("canvas-options")
            .occlude()
            .absolute()
            .top(px(72.))
            .right(px(16.))
            .w(px(284.))
            .max_h((window.viewport_size().height - px(88.)).max(px(120.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(9.))
            .p(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(col(d::LINE))
            .bg(col(d::OVERLAY))
            .text_color(col(d::TEXT))
            .shadow_lg()
            .child(heading(self.graph_doc.title.clone().into()))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h(px(36.))
                    .child(self.render_document_actions(cx)),
            )
            .child(hairline())
            .child(heading(if model.id.trim().is_empty() {
                "Model".into()
            } else {
                format!("{context} · {}", source_title(&model.source)).into()
            }))
            .child(self.model_chip(false, window, cx))
            .child(self.render_graph_actions(cx))
            .child(hairline())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_between()
                    .children((0..3).map(|i| self.hub_link(i, false, cx))),
            )
            .child(hairline())
            .child(heading("Appearance".into()))
            .child(modes)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                // An action may already have focused a picker, dialog, or input.
                if this.canvas_menu_open {
                    this.canvas_menu_open = false;
                    if this.view == MainView::Tab(Tab::Graph)
                        && this.modal.is_none()
                        && !this.workspace_menu_open
                    {
                        this.focus_active_panel_in(window, cx);
                    }
                    cx.notify();
                }
            }));
        let close = || {
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.close_canvas_menu(window, cx);
            })
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, close())
                    .on_mouse_down(MouseButton::Right, close()),
            )
            .child(card)
    }

    pub(super) fn activate_model_chip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dictating() {
            self.open_picker(window, cx);
        } else if self.view == MainView::Picker {
            self.close_picker(cx);
            self.restore_focus_after_picker(window, cx);
            cx.notify();
        } else {
            self.open_picker(window, cx);
        }
    }

    /// Ordered keyboard scope for the open workspace menu: visible recents
    /// (bounded by the fixed handle array) followed by Choose folder.
    pub(super) fn workspace_menu_focus_handles(&self) -> Vec<FocusHandle> {
        let mut handles =
            Vec::with_capacity(self.recents.len().min(self.focus_workspace_rows.len()) + 1);
        for handle in self
            .focus_workspace_rows
            .iter()
            .take(self.recents.len().min(self.focus_workspace_rows.len()))
        {
            handles.push(handle.clone());
        }
        handles.push(self.focus_workspace_choose.clone());
        handles
    }

    pub(super) fn close_workspace_menu_with_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workspace_menu_open {
            return;
        }
        self.workspace_menu_open = false;
        if self.modal.is_some() || self.rail_dialog_open(cx) {
            cx.notify();
            return;
        }
        if self.view == MainView::Tab(Tab::Graph) {
            self.focus_workspace_chip.focus(window);
        } else {
            // Keep Chat composer continuation intact after pointer-opened menus.
            self.focus_active_panel_in(window, cx);
        }
        cx.notify();
    }

    /// Reserve space for activity and errors only while they need attention.
    pub(super) fn render_status_strip(&self) -> Option<AnyElement> {
        let (tint, text) = if let Some(run) = self.run.as_ref() {
            (d::ACCENT, run.pending_label())
        } else {
            (d::DANGER, self.graph_doc.error.clone()?)
        };
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .h(px(30.))
                .bg(col(d::PANEL))
                .border_b_1()
                .border_color(col(d::LINE_SUBTLE))
                .child(dot(tint, 6.))
                .child(
                    div()
                        .id("activity")
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(col(tint))
                        .tooltip(hint(text.clone()))
                        .child(text),
                )
                .into_any_element(),
        )
    }

    // -- Workspace menu -----------------------------------------------------

    pub(super) fn render_workspace_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let running = self.is_running();
        let modifier = primary_modifier();
        let current_path = self.workspace.as_ref().map(|ws| ws.path.clone());
        let viewport = window.viewport_size();
        let menu_max_h = (viewport.height - px(150.)).min(px(430.)).max(px(220.));
        let menu_max_w = (viewport.width - px(24.)).max(px(260.));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, path) in self.recents.iter().enumerate() {
            let is_current = current_path.as_ref() == Some(path);
            let exists = std::fs::canonicalize(path)
                .map(|p| p.is_dir())
                .unwrap_or(false);
            let name = persist::workspace_display_name(path);
            let full = path.display().to_string();
            let path_for_click = path.clone();
            let missing = !exists;

            let name_fg = if is_current && !missing {
                d::ACCENT_TEXT
            } else if missing {
                d::DISABLED
            } else {
                d::TEXT
            };
            let meta_fg = if is_current && !missing {
                d::SECONDARY
            } else if missing {
                d::DISABLED
            } else {
                d::TERTIARY
            };

            let row = div()
                .id(("ws-recent", index))
                .relative()
                .flex_none()
                .w_full()
                .h(px(52.))
                .pl(px(12.))
                .pr(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(6.))
                // A full in-bounds border keeps the focus ring visible inside
                // the clipped scroll region, including on the first and last
                // rows. The current-row accent bar is drawn as an overlay so
                // the resting layout matches the former left-only border.
                .border_2()
                .border_color(cola(0x000000, 0.0))
                .when(is_current && !missing, |this| {
                    this.bg(col(d::SELECTED)).child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(0.))
                            .bottom(px(0.))
                            .w(px(2.))
                            .rounded_l(px(6.))
                            .bg(col(d::ACCENT)),
                    )
                })
                .when(!is_current && !missing, |this| {
                    this.cursor_pointer().hover(|style| style.bg(col(d::HOVER)))
                })
                .when(missing, |this| this.cursor_default())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.choose_recent_workspace(path_for_click.clone(), window, cx);
                }))
                .child(dot(
                    if missing {
                        d::DANGER
                    } else if is_current {
                        d::ACCENT
                    } else {
                        d::SECONDARY
                    },
                    6.,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .ui_font(cx)
                                        .text_size(px(12.5))
                                        .line_height(px(17.))
                                        .font_weight(if is_current {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(col(name_fg))
                                        .truncate()
                                        .child(name),
                                )
                                .when(!exists, |this| {
                                    this.child(
                                        div()
                                            .flex_none()
                                            .mono(cx)
                                            .text_size(px(11.))
                                            .line_height(px(16.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(col(d::DANGER))
                                            .child("MISSING"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .mono(cx)
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .text_color(col(meta_fg))
                                .truncate()
                                .child(full),
                        ),
                );
            let row = if let Some(handle) = self.focus_workspace_rows.get(index) {
                with_focus(row, handle)
            } else {
                row
            };
            rows.push(row.into_any_element());
        }

        if rows.is_empty() {
            rows.push(
                div()
                    .flex_none()
                    .h(px(WORKSPACE_MENU_EMPTY_H))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .ui_font(cx)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(col(d::SECONDARY))
                    .whitespace_nowrap()
                    .truncate()
                    .child("No recent folders yet — choose a folder below.")
                    .into_any_element(),
            );
        }

        let has_workspace = self.workspace.is_some();
        let choose_icon = has_workspace.then_some((UiIcon::Folder, false));
        let choose_tone = if has_workspace {
            Tone::Secondary
        } else {
            Tone::Primary
        };
        let card = div()
            .id("ws-menu-card")
            .occlude()
            .absolute()
            .top(px(WORKSPACE_MENU_TOP))
            .left(px(10.))
            .w(px(WORKSPACE_MENU_WIDTH))
            .max_w(px(menu_max_w.into()))
            .max_h(px(menu_max_h.into()))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(col(OVERLAY_BORDER))
            .bg(col(d::OVERLAY))
            .overflow_hidden()
            .text_color(col(d::TEXT))
            .shadow(vec![BoxShadow {
                color: cola(0x000000, 0.48),
                offset: point(px(0.), px(18.)),
                blur_radius: px(48.),
                spread_radius: px(0.),
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .mono(cx)
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(col(d::TERTIARY))
                            .child("Workspaces"),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(col(d::TERTIARY))
                            .child("trusted folder for this session"),
                    ),
            )
            .child(
                div()
                    .id("ws-menu-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.workspace_menu_scroll)
                    .px(px(6.))
                    .pb(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows)
                    .when(running, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .h(px(WORKSPACE_MENU_WARNING_H))
                                .px(px(8.))
                                .flex()
                                .items_center()
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .text_color(col(d::WARNING))
                                .whitespace_nowrap()
                                .truncate()
                                .child("Stop the current reply before switching workspaces."),
                        )
                    }),
            )
            .child(hairline())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(12.))
                    .child(with_focus(
                        button(
                            "ws-choose-folder",
                            "Choose folder…",
                            choose_icon,
                            choose_tone,
                            true,
                            32.,
                        )
                        .w_full()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.choose_workspace_folder(window, cx);
                        })),
                        &self.focus_workspace_choose,
                    ))
                    .child(
                        div()
                            .flex_none()
                            .h(px(WORKSPACE_MENU_NOTE_H))
                            .truncate()
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(col(d::TERTIARY))
                            .child(format!(
                                "Saves graph, chats & memory privately · {modifier}+O opens graph files"
                            )),
                    ),
            );

        div()
            .id("workspace-menu-layer")
            .occlude()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("workspace-menu-backdrop")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.workspace_menu_open {
                                this.workspace_menu_open = false;
                                this.focus_active_panel_in(window, cx);
                                cx.notify();
                            }
                        }),
                    )
                    .on_scroll_wheel(|_, _, cx| cx.stop_propagation()),
            )
            .child(card)
    }

    // -- Banner -------------------------------------------------------------

    pub(super) fn render_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let banner = self.banner.as_ref()?;
        let (accent, glyph) = match banner.kind {
            BannerKind::Info => (d::ACCENT, UiIcon::Info),
            BannerKind::Success => (d::SUCCESS, UiIcon::Check),
            BannerKind::Error => (d::DANGER, UiIcon::Warning),
        };
        let card = div()
            .id("aero-banner")
            .flex()
            .min_w(px(280.))
            .max_w(px(720.))
            .rounded(px(8.))
            .border_1()
            .border_color(col(OVERLAY_BORDER))
            .bg(col(d::OVERLAY))
            .overflow_hidden()
            .text_color(col(d::TEXT))
            .shadow(vec![BoxShadow {
                color: cola(0x000000, 0.42),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .child(div().flex_none().w(px(3.)).bg(col(accent)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .pl(px(9.))
                    .pr(px(6.))
                    .py(px(6.))
                    .child(icon(glyph, 16., col(accent)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .ui_font(cx)
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(col(d::TEXT))
                            .child(banner.text.clone()),
                    )
                    .child(
                        skin::icon_button("banner-dismiss", UiIcon::Close, Tone::Quiet, true)
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.dismiss_banner(cx)),
                            ),
                    ),
            );

        Some(
            div()
                .id("aero-banner-layer")
                .absolute()
                // Leave Ask, Build and Send accessible after a run. A new
                // notification should never cover the next message's controls.
                .map(|layer| {
                    if self.hub.is_none() && self.view == MainView::Tab(Tab::Chat) {
                        layer.top(px(d::HEADER_HEIGHT + 52. + d::SPACE_2))
                    } else {
                        layer.bottom(px(36.))
                    }
                })
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .px(px(24.))
                .child(card)
                .into_any_element(),
        )
    }

    // -- Store error screen -------------------------------------------------

    pub(super) fn render_store_error(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let message = self
            .store_error
            .clone()
            .unwrap_or_else(|| "Local storage is unavailable.".to_string());
        let viewport = window.viewport_size();
        let max_w = (viewport.width - px(24.)).max(px(320.));
        let max_h = (viewport.height - px(48.)).max(px(240.));
        let card = modal_frame(560., max_w, max_h)
            .child(modal_header(
                d::DANGER,
                "Local storage unavailable",
                None,
                None,
                cx,
            ))
            .child(
                div()
                    .id("store-error-body")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .p(px(16.))
                            .child(
                                div()
                                    .ui_font(cx)
                                    .text_size(px(12.5))
                                    .line_height(px(19.))
                                    .text_color(col(d::TEXT))
                                    .child("aero keeps its settings, chats, workspace memory and graphs in a private local data folder. It could not be opened, so nothing can be saved yet."),
                            )
                            .child(
                                div()
                                    .id("store-error-scroll")
                                    .max_h(px(220.))
                                    .overflow_y_scroll()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(col(d::LINE_SUBTLE))
                                    .bg(col(d::SUNKEN))
                                    .p(px(12.))
                                    .mono(cx)
                                    .text_size(px(12.))
                                    .line_height(px(19.))
                                    .text_color(col(d::TERTIARY))
                                    .child(message),
                            )
                            .child(
                                div()
                                    .ui_font(cx)
                                    .text_size(px(11.5))
                                    .line_height(px(17.))
                                    .text_color(col(d::SECONDARY))
                                    .child("Check permissions for your local data folder, then choose Retry. Your workspace files are never modified by this."),
                            ),
                    ),
            )
            .child(
                modal_footer()
                    .child(with_focus(
                        button("store-quit", "Quit", None, Tone::Secondary, true, 32.).on_click(
                            |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.quit(),
                        ),
                        &self.focus_store_quit,
                    ))
                    .child(with_focus(
                        button("store-retry", "Retry", None, Tone::Primary, true, 32.).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.on_retry_store(window, cx)
                            }),
                        ),
                        &self.focus_store_retry,
                    )),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(12.))
            .bg(col(d::SHELL))
            .child(card)
    }
}

/// A small version of the launcher's ring and detached terminal.
pub(super) fn brand_mark() -> Div {
    div()
        .relative()
        .flex_none()
        .size(px(22.))
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left_0()
                .size(px(16.))
                .rounded_full()
                .border_4()
                .border_color(col(d::ACCENT_FILL)),
        )
        .child(
            div()
                .absolute()
                .top(px(3.))
                .right(px(1.))
                .w(px(4.))
                .h(px(10.))
                .rounded_full()
                .bg(col(d::ACCENT_FILL)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(3.))
                .right_0()
                .size(px(5.))
                .rounded_full()
                .bg(col(d::ACCENT_FILL)),
        )
}

pub(super) fn hint(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

fn tab_button(
    id: &'static str,
    label: &'static str,
    glyph: UiIcon,
    active: bool,
    narrow: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(if narrow { 8. } else { 11. }))
        .flex()
        .items_center()
        .gap(px(7.))
        .rounded(px(7.))
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(active, |s| {
            s.bg(col(d::SELECTED)).text_color(col(d::ACCENT_TEXT))
        })
        .when(!active, |s| {
            s.text_color(col(d::SECONDARY))
                .hover(|s| s.bg(col(d::HOVER)).text_color(col(d::TEXT)))
        })
        .child(inherited_icon(glyph, 16.))
        .when(!narrow, |s| s.child(label))
}

#[cfg(test)]
mod tests {
    use super::{
        flat_palette, model_description, workspace_menu_card_bounds,
        workspace_menu_controls_contain,
    };
    use crate::skin::Tone;
    use aero::design as d;
    use gpui::{point, px, size};

    #[test]
    fn default_model_labels_match_across_discovery_and_pins() {
        for source in ["Pi", "Claude Code", "Codex"] {
            let expected = format!("{source} default");
            assert_eq!(model_description(source, "default"), expected);
            assert_eq!(model_description(source, &expected), expected);
        }
        assert_eq!(model_description("Pi", "acme/reader"), "Pi · acme/reader");
    }

    #[test]
    fn workspace_menu_bounds_and_controls_match_layout() {
        let viewport = size(px(1320.), px(860.));
        let bounds = workspace_menu_card_bounds(viewport, 1, false);
        assert_eq!(bounds.origin, point(px(10.), px(54.)));
        assert_eq!(bounds.size, size(px(400.), px(175.)));

        // Recent row and Choose folder button remain interactive.
        assert!(workspace_menu_controls_contain(
            &bounds,
            point(px(90.), px(100.))
        ));
        assert!(workspace_menu_controls_contain(
            &bounds,
            point(px(90.), px(177.))
        ));
        // Header, lower helper note, card margins and the page behind consume or dismiss.
        assert!(!workspace_menu_controls_contain(
            &bounds,
            point(px(90.), px(70.))
        ));
        assert!(!workspace_menu_controls_contain(
            &bounds,
            point(px(90.), px(215.))
        ));
        assert!(!workspace_menu_controls_contain(
            &bounds,
            point(px(700.), px(100.))
        ));
    }

    #[test]
    fn workspace_menu_bounds_cover_empty_running_and_scrolled_rows() {
        let viewport = size(px(1320.), px(860.));
        // Single-line empty copy is exactly WORKSPACE_MENU_EMPTY_H high.
        let empty = workspace_menu_card_bounds(viewport, 0, false);
        assert_eq!(empty.size.height, px(165.));
        // Running warning adds one explicit 22px row plus the 2px gap.
        let empty_running = workspace_menu_card_bounds(viewport, 0, true);
        assert_eq!(empty_running.size.height, px(189.));
        // Many recents hit the 430px cap and scroll inside the card.
        let many = workspace_menu_card_bounds(viewport, 8, false);
        assert_eq!(many.size.height, px(430.));

        // Choose folder button region of the empty card matches the footer.
        assert!(workspace_menu_controls_contain(
            &empty,
            point(px(90.), px(165.))
        ));
        assert!(!workspace_menu_controls_contain(
            &empty,
            point(px(90.), px(200.))
        ));
        assert!(!workspace_menu_controls_contain(
            &empty,
            point(px(90.), px(70.))
        ));
        // Scrolled row viewport and pinned footer button stay interactive.
        assert!(workspace_menu_controls_contain(
            &many,
            point(px(90.), px(100.))
        ));
        assert!(workspace_menu_controls_contain(
            &many,
            point(px(90.), px(430.))
        ));
        assert!(!workspace_menu_controls_contain(
            &many,
            point(px(90.), px(410.))
        ));
    }

    #[test]
    fn chrome_active_tones_resolve_through_shared_skin_recipe() {
        for tone in [
            Tone::Primary,
            Tone::Secondary,
            Tone::Quiet,
            Tone::Selected,
            Tone::Destructive,
            Tone::DangerOutline,
        ] {
            let palette = flat_palette(tone, true);
            let spec = crate::skin::tone_spec(tone);
            let to_hsla = |hex: u32| -> gpui::Hsla { gpui::rgb(hex).into() };
            assert_eq!(palette.bg, spec.rest_bg.map(to_hsla));
            assert_eq!(palette.hover_bg, spec.hover_bg.map(to_hsla));
            assert_eq!(palette.press_bg, spec.press_bg.map(to_hsla));
            assert_eq!(palette.fg, to_hsla(spec.rest_text));
            assert_eq!(palette.hover_fg, to_hsla(spec.hover_text));
            assert_eq!(palette.press_fg, to_hsla(spec.press_text));
            assert_eq!(palette.weight, spec.weight);
        }
        let disabled = flat_palette(Tone::Primary, false);
        assert_eq!(disabled.fg, gpui::rgb(d::DISABLED).into());
        assert!(disabled.hover_bg.is_none());
        assert!(disabled.press_bg.is_none());
    }
}
