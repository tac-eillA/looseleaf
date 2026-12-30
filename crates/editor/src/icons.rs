//! Shared vector-icon foundation for Looseleaf's UI.
//!
//! Icons are rendered with native [`gpui::svg`] elements using stable,
//! compile-time asset paths. GPUI's SVG renderer and sprite atlas cache the
//! rasterized alpha mask per path and device-pixel size, so repeated frames
//! only recolor/reuse the cached mask; the icon element itself is cheap to
//! construct.
//!
//! The set is a single monoline family: 24x24 viewBox, unfilled, 2px stroke
//! with round caps/joins, tinted by `currentColor`. Where an equivalent icon
//! already exists in `gpui-component-assets` it is reused directly so Looseleaf
//! stays visually consistent with gpui-component widgets. Local glyphs live
//! in `assets/icons/looseleaf-*.svg`, registered in [`OWN_ICONS`] and served by
//! [`LooseleafAssets`] alongside the bundled set. Some local glyphs reproduce or
//! adapt Feather/Lucide geometry; see `packaging/THIRD_PARTY_NOTICES.txt` for
//! the affected files and their license notices.
//!
//! # Usage
//!
//! ```ignore
//! use looseleaf::icons::{UiIcon, icon, inherited_icon};
//!
//! div().child(icon(UiIcon::Search, 16.0, theme.muted_foreground));
//! div().child(icon(UiIcon::Play, 14.0, gpui::rgb(0xffffff)));
//! // For controls whose `.text_color(...)` changes on hover/active:
//! div().text_color(theme.foreground).child(inherited_icon(UiIcon::Search, 16.0));
//! ```
//!
//! Adding an icon: add a variant/path row to [`ui_icons!`]. If the glyph is
//! not already bundled, add `assets/icons/looseleaf-<name>.svg`, register it in
//! [`OWN_ICONS`], and record any third-party-derived artwork in
//! `packaging/THIRD_PARTY_NOTICES.txt`. The unit tests enforce unique paths,
//! full asset resolution, no collisions with bundled assets, and SVG validity.

use std::borrow::Cow;

use gpui::{
    AssetSource, Canvas, Hsla, Result, SharedString, Styled, Svg, TransformationMatrix, canvas, px,
    svg,
};

macro_rules! ui_icons {
    ($($variant:ident => $path:literal),+ $(,)?) => {
        /// Vector icons shared across Looseleaf's UI.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum UiIcon {
            $($variant),+
        }

        impl UiIcon {
            /// Every icon in the set, for exhaustive validation and pickers.
            pub const ALL: &'static [UiIcon] = &[$(UiIcon::$variant),+];

            /// Stable asset path understood by [`LooseleafAssets`].
            pub const fn path(self) -> &'static str {
                match self {
                    $(UiIcon::$variant => $path),+
                }
            }
        }
    };
}

ui_icons! {
    Brand => "icons/looseleaf-mark.svg",
    Home => "icons/looseleaf-home.svg",
    Terminal => "icons/square-terminal.svg",
    Graph => "icons/looseleaf-graph.svg",
    Chat => "icons/looseleaf-chat.svg",
    Folder => "icons/folder.svg",
    FolderOpen => "icons/folder-open.svg",
    Model => "icons/bot.svg",
    ChevronDown => "icons/chevron-down.svg",
    ChevronRight => "icons/chevron-right.svg",
    ChevronLeft => "icons/chevron-left.svg",
    PanelLeft => "icons/panel-left.svg",
    PanelRight => "icons/panel-right.svg",
    Plus => "icons/plus.svg",
    Minus => "icons/minus.svg",
    Close => "icons/close.svg",
    Check => "icons/check.svg",
    More => "icons/ellipsis.svg",
    Settings => "icons/settings.svg",
    Search => "icons/search.svg",
    Refresh => "icons/looseleaf-refresh.svg",
    Save => "icons/looseleaf-save.svg",
    FilePlus => "icons/looseleaf-file-plus.svg",
    Copy => "icons/copy.svg",
    Trash => "icons/looseleaf-trash.svg",
    Pencil => "icons/looseleaf-pencil.svg",
    Pin => "icons/looseleaf-pin.svg",
    Unpin => "icons/looseleaf-unpin.svg",
    Play => "icons/looseleaf-play.svg",
    Stop => "icons/looseleaf-stop.svg",
    Send => "icons/looseleaf-send.svg",
    Mic => "icons/looseleaf-mic.svg",
    Image => "icons/looseleaf-image.svg",
    Paperclip => "icons/looseleaf-paperclip.svg",
    Pen => "icons/looseleaf-pen.svg",
    Eraser => "icons/looseleaf-eraser.svg",
    Select => "icons/looseleaf-select.svg",
    Capture => "icons/looseleaf-capture.svg",
    Fit => "icons/looseleaf-fit.svg",
    Undo => "icons/undo.svg",
    Redo => "icons/redo.svg",
    ArrowLeft => "icons/arrow-left.svg",
    ArrowRight => "icons/arrow-right.svg",
    ExternalLink => "icons/external-link.svg",
    Info => "icons/info.svg",
    Warning => "icons/triangle-alert.svg",
    Lock => "icons/looseleaf-lock.svg",
    Code => "icons/looseleaf-code.svg",
    Box => "icons/looseleaf-box.svg",
    Note => "icons/looseleaf-note.svg",
    Sparkles => "icons/looseleaf-sparkles.svg",
    History => "icons/looseleaf-history.svg",
    Link => "icons/looseleaf-link.svg",
    Unlink => "icons/looseleaf-unlink.svg",
    Download => "icons/looseleaf-download.svg",
    Eye => "icons/eye.svg",
    Keyboard => "icons/looseleaf-keyboard.svg",
}

/// Build a monochrome vector icon element.
///
/// `size_px` is the square edge length in logical pixels (14-18px is the
/// intended optical range for this set). `color` accepts anything convertible
/// into [`Hsla`], including `gpui::rgb(..)` and an existing `Hsla`.
///
/// The returned [`Svg`] is a non-flexing square with its `text_color` set, so
/// it can be dropped straight into any flex row or button without shrinking.
pub fn icon(icon: UiIcon, size_px: f32, color: impl Into<Hsla>) -> Svg {
    svg()
        .path(SharedString::new_static(icon.path()))
        .text_color(color.into())
        .flex_none()
        .w(px(size_px))
        .h(px(size_px))
}

/// Build a monochrome vector icon that inherits its ancestor's ambient
/// `text_color` at paint time.
///
/// GPUI's `Svg` element only paints when its own resolved `text_color` is set
/// (`paint_svg` requires a concrete colour), so a plain icon child cannot
/// follow a parent's hover/pressed `text_color` change. This helper paints the
/// same cached SVG mask through `window.paint_svg` using the inherited text
/// style colour instead. Put it inside a control whose `.text_color(...)`
/// updates for rest/hover/active/focus states; the glyph then tints with the
/// label without duplicating every state's colour at the call site.
///
/// Callers with a genuinely fixed colour can keep using [`icon`].
pub fn inherited_icon(icon: UiIcon, size_px: f32) -> Canvas<()> {
    let path = SharedString::new_static(icon.path());
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let color = window.text_style().color;
            let _ = window.paint_svg(
                bounds,
                path.clone(),
                TransformationMatrix::unit(),
                color,
                cx,
            );
        },
    )
    .flex_none()
    .w(px(size_px))
    .h(px(size_px))
}

/// Local Looseleaf icon assets bundled into the binary. Paths are prefixed
/// `icons/looseleaf-` so they can never shadow a `gpui-component-assets` icon.
/// Not all entries are original Looseleaf artwork; see
/// `packaging/THIRD_PARTY_NOTICES.txt` for Feather/Lucide provenance.
pub const OWN_ICONS: &[(&str, &[u8])] = &[
    (
        "icons/looseleaf-mark.svg",
        include_bytes!("../../../assets/icons/looseleaf-mark.svg"),
    ),
    (
        "icons/looseleaf-home.svg",
        include_bytes!("../../../assets/icons/looseleaf-home.svg"),
    ),
    (
        "icons/looseleaf-box.svg",
        include_bytes!("../../../assets/icons/looseleaf-box.svg"),
    ),
    (
        "icons/looseleaf-capture.svg",
        include_bytes!("../../../assets/icons/looseleaf-capture.svg"),
    ),
    (
        "icons/looseleaf-chat.svg",
        include_bytes!("../../../assets/icons/looseleaf-chat.svg"),
    ),
    (
        "icons/looseleaf-code.svg",
        include_bytes!("../../../assets/icons/looseleaf-code.svg"),
    ),
    (
        "icons/looseleaf-download.svg",
        include_bytes!("../../../assets/icons/looseleaf-download.svg"),
    ),
    (
        "icons/looseleaf-eraser.svg",
        include_bytes!("../../../assets/icons/looseleaf-eraser.svg"),
    ),
    (
        "icons/looseleaf-file-plus.svg",
        include_bytes!("../../../assets/icons/looseleaf-file-plus.svg"),
    ),
    (
        "icons/looseleaf-fit.svg",
        include_bytes!("../../../assets/icons/looseleaf-fit.svg"),
    ),
    (
        "icons/looseleaf-graph.svg",
        include_bytes!("../../../assets/icons/looseleaf-graph.svg"),
    ),
    (
        "icons/looseleaf-history.svg",
        include_bytes!("../../../assets/icons/looseleaf-history.svg"),
    ),
    (
        "icons/looseleaf-image.svg",
        include_bytes!("../../../assets/icons/looseleaf-image.svg"),
    ),
    (
        "icons/looseleaf-keyboard.svg",
        include_bytes!("../../../assets/icons/looseleaf-keyboard.svg"),
    ),
    (
        "icons/looseleaf-link.svg",
        include_bytes!("../../../assets/icons/looseleaf-link.svg"),
    ),
    (
        "icons/looseleaf-lock.svg",
        include_bytes!("../../../assets/icons/looseleaf-lock.svg"),
    ),
    (
        "icons/looseleaf-mic.svg",
        include_bytes!("../../../assets/icons/looseleaf-mic.svg"),
    ),
    (
        "icons/looseleaf-note.svg",
        include_bytes!("../../../assets/icons/looseleaf-note.svg"),
    ),
    (
        "icons/looseleaf-paperclip.svg",
        include_bytes!("../../../assets/icons/looseleaf-paperclip.svg"),
    ),
    (
        "icons/looseleaf-pen.svg",
        include_bytes!("../../../assets/icons/looseleaf-pen.svg"),
    ),
    (
        "icons/looseleaf-pencil.svg",
        include_bytes!("../../../assets/icons/looseleaf-pencil.svg"),
    ),
    (
        "icons/looseleaf-pin.svg",
        include_bytes!("../../../assets/icons/looseleaf-pin.svg"),
    ),
    (
        "icons/looseleaf-play.svg",
        include_bytes!("../../../assets/icons/looseleaf-play.svg"),
    ),
    (
        "icons/looseleaf-refresh.svg",
        include_bytes!("../../../assets/icons/looseleaf-refresh.svg"),
    ),
    (
        "icons/looseleaf-save.svg",
        include_bytes!("../../../assets/icons/looseleaf-save.svg"),
    ),
    (
        "icons/looseleaf-select.svg",
        include_bytes!("../../../assets/icons/looseleaf-select.svg"),
    ),
    (
        "icons/looseleaf-send.svg",
        include_bytes!("../../../assets/icons/looseleaf-send.svg"),
    ),
    (
        "icons/looseleaf-sparkles.svg",
        include_bytes!("../../../assets/icons/looseleaf-sparkles.svg"),
    ),
    (
        "icons/looseleaf-stop.svg",
        include_bytes!("../../../assets/icons/looseleaf-stop.svg"),
    ),
    (
        "icons/looseleaf-trash.svg",
        include_bytes!("../../../assets/icons/looseleaf-trash.svg"),
    ),
    (
        "icons/looseleaf-unlink.svg",
        include_bytes!("../../../assets/icons/looseleaf-unlink.svg"),
    ),
    (
        "icons/looseleaf-unpin.svg",
        include_bytes!("../../../assets/icons/looseleaf-unpin.svg"),
    ),
];

/// Application asset source: Looseleaf's local icons plus every bundled
/// `gpui-component-assets` icon, served without shadowing either set.
pub struct LooseleafAssets;

impl AssetSource for LooseleafAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OWN_ICONS.iter().find(|(owned, _)| *owned == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        gpui_component_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut assets = gpui_component_assets::Assets.list(path)?;
        assets.extend(
            OWN_ICONS
                .iter()
                .filter(|(owned, _)| owned.starts_with(path))
                .map(|(owned, _)| SharedString::from(*owned)),
        );
        Ok(assets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::Path;

    const REQUIRED_ROOT_ATTRS: &[(&str, &str)] = &[
        ("xmlns", "http://www.w3.org/2000/svg"),
        ("width", "24"),
        ("height", "24"),
        ("viewBox", "0 0 24 24"),
        ("fill", "none"),
        ("stroke", "currentColor"),
        ("stroke-linecap", "round"),
        ("stroke-linejoin", "round"),
    ];

    const ALLOWED_SHAPES: &[&str] = &[
        "path", "circle", "rect", "line", "polyline", "polygon", "ellipse",
    ];

    fn bundled_paths() -> HashSet<String> {
        gpui_component_assets::Assets
            .list("")
            .expect("list bundled assets")
            .into_iter()
            .map(|path| path.to_string())
            .collect()
    }

    fn load_bytes(path: &str) -> Vec<u8> {
        LooseleafAssets
            .load(path)
            .unwrap_or_else(|err| panic!("failed to load {path}: {err}"))
            .unwrap_or_else(|| panic!("asset {path} resolved to nothing"))
            .into_owned()
    }

    fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        let mut rest = tag;
        while let Some(pos) = rest.find(name) {
            let boundary_before = pos == 0
                || !matches!(
                    rest.as_bytes()[pos - 1],
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_'
                );
            let after = &rest[pos + name.len()..];
            if boundary_before {
                let trimmed = after.trim_start();
                if let Some(value) = trimmed.strip_prefix('=') {
                    let value = value.trim_start();
                    if let Some(value) = value.strip_prefix('"')
                        && let Some(end) = value.find('"')
                    {
                        return Some(&value[..end]);
                    }
                }
            }
            rest = after;
        }
        None
    }

    fn validate_monoline_svg(path: &str, bytes: &[u8]) {
        let text =
            std::str::from_utf8(bytes).unwrap_or_else(|err| panic!("{path} is not UTF-8: {err}"));
        let trimmed = text.trim();
        assert!(trimmed.starts_with("<svg"), "{path}: missing opening <svg>");
        assert!(
            trimmed.ends_with("</svg>"),
            "{path}: missing closing </svg>"
        );

        let open_end = trimmed
            .find('>')
            .unwrap_or_else(|| panic!("{path}: unterminated <svg>"));
        let root = &trimmed[..open_end];
        assert!(
            !root.contains("/>"),
            "{path}: root <svg> must not be self-closing"
        );
        for &(name, expected) in REQUIRED_ROOT_ATTRS {
            assert_eq!(
                attr(root, name),
                Some(expected),
                "{path}: root attribute {name} must be {expected:?}"
            );
        }
        let stroke_width: f32 = attr(root, "stroke-width")
            .unwrap_or_else(|| panic!("{path}: missing stroke-width"))
            .parse()
            .unwrap_or_else(|_| panic!("{path}: stroke-width is not a number"));
        assert!(
            stroke_width.is_finite() && (1.75..=2.0).contains(&stroke_width),
            "{path}: stroke-width {stroke_width} is outside the 1.75-2.0 monoline range"
        );

        let lower = trimmed.to_ascii_lowercase();
        for forbidden in [
            "<script",
            "<style",
            "<foreignobject",
            "<image",
            "href=",
            "url(",
            "javascript:",
            "data:",
            "onload",
            "onclick",
        ] {
            assert!(
                !lower.contains(forbidden),
                "{path}: contains disallowed content {forbidden:?}"
            );
        }
        let without_xmlns = lower.replace("xmlns=\"http://www.w3.org/2000/svg\"", "");
        assert!(
            !without_xmlns.contains("http://") && !without_xmlns.contains("https://"),
            "{path}: contains an external URL"
        );

        fn number(element: &str, path: &str, key: &str) -> f32 {
            let raw = attr(element, key).unwrap_or_else(|| panic!("{path}: missing {key}"));
            let value: f32 = raw
                .parse()
                .unwrap_or_else(|_| panic!("{path}: {key}={raw:?} is not a number"));
            assert!(value.is_finite(), "{path}: {key}={raw:?} is not finite");
            value
        }

        let body_start = open_end + 1;
        let body_end = trimmed
            .rfind("</svg>")
            .unwrap_or_else(|| panic!("{path}: missing closing </svg>"));
        let body = &trimmed[body_start..body_end];
        let mut shape_count = 0usize;
        let mut cursor = 0usize;
        while let Some(rel_start) = body[cursor..].find('<') {
            let start = cursor + rel_start;
            let rel_end = body[start..]
                .find('>')
                .unwrap_or_else(|| panic!("{path}: unterminated child tag"));
            let tag = body[start + 1..start + rel_end].trim();
            assert!(
                tag.ends_with('/'),
                "{path}: child tag must be self-closing (<{tag}>)"
            );
            let element = tag[..tag.len() - 1].trim_end();
            let name = element
                .split_whitespace()
                .next()
                .unwrap_or_else(|| panic!("{path}: empty child tag"));
            assert!(
                ALLOWED_SHAPES.contains(&name),
                "{path}: unexpected SVG element <{name}>"
            );
            match name {
                "path" => {
                    let d =
                        attr(element, "d").unwrap_or_else(|| panic!("{path}: <path> missing d"));
                    assert!(!d.trim().is_empty(), "{path}: <path> has empty d");
                    assert!(
                        d.chars().all(|c| c.is_ascii_digit()
                            || matches!(c, ' ' | ',' | '.' | '-' | '+' | 'e' | 'E')
                            || matches!(
                                c,
                                'M' | 'm'
                                    | 'Z'
                                    | 'z'
                                    | 'L'
                                    | 'l'
                                    | 'H'
                                    | 'h'
                                    | 'V'
                                    | 'v'
                                    | 'C'
                                    | 'c'
                                    | 'S'
                                    | 's'
                                    | 'Q'
                                    | 'q'
                                    | 'T'
                                    | 't'
                                    | 'A'
                                    | 'a'
                            )),
                        "{path}: <path> d contains unexpected characters: {d}"
                    );
                }
                "circle" => {
                    for key in ["cx", "cy", "r"] {
                        number(element, path, key);
                    }
                }
                "rect" => {
                    for key in ["x", "y", "width", "height"] {
                        number(element, path, key);
                    }
                }
                "line" => {
                    for key in ["x1", "y1", "x2", "y2"] {
                        number(element, path, key);
                    }
                }
                "polyline" | "polygon" => {
                    let points = attr(element, "points")
                        .unwrap_or_else(|| panic!("{path}: <{name}> missing points"));
                    let coords: Vec<&str> = points
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|token| !token.is_empty())
                        .collect();
                    assert!(
                        coords.len() >= 4 && coords.len().is_multiple_of(2),
                        "{path}: <{name}> has invalid points {points:?}"
                    );
                    for token in coords {
                        let value: f32 = token
                            .parse()
                            .unwrap_or_else(|_| panic!("{path}: bad point {token:?}"));
                        assert!(value.is_finite(), "{path}: non-finite point {token:?}");
                    }
                }
                "ellipse" => {
                    for key in ["cx", "cy", "rx", "ry"] {
                        number(element, path, key);
                    }
                }
                _ => unreachable!(),
            }
            shape_count += 1;
            cursor = start + rel_end + 1;
        }
        assert!(shape_count > 0, "{path}: icon has no drawable geometry");
        assert!(
            !body[cursor..].contains('<'),
            "{path}: unbalanced markup in SVG body"
        );
    }

    #[test]
    fn icon_paths_are_unique_stable_and_well_formed() {
        assert!(!UiIcon::ALL.is_empty());
        let mut seen = HashSet::new();
        for &ui_icon in UiIcon::ALL {
            let path = ui_icon.path();
            assert!(
                path.starts_with("icons/"),
                "{ui_icon:?}: path must be under icons/"
            );
            assert!(path.ends_with(".svg"), "{ui_icon:?}: path must end in .svg");
            assert!(
                seen.insert(path),
                "duplicate icon path {path} ({ui_icon:?})"
            );
        }
    }

    #[test]
    fn every_icon_resolves_without_colliding_with_bundled_assets() {
        let bundled = bundled_paths();
        let own_keys: HashSet<&str> = OWN_ICONS.iter().map(|(path, _)| *path).collect();
        assert_eq!(
            own_keys.len(),
            OWN_ICONS.len(),
            "OWN_ICONS contains duplicate paths"
        );
        for &key in &own_keys {
            assert!(
                !bundled.contains(key),
                "owned asset {key} collides with a bundled asset name"
            );
        }

        let listed: HashSet<String> = LooseleafAssets
            .list("icons/")
            .expect("list LooseleafAssets icons")
            .into_iter()
            .map(|path| path.to_string())
            .collect();
        for bundled_path in &bundled {
            assert!(
                listed.contains(bundled_path),
                "LooseleafAssets dropped bundled asset {bundled_path}"
            );
        }

        let mut used_owned = HashSet::new();
        for &ui_icon in UiIcon::ALL {
            let path = ui_icon.path();
            let from_own = own_keys.contains(path);
            let from_bundled = bundled.contains(path);
            assert!(
                from_own || from_bundled,
                "{ui_icon:?}: {path} is not provided by own assets or bundled assets"
            );
            assert!(
                !(from_own && from_bundled),
                "{ui_icon:?}: {path} collides with a bundled asset name"
            );
            if from_own {
                used_owned.insert(path);
            }
            assert!(
                listed.contains(path),
                "{ui_icon:?}: {path} missing from LooseleafAssets::list"
            );
            let bytes = load_bytes(path);
            assert!(!bytes.is_empty(), "{path}: asset is empty");
            validate_monoline_svg(path, &bytes);
        }
        assert_eq!(
            used_owned, own_keys,
            "OWN_ICONS contains assets not referenced by any UiIcon"
        );
        assert!(
            listed.contains("icons/looseleaf-graph.svg"),
            "LooseleafAssets::list must include Looseleaf icons"
        );
    }

    #[test]
    fn owned_icon_files_are_all_registered() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        let own_keys: HashSet<&str> = OWN_ICONS.iter().map(|(path, _)| *path).collect();
        let mut on_disk = 0usize;
        for entry in
            std::fs::read_dir(&dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display()))
        {
            let entry = entry.expect("directory entry");
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if !file_name.ends_with(".svg") {
                continue;
            }
            on_disk += 1;
            assert!(
                file_name.starts_with("looseleaf-"),
                "{file_name}: local assets must use the looseleaf- prefix"
            );
            let key = format!("icons/{file_name}");
            assert!(
                own_keys.contains(key.as_str()),
                "{file_name}: present in assets/icons but missing from OWN_ICONS"
            );
            let disk_bytes = std::fs::read(entry.path()).expect("read icon file");
            let embedded = OWN_ICONS
                .iter()
                .find(|(path, _)| *path == key)
                .map(|(_, bytes)| *bytes)
                .expect("registered icon");
            assert_eq!(
                disk_bytes, embedded,
                "{file_name}: embedded bytes are stale (re-run cargo build)"
            );
        }
        assert_eq!(
            on_disk,
            own_keys.len(),
            "assets/icons contains unregistered or missing files"
        );

        // Every own path must also resolve through the composite source and
        // survive the validity checks even if no UiIcon references it yet
        // (the referenced-assets test covers the enum side).
        for &(path, _) in OWN_ICONS {
            let bytes = load_bytes(path);
            validate_monoline_svg(path, &bytes);
        }
    }

    #[test]
    fn icon_builder_sets_square_size_color_and_flex_none() {
        let color = gpui::rgb(0x8ab4f8);
        let mut element = icon(UiIcon::Graph, 16.0, color);
        let style = Styled::style(&mut element);
        assert_eq!(style.flex_grow, Some(0.0));
        assert_eq!(style.flex_shrink, Some(0.0));
        assert_eq!(style.size.width, Some(px(16.0).into()));
        assert_eq!(style.size.height, Some(px(16.0).into()));
        assert_eq!(
            style.text.as_ref().and_then(|text| text.color),
            Some(Hsla::from(color))
        );

        let hsla = Hsla {
            h: 0.58,
            s: 0.8,
            l: 0.6,
            a: 0.5,
        };
        let mut element = icon(UiIcon::Play, 18.0, hsla);
        let style = Styled::style(&mut element);
        assert_eq!(style.size.width, Some(px(18.0).into()));
        assert_eq!(style.size.height, Some(px(18.0).into()));
        assert_eq!(style.text.as_ref().and_then(|text| text.color), Some(hsla));
    }

    #[test]
    fn inherited_icon_builder_is_square_flex_none_and_forces_no_color() {
        let mut element = inherited_icon(UiIcon::Search, 16.0);
        let style = Styled::style(&mut element);
        assert_eq!(style.flex_grow, Some(0.0));
        assert_eq!(style.flex_shrink, Some(0.0));
        assert_eq!(style.size.width, Some(px(16.0).into()));
        assert_eq!(style.size.height, Some(px(16.0).into()));
        // The glyph reads window.text_style().color during paint instead of
        // freezing a rest colour into the element tree.
        assert_eq!(style.text.as_ref().and_then(|text| text.color), None);
    }
}
