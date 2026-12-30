//! Editor palette derived from the shared [`looseleaf::design`] tokens.
//!
//! Card typography and spacing are shared with the capture renderer through
//! `looseleaf::design::card`.

use gpui::Hsla;

use looseleaf::design::{self as d, rgb};

use crate::editor::geometry::VisualKind;

/// Resting node-card border (one step above `design::LINE` for card edge
/// definition on the graph ground).
pub const CARD_BORDER: u32 = d::GRAPH_CARD_BORDER;
/// Hovered node-card border. Chosen for > 3:1 contrast against `design::NODE`.
pub const CARD_BORDER_HOVER: u32 = d::GRAPH_CARD_BORDER_HOVER;

/// Node-card corner radius in world units, with a small screen-pixel floor.
pub const CARD_RADIUS_WORLD: f32 = d::GRAPH_CARD_RADIUS_WORLD;
pub const CARD_RADIUS_MIN: f32 = d::GRAPH_CARD_RADIUS_MIN;

/// Preview threshold.
pub const DETAIL_ZOOM: f32 = d::GRAPH_DETAIL_ZOOM;

/// Wire styling in screen pixels.
pub const WIRE_REST_W: f32 = d::GRAPH_WIRE_REST_W;
pub const WIRE_REST_ALPHA: f32 = d::GRAPH_WIRE_REST_ALPHA;
pub const WIRE_HOVER_W: f32 = d::GRAPH_WIRE_HOVER_W;
pub const WIRE_SELECTED_W: f32 = d::GRAPH_WIRE_SELECTED_W;
pub const WIRE_REST_CHEVRON: f32 = d::GRAPH_WIRE_REST_CHEVRON;
pub const WIRE_SELECTED_CHEVRON: f32 = d::GRAPH_WIRE_SELECTED_CHEVRON;
pub const WIRE_TERMINAL_RADIUS: f32 = d::GRAPH_WIRE_TERMINAL_RADIUS;

/// Port styling (screen pixels at 1x zoom): 13px outer diameter, 1.5px ring,
/// 5px output / 4px input contact diameter, 2px active ring and a 4px halo.
pub const PORT_DIAMETER: f32 = d::GRAPH_PORT_DIAMETER;
pub const PORT_RING_W: f32 = d::GRAPH_PORT_RING;
pub const PORT_ACTIVE_RING_W: f32 = d::GRAPH_PORT_ACTIVE_RING;
pub const PORT_HALO: f32 = d::GRAPH_PORT_HALO;
pub const PORT_OUTPUT_DIAMETER: f32 = d::GRAPH_PORT_OUTPUT_DIAMETER;
pub const PORT_INPUT_DIAMETER: f32 = d::GRAPH_PORT_INPUT_DIAMETER;

/// Translucent version of a hex colour.
pub fn alpha(hex: u32, a: f32) -> Hsla {
    Hsla::from(rgb(hex)).opacity(a)
}

#[derive(Clone, Copy, Debug)]
pub struct KindPalette {
    /// Kind marker / wire / port colour (Function blue, System jade, Note sand).
    pub accent: u32,
    /// Soft kind band/badge surface.
    pub soft: u32,
}

pub fn kind_palette(kind: VisualKind) -> KindPalette {
    let (accent, soft) = match kind {
        VisualKind::Function => (d::FUNCTION, d::FUNCTION_SOFT),
        VisualKind::System => (d::SYSTEM, d::SYSTEM_SOFT),
        VisualKind::Note => (d::NOTE, d::NOTE_SOFT),
    };
    KindPalette { accent, soft }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_accents_follow_shared_design_tokens() {
        assert_eq!(kind_palette(VisualKind::Function).accent, d::FUNCTION);
        assert_eq!(kind_palette(VisualKind::System).accent, d::SYSTEM);
        assert_eq!(kind_palette(VisualKind::Note).accent, d::NOTE);
        assert_eq!(kind_palette(VisualKind::Function).soft, d::FUNCTION_SOFT);
        assert_eq!(kind_palette(VisualKind::System).soft, d::SYSTEM_SOFT);
        assert_eq!(kind_palette(VisualKind::Note).soft, d::NOTE_SOFT);
    }

    #[test]
    fn card_hover_border_is_visible_on_node_surface() {
        let ratio = d::contrast_ratio(CARD_BORDER_HOVER, d::NODE);
        assert!(
            ratio > 3.0,
            "hover border {CARD_BORDER_HOVER:#08X} on NODE must exceed 3:1, got {ratio:.2}:1"
        );
        assert!(
            d::contrast_ratio(CARD_BORDER, d::NODE) < ratio,
            "hover border must be a visible step above resting border"
        );
    }

    #[test]
    fn graph_paint_constants_are_shared_with_design() {
        assert_eq!(CARD_BORDER, d::GRAPH_CARD_BORDER);
        assert_eq!(CARD_BORDER_HOVER, d::GRAPH_CARD_BORDER_HOVER);
        assert_eq!(DETAIL_ZOOM, d::GRAPH_DETAIL_ZOOM);
        assert_eq!(PORT_DIAMETER, d::GRAPH_PORT_DIAMETER);
        assert_eq!(PORT_OUTPUT_DIAMETER, 5.0);
        assert_eq!(PORT_INPUT_DIAMETER, 4.0);
        assert_eq!(WIRE_REST_ALPHA, d::GRAPH_WIRE_REST_ALPHA);
    }
}
