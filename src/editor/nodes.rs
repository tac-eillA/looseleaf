//! GPUI element rendering for node cards and their ring ports.
//!
//! Cards are real GPUI elements (not painted pixels) so text stays crisp,
//! hover/press states are native and `img` can display decoded thumbnails of
//! the images embedded in the graph. A small glyph and label identify the
//! kind, leaving the rest of the card for its title, preview and thumbnail.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::prelude::{FluentBuilder as _, *};
use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, IntoElement, MouseButton, ObjectFit, RenderImage,
    div, img, point, px,
};
use gpui_component::ActiveTheme as _;

#[cfg(test)]
use looseleaf::design::card::header_columns;
use looseleaf::design::card::{CardLayout, PREVIEW_PLACEHOLDER};
use looseleaf::design::{self as d, rgb};
use looseleaf::icons::{UiIcon, icon};

use crate::editor::Editor;
use crate::editor::geometry::{PortSide, port_hit_radius, port_visual_radius};
use crate::editor::model;
use crate::editor::theme;
use crate::execution::Outcome;
use crate::graph::{NodeId, NodeKind};

/// Measure one short image count from the real font advances. Used only
/// for fixed header columns (badge/kind/image tag), never for ellipsis
/// fitting: overflowing text is shaped and truncated natively by GPUI's own
/// element in O(n) with cached glyph widths.
fn measure_tag_run(
    cx: &Context<Editor>,
    text: &str,
    size: f32,
    family: &gpui::SharedString,
) -> f32 {
    let font = gpui::font(family.clone());
    let text_system = cx.text_system();
    let font_id = text_system.resolve_font(&font);
    let mut width = 0.0_f32;
    for ch in text.chars() {
        width += match text_system.advance(font_id, px(size), ch) {
            Ok(advance) => f32::from(advance.width),
            Err(_) => size * 0.6,
        };
    }
    width
}

const MAX_IMAGE_TAG_CACHE: usize = 64;

/// Cache key for one measured header image tag: text system instance,
/// font family, exact zoom-derived font size and image count.
#[derive(Clone, PartialEq, Eq)]
struct ImageTagKey {
    text_system: usize,
    family: gpui::SharedString,
    size_bits: u32,
    image_count: usize,
}

impl ImageTagKey {
    fn new(text_system: usize, family: gpui::SharedString, size: f32, image_count: usize) -> Self {
        Self {
            text_system,
            family,
            size_bits: size.to_bits(),
            image_count,
        }
    }
}

#[derive(Default)]
struct ImageTagWidthCache {
    entries: Vec<(ImageTagKey, f32)>,
}

impl ImageTagWidthCache {
    fn get_or_measure(&mut self, key: ImageTagKey, measure: impl FnOnce() -> f32) -> f32 {
        if let Some((_, width)) = self.entries.iter().find(|(cached, _)| *cached == key) {
            return *width;
        }
        let width = measure();
        if self.entries.len() >= MAX_IMAGE_TAG_CACHE {
            self.entries.remove(0);
        }
        self.entries.push((key, width));
        width
    }
}

thread_local! {
    static IMAGE_TAG_WIDTHS: RefCell<ImageTagWidthCache> = RefCell::new(ImageTagWidthCache::default());
}

/// Exact tag width with glyph/zoom/token reuse: repeated cards and
/// repaints at the same zoom share one measurement, and the cache is bounded.
fn measured_tag_width(
    cx: &Context<Editor>,
    image_count: usize,
    text: &str,
    size: f32,
    family: &gpui::SharedString,
) -> f32 {
    let text_system = cx.text_system() as *const _ as usize;
    let key = ImageTagKey::new(text_system, family.clone(), size, image_count);
    IMAGE_TAG_WIDTHS.with(|cache| {
        cache
            .borrow_mut()
            .get_or_measure(key, || measure_tag_run(cx, text, size, family))
    })
}

/// Prepared single-line card text for one frame. Text is only prepared when
/// visible; every line comes from a strictly bounded UTF-8-safe prefix and is
/// still ellipsized by GPUI's measured layout.
struct PreparedCardText {
    title_lines: Vec<String>,
    preview_lines: Option<Vec<String>>,
    preview_empty: bool,
}

#[cfg(test)]
thread_local! {
    static CARD_PREVIEW_PREP_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn reset_card_preview_prep_calls() {
    CARD_PREVIEW_PREP_CALLS.with(|c| c.set(0));
}

#[cfg(test)]
fn card_preview_prep_calls() -> usize {
    CARD_PREVIEW_PREP_CALLS.with(|c| c.get())
}

/// Enough source characters for a measured single line at any glyph width;
/// still strictly bounded and far below the 8 KiB title limit.
fn detailed_line_char_cap(text_w: f32, font: f32) -> usize {
    let conservative = if text_w.is_finite() && font.is_finite() && font > 0.0 {
        (text_w / (font * 0.25)).ceil() as usize
    } else {
        0
    };
    conservative
        .saturating_add(16)
        .clamp(32, model::CARD_TITLE_MAX_CHARS)
}

/// Enough source characters to fill `lines` word-wrapped budgets plus the
/// next word, so wrap_chars still detects truncation and adds its ellipsis.
fn wrap_source_char_cap(budget: usize, lines: usize) -> usize {
    budget
        .saturating_mul(lines)
        .saturating_add(budget)
        .saturating_add(16)
        .clamp(24, model::CARD_TITLE_MAX_CHARS)
}

fn prepare_card_text(
    title: &str,
    preview: &str,
    plan: &CardLayout,
    show_detail: bool,
    text_w: f32,
) -> PreparedCardText {
    let title_budget = ((text_w / (plan.title_font * 0.58)).floor() as usize).max(6);
    let title_lines = if show_detail {
        let cap = detailed_line_char_cap(text_w, plan.title_font);
        vec![model::bounded_inline_prefix(
            title,
            cap,
            (cap * 4).min(model::CARD_TITLE_MAX_BYTES),
            true,
        )]
    } else {
        let cap = wrap_source_char_cap(title_budget, plan.title_max_lines);
        let source = model::bounded_inline_prefix(
            title,
            cap,
            (cap * 4).min(model::CARD_TITLE_MAX_BYTES),
            true,
        );
        model::wrap_chars(&source, title_budget, plan.title_max_lines)
    };

    let (preview_lines, preview_empty) = if plan.preview_lines > 0 {
        #[cfg(test)]
        CARD_PREVIEW_PREP_CALLS.with(|c| c.set(c.get().saturating_add(1)));
        let empty = preview.is_empty();
        let raw = if empty { PREVIEW_PLACEHOLDER } else { preview };
        let preview_budget = ((text_w / (plan.preview_font * 0.52)).floor() as usize).max(8);
        let cap = wrap_source_char_cap(preview_budget, plan.preview_lines);
        let source = model::bounded_inline_prefix(
            raw,
            cap,
            (cap * 4).min(model::CARD_PREVIEW_MAX_BYTES),
            false,
        );
        (
            Some(model::wrap_chars(
                &source,
                preview_budget,
                plan.preview_lines,
            )),
            empty,
        )
    } else {
        (None, false)
    };

    PreparedCardText {
        title_lines,
        preview_lines,
        preview_empty,
    }
}

/// Collected in the same pass as the wires. Each blueprint has at most six pins.
#[derive(Default, Clone, Copy)]
pub(super) struct CardLinks {
    pub incoming: usize,
    pub outgoing: usize,
    pub wired: u8,
}
impl CardLinks {
    fn is_wired(self, index: usize) -> bool {
        self.wired & (1 << index) != 0
    }

    fn description(self, items: usize) -> String {
        match (self.incoming, self.outgoing) {
            (0, 0) if items > 1 => format!("{items} items"),
            (0, 0) => "Unconnected".into(),
            (0, 1) => "Feeds 1 node".into(),
            (0, n) => format!("Feeds {n} nodes"),
            (1, 0) => "1 prerequisite".into(),
            (n, 0) => format!("{n} prerequisites"),
            (n, m) => format!("{n} in  ·  {m} out"),
        }
    }
}

/// Everything needed to paint one node card for the current frame.
pub(super) struct CardSpec<'a> {
    pub index: usize,
    pub node: &'a crate::graph::Node,
    pub links: CardLinks,
    pub list_items: usize,
    pub source: Option<crate::reading::Source>,
    pub running: bool,
    pub outcome: Option<&'a Outcome>,
    pub previews: Option<&'a super::run::PinPreviews>,
    /// Already trimmed / placeholder-aware title.
    pub title: &'a str,
    pub title_empty: bool,
    /// Collapsed one-line body preview.
    pub preview: &'a str,
    pub hover: &'a str,
    pub image_count: usize,
    pub thumbnail: Option<Arc<RenderImage>>,
    /// `(x, y, w, h)` in canvas-local screen pixels.
    pub screen: (f32, f32, f32, f32),
    pub zoom: f32,
    pub selected: bool,
    pub dragging: bool,
    /// `false` in Draw mode: the card stays visible but registers no hitbox,
    /// hover style, grab cursor or press handler, so the pen draws straight
    /// across it without moving or selecting the node.
    pub interactive: bool,
}

pub(super) fn render_node_card(spec: CardSpec, cx: &mut Context<Editor>) -> AnyElement {
    let (x, y, w, h) = spec.screen;
    let z = spec.zoom;
    let vkind = model::visual_kind(spec.node.kind);
    let palette = theme::kind_palette(vkind);
    let (kind_label, kind_color, error) = match spec.outcome {
        Some(Outcome::Done(_)) => ("Complete", d::SUCCESS, None),
        Some(Outcome::Failed(message)) => ("Error", d::DANGER, Some(message.as_str())),
        Some(Outcome::Blocked(message)) => ("Blocked", d::WARNING, Some(message.as_str())),
        None if spec.node.blueprint.as_ref().is_some() => ("LuaJIT", palette.accent, None),
        _ => (spec.node.kind.label(), palette.accent, None),
    };
    let card_h_world = vkind.card_height();
    let mut plan = CardLayout::new(z, card_h_world);
    let radius = (theme::CARD_RADIUS_WORLD * z).max(theme::CARD_RADIUS_MIN);
    let node_id = spec.node.id;
    let tag_family = cx.theme().font_family.clone();

    let (offset_y, blur, opacity) = if spec.dragging {
        (8.0, 22.0, if d::is_dark() { 0.36 } else { 0.18 })
    } else {
        (2.0, 8.0, if d::is_dark() { 0.18 } else { 0.09 })
    };
    let mut shadows = vec![BoxShadow {
        color: theme::alpha(0x000000, opacity),
        offset: point(px(0.0), px(offset_y)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
    }];
    if spec.selected {
        shadows.push(BoxShadow {
            color: theme::alpha(d::ACCENT, 1.0),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
        });
    }

    let resting_border = if spec.selected {
        rgb(d::ACCENT)
    } else {
        rgb(theme::CARD_BORDER)
    };

    let glyph = match spec.node.kind {
        NodeKind::Function => UiIcon::Code,
        NodeKind::System => UiIcon::Box,
        NodeKind::Note => UiIcon::Note,
    };
    let badge = div()
        .flex_none()
        .w(px(plan.badge_w))
        .h(px(plan.badge_h))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(plan.badge_radius))
        .bg(rgb(palette.soft))
        .child(icon(glyph, plan.icon_size, rgb(palette.accent)));

    // Keep the card's world rectangle and jack positions independent of
    // content. Only the amount of detail changes with the camera.
    let detail = z >= theme::DETAIL_ZOOM;
    let has_thumb = spec.image_count > 0;
    let pad = (12. * z).max(6.);
    plan.pad_x = pad;
    let header_h = (33. * z).max(19.);
    let footer_h = (26. * z).max(17.);
    let body_h = card_h_world * z - header_h - footer_h - 2.;
    let text_w = plan.text_width(w, has_thumb && detail);
    let caption = error.unwrap_or(spec.preview);
    let code = detail
        && error.is_none()
        && caption.split(" · ").any(|part| {
            (part.contains('/') && !part.contains(' ') && !part.contains("://"))
                || part.contains(" -> ")
        });
    plan.preview_font = if code {
        (11.3 * z).max(9.)
    } else {
        (12. * z).max(10.)
    };
    plan.preview_line_h = plan.preview_font * 1.30;
    plan.preview_lines = if detail {
        (((body_h - 5. * z) / plan.preview_line_h).floor() as usize).clamp(1, 3)
    } else {
        0
    };
    plan.title_font = (14. * z).max(11.);
    plan.title_line_h = plan.title_font * 1.22;
    plan.title_max_lines = if detail { 1 } else { 2 };
    let title_width = plan.inner_width(w) - plan.badge_w - plan.header_gap;
    let prepared = prepare_card_text(spec.title, caption, &plan, detail, text_w);
    let title_color = rgb(if spec.title_empty {
        d::TERTIARY
    } else {
        d::TEXT
    });
    let title =
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .children(prepared.title_lines.into_iter().map(|line| {
                div()
                    .max_w(px(title_width.max(0.)))
                    .truncate()
                    .text_size(px(plan.title_font))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(plan.title_line_h))
                    .text_color(title_color)
                    .child(line)
            }));
    let header = div()
        .flex_none()
        .w_full()
        .h(px(if detail {
            header_h
        } else {
            (card_h_world * z - footer_h - 2.).max(18.)
        }))
        .pt(px(if detail { 8. * z } else { 0. }))
        .px(px(pad))
        .flex()
        .items_center()
        .gap(px(plan.header_gap))
        .child(badge)
        .child(title);

    let preview_color = if error.is_some() {
        kind_color
    } else if prepared.preview_empty {
        d::TERTIARY
    } else {
        d::SECONDARY
    };
    let mono = cx.theme().mono_font_family.clone();
    let mut body = div()
        .flex_none()
        .w_full()
        .h(px(body_h.max(0.)))
        .flex()
        .items_center()
        .gap(px(plan.thumbnail_gap))
        .px(px(pad))
        .overflow_hidden();
    if detail {
        let lines = if code {
            caption
                .split(" · ")
                .take(plan.preview_lines)
                .map(|s| s.replace(" -> ", " → "))
                .collect()
        } else {
            prepared.preview_lines.unwrap_or_default()
        };
        let content =
            div()
                .flex_none()
                .w(px(text_w))
                .flex()
                .flex_col()
                .children(lines.into_iter().map(|text| {
                    let path = code && text.contains('/') && !text.contains(' ');
                    div()
                        .w(px(text_w))
                        .truncate()
                        .text_size(px(plan.preview_font))
                        .line_height(px(plan.preview_line_h))
                        .text_color(rgb(if path { palette.accent } else { preview_color }))
                        .when(code, |s| s.font_family(mono.clone()))
                        .child(text)
                }));
        body = body.child(content);
        if has_thumb {
            let thumb = plan.thumbnail.min((body_h - 4.).max(1.));
            let tile = div()
                .flex_none()
                .size(px(thumb))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5. * z))
                .border_1()
                .border_color(rgb(d::LINE))
                .bg(rgb(d::SUNKEN));
            body = body.child(match spec.thumbnail {
                Some(image) => tile.child(
                    img(image)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(px(5. * z)),
                ),
                None => tile.child(icon(UiIcon::Image, plan.icon_size, rgb(d::TERTIARY))),
            });
        }
    }

    let tag = plan.image_label(spec.image_count);
    let tag_width = tag.as_ref().map(|text| {
        measured_tag_width(cx, spec.image_count, text, plan.tag_font, &tag_family).ceil() + 1.
    });
    let links = spec.links;
    let (status, tint) = if let Some(bp) = spec.node.blueprint.as_ref() {
        let missing = bp
            .inputs
            .iter()
            .enumerate()
            .filter(|(i, name)| {
                !links.is_wired(*i)
                    && spec
                        .node
                        .input_values
                        .get(*name)
                        .is_none_or(|s| s.trim().is_empty())
            })
            .count();
        if spec.outcome.is_some() {
            (kind_label.to_owned(), kind_color)
        } else if spec.running {
            ("Running…".into(), d::ACCENT_TEXT)
        } else if missing > 0 {
            (format!("{} missing", missing), d::WARNING)
        } else if spec.source.is_some() {
            ("Public feed".into(), d::SECONDARY)
        } else {
            ("Ready".into(), d::SECONDARY)
        }
    } else {
        (links.description(spec.list_items), d::TERTIARY)
    };
    let label = if spec.node.blueprint.is_some() {
        "LuaJIT"
    } else if spec.node.kind == NodeKind::Function {
        "Plan"
    } else {
        spec.node.kind.label()
    };
    let label = match spec.node.links.first() {
        Some(link) if w >= 150. => {
            gpui::SharedString::from(format!("{label} · Link v{}", link.revision))
        }
        _ => gpui::SharedString::from(label),
    };
    let mut footer = div()
        .w_full()
        .flex_none()
        .h(px(footer_h))
        .flex()
        .items_center()
        .border_t_1()
        .border_color(rgb(d::LINE_SUBTLE))
        .px(px(pad))
        .gap(px(6. * z))
        .text_size(px((10.8 * z).max(9.)))
        .line_height(px(footer_h - 1.))
        .child(
            div()
                .flex_none()
                .text_color(rgb(palette.accent))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        );
    if let (Some(tag), Some(width)) = (tag, tag_width) {
        footer = footer.child(
            div()
                .w(px(width))
                .truncate()
                .text_size(px(plan.tag_font))
                .text_color(rgb(d::TERTIARY))
                .child(tag),
        );
    }
    // At minimum zoom the kind and a multi-word status no longer fit
    // side by side. Keep the kind legible and leave details to the inspector.
    if w >= 130. || spec.node.blueprint.is_some() {
        footer = footer.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_color(rgb(tint))
                .child(status),
        );
    }

    let selected = spec.selected;
    let mut card = div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(radius))
        .bg(rgb(d::NODE))
        .border_1()
        .border_color(resting_border)
        .shadow(shadows)
        .child(header)
        .when(detail, |s| s.child(body))
        .child(footer);

    if let Some(bp) = spec.node.blueprint.as_ref() {
        let row_h = d::card::PIN_ROW * z;
        let mut pins = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(d::LINE_SUBTLE));
        for i in 0..d::card::pin_rows(bp) {
            let label = |names: &[String], is_output: bool| {
                let cell = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4. * z))
                    .text_size(px((11.2 * z).max(8.)))
                    .when(is_output, |row| row.justify_end());
                let Some(name) = names.get(i) else {
                    return cell;
                };
                let live = spec.previews.and_then(|p| {
                    if is_output {
                        p.outputs.get(name)
                    } else {
                        p.inputs.get(name)
                    }
                });
                let wired = !is_output && links.is_wired(i);
                let (value, color) = if !is_output && !wired && spec.source.is_some() {
                    ("Live".to_owned(), d::FUNCTION)
                } else if let Some(value) = live {
                    (value.clone(), d::SUCCESS)
                } else if is_output {
                    ("—".into(), d::TERTIARY)
                } else if wired {
                    ("Linked".into(), d::FUNCTION)
                } else if let Some(raw) = spec
                    .node
                    .input_values
                    .get(name)
                    .filter(|s| !s.trim().is_empty())
                {
                    (model::bounded_inline_prefix(raw, 14, 56, true), d::TEXT)
                } else {
                    ("Empty".into(), d::WARNING)
                };
                let key = div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(d::SECONDARY))
                    .child(name.clone());
                let chip = div()
                    .flex_none()
                    .max_w(px(51. * z))
                    .rounded(px(4. * z))
                    .px(px(4. * z))
                    .bg(rgb(d::SUNKEN))
                    .text_color(rgb(color))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px((18. * z).max(10.)))
                    .truncate()
                    .child(value);
                if z < 0.58 {
                    cell.child(key)
                } else if is_output {
                    cell.child(chip).child(key)
                } else {
                    cell.child(key).child(chip)
                }
            };
            pins = pins.child(
                div()
                    .w_full()
                    .h(px(row_h))
                    .px(px(pad))
                    .flex()
                    .items_center()
                    .gap(px(4. * z))
                    .child(label(&bp.inputs, false))
                    .child(div().w(px(1.)).h(px(row_h)).bg(rgb(d::LINE_SUBTLE)))
                    .child(label(&bp.outputs, true)),
            );
        }
        card = card.child(pins);
    }
    if spec.interactive {
        let summary = match error {
            Some(message) => model::bounded_inline_prefix(message, 220, 880, true),
            None => spec.hover.to_owned(),
        };
        card.id(("node-card", spec.index))
            .when(!summary.is_empty() && !spec.dragging, |s| {
                s.tooltip(super::tip(summary))
            })
            .when(spec.dragging, |c| c.cursor_grabbing())
            .when(!spec.dragging, |c| c.cursor_grab())
            .hover(move |style| {
                if selected {
                    style
                } else {
                    style.border_color(rgb(theme::CARD_BORDER_HOVER))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev, window, cx| {
                    cx.stop_propagation();
                    this.begin_node_press(node_id, ev, window, cx);
                }),
            )
            .into_any_element()
    } else {
        card.into_any_element()
    }
}

/// Visual state flags for one port.
#[derive(Clone, Copy, Default)]
pub(super) struct PortFlags {
    pub hovered: bool,
    pub source: bool,
    pub ready: bool,
    pub invalid: bool,
    pub dimmed: bool,
}

pub(super) struct PortSpec {
    pub pin: usize,
    pub named: bool,
    pub index: usize,
    pub node_id: NodeId,
    pub side: PortSide,
    /// Canvas-local screen position of the jack centre.
    pub center: (f32, f32),
    pub canvas_bounds: super::CanvasBounds,
    pub zoom: f32,
    pub accent: u32,
    pub flags: PortFlags,
    /// `false` in Draw mode: ports stay visible but take no pointer hits.
    pub interactive: bool,
}

/// Contact diameter for a port whose visual outer diameter is `base_vis * 2`.
/// At 1x zoom this yields exactly the shared 5px output / 4px input diameter.
fn port_contact_diameter(base_vis: f32, nominal_diameter: f32) -> f32 {
    base_vis * 2.0 * (nominal_diameter / theme::PORT_DIAMETER)
}

/// A disc is symmetric around either a physical pixel center or a pixel
/// boundary. Choose the nearer one once for the entire port, so rasterizing
/// opposite sides gives them equal coverage even at fractional display scales.
fn port_center_axis(position: f32, scale: f32) -> f32 {
    let half_pixels = scale * 2.0;
    (position * half_pixels).round() / half_pixels
}

pub(super) fn render_port(spec: PortSpec, cx: &mut Context<Editor>) -> AnyElement {
    let z = spec.zoom;
    // 13px visual diameter at 1x (with the existing low-zoom floor).
    let base_vis = port_visual_radius(z);
    let highlighted =
        spec.flags.hovered || spec.flags.source || spec.flags.ready || spec.flags.invalid;
    // Hit target keeps the previous geometry; visuals no longer balloon on
    // hover because state is carried by ring weight/colour and the halo.
    let hit = port_hit_radius(z).max(base_vis * 1.22 + 6.0);
    let hit = if spec.named {
        hit.min(d::card::PIN_ROW * z * 0.5)
    } else {
        hit
    };
    let (cx_pos, cy_pos) = spec.center;
    let danger = spec.flags.invalid;
    let is_input = spec.side == PortSide::Input;
    let node_id = spec.node_id;
    let side = spec.side;
    let id_name = match side {
        PortSide::Input => "port-in",
        PortSide::Output => "port-out",
    };

    let ring_w = if highlighted {
        theme::PORT_ACTIVE_RING_W
    } else {
        theme::PORT_RING_W
    };
    let ring_color = if danger {
        d::DANGER
    } else if highlighted {
        d::ACCENT
    } else {
        spec.accent
    };

    // Centre contact: outputs carry a 5px kind-coloured pin, inputs a 4px
    // graph-coloured socket; a wired source shows a 4px primary pin and an
    // invalid target a danger centre. Diameters are shared with the capture
    // rasterizer through design.rs and scale with the visual jack.
    let centre_diameter = if is_input || spec.flags.source || danger {
        theme::PORT_INPUT_DIAMETER
    } else {
        theme::PORT_OUTPUT_DIAMETER
    };
    let centre_d = port_contact_diameter(base_vis, centre_diameter);
    let contact_color = if danger {
        d::DANGER
    } else if is_input {
        d::GRAPH
    } else if spec.flags.source {
        d::TEXT
    } else {
        spec.accent
    };
    // Use the same unrounded canvas origin and endpoint as the wire. Flex
    // layout snaps each child independently, which can move the 1.5px ring
    // and its inset by a whole pixel relative to each other at fractional zoom.
    let halo = !danger && (spec.flags.hovered || spec.flags.ready);
    let jack = gpui::canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let Some(bounds) = spec.canvas_bounds.get() else {
                return;
            };
            let scale = window.scale_factor();
            let x = port_center_axis(f32::from(bounds.origin.x) + cx_pos, scale);
            let y = port_center_axis(f32::from(bounds.origin.y) + cy_pos, scale);
            if halo {
                super::canvas::paint_dot(
                    x,
                    y,
                    base_vis + theme::PORT_HALO,
                    theme::alpha(d::ACCENT, 0.20),
                    window,
                );
            }
            window.paint_quad(gpui::quad(
                gpui::Bounds::new(
                    point(px(x - base_vis), px(y - base_vis)),
                    gpui::size(px(base_vis * 2.), px(base_vis * 2.)),
                ),
                px(base_vis),
                rgb(d::NODE),
                px(ring_w),
                rgb(ring_color),
                gpui::BorderStyle::Solid,
            ));
            super::canvas::paint_dot(x, y, centre_d * 0.5, rgb(contact_color).into(), window);
        },
    )
    .size_full();

    // Keep the pointer target independent of the painted diameter.
    let port = div()
        .absolute()
        .left(px(cx_pos - hit))
        .top(px(cy_pos - hit))
        .size(px(hit * 2.0))
        .rounded_full()
        .when(spec.flags.dimmed, |d| d.opacity(0.5))
        .child(jack);
    if spec.interactive {
        port.id((id_name, spec.index))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus_handle);
                    match side {
                        PortSide::Input => {
                            this.connect_input(node_id, spec.pin, ev.position, window, cx)
                        }
                        PortSide::Output => {
                            this.on_output_port_pressed(node_id, spec.pin, ev, window, cx)
                        }
                    }
                }),
            )
            .into_any_element()
    } else {
        port.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::geometry::{FUNCTION_H, NOTE_H, SYSTEM_H};

    const HEIGHTS: [f32; 3] = [FUNCTION_H, SYSTEM_H, NOTE_H];

    fn stack_used(plan: &CardLayout) -> f32 {
        let mut used = plan.title_line_h * plan.title_max_lines as f32;
        if plan.preview_lines > 0 {
            used += plan.gap + plan.preview_lines as f32 * plan.preview_line_h;
        }
        used
    }

    fn available(z: f32, h_world: f32) -> f32 {
        let plan = CardLayout::new(z, h_world);
        h_world * z - 2.0 - plan.header_h - plan.pad_top - plan.pad_bottom
    }

    #[test]
    fn header_columns_never_overlap_or_overflow() {
        for inner_w in [40.0_f32, 80.0, 140.0, 300.0] {
            for badge_w in [18.0_f32, 36.0] {
                for gap in [4.0_f32, 10.8] {
                    for tag in [None, Some(0.0), Some(28.0), Some(80.0), Some(500.0)] {
                        let (kind_w, tag_w) = header_columns(inner_w, badge_w, gap, tag);
                        let children = 1 + usize::from(kind_w > 0.0) + usize::from(tag_w > 0.0);
                        let used =
                            badge_w + kind_w + tag_w + gap * (children.saturating_sub(1)) as f32;
                        assert!(
                            used <= inner_w + 0.01,
                            "header columns {kind_w}+{tag_w} with badge {badge_w} exceed {inner_w}"
                        );
                    }
                }
            }
        }
        assert_eq!(header_columns(120.0, 20.0, 4.0, None), (96.0, 0.0));
        let (kind_w, tag_w) = header_columns(120.0, 20.0, 4.0, Some(30.0));
        assert_eq!(tag_w, 30.0);
        assert_eq!(kind_w + tag_w + 20.0 + 8.0, 120.0);
    }

    #[test]
    fn port_pixel_alignment_stays_within_a_quarter_device_pixel_of_the_wire() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 3.] {
            for pos in [-12.25, 0., 0.49, 89.82, 522.05, 1148.29] {
                let center = port_center_axis(pos, scale) * scale;
                assert!((center - pos * scale).abs() <= 0.2501);
                assert!((center * 2. - (center * 2.).round()).abs() < 0.001);
            }
        }
    }

    #[test]
    fn port_contacts_match_design_diameters_and_keep_a_ring_gap() {
        let base = port_visual_radius(1.0);
        assert_eq!(base * 2.0, d::GRAPH_PORT_DIAMETER);
        assert_eq!(
            port_visual_radius(0.4),
            d::GRAPH_PORT_MIN_RADIUS,
            "overview min port radius must match shared design constant"
        );
        assert_eq!(
            port_contact_diameter(base, theme::PORT_OUTPUT_DIAMETER),
            d::GRAPH_PORT_OUTPUT_DIAMETER
        );
        assert_eq!(
            port_contact_diameter(base, theme::PORT_INPUT_DIAMETER),
            d::GRAPH_PORT_INPUT_DIAMETER
        );
        for z in [0.4_f32, 0.65, 0.9, 1.0, 1.8] {
            let vis = port_visual_radius(z);
            let inner_diameter = (vis - theme::PORT_RING_W).max(1.0) * 2.0;
            for nominal in [theme::PORT_OUTPUT_DIAMETER, theme::PORT_INPUT_DIAMETER] {
                let contact_d = port_contact_diameter(vis, nominal);
                assert!(
                    inner_diameter > contact_d + 0.5,
                    "zoom {z}: contact {contact_d} must leave a visible gap inside {inner_diameter}"
                );
            }
        }
    }

    #[test]
    fn overview_repaints_prepare_no_preview_and_bound_title() {
        let huge_title = "W".repeat(8 * 1024);
        let huge_preview = "word ".repeat(200_000);
        for h_world in HEIGHTS {
            for z in [0.4_f32, 0.5, 0.71] {
                let plan = CardLayout::new(z, h_world);
                assert_eq!(plan.preview_lines, 0);
                reset_card_preview_prep_calls();
                model::reset_card_text_work();
                let prepared = prepare_card_text(&huge_title, &huge_preview, &plan, false, 300.0);
                assert!(prepared.preview_lines.is_none());
                assert_eq!(
                    card_preview_prep_calls(),
                    0,
                    "zoom {z} must not read preview"
                );
                let (inline_work, preview_work) = model::card_text_work();
                assert_eq!(preview_work, 0, "zoom {z}: preview body was scanned");
                assert!(
                    inline_work <= model::CARD_TITLE_MAX_CHARS * 2 + 4,
                    "zoom {z}: title scanned {inline_work} chars"
                );
                assert!(!prepared.title_lines.is_empty());
                for line in &prepared.title_lines {
                    assert!(line.chars().count() <= model::CARD_TITLE_MAX_CHARS);
                }
            }
        }
    }

    #[test]
    fn detailed_repaints_keep_prepared_text_bounded_and_repeatable() {
        let huge_title = "W".repeat(8 * 1024);
        let mut preview = String::from("First line · Second line ");
        preview.push_str(&"word ".repeat(200_000));
        for z in [0.72_f32, 0.88, 1.8] {
            for h_world in HEIGHTS {
                let plan = CardLayout::new(z, h_world);
                assert!(plan.preview_lines > 0, "zoom {z} kind height {h_world}");
                reset_card_preview_prep_calls();
                let mut first = None;
                for repaint in 0..20 {
                    model::reset_card_text_work();
                    let prepared = prepare_card_text(&huge_title, &preview, &plan, true, 300.0);
                    let (inline_work, preview_work) = model::card_text_work();
                    assert!(
                        inline_work <= 128 + model::CARD_PREVIEW_MAX_CHARS + 2,
                        "zoom {z} repaint {repaint}: detailed text scanned {inline_work}"
                    );
                    assert!(
                        preview_work <= model::CARD_PREVIEW_MAX_CHARS * 2,
                        "zoom {z} repaint {repaint}: preview scanned {preview_work}"
                    );
                    assert_eq!(prepared.title_lines.len(), 1);
                    assert!(prepared.title_lines[0].starts_with("WWW"));
                    assert!(prepared.title_lines[0].ends_with('…'));
                    assert!(prepared.title_lines[0].chars().count() <= model::CARD_TITLE_MAX_CHARS);
                    assert!(!prepared.preview_empty);
                    let lines = prepared
                        .preview_lines
                        .clone()
                        .expect("preview visible in detail");
                    assert!(lines.len() <= plan.preview_lines);
                    assert!(lines[0].starts_with("First line"), "{lines:?}");
                    for line in &lines {
                        assert!(line.chars().count() <= model::CARD_PREVIEW_MAX_CHARS);
                    }
                    let snapshot = (prepared.title_lines, lines, prepared.preview_empty);
                    if let Some(previous) = &first {
                        assert_eq!(previous, &snapshot, "zoom {z} repaint {repaint} drifted");
                    } else {
                        first = Some(snapshot);
                    }
                }
                assert_eq!(card_preview_prep_calls(), 20, "zoom {z}");
            }
        }
    }

    #[test]
    fn image_tag_width_cache_reuses_per_token_and_zoom_and_stays_bounded() {
        let family = gpui::SharedString::new_static("Mono");
        let mut cache = ImageTagWidthCache::default();
        let mut calls = 0usize;
        let key = ImageTagKey::new(1, family.clone(), 10.5, 1);
        for _ in 0..100 {
            let width = cache.get_or_measure(key.clone(), || {
                calls += 1;
                33.0
            });
            assert_eq!(width, 33.0);
        }
        assert_eq!(calls, 1, "same token/zoom/font must be measured once");

        let other_zoom = ImageTagKey::new(1, family.clone(), 11.0, 1);
        let _ = cache.get_or_measure(other_zoom, || {
            calls += 1;
            34.0
        });
        let other_count = ImageTagKey::new(1, family.clone(), 10.5, 12);
        let _ = cache.get_or_measure(other_count, || {
            calls += 1;
            51.0
        });
        let other_family = ImageTagKey::new(1, gpui::SharedString::new_static("Mono2"), 10.5, 1);
        let _ = cache.get_or_measure(other_family, || {
            calls += 1;
            36.0
        });
        assert_eq!(calls, 4);

        for i in 0..(MAX_IMAGE_TAG_CACHE * 2) {
            let key = ImageTagKey::new(2, family.clone(), 10.5 + i as f32, 1);
            let _ = cache.get_or_measure(key, || {
                calls += 1;
                30.0
            });
        }
        assert!(cache.entries.len() <= MAX_IMAGE_TAG_CACHE);
        let before = calls;
        let _ = cache.get_or_measure(
            ImageTagKey::new(
                2,
                family.clone(),
                10.5 + (MAX_IMAGE_TAG_CACHE * 2 - 1) as f32,
                1,
            ),
            || {
                calls += 1;
                30.0
            },
        );
        assert_eq!(calls, before, "newest entry remains cached");
    }

    #[test]
    fn text_plan_never_overflows_any_kind_at_any_zoom() {
        for step in 40..=180 {
            let z = step as f32 / 100.0;
            for h_world in HEIGHTS {
                let plan = CardLayout::new(z, h_world);
                let used = stack_used(&plan);
                let avail = available(z, h_world);
                assert!(
                    used <= avail + 0.5,
                    "zoom {z:.2} height {h_world}: text stack {used:.2} exceeds {avail:.2} ({plan:?})"
                );
                assert!(plan.thumbnail <= avail, "zoom {z}: thumbnail clips");
                assert!(plan.title_max_lines >= 1, "title always visible");
                assert!(plan.title_font >= d::GRAPH_TITLE_MIN - f32::EPSILON);
                if plan.preview_lines > 0 {
                    assert!(plan.preview_font >= d::GRAPH_PREVIEW_MIN - f32::EPSILON);
                }
            }
        }
    }

    #[test]
    fn image_counts_share_a_row_with_the_kind_at_detail_zoom() {
        for h_world in HEIGHTS {
            let below = CardLayout::new(0.719, h_world);
            assert_eq!(below.preview_lines, 0);
            assert!(!below.show_image_count);
            let detail = CardLayout::new(0.72, h_world);
            assert!(detail.preview_lines >= 1, "preview visible at 0.72");
            assert!(!detail.show_image_count, "image count hidden below 0.88");
            let near = CardLayout::new(0.879, h_world);
            assert!(!near.show_image_count);
            let meta = CardLayout::new(0.88, h_world);
            assert!(meta.show_image_count, "image count visible at 0.88");
            assert!(near.image_label(1).is_none());
            assert!(meta.image_label(0).is_none());
            assert_eq!(meta.image_label(1).as_deref(), Some("1 image"));
            assert_eq!(meta.image_label(3).as_deref(), Some("3 images"));
            assert_eq!(meta.title_max_lines, 1);
        }
    }

    #[test]
    fn system_card_keeps_title_and_two_preview_lines_at_one_and_point_eight_eight() {
        for z in [0.88_f32, 1.0, 1.8] {
            let plan = CardLayout::new(z, SYSTEM_H);
            assert_eq!(plan.title_max_lines, 1);
            assert_eq!(plan.preview_lines, 2, "zoom {z}: {plan:?}");
            assert!(plan.show_image_count, "zoom {z}");
            assert!(stack_used(&plan) <= available(z, SYSTEM_H) + 0.01);
        }
        // Function and Note have room to spare at the same zoom levels.
        for z in [0.88_f32, 1.0, 1.8] {
            for h_world in [FUNCTION_H, NOTE_H] {
                let plan = CardLayout::new(z, h_world);
                assert_eq!(plan.preview_lines, 2);
                assert!(plan.show_image_count);
            }
        }
    }

    #[test]
    fn overview_titles_never_pretend_to_fit_two_lines_in_a_short_card() {
        let plan = CardLayout::new(0.4, FUNCTION_H);
        assert_eq!(plan.title_max_lines, 1);
        assert_eq!(plan.preview_lines, 0);
        assert!(!plan.show_image_count);
        let plan = CardLayout::new(0.5, FUNCTION_H);
        assert_eq!(plan.title_max_lines, 2);
    }
}
