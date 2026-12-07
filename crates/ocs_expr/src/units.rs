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
    /// A feet or inch mark: inches per one of it (`'` = 12, `"` = 1). The
    /// caller decides its size in millimetres. CALC never produces it.
    InchMark(f64),
}

/// Which family of units a typed entry accepts. The marks `'` and `"` mean
/// feet and inches in the length table, arc minutes and seconds in the angle
/// table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitTable {
    Length,
    Angle,
}

/// Degrees: what `deg`, and in a typed entry `d` and `°`, name.
pub(crate) const DEGREE: Unit = Unit::Angle(std::f64::consts::PI / 180.0);

/// The unit a suffix names in a typed entry, case-insensitive: the marks and
/// the entry-only names, then the CALC names of the table's kind.
pub fn lookup_entry_unit(suffix: &str, table: UnitTable) -> Option<Unit> {
    use std::f64::consts::PI;
    let s = suffix.to_lowercase();
    let unit = match (table, s.as_str()) {
        (UnitTable::Length, "dm") => Unit::Length(100.0),
        (UnitTable::Length, "yd") => Unit::Length(914.4),
        (UnitTable::Length, "mi") => Unit::Length(1_609_344.0),
        (UnitTable::Length, "'") => Unit::InchMark(12.0),
        (UnitTable::Length, "\"") => Unit::InchMark(1.0),
        // A length entry may hold an angle in a function (`2m * sin(30deg)`).
        // Only the full names: `d`, `r`, `g` and the marks mean other things.
        (UnitTable::Length, "°") => DEGREE,
        (UnitTable::Length, "deg" | "rad" | "grad") => return lookup_unit(&s),
        (UnitTable::Angle, "d" | "°") => DEGREE,
        (UnitTable::Angle, "r") => Unit::Angle(1.0),
        (UnitTable::Angle, "g") => Unit::Angle(PI / 200.0),
        (UnitTable::Angle, "'") => Unit::Angle(PI / 10_800.0),
        (UnitTable::Angle, "\"") => Unit::Angle(PI / 648_000.0),
        // The marks are matched above: CALC reads them as feet and inches.
        _ => {
            return lookup_unit(&s).filter(|u| match table {
                UnitTable::Length => matches!(u, Unit::Length(_)),
                UnitTable::Angle => matches!(u, Unit::Angle(_)),
            })
        }
    };
    Some(unit)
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
        "deg" => DEGREE,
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
        // Inches per mark times 25.4 mm per inch.
        Unit::InchMark(inches) => value * inches * 25.4 / base_unit,
    }
}

#[cfg(test)]
#[path = "units_tests.rs"]
mod units_tests;
