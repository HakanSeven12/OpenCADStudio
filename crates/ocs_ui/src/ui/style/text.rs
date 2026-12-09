//! UI text sizes in logical pixels. Whole numbers only: fractional sizes and
//! positions render soft. Line heights are whole pixels too.
//!
//! Hinting is off in the pinned iced (`iced_graphics::text::hint_factor`
//! returns `None`), so whole sizes and whole-pixel positions are the only
//! lever for sharp small text.

use iced::widget::text::LineHeight;
use iced::Pixels;

/// Rows, values, lists, menus, combos.
pub const UI: f32 = 11.0;
/// Captions, hints.
pub const UI_SMALL: f32 = 10.0;
/// Ribbon tabs, dialog headings.
pub const UI_LARGE: f32 = 12.0;
/// Palette titles (PROPERTIES, LAYERS, ...), shown in capitals.
pub const UI_TITLE: f32 = 13.0;
/// Line height for [`UI`] and [`UI_SMALL`].
pub const UI_LINE: f32 = 14.0;
/// Line height for [`UI_LARGE`] and [`UI_TITLE`].
pub const UI_LARGE_LINE: f32 = 16.0;

/// Whole-pixel line height for [`UI`] / [`UI_SMALL`] text.
pub fn line() -> LineHeight {
    LineHeight::Absolute(Pixels(UI_LINE))
}

/// Whole-pixel line height for [`UI_LARGE`] / [`UI_TITLE`] text.
pub fn large_line() -> LineHeight {
    LineHeight::Absolute(Pixels(UI_LARGE_LINE))
}

/// Snap a logical position to whole physical pixels at the current window
/// and UI scale (see [`crate::ui::icons::pixel_scale`]).
pub fn snap_px(v: f32) -> f32 {
    snap(v, crate::ui::icons::pixel_scale())
}

/// [`snap_px`] for both coordinates of a text position.
pub fn snap_point(p: iced::Point) -> iced::Point {
    iced::Point::new(snap_px(p.x), snap_px(p.y))
}

/// Round a logical position to whole physical pixels at `scale`.
/// Snap positions only, never sizes.
pub fn snap(v: f32, scale: f32) -> f32 {
    if scale > 0.0 {
        (v * scale).round() / scale
    } else {
        v.round()
    }
}

/// Place a stroke `width` logical pixels wide so it covers whole physical
/// pixels at the current window and UI scale: a 1-pixel line on a pixel
/// boundary is otherwise blended over two rows, twice as wide and fainter.
pub fn crisp_px(v: f32, width: f32) -> f32 {
    crisp(v, width, crate::ui::icons::pixel_scale())
}

/// [`crisp_px`] for both coordinates of a point.
pub fn crisp_point(p: iced::Point, width: f32) -> iced::Point {
    iced::Point::new(crisp_px(p.x, width), crisp_px(p.y, width))
}

/// Centre of a stroke `width` logical pixels wide at `scale`: on a pixel
/// centre when the stroke covers an odd number of physical pixels, on a
/// pixel boundary when it covers an even one.
pub fn crisp(v: f32, width: f32, scale: f32) -> f32 {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let half = if ((width * scale).round() as i64) % 2 == 1 { 0.5 } else { 0.0 };
    ((v * scale - half).round() + half) / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_one_pixel_stroke_sits_on_a_pixel_centre() {
        assert_eq!(crisp(10.0, 1.0, 1.0), 10.5);
        assert_eq!(crisp(10.3, 1.0, 1.0), 10.5);
        // Two physical pixels wide at 200 %: on the boundary between them.
        assert_eq!(crisp(10.3, 1.0, 2.0), 10.5);
        assert_eq!(crisp(10.1, 1.0, 2.0), 10.0);
    }

    #[test]
    fn sizes_and_line_heights_are_whole_pixels() {
        for v in [UI, UI_SMALL, UI_LARGE, UI_TITLE, UI_LINE, UI_LARGE_LINE] {
            assert_eq!(v.fract(), 0.0, "{v}");
        }
        const {
            assert!(UI_LINE >= UI * 1.2);
            assert!(UI_LARGE_LINE >= UI_TITLE * 1.2);
        }
    }

    #[test]
    fn snap_lands_on_physical_pixels() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            for v in [0.1_f32, 3.4, 10.92, 17.5] {
                let s = snap(v, scale) * scale;
                assert!((s - s.round()).abs() < 1e-4, "{v} @ {scale}");
            }
        }
    }
}
