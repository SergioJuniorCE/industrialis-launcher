//! UI bridge over `industrialis-core` theme tokens.
//!
//! Every color in the UI comes from here — no hardcoded hex in views.

use gpui::{px, Pixels, Rgba};
use industrialis_core::launcher_settings::WindowMaterial;
use industrialis_core::theme::{
    merge_overrides_into_tokens, resolve_preset_or_default, tokens_for_preset, ThemeTokens,
};

/// FIELD_SKIN and caution bands from ff.bio/r/eva-ui.json and eva-hex-field.json.
#[derive(Clone, Copy)]
pub struct HexPalette {
    pub frame: Rgba,
    pub background: [Rgba; 3],
    pub wire: [Rgba; 4],
    pub wire_width: f32,
    pub ruler_width: f32,
    pub ruler_alpha: f32,
    pub cells: [Rgba; 3],
    pub bloom: Rgba,
    /// Vertical grille and horizontal scanline opacity.
    pub grille: [f32; 2],
    /// The original skin glows; modern and mono turn halation off.
    pub glow: bool,
    pub stripe: Rgba,
    /// Stripe repeat and stripe share of it; modern and mono use a 1 px hatch.
    pub stripe_pitch: f32,
    pub stripe_fill: f32,
    pub band: Rgba,
    pub border: Rgba,
    pub plate: Rgba,
    pub label: Rgba,
    pub eyebrow: Rgba,
    pub original: bool,
}
#[derive(Debug, Clone)]
pub struct ActiveTheme {
    pub tokens: ThemeTokens,
    pub editor_theme: Option<serde_json::Value>,
    pub window_material: WindowMaterial,
    pub window_tint_opacity: u8,
    /// Preset fonts; `None` keeps the platform defaults.
    pub font_family: Option<gpui::SharedString>,
    pub mono_font_family: Option<gpui::SharedString>,
    #[allow(dead_code)]
    pub dark: bool,
    #[allow(dead_code)]
    pub preset_id: String,
}

impl ActiveTheme {
    pub fn hex_palette(
        &self,
        mode: industrialis_core::launcher_settings::HexMode,
        style: industrialis_core::launcher_settings::HexStyle,
    ) -> HexPalette {
        use crate::ui::tint;
        use gpui::{rgb, rgba};
        use industrialis_core::launcher_settings::{HexMode, HexStyle};
        let dark = self.dark;
        let surface = |hex: u32| {
            if dark {
                self.window_surface(rgb(hex))
            } else {
                self.window_background()
            }
        };
        let wires = |hexes: [u32; 4], alpha: f32| {
            hexes.map(|hex| tint(rgb(hex), if dark { alpha } else { 0.32 }))
        };
        let spread = mode == HexMode::Spread;
        let breach = mode != HexMode::Operation;
        let mut palette = match style {
            HexStyle::Original => HexPalette {
                frame: rgb(0xe06a26),
                background: [0x08051a, 0x04080b, 0x051408].map(surface),
                wire: wires([0x2f3ac2, 0x1f6192, 0x1e8e62, 0x2ac448], 0.72),
                wire_width: 1.05,
                ruler_width: 1.5,
                ruler_alpha: 0.92,
                cells: if breach {
                    [0xf2322cf2, 0xa41e1ac2, 0x4c111180]
                } else {
                    [0xf4662af0, 0xba3a1eb8, 0x601c1270]
                }
                .map(rgba),
                bloom: if breach {
                    rgba(0xeb2a223d)
                } else {
                    rgba(0xf46c2a38)
                },
                grille: [0.2, 0.1],
                glow: true,
                stripe: rgb(0xeaa626),
                stripe_pitch: 25.0 / 0.8829476, // CSS gradient at -62 degrees
                stripe_fill: 0.52,
                band: rgb(0x47190d),
                border: rgb(0xf08724),
                plate: rgb(0x3d0e0a),
                label: rgb(0xf49058),
                eyebrow: rgb(0xff9d4c),
                original: true,
            },
            HexStyle::Modern | HexStyle::Mono => {
                let modern = style == HexStyle::Modern;
                let line = self.border();
                HexPalette {
                    frame: line,
                    background: [surface(if modern { 0x18181b } else { 0x171717 }); 3],
                    wire: if modern {
                        wires([0x5a69c4, 0x4b58a8, 0x3f4a8f, 0x353f7a], 0.55)
                    } else {
                        wires([0x6a6a6a, 0x5c5c5c, 0x505050, 0x464646], 0.7)
                    },
                    wire_width: 1.,
                    ruler_width: 1.,
                    ruler_alpha: 0.9,
                    cells: match (modern, breach) {
                        (true, true) => [0xe0361cf5, 0x962613d1, 0x54180cb3],
                        (true, false) => [0xd5b465f5, 0xe0361cc7, 0x7e1f108c],
                        (false, true) => [0xfffffffa, 0xaaaaaad6, 0x585858b3],
                        (false, false) => [0xf0f0f0f5, 0x969696c7, 0x4e4e4e99],
                    }
                    .map(rgba),
                    // shortcut: the post-processing bloom tint is not published; reuse the hot cell colour.
                    bloom: match (modern, breach) {
                        (true, true) => rgba(0xe0361c1f),
                        (true, false) => rgba(0xd5b46514),
                        (false, true) => rgba(0xffffff14),
                        (false, false) => rgba(0xf0f0f00d),
                    },
                    grille: [0., 0.],
                    glow: false,
                    stripe: line,
                    stripe_pitch: 10.,
                    stripe_fill: 0.1,
                    band: self.window_background(),
                    border: line,
                    plate: self.card(),
                    label: self.foreground(),
                    eyebrow: self.foreground(),
                    original: false,
                }
            }
        };
        if spread {
            let (background, wire) = match style {
                HexStyle::Original => (0x050506, 0x848a9680),
                HexStyle::Modern => (0x18181b, 0xa1a1aa52),
                HexStyle::Mono => (0x171717, 0x96969666),
            };
            palette.background = [surface(background); 3];
            palette.wire = [if dark {
                rgba(wire)
            } else {
                tint(rgba(wire), 0.32)
            }; 4];
            palette.wire_width = 1.;
        }
        palette
    }
    pub fn from_preferences(
        settings: &industrialis_core::launcher_settings::LauncherSettingsData,
    ) -> Self {
        let dark = settings.theme_mode == industrialis_core::launcher_settings::ThemeMode::Dark;
        let mut theme = Self::from_settings(
            if dark { "dark" } else { "light" },
            &settings.theme_preset,
            &settings.theme_overrides.as_pairs(),
        );
        if let Some(preset) = settings
            .custom_theme_presets
            .iter()
            .filter(|raw| raw["id"].as_str() == Some(&settings.theme_preset))
            .find_map(|raw| {
                serde_json::from_value::<industrialis_core::theme::ThemePreset>(raw.clone()).ok()
            })
        {
            let tokens = tokens_for_preset(&preset, dark);
            if industrialis_core::theme::is_valid_theme_tokens(&tokens) {
                theme.tokens =
                    merge_overrides_into_tokens(tokens, &settings.theme_overrides.as_pairs());
                theme.font_family = preset.font_family.map(Into::into);
                theme.mono_font_family = preset.mono_font_family.map(Into::into);
                theme.preset_id = preset.id;
            }
        }
        if let Some(raw) = settings
            .custom_theme_presets
            .iter()
            .find(|raw| raw["id"].as_str() == Some(&settings.theme_preset))
        {
            let mode_matches = raw["openvsx"]["mode"]
                .as_str()
                .is_none_or(|mode| (mode == "dark") == dark);
            if mode_matches {
                theme.editor_theme = raw.get("editorTheme").filter(|v| v.is_object()).cloned();
            }
        }
        theme
    }
    pub fn from_settings(
        theme_mode: &str,
        preset_id: &str,
        overrides: &[(String, String)],
    ) -> Self {
        let dark = theme_mode != "light";
        let preset = resolve_preset_or_default(preset_id);
        let tokens = merge_overrides_into_tokens(tokens_for_preset(&preset, dark), overrides);
        Self {
            tokens,
            editor_theme: None,
            window_material: WindowMaterial::Opaque,
            window_tint_opacity: 60,
            font_family: preset.font_family.clone().map(Into::into),
            mono_font_family: preset.mono_font_family.clone().map(Into::into),
            dark,
            preset_id: preset.id.clone(),
        }
    }

    /// UI family for the whole window.
    pub fn ui_font(&self) -> gpui::SharedString {
        self.font_family
            .as_deref()
            .map_or_else(|| "Segoe UI Variable".into(), platform_family)
    }

    /// Monospace family for code, logs and readouts.
    pub fn mono_font(&self) -> gpui::SharedString {
        self.mono_font_family
            .as_deref()
            .map_or_else(|| crate::input::code_font_family().into(), platform_family)
    }

    pub fn code_background(&self) -> Rgba {
        if self.editor_theme.is_some() {
            self.background()
        } else {
            editor_background(self.dark)
        }
    }
    pub fn code_active_background(&self) -> Rgba {
        self.editor_theme
            .as_ref()
            .and_then(|raw| raw["colors"]["editor.lineHighlightBackground"].as_str())
            .and_then(|color| {
                industrialis_core::vscode_theme::opaque_color(color, &self.tokens.background)
            })
            .map(|color| parse_hex(&color))
            .unwrap_or_else(|| {
                if self.editor_theme.is_some() {
                    self.code_background()
                } else {
                    editor_active_background(self.dark)
                }
            })
    }

    fn hex(&self, value: &str) -> Rgba {
        parse_hex(value)
    }

    pub fn background(&self) -> Rgba {
        self.hex(&self.tokens.background)
    }

    /// Tint the window only; controls, text, icons and popovers stay opaque.
    pub fn window_background(&self) -> Rgba {
        self.window_surface(self.background())
    }

    pub fn window_surface(&self, mut color: Rgba) -> Rgba {
        if self.window_material != WindowMaterial::Opaque {
            color.a *= f32::from(self.window_tint_opacity) / 100.0;
        }
        color
    }

    /// Chrome overlays the root tint, so use a lighter layer here.
    pub fn chrome_background(&self) -> Rgba {
        let mut color = self.card();
        if self.window_material != WindowMaterial::Opaque {
            color.a = 0.24;
        }
        color
    }
    pub fn foreground(&self) -> Rgba {
        self.hex(&self.tokens.foreground)
    }
    pub fn card(&self) -> Rgba {
        self.hex(&self.tokens.card)
    }
    pub fn card_foreground(&self) -> Rgba {
        self.hex(&self.tokens.card_foreground)
    }
    #[allow(dead_code)]
    pub fn popover(&self) -> Rgba {
        self.hex(&self.tokens.popover)
    }
    pub fn primary(&self) -> Rgba {
        self.hex(&self.tokens.primary)
    }
    pub fn primary_foreground(&self) -> Rgba {
        readable_color(
            self.hex(&self.tokens.primary_foreground),
            self.primary(),
            4.5,
        )
    }
    pub fn secondary(&self) -> Rgba {
        self.hex(&self.tokens.secondary)
    }
    pub fn secondary_foreground(&self) -> Rgba {
        self.hex(&self.tokens.secondary_foreground)
    }
    pub fn muted(&self) -> Rgba {
        self.hex(&self.tokens.muted)
    }
    pub fn muted_foreground(&self) -> Rgba {
        self.hex(&self.tokens.muted_foreground)
    }
    pub fn accent(&self) -> Rgba {
        self.hex(&self.tokens.accent)
    }
    pub fn accent_foreground(&self) -> Rgba {
        self.hex(&self.tokens.accent_foreground)
    }
    pub fn destructive(&self) -> Rgba {
        self.hex(&self.tokens.destructive)
    }
    pub fn destructive_foreground(&self) -> Rgba {
        self.hex(&self.tokens.destructive_foreground)
    }
    pub fn border(&self) -> Rgba {
        self.hex(&self.tokens.border)
    }
    pub fn ring(&self) -> Rgba {
        self.hex(&self.tokens.ring)
    }
    #[allow(dead_code)]
    pub fn input(&self) -> Rgba {
        self.hex(&self.tokens.input)
    }

    /// Imported editor themes can supply a fill color as their input token.
    /// Keep actionable outlines visible without changing the saved palette.
    pub fn control_border(&self, surface: Rgba) -> Rgba {
        readable_color(self.input(), surface, 3.0)
    }

    /// `radius` token (`0.5rem` / `12px`) → pixels (1rem = 16px, like the web).
    pub fn radius(&self) -> Pixels {
        parse_radius(&self.tokens.radius)
    }
}

pub fn editor_background(dark: bool) -> Rgba {
    gpui::rgb(if dark { 0x0b0f13 } else { 0xf8fafc })
}

pub fn editor_active_background(dark: bool) -> Rgba {
    gpui::rgb(if dark { 0x161d24 } else { 0xe8edf2 })
}

pub fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
    let luminance = |color: Rgba| {
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Preserve the chosen hue while meeting contrast against the given surface.
pub fn readable_color(color: Rgba, background: Rgba, minimum: f32) -> Rgba {
    if contrast_ratio(color, background) >= minimum {
        return color;
    }
    let light = gpui::rgb(0xfefefe);
    let dark = gpui::rgb(0x010203);
    let target = if contrast_ratio(light, background) > contrast_ratio(dark, background) {
        light
    } else {
        dark
    };
    for step in 1..=20 {
        let t = step as f32 / 20.;
        let candidate = Rgba {
            r: color.r + (target.r - color.r) * t,
            g: color.g + (target.g - color.g) * t,
            b: color.b + (target.b - color.b) * t,
            a: 1.,
        };
        if contrast_ratio(candidate, background) >= minimum {
            return candidate;
        }
    }
    target
}

fn hex_digit(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => 0,
    }
}

pub fn parse_hex(value: &str) -> Rgba {
    // Invalid values render magenta so theme bugs scream during review.
    const INVALID: Rgba = Rgba {
        r: 1.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let bytes = value.trim().as_bytes();
    let hex: &[u8] = bytes.strip_prefix(b"#").unwrap_or(bytes);
    if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.iter().all(|b| b.is_ascii_hexdigit()) {
        return INVALID;
    }
    let channel = |pair: &[u8]| -> f32 {
        let (hi, lo) = match pair {
            [h, l] => (*h, *l),
            [h] => (*h, *h),
            _ => (0, 0),
        };
        f32::from(hex_digit(hi) * 16 + hex_digit(lo)) / 255.0
    };
    let (r, g, b) = match hex.len() {
        3 | 4 => (
            channel(&hex[0..1]),
            channel(&hex[1..2]),
            channel(&hex[2..3]),
        ),
        _ => (
            channel(&hex[0..2]),
            channel(&hex[2..4]),
            channel(&hex[4..6]),
        ),
    };
    Rgba { r, g, b, a: 1.0 }
}

pub fn parse_radius(value: &str) -> Pixels {
    let value = value.trim();
    if let Some(number) = value
        .strip_suffix("rem")
        .and_then(|n| n.parse::<f32>().ok())
    {
        return px(number * 16.0);
    }
    if let Some(number) = value.strip_suffix("px").and_then(|n| n.parse::<f32>().ok()) {
        return px(number);
    }
    px(6.0)
}

/// gpui's DirectWrite backend matches WWS family names at normal width, so the
/// bundled width variants are only reachable through their WWS family there.
/// shortcut: one known alias; extend the match if more width-variant fonts are bundled.
pub(crate) fn platform_family(name: &str) -> gpui::SharedString {
    match name {
        "Barlow Condensed" if cfg!(target_os = "windows") => "Barlow".into(),
        _ => name.to_string().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_button_text_and_sandstone_surfaces_have_readable_contrast() {
        for mode in ["dark", "light"] {
            for preset in industrialis_core::theme::builtin_presets() {
                let theme = ActiveTheme::from_settings(mode, &preset.id, &[]);
                assert!(
                    contrast_ratio(theme.primary_foreground(), theme.primary()) >= 4.49,
                    "{mode} {} button contrast {}",
                    preset.id,
                    contrast_ratio(theme.primary_foreground(), theme.primary())
                );
            }
            let theme = ActiveTheme::from_settings(mode, "sandstone", &[]);
            assert!(contrast_ratio(theme.foreground(), theme.background()) >= 7.);
            assert!(contrast_ratio(theme.muted_foreground(), theme.card()) >= 4.5);
            assert!(contrast_ratio(theme.border(), theme.card()) >= 3.);
        }
    }

    #[test]
    fn action_borders_stay_visible_with_imported_input_fill_colors() {
        for (dark, background, input, foreground) in [
            (true, "#303446", "#292c3c", "#c6d0f5"),
            (false, "#eff1f5", "#e6e9ef", "#4c4f69"),
        ] {
            let document = serde_json::json!({"colors": {
                "editor.background": background,
                "editor.foreground": foreground,
                "editorWidget.background": background,
                "input.background": input,
                "list.hoverBackground": input,
            }});
            let mut theme =
                ActiveTheme::from_settings(if dark { "dark" } else { "light" }, "monochrome", &[]);
            theme.tokens = industrialis_core::vscode_theme::convert(&document, dark);
            let saved_tokens = theme.tokens.clone();
            for surface in [theme.card(), theme.accent()] {
                assert!(contrast_ratio(theme.control_border(surface), surface) >= 3.0);
            }
            assert_eq!(
                theme.tokens, saved_tokens,
                "Presentation must not rewrite imported colors"
            );
        }
        for preset in industrialis_core::theme::builtin_presets() {
            for mode in ["dark", "light"] {
                let theme = ActiveTheme::from_settings(mode, &preset.id, &[]);
                for surface in [theme.card(), theme.accent()] {
                    assert!(contrast_ratio(theme.control_border(surface), surface) >= 3.0);
                }
            }
        }
    }

    #[test]
    fn preset_fonts_resolve_with_platform_fallback() {
        let eva = ActiveTheme::from_settings("dark", "evangelion", &[]);
        let barlow = if cfg!(target_os = "windows") {
            "Barlow"
        } else {
            "Barlow Condensed"
        };
        assert_eq!(eva.ui_font().as_ref(), barlow);
        assert_eq!(eva.mono_font().as_ref(), "Share Tech Mono");
        let plain = ActiveTheme::from_settings("dark", "industrialis", &[]);
        assert_eq!(plain.ui_font().as_ref(), "Segoe UI Variable");
        assert_eq!(plain.mono_font().as_ref(), crate::input::code_font_family());
    }

    #[test]
    fn parses_hex_forms() {
        let white = parse_hex("#fafafa");
        assert!((white.r - 0.980).abs() < 0.01);
        assert_eq!(
            parse_hex("#000"),
            Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0
            }
        );
        // Invalid values render magenta so theme bugs scream during review.
        assert_eq!(
            parse_hex("nope"),
            Rgba {
                r: 1.0,
                g: 0.0,
                b: 1.0,
                a: 1.0
            }
        );
    }

    #[test]
    fn parses_radius() {
        assert_eq!(parse_radius("0.5rem"), px(8.0));
        assert_eq!(parse_radius("12px"), px(12.0));
    }

    #[test]
    fn industrialis_dark_uses_foundry_tokens() {
        let theme = ActiveTheme::from_settings("dark", "industrialis", &[]);
        assert_eq!(theme.tokens.primary, "#f5a524");
        assert_eq!(theme.tokens.background, "#0a0b0d");
        assert!(contrast_ratio(theme.foreground(), theme.background()) >= 12.0);
        assert!(contrast_ratio(theme.muted_foreground(), theme.card()) >= 4.5);
    }

    #[test]
    fn native_materials_tint_surfaces_without_fading_content() {
        for mode in ["dark", "light"] {
            let mut theme = ActiveTheme::from_settings(mode, "industrialis", &[]);
            assert_eq!(theme.window_background(), theme.background());
            assert_eq!(theme.chrome_background(), theme.card());
            for material in [WindowMaterial::Frosted, WindowMaterial::Mica] {
                theme.window_material = material;
                theme.window_tint_opacity = 40;
                assert_eq!(theme.window_background().a, 0.4);
                assert_eq!(theme.window_background().r, theme.background().r);
                assert_eq!(theme.chrome_background().a, 0.24);
                assert_eq!(theme.foreground().a, 1.0);
                assert_eq!(theme.primary().a, 1.0);
                assert_eq!(theme.popover().a, 1.0);
            }
            theme.window_material = WindowMaterial::Opaque;
            assert_eq!(theme.window_background(), theme.background());
        }
    }
}
