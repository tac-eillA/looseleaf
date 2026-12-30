//! Shared design tokens for native controls, canvas painting and captures.
//! Surfaces stay neutral so selection, node types and warnings remain distinct.

pub mod card;

use crate::graph::NodeKind;

use std::sync::atomic::{AtomicBool, Ordering};

// GPUI renders on the main thread. Capture workers take one snapshot per image.
static DARK: AtomicBool = AtomicBool::new(true);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

/// Resolve a UI token for painting. Literal artwork always uses gpui::rgb.
pub fn rgb(token: u32) -> gpui::Rgba {
    gpui::rgb(resolve_for(token, is_dark()))
}

// Tokens retain their dark RGB values so they also work in headless renderers.
// Keep them distinct to allow each role to vary independently in light mode.
macro_rules! palette {
    ($($role:ident: $dark:literal, $light:literal;)*) => {
        $(pub const $role: u32 = $dark;)*

        pub(crate) fn resolve_for(token: u32, dark: bool) -> u32 {
            if dark {
                return token;
            }
            match token {
                $($role => $light,)*
                _ => token,
            }
        }
    };
}

palette! {
    // Surfaces                dark      light
    ROOT:                      0x121212, 0xEDEDED;
    SHELL:                     0x1B1B1B, 0xFAFAFA;
    PANEL:                     0x202020, 0xFFFFFF;
    RAISED:                    0x2B2B2B, 0xF2F2F2;
    HOVER:                     0x323232, 0xECECEC;
    SELECTED:                  0x393939, 0xE2E2E2;
    SELECTED_PRESSED:          0x303030, 0xDADADA;
    SECONDARY_PRESSED:         0x232323, 0xE0E0E0;
    SUNKEN:                    0x161616, 0xF4F4F4;
    GRAPH:                     0x181818, 0xF8F8F8;
    OVERLAY:                   0x262626, 0xFFFFFF;
    NODE:                      0x252525, 0xFFFFFF;
    USER_BUBBLE:               0x313131, 0xEDEDED;
    LINE_SUBTLE:               0x353535, 0xE5E5E5;
    LINE:                      0x474747, 0xD3D3D3;
    LINE_STRONG:               0x929292, 0x777777;
    GRAPH_CARD_BORDER:         0x515151, 0xC8C8C8;
    GRAPH_CARD_BORDER_HOVER:   0x898989, 0x808080;

    // Typography and controls
    TEXT:                      0xF4F4F4, 0x181818;
    SECONDARY:                 0xCDCDCD, 0x414141;
    TERTIARY:                  0xB1B1B1, 0x575757;
    PLACEHOLDER:               0x989898, 0x696969;
    DISABLED:                  0xADADAD, 0x555555;
    DISABLED_FILL:             0x292929, 0xEFEFEF;
    DISABLED_BORDER:           0x3C3C3C, 0xDDDDDD;
    ACCENT:                    0xE8E8E8, 0x222222;
    ACCENT_HOVER:              0xFFFFFF, 0x000000;
    ACCENT_PRESSED:            0xD1D1D1, 0x383838;
    ACCENT_FILL:               0xEEEEEE, 0x252525;
    ACCENT_FILL_HOVER:         0xFCFCFC, 0x3B3B3B;
    ACCENT_FILL_PRESSED:       0xC8C8C8, 0x101010;
    ON_ACCENT:                 0x151515, 0xFFFFFF;
    ACCENT_TEXT:               0xF8F8F8, 0x111111;
    ACCENT_BORDER:             0x9B9B9B, 0x6B6B6B;
    FOCUS:                     0xDFDFDF, 0x333333;

    // Status and graph semantics remain distinct on a neutral canvas.
    SUCCESS:                   0x80DABB, 0x136245;
    SUCCESS_SOFT:              0x20342D, 0xE4F3EC;
    WARNING:                   0xF4C486, 0x784708;
    WARNING_SOFT:              0x362C22, 0xFCF0D9;
    DANGER:                    0xFF99A7, 0xA12132;
    DANGER_SOFT:               0x40262C, 0xFCE7EB;
    DANGER_FILL:               0xB64152, 0xB03545;
    DANGER_FILL_HOVER:         0xBC4354, 0xBB3749;
    DANGER_FILL_PRESSED:       0x9B3444, 0x901C30;
    DANGER_OUTLINE_PRESSED:    0x301C22, 0xF8D8DD;
    ON_DANGER:                 0xFFF2F3, 0xFFFFFF;
    FUNCTION:                  0x98C3F1, 0x1C528A;
    FUNCTION_SOFT:             0x263747, 0xE3EFFA;
    SYSTEM:                    0x7ADABE, 0x126347;
    SYSTEM_SOFT:               0x213E37, 0xDDF1EA;
    NOTE:                      0xF6C18B, 0x794611;
    NOTE_SOFT:                 0x473627, 0xFAEEDC;
}

pub const ACCENT_SOFT: u32 = SELECTED;

// ---------------------------------------------------------------------------
// Ink swatches (Draw palette)
// ---------------------------------------------------------------------------

/// A literal mid-gray stays visible on either canvas, including after a theme switch.
pub const INK_GRAPHITE: u32 = 0x7B7B7B;
/// Jade ink swatch.
pub const INK_JADE: u32 = 0x148971;
/// Blue ink swatch.
pub const INK_BLUE: u32 = 0x2F7AD0;
/// Amber ink swatch.
pub const INK_AMBER: u32 = 0xAD6A05;
/// Rose ink swatch.
pub const INK_ROSE: u32 = 0xCB4D65;

/// Draw swatches in canonical order: `(rgb, label)`.
pub const INK_SWATCHES: [(u32, &str); 5] = [
    (INK_GRAPHITE, "Graphite"),
    (INK_JADE, "Jade"),
    (INK_BLUE, "Blue"),
    (INK_AMBER, "Amber"),
    (INK_ROSE, "Rose"),
];

// ---------------------------------------------------------------------------
// Type, space, radii, geometry
// ---------------------------------------------------------------------------

/// Compact layouts engage below this client width.
pub const COMPACT_WIDTH: f32 = 1120.;
/// The sidebar can be opened temporarily below this width.
pub const SIDEBAR_BREAKPOINT: f32 = 800.;
pub const HEADER_HEIGHT: f32 = 56.;
pub const MIN_HEIGHT: f32 = 420.;
/// Minimum supported client width.
pub const MIN_WIDTH: f32 = 520.0;

/// Base UI body size (13/20).
pub const FONT_BODY: f32 = 13.;
/// Secondary UI size (12/18).
pub const FONT_SECONDARY: f32 = 12.;
/// Label/button/tab/chip size (11–12/16).
pub const FONT_LABEL: f32 = 11.5;
/// Smallest informative text (mono overlines, readouts).
pub const FONT_MIN: f32 = 11.;

/// 4px spacing step.
pub const SPACE_1: f32 = 4.;
/// 6px spacing step.
pub const SPACE_1_5: f32 = 6.;
/// 8px spacing step.
pub const SPACE_2: f32 = 8.;
/// 12px spacing step.
pub const SPACE_3: f32 = 12.;
/// 16px spacing step.
pub const SPACE_4: f32 = 16.;
/// 20px spacing step.
pub const SPACE_5: f32 = 20.;
/// 24px spacing step.
pub const SPACE_6: f32 = 24.;

/// Tag radius.
pub const RADIUS_TAG: f32 = 4.;
/// Control/input/row radius.
pub const RADIUS_CONTROL: f32 = 7.0;
/// Node (world) radius.
pub const RADIUS_NODE: f32 = 8.;
/// Pane/stage radius.
pub const RADIUS_PANE: f32 = 10.;
/// Modal/composer radius.
pub const RADIUS_MODAL: f32 = 14.0;

/// Icon button hit target.
pub const ICON_BUTTON: f32 = 28.;
/// Standard button height.
pub const BUTTON_HEIGHT: f32 = 32.;
/// Draw-control height.
pub const DRAW_CONTROL: f32 = 36.;
/// Rail/list/action row height.
pub const ROW_HEIGHT: f32 = 44.;

// ---------------------------------------------------------------------------
// Graph paint geometry (shared by the native editor and capture rasterizer)
// ---------------------------------------------------------------------------

/// Card corner radius in world units, with a small screen-pixel floor.
pub const GRAPH_CARD_RADIUS_WORLD: f32 = 12.0;
pub const GRAPH_CARD_RADIUS_MIN: f32 = 6.0;

/// World-unit card type sizes and their screen-pixel floors.
pub const GRAPH_TITLE_WORLD: f32 = 15.0;
pub const GRAPH_TITLE_MIN: f32 = 12.5;
pub const GRAPH_TITLE_LINE: f32 = 1.15;
pub const GRAPH_PREVIEW_WORLD: f32 = 12.5;
pub const GRAPH_PREVIEW_MIN: f32 = 11.0;
pub const GRAPH_PREVIEW_LINE: f32 = 1.3;
pub const GRAPH_KIND_WORD_WORLD: f32 = 12.0;
pub const GRAPH_KIND_WORD_MIN: f32 = 10.5;
pub const GRAPH_IMAGE_TAG_WORLD: f32 = 10.5;
pub const GRAPH_IMAGE_TAG_MIN: f32 = 10.5;
pub const GRAPH_BADGE_W_WORLD: f32 = 21.0;
pub const GRAPH_BADGE_H_WORLD: f32 = 21.0;
pub const GRAPH_BADGE_W_MIN: f32 = 16.0;
pub const GRAPH_BADGE_H_MIN: f32 = 16.0;

/// Card detail and attachment count thresholds.
pub const GRAPH_DETAIL_ZOOM: f32 = 0.72;
pub const GRAPH_META_ZOOM: f32 = 0.88;

/// Wire styling in screen pixels.
pub const GRAPH_WIRE_REST_W: f32 = 1.75;
pub const GRAPH_WIRE_REST_ALPHA: f32 = 0.72;
pub const GRAPH_WIRE_HOVER_W: f32 = 2.0;
pub const GRAPH_WIRE_SELECTED_W: f32 = 2.25;
pub const GRAPH_WIRE_REST_CHEVRON: f32 = 7.0;
pub const GRAPH_WIRE_SELECTED_CHEVRON: f32 = 9.0;
pub const GRAPH_WIRE_TERMINAL_RADIUS: f32 = 3.0;

/// Grid dot radii, tiers and alphas in screen pixels.
pub const GRAPH_GRID_MINOR_RADIUS: f32 = 0.75;
pub const GRAPH_GRID_MID_RADIUS: f32 = 1.0;
pub const GRAPH_GRID_MAJOR_RADIUS: f32 = 1.25;
pub const GRAPH_GRID_MINOR_ALPHA: f32 = 0.17;
pub const GRAPH_GRID_MID_ALPHA: f32 = 0.23;
pub const GRAPH_GRID_MAJOR_ALPHA: f32 = 0.30;

/// Port styling (screen pixels at 1x zoom): 13px outer diameter, 1.5px ring,
/// 5px output / 4px input contact diameter, 2px active ring and 4px halo.
pub const GRAPH_PORT_DIAMETER: f32 = 13.0;
/// Minimum visual port radius at overview zoom (screen pixels).
pub const GRAPH_PORT_MIN_RADIUS: f32 = 5.4;
pub const GRAPH_PORT_RING: f32 = 1.5;
pub const GRAPH_PORT_ACTIVE_RING: f32 = 2.0;
pub const GRAPH_PORT_HALO: f32 = 4.0;
pub const GRAPH_PORT_OUTPUT_DIAMETER: f32 = 5.0;
pub const GRAPH_PORT_INPUT_DIAMETER: f32 = 4.0;

// ---------------------------------------------------------------------------
// Kind mapping
// ---------------------------------------------------------------------------

/// Flat kind marker/wire/port colour.
pub const fn kind_color(kind: NodeKind) -> u32 {
    match kind {
        NodeKind::Function => FUNCTION,
        NodeKind::System => SYSTEM,
        NodeKind::Note => NOTE,
    }
}

/// Soft kind surface for badges and bands.
pub const fn kind_soft(kind: NodeKind) -> u32 {
    match kind {
        NodeKind::Function => FUNCTION_SOFT,
        NodeKind::System => SYSTEM_SOFT,
        NodeKind::Note => NOTE_SOFT,
    }
}

/// Uppercase kind word used on cards and labels.
pub const fn kind_word(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Function => "FUNCTION",
        NodeKind::System => "SYSTEM",
        NodeKind::Note => "NOTE",
    }
}

/// Non-colour kind letter (F/S/N) for badges.
pub const fn kind_letter(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Function => "F",
        NodeKind::System => "S",
        NodeKind::Note => "N",
    }
}

// ---------------------------------------------------------------------------
// Pure colour math (no GPUI)
// ---------------------------------------------------------------------------

/// Mix two sRGB hex colours (`t = 0` -> `a`, `t = 1` -> `b`), rounded.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ar = ((a >> 16) & 0xFF) as f32;
    let ag = ((a >> 8) & 0xFF) as f32;
    let ab = (a & 0xFF) as f32;
    let br = ((b >> 16) & 0xFF) as f32;
    let bg = ((b >> 8) & 0xFF) as f32;
    let bb = (b & 0xFF) as f32;
    let r = (ar + (br - ar) * t).round() as u32;
    let g = (ag + (bg - ag) * t).round() as u32;
    let bl = (ab + (bb - ab) * t).round() as u32;
    (r << 16) | (g << 8) | bl
}

/// Composite an opaque foreground over an opaque background at `alpha`.
pub fn alpha_over(fg: u32, bg: u32, alpha: f32) -> u32 {
    mix(bg, fg, alpha)
}

/// WCAG 2.x relative luminance for an sRGB `0xRRGGBB` colour.
pub fn relative_luminance(hex: u32) -> f32 {
    let channel = |shift: u32| -> f32 {
        let c = ((hex >> shift) & 0xFF) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// WCAG 2.x contrast ratio between two opaque sRGB colours.
pub fn contrast_ratio(a: u32, b: u32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_text(fg: u32, bg: u32, label: &str) {
        for dark in [true, false] {
            let ratio = contrast_ratio(resolve_for(fg, dark), resolve_for(bg, dark));
            assert!(
                ratio >= 4.5,
                "dark={dark}: {label}: {ratio:.2}:1 is below 4.5:1"
            );
        }
    }

    fn assert_ui(fg: u32, bg: u32, label: &str) {
        for dark in [true, false] {
            let ratio = contrast_ratio(resolve_for(fg, dark), resolve_for(bg, dark));
            assert!(
                ratio >= 3.0,
                "dark={dark}: {label}: {ratio:.2}:1 is below 3:1"
            );
        }
    }

    const SURFACES: [(&str, u32); 8] = [
        ("shell", SHELL),
        ("panel", PANEL),
        ("raised", RAISED),
        ("overlay", OVERLAY),
        ("selected", SELECTED),
        ("graph", GRAPH),
        ("sunken", SUNKEN),
        ("node", NODE),
    ];

    #[test]
    fn primary_and_secondary_ink_clear_normal_text_contrast() {
        for (name, bg) in SURFACES {
            assert_text(TEXT, bg, &format!("TEXT on {name}"));
            assert_text(SECONDARY, bg, &format!("SECONDARY on {name}"));
            assert_text(TERTIARY, bg, &format!("TERTIARY on {name}"));
            assert_text(ACCENT, bg, &format!("ACCENT on {name}"));
            assert_text(SUCCESS, bg, &format!("SUCCESS on {name}"));
            assert_text(WARNING, bg, &format!("WARNING on {name}"));
            assert_text(DANGER, bg, &format!("DANGER on {name}"));
        }
        assert_text(PLACEHOLDER, SUNKEN, "PLACEHOLDER on SUNKEN");
        assert_text(TEXT, USER_BUBBLE, "TEXT on USER_BUBBLE");
        assert_text(SECONDARY, USER_BUBBLE, "SECONDARY on USER_BUBBLE");
        assert_text(TERTIARY, USER_BUBBLE, "TERTIARY on USER_BUBBLE");
    }

    #[test]
    fn selected_recipe_is_accessible_including_pressed() {
        assert_text(ACCENT_TEXT, SELECTED, "ACCENT_TEXT on SELECTED");
        assert_text(
            ACCENT_TEXT,
            SELECTED_PRESSED,
            "ACCENT_TEXT on SELECTED_PRESSED",
        );
        assert_text(ACCENT, SELECTED, "ACCENT on SELECTED");
        assert_text(ACCENT_PRESSED, SELECTED, "ACCENT_PRESSED on SELECTED");
        assert_text(
            ACCENT_PRESSED,
            SELECTED_PRESSED,
            "ACCENT_PRESSED on SELECTED_PRESSED",
        );
        assert_text(DISABLED, SELECTED, "DISABLED on SELECTED");
        assert_text(DISABLED, DISABLED_FILL, "DISABLED on DISABLED_FILL");
        assert_text(DISABLED, SELECTED_PRESSED, "DISABLED on SELECTED_PRESSED");
        assert_ui(ACCENT_BORDER, SELECTED, "ACCENT_BORDER on SELECTED");
        assert_ui(ACCENT, SELECTED, "active accent boundary on SELECTED");
        assert_ui(FOCUS, SELECTED, "FOCUS on SELECTED");
    }

    #[test]
    fn filled_actions_clear_contrast_in_every_state() {
        for (name, bg) in [
            ("rest", ACCENT_FILL),
            ("hover", ACCENT_FILL_HOVER),
            ("pressed", ACCENT_FILL_PRESSED),
        ] {
            assert_text(ON_ACCENT, bg, &format!("ON_ACCENT on accent fill {name}"));
        }
        for (name, bg) in [
            ("rest", DANGER_FILL),
            ("hover", DANGER_FILL_HOVER),
            ("pressed", DANGER_FILL_PRESSED),
        ] {
            assert_text(ON_DANGER, bg, &format!("ON_DANGER on danger fill {name}"));
        }
        // Pressed fills actually darken from rest (state feedback, not color-only).
        assert!(relative_luminance(ACCENT_FILL_PRESSED) < relative_luminance(ACCENT_FILL));
        assert!(relative_luminance(DANGER_FILL_PRESSED) < relative_luminance(DANGER_FILL));
        assert!(relative_luminance(DANGER_FILL_HOVER) > relative_luminance(DANGER_FILL));
    }

    #[test]
    fn danger_outline_and_warning_states_are_accessible() {
        assert_text(DANGER, PANEL, "DANGER on PANEL");
        assert_text(DANGER, DANGER_SOFT, "DANGER on DANGER_SOFT");
        assert_text(
            DANGER,
            DANGER_OUTLINE_PRESSED,
            "DANGER on DANGER_OUTLINE_PRESSED",
        );
        assert_text(WARNING, WARNING_SOFT, "WARNING on WARNING_SOFT");
        assert_text(WARNING, RAISED, "WARNING on RAISED");
        assert_text(TEXT, WARNING_SOFT, "TEXT on WARNING_SOFT");
        assert_text(SECONDARY, WARNING_SOFT, "SECONDARY on WARNING_SOFT");
        assert_text(SUCCESS, SUCCESS_SOFT, "SUCCESS on SUCCESS_SOFT");
        assert_text(SUCCESS, RAISED, "SUCCESS on RAISED");
    }

    #[test]
    fn kind_markers_are_accessible_on_cards_and_soft_bands() {
        for kind in NodeKind::ALL {
            let accent = kind_color(kind);
            let soft = kind_soft(kind);
            assert_text(accent, NODE, &format!("{} on NODE", kind_word(kind)));
            assert_text(accent, soft, &format!("{} on soft band", kind_word(kind)));
            assert_text(TEXT, soft, &format!("TEXT on {} soft", kind_word(kind)));
            for dark in [true, false] {
                let ground = resolve_for(GRAPH, dark);
                let wire = alpha_over(resolve_for(accent, dark), ground, GRAPH_WIRE_REST_ALPHA);
                assert!(contrast_ratio(wire, ground) >= 3.0);
            }
        }
        assert_eq!(kind_letter(NodeKind::Function), "F");
        assert_eq!(kind_word(NodeKind::System), "SYSTEM");
        assert_eq!(kind_soft(NodeKind::Note), NOTE_SOFT);
    }

    #[test]
    fn interactive_boundaries_and_focus_clear_three_to_one() {
        for (name, bg) in [
            ("shell", SHELL),
            ("panel", PANEL),
            ("raised", RAISED),
            ("overlay", OVERLAY),
            ("selected", SELECTED),
            ("graph", GRAPH),
            ("sunken", SUNKEN),
            ("node", NODE),
            ("user bubble", USER_BUBBLE),
        ] {
            assert_ui(
                LINE_STRONG,
                bg,
                &format!("LINE_STRONG hover border on {name}"),
            );
            assert_ui(FOCUS, bg, &format!("FOCUS ring on {name}"));
            assert_ui(ACCENT, bg, &format!("ACCENT active icon on {name}"));
        }
        assert_ui(GRAPH_CARD_BORDER_HOVER, NODE, "hover border on node");
        assert_text(DISABLED, PANEL, "DISABLED on PANEL");
        assert_text(DISABLED, DISABLED_FILL, "DISABLED on DISABLED_FILL");
    }

    #[test]
    fn ink_swatches_match_the_draw_palette() {
        for (color, name) in INK_SWATCHES {
            for dark in [true, false] {
                let ground = resolve_for(GRAPH, dark);
                assert!(
                    contrast_ratio(color, ground) >= 3.0,
                    "{name} ink, dark={dark}"
                );
            }
            assert!(contrast_ratio(0x000000, color) >= 4.5, "swatch checkmark");
        }
        assert_eq!(
            INK_SWATCHES,
            [
                (0x7B7B7B, "Graphite"),
                (0x148971, "Jade"),
                (0x2F7AD0, "Blue"),
                (0xAD6A05, "Amber"),
                (0xCB4D65, "Rose"),
            ]
        );
    }

    #[test]
    fn graph_paint_constants_keep_port_ring_gap_and_threshold_order() {
        assert_eq!(GRAPH_PORT_DIAMETER, 13.0);
        assert_eq!(GRAPH_PORT_MIN_RADIUS, 5.4);
        assert_eq!(GRAPH_PORT_RING, 1.5);
        assert_eq!(GRAPH_PORT_OUTPUT_DIAMETER, 5.0);
        assert_eq!(GRAPH_PORT_INPUT_DIAMETER, 4.0);
        let inner_radius = GRAPH_PORT_DIAMETER * 0.5 - GRAPH_PORT_RING;
        assert!(inner_radius > GRAPH_PORT_OUTPUT_DIAMETER * 0.5);
        assert!(inner_radius > GRAPH_PORT_INPUT_DIAMETER * 0.5);
        const {
            assert!(GRAPH_DETAIL_ZOOM < GRAPH_META_ZOOM);
            assert!(GRAPH_GRID_MINOR_RADIUS < GRAPH_GRID_MID_RADIUS);
            assert!(GRAPH_GRID_MID_RADIUS < GRAPH_GRID_MAJOR_RADIUS);
            assert!(GRAPH_GRID_MINOR_ALPHA < GRAPH_GRID_MID_ALPHA);
            assert!(GRAPH_GRID_MID_ALPHA < GRAPH_GRID_MAJOR_ALPHA);
            assert!(GRAPH_WIRE_REST_W < GRAPH_WIRE_HOVER_W);
            assert!(GRAPH_WIRE_HOVER_W < GRAPH_WIRE_SELECTED_W);
        }
    }

    #[test]
    fn compact_breakpoint_is_1120() {
        assert_eq!(COMPACT_WIDTH, 1120.);
        const {
            assert!(COMPACT_WIDTH > MIN_WIDTH);
        }
    }
}
