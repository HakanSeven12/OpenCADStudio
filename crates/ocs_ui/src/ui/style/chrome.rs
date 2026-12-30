//! Colour tokens of the window chrome (ribbon, menu bar and their popups).
//!
//! The surfaces (bars, panels, hover, borders) come from the theme's
//! background alone: its OKLCH lightness moved a fixed step, lighter on a
//! dark theme and darker on a light one, with its hue kept (see
//! [`super::readable::surface`]). The text colour has no part in them, so a
//! theme's text can change without the ribbon changing shade. The steps are
//! those of the prototype design, the Studio Dark theme.
//!
//! The text tokens mix the theme's background and text colours:
//! `mix(bg, fg, t)` per channel, clamped, and are kept readable.

use iced::{Color, Theme};

/// `bg` moved towards `fg` by `t` per channel, clamped to the colour range,
/// as solid as `bg`.
pub fn mix(bg: Color, fg: Color, t: f32) -> Color {
    let channel = |b: f32, f: f32| (b + (f - b) * t).clamp(0.0, 1.0);
    Color {
        r: channel(bg.r, fg.r),
        g: channel(bg.g, fg.g),
        b: channel(bg.b, fg.b),
        a: bg.a,
    }
}

/// A text colour: the background mixed towards the text by `t`.
fn token(theme: &Theme, t: f32) -> Color {
    let background = theme.palette().background.base;
    Color {
        a: background.text.a,
        ..mix(background.color, background.text, t)
    }
}

/// A surface `step` of OKLCH lightness away from the background.
fn step(theme: &Theme, by: f32) -> Color {
    super::readable::surface(theme, by)
}

/// Lines between bars; the darkest recess (a step back from the bars).
pub fn page(theme: &Theme) -> Color {
    step(theme, -0.070)
}

/// Menu-bar and tab-row background.
pub fn bar(theme: &Theme) -> Color {
    theme.palette().background.base.color
}

/// Panel title strip.
pub fn title_bar(theme: &Theme) -> Color {
    step(theme, 0.039)
}

/// Ribbon tool area, active tab, popups.
pub fn panel(theme: &Theme) -> Color {
    step(theme, 0.073)
}

/// Panel body while its slide-out is open and unpinned.
pub fn open_panel(theme: &Theme) -> Color {
    step(theme, 0.107)
}

/// Hover and pressed background.
pub fn hover(theme: &Theme) -> Color {
    step(theme, 0.135)
}

/// Popup and control borders.
pub fn border(theme: &Theme) -> Color {
    step(theme, 0.175)
}

/// Hover outline of buttons.
pub fn hover_border(theme: &Theme) -> Color {
    step(theme, 0.199)
}

/// The indent guide of the picked row's branch.
pub fn guide_lit(theme: &Theme) -> Color {
    step(theme, 0.33)
}

/// Section labels, shortcut text.
pub fn muted(theme: &Theme) -> Color {
    super::readable::at_least_muted(token(theme, 0.652), theme)
}

/// Panel title text.
pub fn title_text(theme: &Theme) -> Color {
    super::readable::at_least_muted(token(theme, 0.714), theme)
}

/// Inactive tab and menu-bar text.
pub fn tab_text(theme: &Theme) -> Color {
    super::readable::at_least_muted(token(theme, 0.859), theme)
}

/// Button labels.
pub fn text(theme: &Theme) -> Color {
    token(theme, 1.0)
}

/// Active and hovered text.
pub fn strong(theme: &Theme) -> Color {
    token(theme, 1.154)
}

pub fn accent(theme: &Theme) -> Color {
    theme.palette().primary.base.color
}

/// Text and icons on an accent fill (a primary button).
pub fn on_accent(theme: &Theme) -> Color {
    theme.palette().primary.base.text
}

pub fn danger(theme: &Theme) -> Color {
    theme.palette().danger.base.color
}

/// A caution: a choice that does not hold for now.
pub fn warning(theme: &Theme) -> Color {
    theme.palette().warning.base.color
}

/// The soft shadow under something that stands free over the page (the
/// Customize window's ribbon panels): stronger in a dark theme.
pub fn shadow(theme: &Theme) -> iced::Shadow {
    iced::Shadow {
        color: Color {
            a: if is_dark(theme) { 0.35 } else { 0.12 },
            ..Color::BLACK
        },
        offset: iced::Vector::new(0.0, 6.0),
        blur_radius: 18.0,
    }
}

/// Whether the theme is a dark one (light text on a dark background).
pub fn is_dark(theme: &Theme) -> bool {
    let c = theme.palette().background.base.color;
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b < 0.5
}

/// A good outcome: a live connection, a step that worked.
pub fn success(theme: &Theme) -> Color {
    theme.palette().success.base.color
}

/// Background of a lit button: the command it runs is running, or the
/// switch it shows is on. The panel tinted with the accent.
pub fn lit(theme: &Theme) -> Color {
    mix(panel(theme), accent(theme), 0.25)
}

/// Outline of a lit button.
pub fn lit_border(theme: &Theme) -> Color {
    mix(panel(theme), accent(theme), 0.7)
}

// ── Palette area (strip, docked palettes, Properties, drawing tabs) ──────
//
// The prototype "palettes up to the ribbon" names its own surfaces. Where
// one is within a step of a chrome surface it is that surface, so the
// palettes and the ribbon stay one family; the others are steps of their
// own, by the same OKLCH rule, so every theme follows.

/// Palette background, its title bar, the open strip group and the active
/// drawing tab.
pub fn surface(theme: &Theme) -> Color {
    // See-through, only the frame of the box paints it: once more in every
    // cell would make it solid again.
    if opacity(theme) < 1.0 {
        Color::TRANSPARENT
    } else {
        panel(theme)
    }
}

/// How solid what is drawn in `theme` is (see [`see_through`]).
pub fn opacity(theme: &Theme) -> f32 {
    theme.palette().background.base.text.a
}

/// `theme` for a box that lets the drawing through: all of it, its texts
/// too, `opacity` solid.
pub fn see_through(theme: &Theme, opacity: f32) -> Theme {
    use iced::theme::palette::{Pair, Swatch};
    let mut palette = *theme.palette();
    let fade = |pair: &mut Pair, fill: f32| {
        pair.color.a *= fill;
        pair.text.a *= opacity;
    };
    let background = &mut palette.background;
    for pair in [
        &mut background.base,
        &mut background.weakest,
        &mut background.weaker,
        &mut background.weak,
        &mut background.neutral,
        &mut background.strong,
        &mut background.stronger,
        &mut background.strongest,
    ] {
        // Bars and lines lie on the frame, which is there already.
        fade(pair, opacity / 2.0);
    }
    let swatches: [&mut Swatch; 5] = [
        &mut palette.primary,
        &mut palette.secondary,
        &mut palette.success,
        &mut palette.warning,
        &mut palette.danger,
    ];
    for swatch in swatches {
        for pair in [&mut swatch.base, &mut swatch.weak, &mut swatch.strong] {
            fade(pair, opacity);
        }
    }
    Theme::custom_with_fn("See-through", theme.seed(), move |_| palette)
}

/// Category bars, property grid lines, the combo field, the splitter.
pub fn surface_raised(theme: &Theme) -> Color {
    step(theme, 0.013)
}

/// Palette strip and drawing-tab bar background.
pub fn strip(theme: &Theme) -> Color {
    bar(theme)
}

/// The dark 1 px edge: strip and palette border, the lines around the open
/// strip group, the line under the ribbon.
pub fn edge(theme: &Theme) -> Color {
    step(theme, -0.041)
}

/// Line between strip groups.
pub fn strip_divider(theme: &Theme) -> Color {
    step(theme, 0.132)
}

/// Name cell of the selected property row: the accent at 38 % over the
/// surface.
pub fn row_selected(theme: &Theme) -> Color {
    mix(panel(theme), accent(theme), 0.38)
}

/// A selected row in a window that is not the active one: the accent
/// toned down, as the desktop shows an inactive window's selection.
pub fn row_selected_inactive(theme: &Theme) -> Color {
    mix(panel(theme), accent(theme), 0.16)
}

/// Inactive drawing tab.
pub fn tab_inactive(theme: &Theme) -> Color {
    title_bar(theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Color) -> String {
        let [r, g, b, _] = color.into_rgba8();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    #[test]
    fn tokens_mix_each_channel_and_clamp() {
        // The dark reference design: bg #2a313c, fg #dfe3e9.
        let bg = Color::from_rgb8(0x2a, 0x31, 0x3c);
        let fg = Color::from_rgb8(0xdf, 0xe3, 0xe9);
        let at = |t| hex(mix(bg, fg, t));
        assert_eq!(at(0.0), "#2a313c");
        assert_eq!(at(1.0), "#dfe3e9");
        assert_eq!(at(-0.10), "#181f2b");
        // Past the text colour the blue channel clamps at white.
        assert_eq!(at(1.154), "#fbfeff");
    }

    #[test]
    fn a_negative_amount_goes_past_the_background() {
        // On a light theme `page` is lighter than the background.
        let bg = Color::from_rgb8(0xe0, 0xe0, 0xe0);
        let fg = Color::from_rgb8(0x20, 0x20, 0x20);
        assert!(mix(bg, fg, -0.1).r > bg.r);
    }
}
