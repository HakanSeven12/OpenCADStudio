//! Unit suffixes on number literals (`3.6m`, `90deg`, `2'9"`).

/// How trig functions read and return angles, and what an unsuffixed angle
/// literal means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AngleMode {
    #[default]
    Degrees,
    Radians,
}

impl AngleMode {
    pub fn to_radians(self, a: f64) -> f64 {
        match self {
            AngleMode::Degrees => a.to_radians(),
            AngleMode::Radians => a,
        }
    }

    pub fn radians_to_mode(self, a: f64) -> f64 {
        match self {
            AngleMode::Degrees => a.to_degrees(),
            AngleMode::Radians => a,
        }
    }
}

/// A unit suffix attached to a numeric literal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    /// Millimetres per one of this unit.
    Length(f64),
    /// Radians per one of this unit.
    Angle(f64),
}

/// The unit a suffix names, case-insensitive. `'` and `"` are feet and inches.
pub fn lookup_unit(suffix: &str) -> Option<Unit> {
    use std::f64::consts::PI;
    Some(match suffix.to_ascii_lowercase().as_str() {
        "mm" => Unit::Length(1.0),
        "cm" => Unit::Length(10.0),
        "m" => Unit::Length(1000.0),
        "km" => Unit::Length(1_000_000.0),
        "in" | "\"" => Unit::Length(25.4),
        "ft" | "'" => Unit::Length(304.8),
        "deg" => Unit::Angle(PI / 180.0),
        "rad" => Unit::Angle(1.0),
        "grad" => Unit::Angle(PI / 200.0),
        _ => return None,
    })
}

/// `value` in `unit`, expressed in drawing units (lengths) or in the current
/// angle mode (angles).
pub fn apply_unit(value: f64, unit: Unit, base_unit: f64, mode: AngleMode) -> f64 {
    match unit {
        Unit::Length(mm) => value * mm / base_unit,
        Unit::Angle(rad) => mode.radians_to_mode(value * rad),
    }
}
