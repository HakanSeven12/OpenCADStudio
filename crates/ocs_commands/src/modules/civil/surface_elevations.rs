//! SURFACEELEVATIONS's command line, and the ranges and colours it gives a
//! surface; bare, the command opens its panel.
//!
//! `SURFACEELEVATIONS SURFACE "<surface>" [RANGES <count> | EVERY <height>]
//! [FROM <elevation>] [TO <elevation>]
//! [COLORS RAINBOW|TERRAIN|BLUE|GREY|MOUNTAIN|DEPTH|BLUEYELLOW]
//! [COLORS MOUNTAINDEPTH ZERO <elevation>]
//! [REVERSE YES|NO] [FADE YES|NO] [TRANSPARENCY <0-90>]
//! [TRUEHEIGHT YES|NO]`, or
//! `SURFACEELEVATIONS SURFACE "<surface>" OFF`.

use super::color_schemes::{color_at, halves, is_scheme, side_color_at, Side};
pub use super::color_schemes::{MOUNTAIN_DEPTH, SCHEMES};
use super::conform::{number, words};
use document::types::Color;

pub const NAME: &str = "SURFACEELEVATIONS";

/// The most ranges a surface holds.
pub const MOST: usize = document::classes::aec::civil::MAX_ELEVATION_RANGES;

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
    /// One of [`SCHEMES`] (in `super::color_schemes`).
    pub scheme: String,
    /// The scheme's highest colour at the lowest elevation.
    pub reverse: bool,
    /// Thin ranges, so the colours run into each other.
    pub fade: bool,
    /// MOUNTAINDEPTH's water level: DEPTH below it, MOUNTAIN above.
    pub zero: Option<f64>,
    /// Percent; none leaves the surface's as it is.
    pub transparency: Option<f64>,
    /// The colours at the surface's height in other programs' 3D views,
    /// whose 2D plan then shows only their edges; none leaves the style.
    pub true_height: Option<bool>,
}

impl Default for Request {
    fn default() -> Self {
        Request { surface: String::new(), off: false, division: Division::Count(8), from: None, to: None, scheme: SCHEMES[0].into(), reverse: false, fade: false, zero: None, transparency: None, true_height: None }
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
            "ZERO" => request.zero = Some(number("ZERO", &value)?),
            "COLORS" | "COLOURS" => {
                request.scheme = value.to_ascii_uppercase();
                if !is_scheme(&request.scheme) {
                    return Err(format!("{key} is {}, not \"{value}\".", SCHEMES.join(", ")));
                }
            }
            "REVERSE" => request.reverse = yes()?,
            "FADE" => request.fade = yes()?,
            "TRANSPARENCY" => request.transparency = Some(number("TRANSPARENCY", &value)?),
            "TRUEHEIGHT" => request.true_height = Some(yes()?),
            _ => return Err(format!("Unknown option \"{keyword}\": SURFACE, RANGES, EVERY, FROM, TO, COLORS, REVERSE, FADE, TRANSPARENCY, TRUEHEIGHT, ZERO or OFF.")),
        }
    }
    if request.surface.is_empty() {
        return Err("SURFACE is missing.".into());
    }
    if request.transparency.is_some_and(|t| !(0.0..=90.0).contains(&t)) {
        return Err("TRANSPARENCY is 0 to 90.".into());
    }
    if request.scheme == MOUNTAIN_DEPTH {
        if request.zero.is_none() {
            return Err(format!("COLORS {MOUNTAIN_DEPTH} needs the water level: ZERO <elevation>."));
        }
        if request.reverse {
            return Err(format!("REVERSE does not go with {MOUNTAIN_DEPTH}: the depth colors are below the water level."));
        }
    } else if request.zero.is_some() {
        return Err(format!("ZERO goes only with COLORS {MOUNTAIN_DEPTH}."));
    }
    Ok(request)
}

/// What colours a run of ranges: a whole scheme, or a side of the water
/// level.
#[derive(Clone, Copy)]
enum Paint<'a> {
    Whole(&'a str),
    Half(Side),
}

/// Limits of ranges of `height` on its multiples, from below `low` to above
/// `high`; a cut end stops at its own elevation instead.
fn every_limits(height: f64, low: f64, high: f64, cut_low: bool, cut_high: bool) -> Vec<f64> {
    // Forgives an elevation a rounding error off a multiple.
    let (first, last) = ((low / height + 1e-9).floor(), (high / height - 1e-9).ceil());
    let near = 1e-9 * height;
    let mut limits: Vec<f64> = (0..=((last - first).max(0.0) as usize)).map(|k| (first + k as f64) * height).collect();
    if cut_low {
        limits.retain(|v| *v > low + near);
        limits.insert(0, low);
    }
    if cut_high {
        limits.retain(|v| *v < high - near);
        limits.push(high);
    }
    limits
}

/// Limits of `n` equal ranges from `low` to `high`.
fn count_limits(n: usize, low: f64, high: f64) -> Vec<f64> {
    (0..=n).map(|k| if k == n { high } else { low + (high - low) * k as f64 / n as f64 }).collect()
}

/// The ranges `request` gives a surface between the elevations `low` and
/// `high`, lowest first.
pub fn ranges(request: &Request, low: f64, high: f64) -> Result<Vec<(Color, f64, f64)>, String> {
    let (low, high) = (request.from.unwrap_or(low), request.to.unwrap_or(high));
    if low >= high || low.is_nan() || high.is_nan() {
        return Err(crate::t!("The highest elevation is not above the lowest.").into_owned());
    }
    let too_many = || crate::tf!("A surface holds at most {} ranges.", MOST).into_owned();
    // Each side of the water level with its own scheme; one side without.
    let level = if let Some((below, above)) = halves(&request.scheme) {
        let z = request.zero.ok_or_else(|| crate::t!("Mountain and depth needs a water level.").into_owned())?;
        let near = 1e-9 * (high - low);
        if z <= low + near {
            Err(above)
        } else if z >= high - near {
            Err(below)
        } else {
            Ok(z)
        }
    } else {
        Err(request.scheme.as_str())
    };
    use Paint::{Half, Whole};
    let mut sides: Vec<(Paint, Vec<f64>)> = match request.division {
        Division::Count(n) => {
            if !(1..=MOST).contains(&n) {
                return Err(crate::tf!("The number of ranges is 1 to {}.", MOST).into_owned());
            }
            match level {
                Err(scheme) => vec![(Whole(scheme), count_limits(n, low, high))],
                // Shared out by height, at least one a side.
                Ok(z) => {
                    let below = ((n as f64 * (z - low) / (high - low)).round() as usize).clamp(1, n.saturating_sub(1).max(1));
                    vec![(Half(Side::Below), count_limits(below, low, z)), (Half(Side::Above), count_limits(n.saturating_sub(below).max(1), z, high))]
                }
            }
        }
        Division::Every(height) => {
            if !(height.is_finite() && height > 0.0) {
                return Err(crate::t!("The height of a range is more than 0.").into_owned());
            }
            if (high / height).ceil() - (low / height).floor() > (MOST + 2) as f64 {
                return Err(too_many());
            }
            match level {
                Err(scheme) => vec![(Whole(scheme), every_limits(height, low, high, false, false))],
                Ok(z) => vec![(Half(Side::Below), every_limits(height, low, z, false, true)), (Half(Side::Above), every_limits(height, z, high, true, false))],
            }
        }
    };
    let total: usize = sides.iter().map(|s| s.1.len() - 1).sum();
    if total > MOST {
        return Err(too_many());
    }
    if request.fade {
        // Each range in as many thin ones as the surface holds.
        let parts = (MOST / total).max(1);
        for (_, limits) in &mut sides {
            let last = limits[limits.len() - 1];
            *limits = limits.windows(2).flat_map(|w| (0..parts).map(move |k| w[0] + (w[1] - w[0]) * k as f64 / parts as f64)).chain([last]).collect();
        }
    }
    let reverse = request.reverse && halves(&request.scheme).is_none();
    let scheme = request.scheme.as_str();
    Ok(sides
        .iter()
        .flat_map(|(paint, limits)| {
            let n = limits.len() - 1;
            // One range: the scheme's top colour, or its middle beside the water.
            let t = move |k: usize| if n == 1 { if matches!(paint, Whole(_)) { 1.0 } else { 0.5 } } else { k as f64 / (n - 1) as f64 };
            limits.windows(2).enumerate().map(move |(k, w)| {
                let color = match *paint {
                    Whole(whole) => color_at(whole, reverse, t(k)),
                    // The lowest range is the farthest below the water.
                    Half(Side::Below) => side_color_at(scheme, Side::Below, 1.0 - t(k)).unwrap_or(Color::Rgb { r: 0, g: 0, b: 0 }),
                    Half(Side::Above) => side_color_at(scheme, Side::Above, t(k)).unwrap_or(Color::Rgb { r: 0, g: 0, b: 0 }),
                };
                (color, w[0], w[1])
            })
        })
        .collect())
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
        let want = Request { surface: "Sub grade".into(), off: false, division: Division::Every(0.1), from: Some(10.0), to: Some(12.5), scheme: "TERRAIN".into(), reverse: true, fade: true, transparency: Some(40.0), true_height: Some(true), zero: None };
        assert_eq!(r, want);
        assert!(parse("SURFACEELEVATIONS SURFACE A OFF").unwrap().off);
        for line in ["SURFACEELEVATIONS OFF", "SURFACEELEVATIONS SURFACE A RANGES x", "SURFACEELEVATIONS SURFACE A COLORS pink", "SURFACEELEVATIONS SURFACE A TRANSPARENCY 95", "SURFACEELEVATIONS SURFACE A FADE maybe", "SURFACEELEVATIONS SURFACE A RANGES"] {
            assert!(parse(line).is_err(), "{line}");
        }
        for (division, low, high) in [(Division::Count(0), 0.0, 1.0), (Division::Count(64), 0.0, 1.0), (Division::Every(0.0), 0.0, 1.0), (Division::Every(0.01), 0.0, 1.0), (Division::Count(8), 1.0, 1.0)] {
            assert!(ranges(&of(division), low, high).is_err(), "{division:?}");
        }
    }

    fn rgb(c: Color) -> [u8; 3] {
        match c {
            Color::Rgb { r, g, b } => [r, g, b],
            other => panic!("{other:?}"),
        }
    }

    fn colors(scheme: &str, n: usize) -> Vec<[u8; 3]> {
        ranges(&Request { scheme: scheme.into(), ..of(Division::Count(n)) }, 0.0, 1.0).unwrap().into_iter().map(|r| rgb(r.0)).collect()
    }

    fn water(division: Division, level: f64) -> Request {
        Request { scheme: "MOUNTAINDEPTH".into(), zero: Some(level), ..of(division) }
    }

    /// The colour's lightness, 0 black to 1 white, as eyes see it (OKLab).
    fn lightness(c: [u8; 3]) -> f64 {
        let lin = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        0.210_454_255_3 * l.cbrt() + 0.793_617_785 * m.cbrt() - 0.004_072_046_8 * s.cbrt()
    }

    #[test]
    fn the_first_four_schemes_keep_their_colours() {
        let want: [(&str, [[u8; 3]; 8]); 4] = [
            ("RAINBOW", [[110, 40, 200], [50, 74, 226], [11, 144, 201], [0, 187, 116], [109, 217, 34], [255, 214, 0], [251, 133, 3], [225, 30, 20]]),
            ("TERRAIN", [[30, 110, 60], [101, 160, 74], [175, 199, 106], [227, 210, 129], [188, 135, 71], [146, 94, 51], [156, 124, 102], [245, 245, 245]]),
            ("BLUE", [[225, 240, 255], [186, 217, 248], [148, 194, 241], [109, 171, 234], [79, 143, 213], [56, 109, 179], [33, 74, 144], [10, 40, 110]]),
            ("GREY", [[50, 50, 50], [76, 76, 76], [103, 103, 103], [129, 129, 129], [156, 156, 156], [182, 182, 182], [209, 209, 209], [235, 235, 235]]),
        ];
        for (scheme, colours) in want {
            assert_eq!(colors(scheme, 8), colours, "{scheme}");
            assert_eq!(parse(&format!("SURFACEELEVATIONS SURFACE A COLORS {scheme}")).unwrap().scheme, scheme);
        }
    }

    #[test]
    fn mountain_runs_from_green_through_yellow_to_orange() {
        let c = colors("MOUNTAIN", 9);
        assert!(c[0][1] > c[0][0] && c[0][1] > c[0][2], "green low: {:?}", c[0]);
        let mid = c[4];
        assert!(mid[0] > 150 && mid[1] > 150 && mid[2] < 120, "yellow in the middle: {mid:?}");
        let top = c[8];
        assert!(top[0] > 200 && top[0] > top[1] && top[1] > top[2], "orange high: {top:?}");
        assert_eq!(ranges(&Request { reverse: true, scheme: "MOUNTAIN".into(), ..of(Division::Count(9)) }, 0.0, 1.0).unwrap()[0].0, Color::Rgb { r: top[0], g: top[1], b: top[2] });
    }

    #[test]
    fn depth_runs_from_dark_blue_to_white() {
        let c = colors("DEPTH", 8);
        assert!(c[0][2] > 2 * c[0][0].max(c[0][1]) && lightness(c[0]) < 0.4, "dark blue at the deepest: {:?}", c[0]);
        assert_eq!(c[7], [255, 255, 255]);
        assert!(c.windows(2).all(|w| lightness(w[1]) > lightness(w[0])), "{c:?}");
        assert!(c[1..7].iter().all(|x| x[2] >= x[0] && x[2] >= x[1]), "blues in between: {c:?}");
    }

    #[test]
    fn blue_to_yellow_grows_evenly_lighter() {
        let c = colors("BLUEYELLOW", 15);
        assert!(c[0][2] > c[0][0] && c[14][0] > c[14][2] && c[14][1] > c[14][2], "{:?} .. {:?}", c[0], c[14]);
        let steps: Vec<f64> = c.windows(2).map(|w| lightness(w[1]) - lightness(w[0])).collect();
        let (least, most) = steps.iter().fold((f64::MAX, 0.0_f64), |(a, b), s| (a.min(*s), b.max(*s)));
        assert!(least > 0.0 && most / least < 1.2, "{steps:?}");
        assert!(lightness(c[14]) - lightness(c[0]) > 0.5);
    }

    #[test]
    fn mountain_and_depth_change_exactly_at_the_water_level() {
        let depth = colors("DEPTH", 3);
        let mountain = colors("MOUNTAIN", 5);
        for division in [Division::Count(8), Division::Count(1), Division::Count(63), Division::Every(1.0), Division::Every(0.3)] {
            for fade in [false, true] {
                let r = ranges(&Request { fade, ..water(division, 3.3) }, 0.0, 10.0).unwrap();
                assert!(r.len() <= MOST, "{division:?} {fade}");
                assert!(r.windows(2).all(|w| w[0].2 == w[1].1));
                let cut = r.iter().position(|x| x.1 == 3.3).unwrap_or_else(|| panic!("no range starts at the level: {division:?} {fade}"));
                assert_eq!(r[cut - 1].2, 3.3);
                assert!(r[..cut].iter().all(|x| x.2 <= 3.3) && r[cut..].iter().all(|x| x.1 >= 3.3));
                // Each side over its own part of the scale.
                if cut > 1 {
                    assert_eq!((rgb(r[0].0), rgb(r[cut - 1].0)), (depth[0], depth[2]), "{division:?} {fade}");
                }
                if r.len() - cut > 1 {
                    assert_eq!((rgb(r[cut].0), rgb(r[r.len() - 1].0)), (mountain[0], mountain[4]), "{division:?} {fade}");
                }
            }
        }
        // A number of ranges shares them out by height, at least one a side.
        let r = ranges(&water(Division::Count(10), 2.5), 0.0, 10.0).unwrap();
        assert_eq!((r.len(), r.iter().filter(|x| x.2 <= 2.5).count()), (10, 3));
        assert_eq!(ranges(&water(Division::Count(1), 2.5), 0.0, 10.0).unwrap().len(), 2);
        // The limit holds with both sides together.
        assert!(ranges(&water(Division::Every(0.1), 3.25), 0.0, 6.3).is_err());
        // The level counts from FROM and TO, not the surface's own limits.
        let r = ranges(&Request { from: Some(2.0), to: Some(6.0), ..water(Division::Count(4), 3.0) }, 0.0, 10.0).unwrap();
        assert_eq!(r.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>()[0], (2.0, 3.0));
    }

    #[test]
    fn a_level_outside_the_surface_uses_one_side() {
        let all = |scheme: &str| ranges(&Request { scheme: scheme.into(), ..of(Division::Count(6)) }, 0.0, 10.0).unwrap();
        assert_eq!(ranges(&water(Division::Count(6), -2.0), 0.0, 10.0).unwrap(), all("MOUNTAIN"));
        assert_eq!(ranges(&water(Division::Count(6), 0.0), 0.0, 10.0).unwrap(), all("MOUNTAIN"));
        assert_eq!(ranges(&water(Division::Count(6), 10.0), 0.0, 10.0).unwrap(), all("DEPTH"));
        assert_eq!(ranges(&water(Division::Count(6), 40.0), 0.0, 10.0).unwrap(), all("DEPTH"));
        let missing = ranges(&Request { scheme: "MOUNTAINDEPTH".into(), ..of(Division::Count(6)) }, 0.0, 10.0).unwrap_err();
        assert!(missing.contains("water level"), "{missing}");
    }

    #[test]
    fn a_line_with_a_water_level_is_read_and_bad_ones_are_refused() {
        let r = parse("SURFACEELEVATIONS SURFACE A COLOURS mountaindepth ZERO 12.5 RANGES 6").unwrap();
        assert_eq!((r.scheme.as_str(), r.zero, r.division), ("MOUNTAINDEPTH", Some(12.5), Division::Count(6)));
        for scheme in ["MOUNTAIN", "DEPTH", "BLUEYELLOW"] {
            assert_eq!(parse(&format!("SURFACEELEVATIONS SURFACE A COLORS {}", scheme.to_lowercase())).unwrap().scheme, scheme);
        }
        for line in ["SURFACEELEVATIONS SURFACE A COLORS MOUNTAINDEPTH", "SURFACEELEVATIONS SURFACE A COLORS MOUNTAINDEPTH ZERO 1 REVERSE YES", "SURFACEELEVATIONS SURFACE A ZERO 1", "SURFACEELEVATIONS SURFACE A COLORS RAINBOW ZERO 1", "SURFACEELEVATIONS SURFACE A COLORS MOUNTAINDEPTH ZERO x"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
