//! What a dimension's text says (its value, tolerance, prefix and suffix) and
//! where its line lies: the data the dimension commands hand the host.

use document::entities::Dimension;
use glam::DVec3;

use super::iso_fit::{self, Display, Zone};

/// What a dimension's text says of its tolerance.
#[derive(Clone, Debug, PartialEq)]
pub enum Tolerance {
    /// Nothing but the measured value.
    None,
    /// The text the dimension had when it was picked.
    Kept(String),
    /// A zone (`H7`), its deviations worked out from the size.
    Fit(Zone, Display),
    /// A fit pair (`H7/g6`), written as it is.
    Pair(Zone, Zone),
    /// `±0.1`: the number as typed.
    Symmetric(String),
    /// `+0.2/-0.1`: the two numbers as typed, with their signs.
    Deviations(String, String),
}

impl Tolerance {
    /// Reads what is typed for a tolerance: `H7`, `H7/g6`, `±0.1` (also
    /// `+-0.1`, `+/-0.1`, `%%p0.1`) or `+0.2/-0.1`. `None` for anything else,
    /// a plain number included.
    pub fn parse(text: &str, display: Display) -> Option<Self> {
        let text = text.trim();
        let number = |typed: &str| typed.parse::<f64>().ok().filter(|value| value.is_finite());
        for sign in ["±", "+/-", "+-", "%%p", "%%P"] {
            if let Some(typed) = text.strip_prefix(sign) {
                let typed = typed.trim();
                return number(typed)
                    .filter(|value| *value > 0.0 && !typed.starts_with('+'))
                    .map(|_| Self::Symmetric(typed.to_string()));
            }
        }
        if let Some((first, second)) = text.split_once('/') {
            let (first, second) = (first.trim(), second.trim());
            if let (Some(hole), Some(shaft)) = (Zone::parse(first), Zone::parse(second)) {
                return Some(Self::Pair(hole, shaft));
            }
            if ![first, second].iter().any(|typed| typed.starts_with(['+', '-'])) {
                return None;
            }
            let (a, b) = (number(first)?, number(second)?);
            let signed = |typed: &str, value: f64| {
                if value == 0.0 {
                    "0".to_string()
                } else if value > 0.0 && !typed.starts_with('+') {
                    format!("+{typed}")
                } else {
                    typed.to_string()
                }
            };
            let (first, second) = (signed(first, a), signed(second, b));
            // The upper deviation stands on top, whichever was typed first.
            return Some(if a >= b {
                Self::Deviations(first, second)
            } else {
                Self::Deviations(second, first)
            });
        }
        Zone::parse(text).map(|zone| Self::Fit(zone, display))
    }
}

/// The text of a dimension: its value and tolerance between a prefix and a
/// suffix.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerText {
    pub prefix: String,
    pub suffix: String,
    pub tolerance: Tolerance,
}

impl PowerText {
    pub fn new(tolerance: Tolerance) -> Self {
        Self { prefix: String::new(), suffix: String::new(), tolerance }
    }

    /// The text override of `dimension`: `Some(None)` where the measured
    /// value stands alone, `None` where the fit has no value for its size or
    /// it measures no length.
    pub fn override_of(&self, dimension: &Dimension) -> Option<Option<String>> {
        let value = match &self.tolerance {
            Tolerance::None => "<>".to_string(),
            Tolerance::Kept(text) => text.clone(),
            Tolerance::Pair(hole, shaft) => format!("<>{hole}/{shaft}"),
            Tolerance::Symmetric(value) => format!("<>%%p{value}"),
            Tolerance::Deviations(upper, lower) => format!("<>{{\\H0.7x;\\S{upper}^{lower};}}"),
            Tolerance::Fit(zone, display) => {
                let symbol = match dimension {
                    Dimension::Linear(_) | Dimension::Aligned(_) => "",
                    Dimension::Diameter(_) => "%%c",
                    Dimension::Radius(_) => "R",
                    _ => return None,
                };
                let text = iso_fit::dimension_text(zone, *display, dimension.measurement())?;
                // The limit sizes stand in for the value and its symbol.
                match display {
                    Display::Limits => format!("{symbol}{text}"),
                    _ => text,
                }
            }
        };
        let text = format!("{}{value}{}", self.prefix, self.suffix);
        Some((text != "<>").then_some(text))
    }
}

/// The axis, normal and dimension-line point of a linear or aligned
/// dimension.
pub fn spacing_axis(dimension: &Dimension) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
    let array = |p: &document::types::Vector3| [p.x, p.y, p.z];
    match dimension {
        Dimension::Linear(d) => Some((
            [d.rotation.cos(), d.rotation.sin(), 0.0],
            array(&d.base.normal),
            array(&d.definition_point),
        )),
        Dimension::Aligned(d) => Some((
            array(&(d.second_point - d.first_point)),
            array(&d.base.normal),
            array(&d.definition_point),
        )),
        _ => None,
    }
}

/// Where a linear or aligned dimension's line lies.
#[derive(Clone, Copy, Debug)]
pub struct DimensionLine {
    axis: DVec3,
    perpendicular: DVec3,
    line: DVec3,
    ends: [DVec3; 2],
}

impl DimensionLine {
    pub fn of(dimension: &Dimension) -> Option<Self> {
        let (axis, normal, line) = spacing_axis(dimension)?;
        let (first, second) = match dimension {
            Dimension::Linear(d) => (d.first_point, d.second_point),
            Dimension::Aligned(d) => (d.first_point, d.second_point),
            _ => return None,
        };
        let point = |p: document::types::Vector3| DVec3::new(p.x, p.y, p.z);
        let axis = DVec3::from_array(axis).try_normalize()?;
        Some(Self {
            axis,
            perpendicular: DVec3::from_array(normal).cross(axis).try_normalize()?,
            line: DVec3::from_array(line),
            ends: [point(first), point(second)],
        })
    }

    /// How far the line has to move, across itself, to stand `step` (or a
    /// multiple of it) off what it measures, or in line with or one step off
    /// one of `others`; `None` where none of those is near.
    pub fn lock(&self, others: &[DimensionLine], step: f64) -> Option<f64> {
        if step.is_nan() || step <= 0.0 {
            return None;
        }
        let across = |p: DVec3| (p - self.line).dot(self.perpendicular);
        let along = |p: DVec3| (p - self.line).dot(self.axis);
        let span = |ends: [DVec3; 2]| {
            let (a, b) = (along(ends[0]), along(ends[1]));
            (a.min(b), a.max(b))
        };
        let mut offsets = Vec::new();
        // Off the nearer of the two points measured, outside them.
        let (a, b) = (across(self.ends[0]), across(self.ends[1]));
        if a.signum() == b.signum() {
            let near = if a.abs() < b.abs() { a } else { b };
            let steps = (near.abs() / step).round().max(1.0);
            offsets.push(near - near.signum() * steps * step);
        }
        let (low, high) = span(self.ends);
        let reach = (high - low).max(step * 5.0);
        for other in others {
            if other.axis.cross(self.axis).length() > 1.0e-9 {
                continue;
            }
            let (a, b) = span(other.ends);
            if a > high + reach || b < low - reach {
                continue;
            }
            let line = across(other.line);
            offsets.extend([line, line - step, line + step]);
        }
        offsets
            .into_iter()
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .filter(|offset| offset.abs() <= step * 0.3)
    }

    /// Whether `other` runs the same way.
    pub fn runs_along(&self, other: &DimensionLine) -> bool {
        self.axis.cross(other.axis).length() <= 1.0e-9
    }

    /// `point` moved by `offset` across the line.
    pub fn moved(&self, point: DVec3, offset: f64) -> DVec3 {
        point + self.perpendicular * offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_tolerances_are_told_from_other_input() {
        let parse = |text: &str| Tolerance::parse(text, Display::Both);
        let zone = |text: &str| Zone::parse(text).unwrap();
        assert_eq!(parse("H7"), Some(Tolerance::Fit(zone("H7"), Display::Both)));
        assert_eq!(parse("H7/g6"), Some(Tolerance::Pair(zone("H7"), zone("g6"))));
        for typed in ["±0.1", "+-0.1", "+/-0.1", "%%p0.1"] {
            assert_eq!(parse(typed), Some(Tolerance::Symmetric("0.1".into())), "{typed}");
        }
        let two = |a: &str, b: &str| Some(Tolerance::Deviations(a.into(), b.into()));
        assert_eq!(parse("+0.2/-0.1"), two("+0.2", "-0.1"));
        assert_eq!(parse("-0.1/+0.2"), two("+0.2", "-0.1"));
        assert_eq!(parse("0/-0.05"), two("0", "-0.05"));
        for typed in ["12", "1/2", "10,5", "@5<30", "+5", "A", "±x", ""] {
            assert_eq!(parse(typed), None, "{typed}");
        }
    }
}
