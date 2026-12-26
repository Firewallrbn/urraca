//! Design system, shared with Aula, another app by the same author.
//!
//! Neutral grays, translucent glass over the desktop, content in a rounded card and one warm accent.

use gpui::{App, Global, Hsla, Pixels, WindowAppearance, hsla, px, rgba};

use crate::settings::{AppSettings, ColorScheme};

fn c(hex: u32) -> Hsla {
    rgba(hex).into()
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub glass: bool,

    /// The whole window, over the blurred desktop.
    pub window_bg: Hsla,
    /// Main card that holds the content.
    pub surface: Hsla,
    /// Raised surfaces inside the content.
    pub elevated: Hsla,
    pub elevated_hover: Hsla,
    /// Menus and dialogs.
    pub overlay: Hsla,
    pub scrim: Hsla,

    pub hover: Hsla,
    pub active: Hsla,
    pub selected: Hsla,

    pub border: Hsla,
    pub border_strong: Hsla,
    pub divider: Hsla,

    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_disabled: Hsla,

    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_soft: Hsla,
    pub on_accent: Hsla,

    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub success: Hsla,

    pub control_bg: Hsla,
    pub control_border: Hsla,
    pub input_bg: Hsla,
    pub keycap: Hsla,
}

impl Global for Theme {}

/// Background, text, accent and the swatches on its card. Every other color comes from these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    pub bg: u32,
    pub fg: u32,
    pub accent: u32,
    pub dots: [u32; 5],
}

const fn dark(
    id: &'static str,
    name: &'static str,
    bg: u32,
    fg: u32,
    accent: u32,
    dots: [u32; 5],
) -> Preset {
    Preset {
        id,
        name,
        dark: true,
        bg,
        fg,
        accent,
        dots,
    }
}

const fn light(
    id: &'static str,
    name: &'static str,
    bg: u32,
    fg: u32,
    accent: u32,
    dots: [u32; 5],
) -> Preset {
    Preset {
        id,
        name,
        dark: false,
        bg,
        fg,
        accent,
        dots,
    }
}

pub const DARK_THEMES: [Preset; 7] = [
    dark(
        "charcoal",
        "Charcoal",
        0x232120,
        0xebe6e1,
        0xef5a3c,
        [0xef5a3c, 0x93b07f, 0xbaa86b, 0x7f9cc0, 0xa98cb6],
    ),
    dark(
        "graphite",
        "Graphite",
        0x202022,
        0xf2f2f2,
        0xec4d8f,
        [0xec4d8f, 0xf08a4b, 0xf3c14b, 0x5cc98a, 0x4fc2b0],
    ),
    dark(
        "night-amber",
        "Night amber",
        0x1f1a14,
        0xf2e4c9,
        0xf5a524,
        [0xf5a524, 0xe0703c, 0xd3bb6e, 0x9db36d, 0xd98c5f],
    ),
    dark(
        "cherry",
        "Cherry",
        0x231b1c,
        0xf1e4e5,
        0xf0485f,
        [0xf0485f, 0xf08a5d, 0xe7c16b, 0x8fbf8a, 0x7fb5c9],
    ),
    dark(
        "slate",
        "Slate",
        0x1b2028,
        0xe6ebf2,
        0x4b8ef5,
        [0x4b8ef5, 0xf26b5b, 0xf0b85a, 0x5cc98a, 0x56c2d6],
    ),
    dark(
        "forest",
        "Forest",
        0x19201c,
        0xe3eee8,
        0x3fbf86,
        [0x3fbf86, 0xe8735a, 0xd9bf6a, 0x8fc1e0, 0x6fc9b8],
    ),
    dark(
        "plum",
        "Plum",
        0x211c26,
        0xece6f2,
        0xa983f5,
        [0xa983f5, 0xf0729a, 0xf0b85a, 0x6fcf97, 0x5ab8e0],
    ),
];

pub const LIGHT_THEMES: [Preset; 6] = [
    light(
        "paper",
        "Paper",
        0xfcfcfb,
        0x1d1d1f,
        0xe5533a,
        [0xe5533a, 0xe39b2d, 0x4e9a5f, 0x2f9c95, 0x3a7bd5],
    ),
    light(
        "linen",
        "Linen",
        0xf7f3ec,
        0x2b2722,
        0xc8643b,
        [0xc8643b, 0xc99436, 0x6f8f4e, 0x4a8f8a, 0x56789f],
    ),
    light(
        "cream",
        "Cream",
        0xfcf5e3,
        0x2e2718,
        0xd9822b,
        [0xd9822b, 0xc8553d, 0xb89a2e, 0x6f9a4e, 0x4f8fa0],
    ),
    light(
        "mist",
        "Mist",
        0xf3f6f8,
        0x1c232b,
        0x2f7fd6,
        [0x2f7fd6, 0xe0623f, 0xd9a032, 0x3f9e6a, 0x2c9fae],
    ),
    light(
        "mint",
        "Mint",
        0xf0f7f3,
        0x1b2a23,
        0x1f9e74,
        [0x1f9e74, 0xe06a4f, 0xd3a53a, 0x3f86c9, 0x2fa3a0],
    ),
    light(
        "blush",
        "Blush",
        0xfaf1f3,
        0x2d1f24,
        0xd6457a,
        [0xd6457a, 0xe57a4f, 0xd6a43c, 0x5f9e72, 0x4f8fc0],
    ),
];

/// The theme with that id, or the first one if it no longer exists.
pub fn preset(id: &str, dark: bool) -> &'static Preset {
    let list: &'static [Preset] = if dark { &DARK_THEMES } else { &LIGHT_THEMES };
    list.iter().find(|p| p.id == id).unwrap_or(&list[0])
}

/// Mixes two `0xRRGGBB` colors (t = 0 gives `a`, t = 1 gives `b`).
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |x: u32, s: u32| ((x >> s) & 0xff) as f32;
    let m = |s: u32| {
        (ch(a, s) + (ch(b, s) - ch(a, s)) * t)
            .round()
            .clamp(0.0, 255.0) as u32
    };
    (m(16) << 16) | (m(8) << 8) | m(0)
}

/// `0xRRGGBB` and opacity (0..=255) to a color.
pub fn rgb_a(x: u32, alpha: u32) -> Hsla {
    rgba((x << 8) | (alpha & 0xff)).into()
}

/// Relative luminance (WCAG).
fn relative_luminance(color: Hsla) -> f32 {
    let rgba = gpui::Rgba::from(color);
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgba.r) + 0.7152 * lin(rgba.g) + 0.0722 * lin(rgba.b)
}

/// Dark text reads better than white on this background.
fn prefers_dark_text(bg: Hsla) -> bool {
    let l = relative_luminance(bg);
    let white = 1.05 / (l + 0.05);
    let black = (l + 0.05) / 0.05;
    // With similar contrast, white wins: that is how buttons usually look.
    black > white * 1.6
}

impl Theme {
    pub fn new(settings: &AppSettings, system: WindowAppearance) -> Self {
        let dark = match settings.color_scheme {
            ColorScheme::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            ColorScheme::Light => false,
            ColorScheme::Dark => true,
        };
        let glass = settings.glass;
        let p = if dark {
            preset(&settings.dark_theme, true)
        } else {
            preset(&settings.light_theme, false)
        };
        let accent = rgb_a(p.accent, 0xff);
        // Text on the accent: white or dark, whichever reads better.
        let on_accent = if prefers_dark_text(accent) {
            // Almost black with a touch of the theme background.
            rgb_a(mix(p.bg, 0x000000, 0.85), 0xff)
        } else {
            c(0xffffffff)
        };
        let (bg, fg) = (p.bg, p.fg);
        let text = |t: f32| rgb_a(mix(fg, bg, t), 0xff);

        if dark {
            let window = mix(bg, 0x000000, 0.12);
            Self {
                glass,
                window_bg: rgb_a(window, if glass { 0xe8 } else { 0xff }),
                surface: rgb_a(bg, if glass { 0xe6 } else { 0xff }),
                elevated: c(0xffffff0b),
                elevated_hover: c(0xffffff12),
                overlay: rgb_a(mix(bg, 0xffffff, 0.04), 0xf5),
                scrim: c(0x00000059),
                hover: c(0xffffff0f),
                active: c(0xffffff17),
                selected: c(0xffffff2e),
                border: c(0xffffff14),
                border_strong: c(0xffffff24),
                divider: c(0xffffff0d),
                text: rgb_a(fg, 0xff),
                text_secondary: text(0.28),
                text_muted: text(0.47),
                text_disabled: text(0.66),
                accent,
                accent_hover: accent.opacity(0.88),
                accent_soft: accent.opacity(0.16),
                on_accent,
                danger: hsla(358.0 / 360.0, 0.80, 0.62, 1.0),
                danger_soft: hsla(358.0 / 360.0, 0.80, 0.62, 0.16),
                success: hsla(145.0 / 360.0, 0.55, 0.52, 1.0),
                control_bg: c(0xffffff0f),
                control_border: c(0xffffff12),
                input_bg: c(0x00000033),
                keycap: c(0xffffff14),
            }
        } else {
            let window = mix(bg, 0x000000, 0.065);
            Self {
                glass,
                window_bg: rgb_a(window, if glass { 0xc8 } else { 0xff }),
                surface: rgb_a(bg, if glass { 0xeb } else { 0xff }),
                elevated: c(0x0000000a),
                elevated_hover: c(0x00000010),
                overlay: rgb_a(mix(bg, 0xffffff, 0.5), 0xf7),
                scrim: c(0x00000026),
                hover: c(0x0000000b),
                active: c(0x00000014),
                selected: c(0x0000001c),
                border: c(0x00000014),
                border_strong: c(0x00000024),
                divider: c(0x0000000d),
                text: rgb_a(fg, 0xff),
                text_secondary: text(0.34),
                text_muted: text(0.52),
                text_disabled: text(0.7),
                accent,
                accent_hover: accent.opacity(0.9),
                accent_soft: accent.opacity(0.13),
                on_accent,
                danger: hsla(358.0 / 360.0, 0.72, 0.52, 1.0),
                danger_soft: hsla(358.0 / 360.0, 0.72, 0.52, 0.12),
                success: hsla(145.0 / 360.0, 0.55, 0.38, 1.0),
                control_bg: c(0xffffffff),
                control_border: c(0x0000001a),
                input_bg: c(0x0000000a),
                keycap: c(0x0000000f),
            }
        }
    }

    pub fn get(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    /// Height of list and sidebar rows.
    pub fn row_h(&self) -> Pixels {
        px(30.0)
    }

    pub fn radius_lg(&self) -> Pixels {
        px(12.0)
    }
}

/// The system font (SF Pro on macOS).
pub const FONT_UI: &str = ".SystemUIFont";

pub const TEXT_XS: f32 = 11.0;
pub const TEXT_SM: f32 = 12.0;
pub const TEXT_MD: f32 = 13.0;
pub const TEXT_LG: f32 = 15.0;
pub const TEXT_XL: f32 = 20.0;

#[cfg(test)]
mod tests {
    fn luminance(x: u32) -> f32 {
        let ch = |s: u32| ((x >> s) & 0xff) as f32 / 255.0;
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    }

    use super::*;

    #[test]
    fn text_on_accent_is_readable() {
        for p in DARK_THEMES.iter().chain(&LIGHT_THEMES) {
            let bg = rgb_a(p.accent, 0xff);
            let l = relative_luminance(bg);
            let fg = if prefers_dark_text(bg) { 0.0 } else { 1.0 };
            let ratio = (l.max(fg) + 0.05) / (l.min(fg) + 0.05);
            assert!(ratio >= 3.0, "{}: contrast {ratio:.2}", p.name);
        }
    }

    #[test]
    fn themes_have_unique_ids_and_readable_text() {
        for list in [&DARK_THEMES[..], &LIGHT_THEMES[..]] {
            let mut ids: Vec<_> = list.iter().map(|p| p.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), list.len());
            for p in list {
                let contrast = (luminance(p.fg) - luminance(p.bg)).abs();
                assert!(contrast > 0.7, "{} has low contrast", p.name);
                assert_eq!(p.dark, luminance(p.bg) < 0.5, "{}", p.name);
            }
        }
        assert_eq!(preset("missing", true).id, "charcoal");
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
    }
}
