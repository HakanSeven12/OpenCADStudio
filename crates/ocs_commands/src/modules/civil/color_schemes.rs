//! Colour schemes for colouring along a scale: their names as a command
//! line writes them, their colours, and the colour at a place on the scale.
//! A two-sided scheme has a fixed middle (a water level, zero cut and fill)
//! and a scheme of its own each side of it.
//!
//! Nothing here knows what the scale measures; SURFACEELEVATIONS uses it for
//! elevations.

use document::types::Color;

/// The schemes, as a command line writes them.
pub const SCHEMES: [&str; 8] = ["RAINBOW", "TERRAIN", "BLUE", "GREY", "MOUNTAIN", "DEPTH", MOUNTAIN_DEPTH, "BLUEYELLOW"];

/// DEPTH below the middle and MOUNTAIN above it.
pub const MOUNTAIN_DEPTH: &str = "MOUNTAINDEPTH";

/// Which side of a two-sided scheme's middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
}

/// Whether `name` (as written, upper case) is a scheme.
pub fn is_scheme(name: &str) -> bool {
    SCHEMES.contains(&name)
}

/// The one-sided schemes below and above a two-sided scheme's middle; none
/// for a one-sided scheme.
pub fn halves(scheme: &str) -> Option<(&'static str, &'static str)> {
    (scheme == MOUNTAIN_DEPTH).then_some(("DEPTH", "MOUNTAIN"))
}

/// A one-sided scheme's colours from the low end of the scale to the high
/// end; an unknown name gives the rainbow.
pub fn stops(scheme: &str) -> &'static [[u8; 3]] {
    match scheme {
        "TERRAIN" => &[[30, 110, 60], [130, 180, 80], [235, 225, 140], [180, 120, 60], [120, 75, 45], [245, 245, 245]],
        "BLUE" => &[[225, 240, 255], [90, 160, 230], [10, 40, 110]],
        "GREY" => &[[50, 50, 50], [235, 235, 235]],
        "MOUNTAIN" => &[[46, 125, 50], [120, 170, 60], [200, 210, 80], [245, 200, 70], [240, 150, 50], [220, 100, 30]],
        // Dark blue at the deepest.
        "DEPTH" => &[[10, 30, 90], [25, 80, 160], [80, 150, 215], [170, 210, 240], [255, 255, 255]],
        // Evenly lighter from dark blue to yellow, colours that eyes which
        // mix up red and green still tell apart.
        "BLUEYELLOW" => &[[23, 34, 109], [45, 61, 116], [70, 84, 120], [97, 107, 124], [126, 129, 125], [156, 152, 124], [188, 174, 121], [220, 197, 114], [252, 220, 103]],
        // Red is high.
        _ => &[[110, 40, 200], [40, 80, 230], [0, 170, 190], [0, 200, 60], [255, 240, 0], [255, 150, 0], [225, 30, 20]],
    }
}

/// A one-sided `scheme`'s colour at `t`, 0 the low end and 1 the high end;
/// `reverse` swaps the ends.
pub fn color_at(scheme: &str, reverse: bool, t: f64) -> Color {
    let stops = stops(scheme);
    let t = if reverse { 1.0 - t } else { t }.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
    let k = (t as usize).min(stops.len() - 2);
    let mix = |c: usize| {
        let (a, b) = (f64::from(stops[k][c]), f64::from(stops[k + 1][c]));
        (a + (b - a) * (t - k as f64)).round() as u8
    };
    Color::Rgb { r: mix(0), g: mix(1), b: mix(2) }
}

/// A two-sided `scheme`'s colour on `side`, `away` from its middle: 0 at the
/// middle, 1 as far from it as the scale goes on that side. None for a
/// one-sided scheme.
pub fn side_color_at(scheme: &str, side: Side, away: f64) -> Option<Color> {
    let (below, above) = halves(scheme)?;
    Some(match side {
        // The low end of the scheme below is the farthest from the middle.
        Side::Below => color_at(below, false, 1.0 - away),
        Side::Above => color_at(above, false, away),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_two_sided_scheme_meets_at_its_middle() {
        assert_eq!(halves(MOUNTAIN_DEPTH), Some(("DEPTH", "MOUNTAIN")));
        assert!(halves("DEPTH").is_none() && side_color_at("RAINBOW", Side::Above, 0.5).is_none());
        // White just below the middle, green just above it.
        assert_eq!(side_color_at(MOUNTAIN_DEPTH, Side::Below, 0.0), Some(Color::Rgb { r: 255, g: 255, b: 255 }));
        assert_eq!(side_color_at(MOUNTAIN_DEPTH, Side::Above, 0.0), Some(color_at("MOUNTAIN", false, 0.0)));
        // Farthest away: the darkest blue and the orange.
        assert_eq!(side_color_at(MOUNTAIN_DEPTH, Side::Below, 1.0), Some(Color::Rgb { r: 10, g: 30, b: 90 }));
        assert_eq!(side_color_at(MOUNTAIN_DEPTH, Side::Above, 1.0), Some(Color::Rgb { r: 220, g: 100, b: 30 }));
        // Past the ends the end colours stay.
        assert_eq!(side_color_at(MOUNTAIN_DEPTH, Side::Above, 3.0), side_color_at(MOUNTAIN_DEPTH, Side::Above, 1.0));
    }

    #[test]
    fn every_name_is_a_scheme_and_others_are_not() {
        assert!(SCHEMES.iter().all(|s| is_scheme(s)));
        assert!(!is_scheme("PINK") && !is_scheme("rainbow"));
        assert_eq!(color_at("RAINBOW", true, 0.0), color_at("RAINBOW", false, 1.0));
    }
}
