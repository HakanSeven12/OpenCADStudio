//! The colours of selection windows on a light or a dark canvas.

use super::*;

/// Visual effect options for selection windows, crossings, entity highlights, and grips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionVisualOptions {
    pub area: bool,
    pub opacity: u8,
    pub window_color: u8,
    pub crossing_color: u8,
    pub highlight_color: u8,
    pub grip_size: f32,
    pub grip_color: u8,
    pub grip_hot: u8,
    pub grip_hover: u8,
    pub grip_dynamic: u8,
    /// True colours for the grips; each wins over its ACI index above.
    pub grip_rgb: Option<[u8; 3]>,
    pub grip_hot_rgb: Option<[u8; 3]>,
    pub grip_hover_rgb: Option<[u8; 3]>,
}

impl Default for SelectionVisualOptions {
    fn default() -> Self {
        Self {
            area: true,
            opacity: 12,
            window_color: 0,
            crossing_color: 0,
            highlight_color: 0,
            grip_size: 5.0,
            grip_color: 0,
            grip_hot: 0,
            grip_hover: 0,
            grip_dynamic: 140,
            grip_rgb: None,
            grip_hot_rgb: None,
            grip_hover_rgb: None,
        }
    }
}

/// Standard CAD crossing selection color (emerald green: `#33B870` / RGB `0.20, 0.72, 0.44`).
pub const DEFAULT_CROSSING_COLOR: Color = Color {
    r: 0.20,
    g: 0.72,
    b: 0.44,
    a: 1.0,
};

/// Standard CAD window selection color (cobalt blue: `#3370B8` / RGB `0.20, 0.44, 0.72`).
pub const DEFAULT_WINDOW_COLOR: Color = Color {
    r: 0.20,
    g: 0.44,
    b: 0.72,
    a: 1.0,
};

/// Returns the curated (crossing_color, window_color) pair tailored for a specific theme.
/// Crossing is always a theme-harmonious green/teal variant, and Window is always a theme-harmonious blue/cyan variant.
pub fn theme_selection_colors(theme: &Theme) -> (Color, Color) {
    match theme {
        Theme::Dark => (DEFAULT_CROSSING_COLOR, DEFAULT_WINDOW_COLOR),
        Theme::Light => (
            Color::from_rgb(0.12, 0.52, 0.30), // Engineering Forest Green
            Color::from_rgb(0.13, 0.40, 0.70), // Engineering Blueprint Blue
        ),
        Theme::Oxocarbon => (
            Color::from_rgb(0.26, 0.75, 0.40), // Oxocarbon Green (#42be65)
            Color::from_rgb(0.20, 0.69, 1.00), // Oxocarbon Vibrant Cyan (#33b1ff)
        ),
        Theme::Dracula => (
            Color::from_rgb(0.31, 0.98, 0.48), // Dracula Neon Green (#50fa7b)
            Color::from_rgb(0.54, 0.91, 0.99), // Dracula Vibrant Cyan (#8be9fd)
        ),
        Theme::Nord => (
            Color::from_rgb(0.64, 0.75, 0.55), // Nord Aurora Green (#a3be8c)
            Color::from_rgb(0.53, 0.75, 0.82), // Nord Frost Cyan (#88c0d0)
        ),
        Theme::GruvboxDark => (
            Color::from_rgb(0.72, 0.73, 0.15), // Gruvbox Bright Green (#b8bb26)
            Color::from_rgb(0.51, 0.65, 0.60), // Gruvbox Blue/Aqua (#83a598)
        ),
        Theme::GruvboxLight => (
            Color::from_rgb(0.47, 0.46, 0.05), // Gruvbox Dark Olive Green (#78750d)
            Color::from_rgb(0.03, 0.40, 0.47), // Gruvbox Deep Teal (#076678)
        ),
        Theme::SolarizedDark => (
            Color::from_rgb(0.52, 0.60, 0.00), // Solarized Green (#859900)
            Color::from_rgb(0.15, 0.55, 0.82), // Solarized Blue (#268bd2)
        ),
        Theme::SolarizedLight => (
            Color::from_rgb(0.44, 0.53, 0.00), // Solarized Deep Green (#708700)
            Color::from_rgb(0.12, 0.47, 0.72), // Solarized Deep Blue (#1f78b8)
        ),
        Theme::TokyoNight | Theme::TokyoNightStorm => (
            Color::from_rgb(0.45, 0.85, 0.79), // Tokyo Night Teal Green (#73daca)
            Color::from_rgb(0.48, 0.64, 0.97), // Tokyo Night Electric Blue (#7aa2f7)
        ),
        Theme::TokyoNightLight => (
            Color::from_rgb(0.22, 0.45, 0.37), // Tokyo Night Dark Teal (#38735e)
            Color::from_rgb(0.20, 0.35, 0.60), // Tokyo Night Deep Blue (#335999)
        ),
        Theme::KanagawaWave => (
            Color::from_rgb(0.60, 0.73, 0.42), // Spring Green (#98bb6c)
            Color::from_rgb(0.49, 0.61, 0.85), // Crystal Blue (#7e9cd8)
        ),
        Theme::KanagawaDragon => (
            Color::from_rgb(0.53, 0.66, 0.53), // Dragon Green (#87a987)
            Color::from_rgb(0.40, 0.52, 0.58), // Dragon Blue (#668594)
        ),
        Theme::KanagawaLotus => (
            Color::from_rgb(0.38, 0.49, 0.25), // Lotus Deep Green (#617d40)
            Color::from_rgb(0.24, 0.38, 0.53), // Lotus Deep Blue (#3d6187)
        ),
        Theme::CatppuccinMocha => (
            Color::from_rgb(0.65, 0.89, 0.63), // Mocha Green (#a6e3a1)
            Color::from_rgb(0.54, 0.71, 0.98), // Mocha Sapphire (#89b4fa)
        ),
        Theme::CatppuccinMacchiato => (
            Color::from_rgb(0.65, 0.85, 0.58), // Macchiato Green (#a6da95)
            Color::from_rgb(0.54, 0.68, 0.96), // Macchiato Blue (#8aadf4)
        ),
        Theme::CatppuccinFrappe => (
            Color::from_rgb(0.65, 0.82, 0.54), // Frappe Green (#a6d189)
            Color::from_rgb(0.55, 0.67, 0.93), // Frappe Blue (#8caaee)
        ),
        Theme::CatppuccinLatte => (
            Color::from_rgb(0.25, 0.63, 0.17), // Latte Green (#40a02b)
            Color::from_rgb(0.12, 0.40, 0.96), // Latte Blue (#1e66f5)
        ),
        Theme::Moonfly => (
            Color::from_rgb(0.55, 0.78, 0.37), // Moonfly Lime Green (#8cc85f)
            Color::from_rgb(0.50, 0.63, 1.00), // Moonfly Sky Blue (#80a0ff)
        ),
        Theme::Nightfly => (
            Color::from_rgb(0.13, 0.85, 0.43), // Nightfly Emerald (#21d96e)
            Color::from_rgb(0.51, 0.67, 1.00), // Nightfly Electric Blue (#82aaff)
        ),
        Theme::Ferra => (
            Color::from_rgb(0.69, 0.87, 0.63), // Ferra Sage Green (#b1dda1)
            Color::from_rgb(0.69, 0.84, 0.97), // Ferra Ice Blue (#b1d5f7)
        ),
        _ => (DEFAULT_CROSSING_COLOR, DEFAULT_WINDOW_COLOR),
    }
}

/// Selection colors for light surfaces (paper space sheet or user-configured light model space background).
/// Uses deep-contrast pairs for the six light themes and the shared engineering pair (#1F854D / #2166B3)
/// for dark themes rendered on a light canvas.
pub fn light_canvas_color(crossing: bool, theme: &Theme) -> Color {
    let (crossing_color, window_color) = match theme {
        Theme::Light => (
            Color::from_rgb8(0x1F, 0x85, 0x4D), // Engineering Forest Green (#1F854D)
            Color::from_rgb8(0x21, 0x66, 0xB3), // Engineering Blueprint Blue (#2166B3)
        ),
        Theme::GruvboxLight => (
            Color::from_rgb8(0x78, 0x75, 0x0D), // Gruvbox Dark Olive Green (#78750d)
            Color::from_rgb8(0x07, 0x66, 0x78), // Gruvbox Deep Teal (#076678)
        ),
        Theme::SolarizedLight => (
            Color::from_rgb8(0x70, 0x87, 0x00), // Solarized Deep Green (#708700)
            Color::from_rgb8(0x1F, 0x78, 0xB8), // Solarized Deep Blue (#1f78b8)
        ),
        Theme::TokyoNightLight => (
            Color::from_rgb8(0x38, 0x73, 0x5E), // Tokyo Night Dark Teal (#38735e)
            Color::from_rgb8(0x33, 0x59, 0x99), // Tokyo Night Deep Blue (#335999)
        ),
        Theme::KanagawaLotus => (
            Color::from_rgb8(0x61, 0x7D, 0x40), // Lotus Deep Green (#617d40)
            Color::from_rgb8(0x3D, 0x61, 0x87), // Lotus Deep Blue (#3d6187)
        ),
        Theme::CatppuccinLatte => (
            Color::from_rgb8(0x40, 0xA0, 0x2B), // Latte Green (#40a02b)
            Color::from_rgb8(0x1E, 0x66, 0xF5), // Latte Blue (#1e66f5)
        ),
        Theme::Dark
        | Theme::Oxocarbon
        | Theme::Dracula
        | Theme::Nord
        | Theme::GruvboxDark
        | Theme::SolarizedDark
        | Theme::TokyoNight
        | Theme::TokyoNightStorm
        | Theme::KanagawaWave
        | Theme::KanagawaDragon
        | Theme::CatppuccinMocha
        | Theme::CatppuccinMacchiato
        | Theme::CatppuccinFrappe
        | Theme::Moonfly
        | Theme::Nightfly
        | Theme::Ferra
        | Theme::Custom(_) => (
            Color::from_rgb8(0x1F, 0x85, 0x4D), // Shared engineering crossing (#1F854D)
            Color::from_rgb8(0x21, 0x66, 0xB3), // Shared engineering window (#2166B3)
        ),
    };
    if crossing {
        crossing_color
    } else {
        window_color
    }
}

/// Calculates the fill opacity for selection marquees.
/// The 1.35× scale and 0.45 ceiling on light canvases compensate for the reduced
/// perceived contrast of translucent fills on light surfaces, ensuring the fill
/// remains perceptible without washing out underlying drawing geometry.
pub fn selection_fill_alpha(user_opacity_percent: f32, canvas_light: bool) -> f32 {
    let base = (user_opacity_percent / 100.0).clamp(0.0, 1.0);
    if canvas_light {
        (base * 1.35).clamp(0.0, 0.45)
    } else {
        base
    }
}

/// Resolve the base color for selection marquee / polygon.
/// Resolves in this priority order:
/// 1. User ACI override (if custom > 0)
/// 2. Light-canvas palette (if canvas background is light)
/// 3. Theme curated palette (for dark/normal canvas)
pub fn resolve_selection_base_color(
    crossing: bool,
    theme: &Theme,
    visual: &SelectionVisualOptions,
    canvas_bg: [f32; 4],
) -> Color {
    let custom = if crossing {
        visual.crossing_color
    } else {
        visual.window_color
    };
    // ACI 0 (BYBLOCK) and 256 (BYLAYER) are not explicit overrides;
    // the sysvar uses 0 as the unset sentinel; valid user picks are 1..=255.
    if custom > 0 {
        if let Some((r, g, b)) = document::types::aci_table::aci_to_rgb(custom) {
            return Color::from_rgb8(r, g, b);
        }
    }
    if crate::ui::style::common::canvas_is_light(canvas_bg) {
        return light_canvas_color(crossing, theme);
    }
    let (theme_crossing, theme_window) = theme_selection_colors(theme);
    if crossing {
        theme_crossing
    } else {
        theme_window
    }
}
