//! Screen-space node layout shared by the GPUI editor and graph captures.
//! The rasterizer scales these measurements by its output pixels per screen
//! pixel, keeping the same detail level as the live viewport.

use super::*;

pub const PREVIEW_PLACEHOLDER: &str = "No description yet";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardLayout {
    pub header_h: f32,
    pub header_gap: f32,
    pub badge_w: f32,
    pub badge_h: f32,
    pub badge_radius: f32,
    pub icon_size: f32,
    pub kind_font: f32,
    pub tag_font: f32,
    pub show_image_count: bool,
    pub pad_x: f32,
    pub pad_top: f32,
    pub pad_bottom: f32,
    pub thumbnail: f32,
    pub thumbnail_gap: f32,
    pub title_font: f32,
    pub title_line_h: f32,
    pub title_max_lines: usize,
    pub preview_lines: usize,
    pub preview_font: f32,
    pub preview_line_h: f32,
    pub gap: f32,
}

impl CardLayout {
    pub fn new(z: f32, card_height_world: f32) -> Self {
        let detail = z >= GRAPH_DETAIL_ZOOM;
        // Align the content near the vertical centre on the taller cards.
        // At overview zoom, reserve that extra room for a second title line.
        let breathing_room = if detail {
            (card_height_world - 108.0).max(0.0) * 0.4
        } else {
            0.0
        };
        let header_h = ((30.0 + breathing_room) * z).max(19.0);
        let pad_top = (9.0 * z).max(3.5);
        let pad_bottom = (8.0 * z).max(3.0);
        let available = card_height_world * z - 2.0 - header_h - pad_top - pad_bottom;
        let title_font = (GRAPH_TITLE_WORLD * z).max(GRAPH_TITLE_MIN);
        let title_line_h = title_font * GRAPH_TITLE_LINE;
        let preview_font = (GRAPH_PREVIEW_WORLD * z).max(GRAPH_PREVIEW_MIN);
        let preview_line_h = preview_font * GRAPH_PREVIEW_LINE;
        let gap = (5.0 * z).max(3.0);
        let remaining = available - title_line_h - gap;

        Self {
            header_h,
            header_gap: (7.0 * z).max(4.0),
            badge_w: (GRAPH_BADGE_W_WORLD * z).max(GRAPH_BADGE_W_MIN),
            badge_h: (GRAPH_BADGE_H_WORLD * z).max(GRAPH_BADGE_H_MIN),
            badge_radius: (6.0 * z).max(4.0),
            icon_size: (15.0 * z).max(12.0),
            kind_font: (GRAPH_KIND_WORD_WORLD * z).max(GRAPH_KIND_WORD_MIN),
            tag_font: (GRAPH_IMAGE_TAG_WORLD * z).max(GRAPH_IMAGE_TAG_MIN),
            show_image_count: z >= GRAPH_META_ZOOM,
            pad_x: (14.0 * z).max(7.0),
            pad_top,
            pad_bottom,
            // Keep the entire image visible on short cards at minimum zoom.
            thumbnail: (46.0 * z).max(30.0).min(available.max(0.0)),
            thumbnail_gap: (10.0 * z).max(5.0),
            title_font,
            title_line_h,
            title_max_lines: if !detail && available >= 2.0 * title_line_h {
                2
            } else {
                1
            },
            preview_lines: if detail {
                ((remaining / preview_line_h).floor() as usize).min(2)
            } else {
                0
            },
            preview_font,
            preview_line_h,
            gap,
        }
    }

    /// Width inside both one-pixel borders and the shared horizontal padding.
    pub fn inner_width(&self, width: f32) -> f32 {
        (width - 2.0 - 2.0 * self.pad_x).max(0.0)
    }

    pub fn text_width(&self, width: f32, has_image: bool) -> f32 {
        let available = self.inner_width(width);
        if has_image {
            (available - self.thumbnail - self.thumbnail_gap).max(0.0)
        } else {
            available
        }
    }

    pub fn image_label(&self, count: usize) -> Option<String> {
        match count {
            0 => None,
            _ if !self.show_image_count => None,
            1 => Some("1 image".into()),
            count => Some(format!("{count} images")),
        }
    }
}

/// Give the image count its measured width, then fit the kind label in the
/// remaining space. Both the editor and the rasterizer clip to these columns.
pub fn header_columns(
    inner_w: f32,
    badge_w: f32,
    gap: f32,
    tag_measured: Option<f32>,
) -> (f32, f32) {
    let after_badge = (inner_w - badge_w - gap).max(0.0);
    match tag_measured {
        None => (after_badge, 0.0),
        Some(measured) => {
            let tag_w = measured.clamp(0.0, after_badge);
            if tag_w + gap < after_badge {
                (after_badge - tag_w - gap, tag_w)
            } else {
                (0.0, after_badge)
            }
        }
    }
}

/// Custom cards keep the ordinary Function body and append one row per
/// opposing pair of pins. Both the canvas and PNG renderer use these offsets.
pub use crate::graph::NODE_W;
pub const PIN_ROW: f32 = 30.;
pub const FUNCTION_BODY: f32 = 118.;
pub fn pin_rows(blueprint: &crate::graph::Blueprint) -> usize {
    blueprint.inputs.len().max(blueprint.outputs.len())
}
pub fn pin_y(index: usize) -> f32 {
    FUNCTION_BODY + (index as f32 + 0.5) * PIN_ROW
}
pub fn pin_index(names: &[String], name: Option<&str>) -> usize {
    names
        .iter()
        .position(|n| Some(n.as_str()) == name)
        .unwrap_or(0)
}
