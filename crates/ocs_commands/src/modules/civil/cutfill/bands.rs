//! The colour classes of a cut/fill map.

use crate::modules::civil::cutfill::error::Error;

/// A colour, red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Colour {
    /// The colour as a string of six hex digits, for a drawing or a report.
    pub fn to_hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.red, self.green, self.blue)
    }
}

/// The colour of a class before it is painted; it is replaced at once.
pub const BLACK: Colour = Colour { red: 0, green: 0, blue: 0 };

/// The green of the class within the tolerance.
pub const GREEN: Colour = Colour { red: 40, green: 160, blue: 60 };

/// The colours of the classes: cut red and fill blue, which can be swapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
    /// The colour of the cut classes.
    pub cut: Colour,
    /// The colour of the fill classes.
    pub fill: Colour,
}

impl Default for Colours {
    fn default() -> Colours {
        Colours { cut: Colour { red: 200, green: 40, blue: 40 }, fill: Colour { red: 40, green: 90, blue: 200 } }
    }
}

impl Colours {
    /// The same colours the other way round: cut blue and fill red.
    pub fn swapped(self) -> Colours {
        Colours { cut: self.fill, fill: self.cut }
    }
}

/// Which side of the zero a class is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Below the zero: ground to cut away.
    Cut,
    /// Within the tolerance: ground to leave alone.
    Within,
    /// Above the zero: ground to fill in.
    Fill,
}

/// One class of the map: the differences it covers and its colour.
///
/// The class covers the differences from `lower` up to `upper`, both ends
/// included. The class within the tolerance takes the tie at its own two
/// ends, so a difference of exactly the tolerance is within it.
#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    /// The smallest difference in the class; negative infinity for the open
    /// cut end.
    pub lower: f64,
    /// The largest difference in the class; positive infinity for the open
    /// fill end.
    pub upper: f64,
    /// Which side of the zero the class is on.
    pub side: Side,
    /// The colour of the class.
    pub colour: Colour,
}

/// The classes of a cut/fill map.
///
/// The limits are the magnitudes of the differences, one list for the cut side
/// and one for the fill side, each rising: 0.02, 0.05, 0.10 for instance.
/// The tolerance is the one class in the middle that covers everything from
/// -down to +up, which may differ.
///
/// The classes run from the open cut end to the open fill end: the cut side
/// mirrors the fill side, so with three limits on each side there are nine
/// classes, the one within the tolerance in the middle.
#[derive(Debug)]
pub struct Bands {
    classes: Vec<Class>,
    cut_limits: Vec<f64>,
    fill_limits: Vec<f64>,
    /// How far the class within the tolerance reaches below the zero, and above.
    down: f64,
    up: f64,
}

/// How light the class nearest the zero is, as a share of white.
const LIGHT: f64 = 0.65;

impl Bands {
    /// The classes for the given limits and tolerance, in the default colours.
    pub fn new(cut_limits: &[f64], fill_limits: &[f64], tolerance: f64) -> Result<Bands, Error> {
        Bands::with_colours(cut_limits, fill_limits, tolerance, Colours::default())
    }

    /// The classes for the given limits, tolerance and colours.
    pub fn with_colours(
        cut_limits: &[f64],
        fill_limits: &[f64],
        tolerance: f64,
        colours: Colours,
    ) -> Result<Bands, Error> {
        Bands::with_tolerances(cut_limits, fill_limits, tolerance, tolerance, colours)
    }

    /// As [`Bands::with_colours`], with a tolerance `down` below the zero and
    /// one `up` above it.
    pub fn with_tolerances(
        cut_limits: &[f64],
        fill_limits: &[f64],
        down: f64,
        up: f64,
        colours: Colours,
    ) -> Result<Bands, Error> {
        if [down, up].iter().any(|t| !t.is_finite() || *t < 0.0) {
            return Err(Error::Settings("the tolerance must be a number of metres, not a negative one".into()));
        }
        check_limits(cut_limits, down, "cut")?;
        check_limits(fill_limits, up, "fill")?;

        let mut classes = Vec::new();
        // The cut side: the open end first, then the classes down to the
        // tolerance.
        let cut_open = cut_limits.last().map_or(-down, |l| -l);
        classes.push(Class { lower: f64::NEG_INFINITY, upper: cut_open, side: Side::Cut, colour: BLACK });
        for k in (0..cut_limits.len()).rev() {
            let lower = -cut_limits[k];
            let upper = if k == 0 { -down } else { -cut_limits[k - 1] };
            classes.push(Class { lower, upper, side: Side::Cut, colour: BLACK });
        }
        // The class within the tolerance takes the tie at its own two ends.
        classes.push(Class { lower: -down, upper: up, side: Side::Within, colour: GREEN });
        // The fill side: from the tolerance out to the open end.
        for k in 0..fill_limits.len() {
            let lower = if k == 0 { up } else { fill_limits[k - 1] };
            let upper = fill_limits[k];
            classes.push(Class { lower, upper, side: Side::Fill, colour: BLACK });
        }
        let fill_open = fill_limits.last().map_or(up, |l| *l);
        classes.push(Class { lower: fill_open, upper: f64::INFINITY, side: Side::Fill, colour: BLACK });

        let mut bands = Bands {
            classes,
            cut_limits: cut_limits.to_vec(),
            fill_limits: fill_limits.to_vec(),
            down,
            up,
        };
        bands.paint(colours);
        Ok(bands)
    }

    /// The classes, from the open cut end to the open fill end.
    pub fn classes(&self) -> &[Class] {
        &self.classes
    }

    /// The class a difference falls in.
    pub fn class_of(&self, difference: f64) -> usize {
        // The class within the tolerance sits after the cut classes.
        let within = self.cut_limits.len() + 1;
        if difference >= -self.down && difference <= self.up {
            return within;
        }
        let cut = difference < 0.0;
        let limits = if cut { &self.cut_limits } else { &self.fill_limits };
        let magnitude = difference.abs();
        // How far the class is from the zero: 0 is the class next to the
        // tolerance, the last one is the open end.
        let away = match limits.iter().position(|l| magnitude <= *l) {
            Some(i) => i,
            None => limits.len(),
        };
        if cut {
            limits.len() - away
        } else {
            within + 1 + away
        }
    }

    /// Paints the classes anew: `within` for the one within the tolerance,
    /// else `of` the class's side and how far it is from the zero, 0 for the
    /// nearest and 1 for the open end.
    pub fn repaint(&mut self, within: Colour, of: impl Fn(Side, f64) -> Colour) {
        let cut_count = self.cut_limits.len() + 1;
        let (cut, fill) = (self.cut_limits.len(), self.fill_limits.len());
        let share = |away: usize, limits: usize| if limits == 0 { 0.5 } else { away as f64 / limits as f64 };
        for (k, class) in self.classes.iter_mut().enumerate() {
            class.colour = match class.side {
                Side::Within => within,
                Side::Cut => of(Side::Cut, share(cut_count - 1 - k, cut)),
                Side::Fill => of(Side::Fill, share(k - cut_count - 1, fill)),
            };
        }
    }

    /// Give every class its colour: the one nearest the zero is the lightest,
    /// the ones at the ends the strongest.
    fn paint(&mut self, colours: Colours) {
        let cut_count = self.cut_limits.len() + 1;
        for (k, class) in self.classes.iter_mut().enumerate() {
            class.colour = match class.side {
                Side::Within => GREEN,
                Side::Cut => {
                    let away = cut_count as i64 - 1 - k as i64;
                    mix(colours.cut, lightness(self.cut_limits.len(), away as f64))
                }
                Side::Fill => {
                    let away = k as i64 - cut_count as i64 - 1;
                    mix(colours.fill, lightness(self.fill_limits.len(), away as f64))
                }
            };
        }
    }
}

/// How much white is mixed into a class `away` steps from the zero: the one
/// nearest the zero is the lightest, the open end the strongest.
fn lightness(limits: usize, away: f64) -> f64 {
    // A band alone on its side: neither the lightest nor the strongest, so it
    // does not shout beside a side with several.
    if limits == 0 {
        return LIGHT / 2.0;
    }
    LIGHT * (1.0 - away / limits as f64)
}

/// A colour mixed with white.
fn mix(base: Colour, white: f64) -> Colour {
    let part = |c: u8| (c as f64 * (1.0 - white) + 255.0 * white).round().clamp(0.0, 255.0) as u8;
    Colour { red: part(base.red), green: part(base.green), blue: part(base.blue) }
}

/// Check that the limits of one side rise, are positive and lie outside the
/// tolerance.
fn check_limits(limits: &[f64], tolerance: f64, side: &str) -> Result<(), Error> {
    let mut previous = 0.0;
    for (k, limit) in limits.iter().enumerate() {
        if !limit.is_finite() {
            return Err(Error::Settings(format!("the {side} limits must be numbers")));
        }
        if *limit <= 0.0 {
            return Err(Error::Settings(format!("the {side} limits must be bigger than zero")));
        }
        if *limit <= tolerance {
            return Err(Error::Settings(format!(
                "the {side} limits must be bigger than the tolerance of {tolerance}"
            )));
        }
        if k > 0 && *limit <= previous {
            return Err(Error::Settings(format!(
                "the {side} limits must rise, but {limit} comes after {previous}"
            )));
        }
        previous = *limit;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: [f64; 3] = [0.02, 0.05, 0.10];

    #[test]
    fn three_limits_on_each_side_make_nine_classes() {
        let bands = Bands::new(&LIMITS, &LIMITS, 0.01).unwrap();
        let classes = bands.classes();
        assert_eq!(classes.len(), 9);
        assert_eq!(classes[0].side, Side::Cut);
        assert_eq!(classes[0].lower, f64::NEG_INFINITY);
        assert_eq!(classes[0].upper, -0.10);
        assert_eq!(classes[4].side, Side::Within);
        assert_eq!(classes[4].lower, -0.01);
        assert_eq!(classes[4].upper, 0.01);
        assert_eq!(classes[8].side, Side::Fill);
        assert_eq!(classes[8].lower, 0.10);
        assert_eq!(classes[8].upper, f64::INFINITY);
    }

    #[test]
    fn the_classes_mirror_each_other() {
        let bands = Bands::new(&LIMITS, &LIMITS, 0.01).unwrap();
        let classes = bands.classes();
        // The open ends are the mirror of each other.
        assert_eq!(classes[0].lower, f64::NEG_INFINITY);
        assert_eq!(classes[8].upper, f64::INFINITY);
        for k in 1..4 {
            let cut = &classes[k];
            let fill = &classes[8 - k];
            assert_eq!(cut.side, Side::Cut);
            assert_eq!(fill.side, Side::Fill);
            assert!((cut.lower + fill.upper).abs() < 1e-12);
            assert!((cut.upper + fill.lower).abs() < 1e-12);
        }
    }

    #[test]
    fn uneven_limits_for_cut_and_fill_are_allowed() {
        let bands = Bands::new(&[0.03], &[0.02, 0.10], 0.01).unwrap();
        // Two cut classes, one within the tolerance and three fill classes.
        assert_eq!(bands.classes().len(), 2 + 1 + 3);
        let cut = &bands.classes()[0];
        assert_eq!(cut.upper, -0.03);
        let fill = &bands.classes()[bands.classes().len() - 1];
        assert_eq!(fill.lower, 0.10);
    }

    #[test]
    fn a_difference_falls_in_the_right_class() {
        let bands = Bands::new(&LIMITS, &LIMITS, 0.01).unwrap();
        // Within the tolerance.
        assert_eq!(bands.classes()[bands.class_of(0.0)].side, Side::Within);
        assert_eq!(bands.classes()[bands.class_of(0.01)].side, Side::Within);
        assert_eq!(bands.classes()[bands.class_of(-0.01)].side, Side::Within);
        // Just past the tolerance.
        let past = bands.class_of(0.015);
        assert_eq!(bands.classes()[past].side, Side::Fill);
        assert!((bands.classes()[past].lower - 0.01).abs() < 1e-12);
        assert!((bands.classes()[past].upper - 0.02).abs() < 1e-12);
        // A limit is the top of its class.
        let at = bands.class_of(0.02);
        assert!((bands.classes()[at].upper - 0.02).abs() < 1e-12);
        // Past the last limit.
        let past = bands.class_of(0.5);
        assert_eq!(bands.classes()[past].side, Side::Fill);
        assert_eq!(bands.classes()[past].upper, f64::INFINITY);
        // And the same on the cut side.
        let cut = bands.class_of(-0.07);
        assert_eq!(bands.classes()[cut].side, Side::Cut);
        assert!((bands.classes()[cut].lower + 0.10).abs() < 1e-12);
        assert!((bands.classes()[cut].upper + 0.05).abs() < 1e-12);
    }

    #[test]
    fn limits_that_do_not_rise_are_refused() {
        let error = Bands::new(&[0.05, 0.02], &[], 0.01).unwrap_err();
        assert!(matches!(&error, Error::Settings(m) if m.contains("rise")), "{error:?}");
    }

    #[test]
    fn limits_inside_the_tolerance_are_refused() {
        let error = Bands::new(&[0.005], &[], 0.01).unwrap_err();
        assert!(matches!(&error, Error::Settings(m) if m.contains("tolerance")), "{error:?}");
    }

    #[test]
    fn a_limit_that_is_not_positive_is_refused() {
        let error = Bands::new(&[-0.02], &[], 0.01).unwrap_err();
        assert!(matches!(&error, Error::Settings(m) if m.contains("bigger than zero")), "{error:?}");
    }

    #[test]
    fn a_negative_tolerance_is_refused() {
        let error = Bands::new(&[], &[], -0.01).unwrap_err();
        assert!(matches!(&error, Error::Settings(m) if m.contains("tolerance")), "{error:?}");
    }

    #[test]
    fn cut_is_red_and_fill_is_blue_and_they_can_be_swapped() {
        let bands = Bands::new(&LIMITS, &LIMITS, 0.01).unwrap();
        let classes = bands.classes();
        assert_eq!(classes[0].colour, Colours::default().cut);
        assert_eq!(classes[8].colour, Colours::default().fill);
        let swapped = Bands::with_colours(&LIMITS, &LIMITS, 0.01, Colours::default().swapped()).unwrap();
        assert_eq!(swapped.classes()[0].colour, Colours::default().fill);
        assert_eq!(swapped.classes()[8].colour, Colours::default().cut);
    }

    #[test]
    fn the_class_within_the_tolerance_is_green() {
        let bands = Bands::new(&LIMITS, &LIMITS, 0.01).unwrap();
        assert_eq!(bands.classes()[4].colour, GREEN);
    }

    #[test]
    fn the_class_nearest_the_zero_is_light_and_the_ends_are_strong() {
        let bands = Bands::new(&LIMITS, &LIMITS, 0.01).unwrap();
        let classes = bands.classes();
        // The class next to the tolerance is lighter than the open end.
        let near = classes[3].colour;
        let far = classes[0].colour;
        assert!(near.red > far.red, "near {near:?} far {far:?}");
        assert_eq!(far, Colours::default().cut);
        // And the same on the fill side.
        assert!(classes[5].colour.blue > classes[8].colour.blue);
    }
}
