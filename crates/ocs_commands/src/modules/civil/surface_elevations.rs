//! SURFACEELEVATIONS's command line, and the ranges and colours it gives a
//! surface; bare, the command opens its panel.
//!
//! `SURFACEELEVATIONS SURFACE "<surface>" [RANGES <count> | EVERY <height>]
//! [FROM <elevation>] [TO <elevation>] [COLORS RAINBOW|TERRAIN|BLUE|GREY]
//! [REVERSE YES|NO] [FADE YES|NO] [TRANSPARENCY <0-90>]
//! [TRUEHEIGHT YES|NO]`, or
//! `SURFACEELEVATIONS SURFACE "<surface>" OFF`.

use super::conform::{number, words};
use document::types::Color;

pub const NAME: &str = "SURFACEELEVATIONS";

/// The most ranges a surface holds.
pub const MOST: usize = document::classes::civil::MAX_ELEVATION_RANGES;

/// The colour schemes, as the line writes them.
pub const SCHEMES: [&str; 4] = ["RAINBOW", "TERRAIN", "BLUE", "GREY"];

/// A scheme's colours from the lowest elevation to the highest.
fn stops(scheme: &str) -> &'static [[u8; 3]] {
    match scheme {
        "TERRAIN" => &[[30, 110, 60], [130, 180, 80], [235, 225, 140], [180, 120, 60], [120, 75, 45], [245, 245, 245]],
        "BLUE" => &[[225, 240, 255], [90, 160, 230], [10, 40, 110]],
        "GREY" => &[[50, 50, 50], [235, 235, 235]],
        // Red is high.
        _ => &[[110, 40, 200], [40, 80, 230], [0, 170, 190], [0, 200, 60], [255, 240, 0], [255, 150, 0], [225, 30, 20]],
    }
}

/// How the surface's elevations are divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Division {
    Count(usize),
    /// Ranges of this height, on whole multiples of it.
    Every(f64),
}

/// What a SURFACEELEVATIONS asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub surface: String,
    /// Take the colours away again.
    pub off: bool,
    pub division: Division,
    /// Where the colours start and end; none for the surface's own limits.
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// One of [`SCHEMES`].
    pub scheme: String,
    /// The scheme's highest colour at the lowest elevation.
    pub reverse: bool,
    /// Thin ranges, so the colours run into each other.
    pub fade: bool,
    /// Percent; none leaves the surface's as it is.
    pub transparency: Option<f64>,
    /// The colours at the surface's height in other programs' 3D views,
    /// whose 2D plan then shows only their edges; none leaves the style.
    pub true_height: Option<bool>,
}

impl Default for Request {
    fn default() -> Self {
        Request { surface: String::new(), off: false, division: Division::Count(8), from: None, to: None, scheme: SCHEMES[0].into(), reverse: false, fade: false, transparency: None, true_height: None }
    }
}

/// Reads a SURFACEELEVATIONS line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let mut request = Request::default();
    let mut rest = words(command_text)?.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        if key == "OFF" {
            request.off = true;
            continue;
        }
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        let yes = || match value.to_ascii_uppercase().as_str() {
            "YES" | "ON" => Ok(true),
            "NO" | "OFF" => Ok(false),
            _ => Err(format!("{key} is YES or NO, not \"{value}\".")),
        };
        match key.as_str() {
            "SURFACE" => request.surface = value,
            "RANGES" => request.division = Division::Count(value.trim().parse().map_err(|_| format!("{key} is a whole number, not \"{value}\"."))?),
            "EVERY" => request.division = Division::Every(number("EVERY", &value)?),
            "FROM" => request.from = Some(number("FROM", &value)?),
            "TO" => request.to = Some(number("TO", &value)?),
            "COLORS" | "COLOURS" => {
                request.scheme = value.to_ascii_uppercase();
                if !SCHEMES.contains(&request.scheme.as_str()) {
                    return Err(format!("{key} is RAINBOW, TERRAIN, BLUE or GREY, not \"{value}\"."));
                }
            }
            "REVERSE" => request.reverse = yes()?,
            "FADE" => request.fade = yes()?,
            "TRANSPARENCY" => request.transparency = Some(number("TRANSPARENCY", &value)?),
            "TRUEHEIGHT" => request.true_height = Some(yes()?),
            _ => return Err(format!("Unknown option \"{keyword}\": SURFACE, RANGES, EVERY, FROM, TO, COLORS, REVERSE, FADE, TRANSPARENCY, TRUEHEIGHT or OFF.")),
        }
    }
    if request.surface.is_empty() {
        return Err("SURFACE is missing.".into());
    }
    if request.transparency.is_some_and(|t| !(0.0..=90.0).contains(&t)) {
        return Err("TRANSPARENCY is 0 to 90.".into());
    }
    Ok(request)
}

/// The scheme's colour at `t` (0 the lowest elevation, 1 the highest).
fn color_at(request: &Request, t: f64) -> Color {
    let stops = stops(&request.scheme);
    let t = if request.reverse { 1.0 - t } else { t }.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
    let k = (t as usize).min(stops.len() - 2);
    let mix = |c: usize| {
        let (a, b) = (f64::from(stops[k][c]), f64::from(stops[k + 1][c]));
        (a + (b - a) * (t - k as f64)).round() as u8
    };
    Color::Rgb { r: mix(0), g: mix(1), b: mix(2) }
}

/// The ranges `request` gives a surface between the elevations `low` and
/// `high`, lowest first.
pub fn ranges(request: &Request, low: f64, high: f64) -> Result<Vec<(Color, f64, f64)>, String> {
    let (low, high) = (request.from.unwrap_or(low), request.to.unwrap_or(high));
    if !(low < high) {
        return Err(crate::t!("The highest elevation is not above the lowest.").into_owned());
    }
    let too_many = || crate::tf!("A surface holds at most {} ranges.", MOST).into_owned();
    let mut limits: Vec<f64> = match request.division {
        Division::Count(n) => {
            if !(1..=MOST).contains(&n) {
                return Err(crate::tf!("The number of ranges is 1 to {}.", MOST).into_owned());
            }
            (0..=n).map(|k| if k == n { high } else { low + (high - low) * k as f64 / n as f64 }).collect()
        }
        Division::Every(height) => {
            if !(height.is_finite() && height > 0.0) {
                return Err(crate::t!("The height of a range is more than 0.").into_owned());
            }
            // Forgives an elevation a rounding error off a multiple.
            let (first, last) = ((low / height + 1e-9).floor(), (high / height - 1e-9).ceil());
            if last - first > MOST as f64 {
                return Err(too_many());
            }
            (0..=(last - first) as usize).map(|k| (first + k as f64) * height).collect()
        }
    };
    if request.fade {
        // Each range in as many thin ones as the surface holds.
        let parts = (MOST / (limits.len() - 1)).max(1);
        let last = limits[limits.len() - 1];
        limits = limits.windows(2).flat_map(|w| (0..parts).map(move |k| w[0] + (w[1] - w[0]) * k as f64 / parts as f64)).chain([last]).collect();
    }
    let n = limits.len() - 1;
    Ok(limits.windows(2).enumerate().map(|(k, w)| (color_at(request, if n == 1 { 1.0 } else { k as f64 / (n - 1) as f64 }), w[0], w[1])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(division: Division) -> Request {
        Request { division, ..Request::default() }
    }

    #[test]
    fn red_is_high_unless_reversed() {
        let r = ranges(&of(Division::Count(8)), 19.0, 27.0).unwrap();
        assert_eq!((r.len(), r[0].1, r[0].2, r[7].2), (8, 19.0, 20.0, 27.0));
        assert_eq!((r[0].0, r[7].0), (Color::Rgb { r: 110, g: 40, b: 200 }, Color::Rgb { r: 225, g: 30, b: 20 }));
        let back = ranges(&Request { reverse: true, ..of(Division::Count(8)) }, 19.0, 27.0).unwrap();
        assert_eq!((back[0].0, back[7].0), (r[7].0, r[0].0));
        assert_eq!(ranges(&of(Division::Count(1)), 0.0, 1.0).unwrap().len(), 1);
    }

    #[test]
    fn ranges_of_a_height_lie_on_its_multiples() {
        let r = ranges(&of(Division::Every(0.25)), 19.1, 19.9).unwrap();
        assert_eq!((r.len(), r[0].1, r[3].2), (4, 19.0, 20.0));
        // Exactly on the multiples there is no empty range at either end.
        assert_eq!(ranges(&of(Division::Every(0.1)), 0.3, 0.7).unwrap().len(), 4);
    }

    #[test]
    fn fading_keeps_the_limits_and_fits_the_surface() {
        let r = ranges(&Request { fade: true, ..of(Division::Count(8)) }, 0.0, 8.0).unwrap();
        assert_eq!(r.len(), 56);
        assert!((0..=8).all(|k| r.iter().any(|x| (x.1 - f64::from(k)).abs() < 1e-12 || (x.2 - f64::from(k)).abs() < 1e-12)));
        assert!(r.windows(2).all(|w| w[0].2 == w[1].1));
    }

    #[test]
    fn a_line_is_read_and_bad_ones_are_refused() {
        let r = parse(r#"SURFACEELEVATIONS SURFACE "Sub grade" EVERY 0.1 FROM 10 TO 12.5 COLORS terrain REVERSE yes FADE yes TRANSPARENCY 40 TRUEHEIGHT yes"#).unwrap();
        let want = Request { surface: "Sub grade".into(), off: false, division: Division::Every(0.1), from: Some(10.0), to: Some(12.5), scheme: "TERRAIN".into(), reverse: true, fade: true, transparency: Some(40.0), true_height: Some(true) };
        assert_eq!(r, want);
        assert!(parse("SURFACEELEVATIONS SURFACE A OFF").unwrap().off);
        for line in ["SURFACEELEVATIONS OFF", "SURFACEELEVATIONS SURFACE A RANGES x", "SURFACEELEVATIONS SURFACE A COLORS pink", "SURFACEELEVATIONS SURFACE A TRANSPARENCY 95", "SURFACEELEVATIONS SURFACE A FADE maybe", "SURFACEELEVATIONS SURFACE A RANGES"] {
            assert!(parse(line).is_err(), "{line}");
        }
        for (division, low, high) in [(Division::Count(0), 0.0, 1.0), (Division::Count(64), 0.0, 1.0), (Division::Every(0.0), 0.0, 1.0), (Division::Every(0.01), 0.0, 1.0), (Division::Count(8), 1.0, 1.0)] {
            assert!(ranges(&of(division), low, high).is_err(), "{division:?}");
        }
    }
}
