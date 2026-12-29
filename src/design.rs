//! Shared design tokens for native controls, canvas painting and captures.
//! Surfaces stay neutral so selection, node types and warnings remain distinct.

pub mod card;

use crate::graph::NodeKind;

// ---------------------------------------------------------------------------
// Surfaces and ink
// ---------------------------------------------------------------------------

/// Outside the app frame, if any.
pub const ROOT: u32 = 0x141416;
/// Window body, chat column, bars.
pub const SHELL: u32 = 0x1B1B1E;
/// Rail, inspector, sidebar, panes.
pub const PANEL: u32 = 0x1E1E21;
/// Secondary buttons, cards, nested blocks.
pub const RAISED: u32 = 0x29292E;
/// Neutral hover.
pub const HOVER: u32 = 0x323237;
/// Selected rows, latched modes, active canvas, soft iris bands.
pub const SELECTED: u32 = 0x39324D;
/// Inputs, code/log wells, segmented tracks.
pub const SUNKEN: u32 = 0x18181B;
/// Canvas, context/footer strips.
pub const GRAPH: u32 = 0x18181B;
/// Dialogs, menus, inspector sheet.
pub const OVERLAY: u32 = 0x26262B;
/// Graph node cards.
pub const NODE: u32 = 0x252529;
/// User messages.
pub const USER_BUBBLE: u32 = 0x303036;
/// Section, header and footer hairlines.
pub const LINE_SUBTLE: u32 = 0x303035;
/// Control and card borders.
pub const LINE: u32 = 0x404047;
/// High-contrast hover borders.
pub const LINE_STRONG: u32 = 0x83838F;
/// Titles, body, values.
pub const TEXT: u32 = 0xF2F2F4;
/// Body copy, descriptions, quiet labels.
pub const SECONDARY: u32 = 0xC1C0C9;
/// Metadata, helper text, sentence-case secondary labels.
pub const TERTIARY: u32 = 0xAAA9B3;
/// Input placeholders only.
pub const PLACEHOLDER: u32 = 0x92919E;
/// Disabled labels remain readable on the disabled fill.
pub const DISABLED: u32 = 0xA7A5B1;

// ---------------------------------------------------------------------------
// Accent, status, kinds
// ---------------------------------------------------------------------------

/// Links, active icons, Function text.
pub const ACCENT: u32 = 0xB7A4FF;
/// Accent hover.
pub const ACCENT_HOVER: u32 = 0xD5C9FF;
/// Pressed accent text and icons.
pub const ACCENT_PRESSED: u32 = 0xAF9CF2;
/// Primary button fill.
pub const ACCENT_FILL: u32 = 0xB9A5FF;
/// Primary button hover fill.
pub const ACCENT_FILL_HOVER: u32 = 0xCCBCFF;
/// Primary button pressed fill. One step darker than rest, and keeps
/// `ON_ACCENT` above 4.5:1 while pressed.
pub const ACCENT_FILL_PRESSED: u32 = 0xA28AED;
/// Label/icons on a primary fill.
pub const ON_ACCENT: u32 = 0x221A33;
/// Selected/latched text on soft iris.
pub const ACCENT_TEXT: u32 = 0xE0D6FF;
/// Selected/latched border.
pub const ACCENT_BORDER: u32 = 0x9784D8;
/// Soft iris surface (alias of [`SELECTED`]).
pub const ACCENT_SOFT: u32 = SELECTED;
/// 2px focus ring.
pub const FOCUS: u32 = 0xC5B5FF;

/// Saved/ready/on-device.
pub const SUCCESS: u32 = 0x80DABB;
/// Success soft band.
pub const SUCCESS_SOFT: u32 = 0x20342D;
/// Build caution, missing model/workspace, attention.
pub const WARNING: u32 = 0xF4C486;
/// Warning soft band.
pub const WARNING_SOFT: u32 = 0x362C22;
/// Error text/icons, destructive outline/hover.
pub const DANGER: u32 = 0xFF99A7;
/// Danger soft band.
pub const DANGER_SOFT: u32 = 0x40262C;
/// Destructive confirm, Stop while active.
pub const DANGER_FILL: u32 = 0xB64152;
/// Destructive fill hover. Corrected from the brief's `#C54B5C` (which put
/// `ON_DANGER` at 4.24:1) so hover text clears 4.5:1.
pub const DANGER_FILL_HOVER: u32 = 0xBC4354;
/// Destructive fill pressed.
pub const DANGER_FILL_PRESSED: u32 = 0x9B3444;
/// Label on a danger fill.
pub const ON_DANGER: u32 = 0xFFF2F3;

/// Function marker, port, wire.
pub const FUNCTION: u32 = 0xBBA6FF;
/// Function soft badge/band.
pub const FUNCTION_SOFT: u32 = 0x3E3459;
/// System marker, port, wire.
pub const SYSTEM: u32 = 0x7ADABE;
/// System soft badge/band.
pub const SYSTEM_SOFT: u32 = 0x213E37;
/// Note marker, port, wire.
pub const NOTE: u32 = 0xF6C18B;
/// Note soft badge/band.
pub const NOTE_SOFT: u32 = 0x473627;

/// Explicit disabled control fill (distinct from hover/pressed tints).
pub const DISABLED_FILL: u32 = 0x28282D;
/// Explicit disabled control border.
pub const DISABLED_BORDER: u32 = 0x343439;

/// Selected pressed surface, one step darker than [`SELECTED`].
pub const SELECTED_PRESSED: u32 = 0x312B41;
/// Secondary button pressed surface, one step darker than rest.
pub const SECONDARY_PRESSED: u32 = 0x222225;
/// Danger-outline pressed surface, one step darker than [`DANGER_SOFT`].
pub const DANGER_OUTLINE_PRESSED: u32 = 0x301C22;

// ---------------------------------------------------------------------------
// Ink swatches (Draw palette)
// ---------------------------------------------------------------------------

/// Default ink: Iris.
pub const INK_IRIS: u32 = 0xA99BFF;
/// Jade ink swatch.
pub const INK_JADE: u32 = 0x6FCFB3;
/// Porcelain ink swatch.
pub const INK_PORCELAIN: u32 = 0xF2F4F8;
/// Amber ink swatch.
pub const INK_AMBER: u32 = 0xF0C36B;
/// Rose ink swatch.
pub const INK_ROSE: u32 = 0xFF8D9D;

/// Draw swatches in canonical order: `(rgb, label)`.
pub const INK_SWATCHES: [(u32, &str); 5] = [
    (INK_IRIS, "Iris"),
    (INK_JADE, "Jade"),
    (INK_PORCELAIN, "Porcelain"),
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

/// Resting node-card border (one step above [`LINE`] on the graph ground).
pub const GRAPH_CARD_BORDER: u32 = 0x44434B;
/// Hovered node-card border (> 3:1 against [`NODE`]).
pub const GRAPH_CARD_BORDER_HOVER: u32 = 0x827F8F;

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
        let ratio = contrast_ratio(fg, bg);
        assert!(ratio >= 4.5, "{label}: {ratio:.2}:1 is below 4.5:1");
    }

    fn assert_ui(fg: u32, bg: u32, label: &str) {
        let ratio = contrast_ratio(fg, bg);
        assert!(ratio >= 3.0, "{label}: {ratio:.2}:1 is below 3:1");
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
        assert_text(DISABLED, PANEL, "DISABLED on PANEL");
        assert_text(DISABLED, DISABLED_FILL, "DISABLED on DISABLED_FILL");
    }

    #[test]
    fn ink_swatches_match_the_draw_palette() {
        assert_eq!(
            INK_SWATCHES,
            [
                (0xA99BFF, "Iris"),
                (0x6FCFB3, "Jade"),
                (0xF2F4F8, "Porcelain"),
                (0xF0C36B, "Amber"),
                (0xFF8D9D, "Rose"),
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
