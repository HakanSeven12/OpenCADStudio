//! Snapping a floating frame (a ribbon panel, a palette, a toolbar) onto
//! the frames around it and the edges of the room it floats in.

/// Where a floating frame moved to `moving` lands: each axis snaps on its
/// own to the nearest edge within `threshold` px. A frame snaps side by
/// side to another (their borders overlapping 1 px) or level with it
/// (top/top, bottom/bottom, left/left, right/right) when the two are near
/// across that axis; and to the edges of the `window` and to `line`, a
/// horizontal edge such as the bottom of the ribbon. `others` are the
/// other frames' full extents, as `moving`'s is (a ribbon panel's extra
/// tools included).
pub fn snap(
    moving: iced::Rectangle,
    others: &[iced::Rectangle],
    window: iced::Rectangle,
    line: Option<f32>,
    threshold: f32,
) -> iced::Point {
    let hair = crate::ui::icons::hairline();
    let (w, h) = (moving.width, moving.height);
    // Whether `a..a_len` and `b..b_len` come within `threshold`.
    let near = |a: f32, a_len: f32, b: f32, b_len: f32| {
        a <= b + b_len + threshold && b <= a + a_len + threshold
    };
    let mut xs: Vec<f32> = vec![window.x, window.x + window.width - w];
    let mut ys: Vec<f32> = vec![window.y, window.y + window.height - h];
    ys.extend(line);
    for other in others {
        if near(moving.y, h, other.y, other.height) {
            xs.extend([
                other.x - w + hair,
                other.x + other.width - hair,
                other.x,
                other.x + other.width - w,
            ]);
        }
        if near(moving.x, w, other.x, other.width) {
            ys.extend([
                other.y - h + hair,
                other.y + other.height - hair,
                other.y,
                other.y + other.height - h,
            ]);
        }
    }
    let nearest = |at: f32, candidates: &[f32]| {
        candidates
            .iter()
            .copied()
            .filter(|c| (c - at).abs() <= threshold)
            .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
            .unwrap_or(at)
    };
    iced::Point::new(nearest(moving.x, &xs), nearest(moving.y, &ys))
}
