//! The number on a label, as text.

use ocs_survey::conform::signed;

/// The unit a number on a label is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    /// The number as it is, in metres.
    Metres,
    /// The number in millimetres.
    Millimetres,
}

/// How the numbers on the labels are written.
///
/// The difference follows the unit and the plus sign; the levels are always
/// in metres, to their own number of decimals, and never have a plus sign.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSettings {
    /// Metres per drawing unit of the surfaces.
    pub metres_per_unit: f64,
    /// The unit the difference is shown in.
    pub unit: LengthUnit,
    /// The decimals the difference is shown to.
    pub decimals: usize,
    /// Whether a positive difference gets a plus sign.
    pub plus: bool,
    /// The decimals the levels are shown to.
    pub level_decimals: usize,
}

impl Default for TextSettings {
    fn default() -> TextSettings {
        TextSettings {
            metres_per_unit: 1.0,
            unit: LengthUnit::Metres,
            decimals: 2,
            plus: false,
            level_decimals: 2,
        }
    }
}

/// The name of the unit the difference is shown in, for the heading of the
/// column it is in.
pub fn unit_name(settings: &TextSettings) -> &'static str {
    match settings.unit {
        LengthUnit::Metres => "m",
        LengthUnit::Millimetres => "mm",
    }
}

/// The difference on a label, as text.
///
/// The value is in drawing units; the settings say how long a drawing unit
/// is and whether the number is shown in metres or in millimetres. A value
/// that rounds to zero never gets a minus sign.
pub fn label_text(value: f64, settings: &TextSettings) -> String {
    let metres = value * settings.metres_per_unit;
    let number = match settings.unit {
        LengthUnit::Metres => metres,
        LengthUnit::Millimetres => metres * 1000.0,
    };
    let text = signed(number, settings.decimals);
    if settings.plus {
        text
    } else {
        text.trim_start_matches('+').to_string()
    }
}

/// The level on a label, as text.
///
/// The levels are always in metres, to their own number of decimals, and
/// never have a plus sign.
pub fn level_text(value: f64, settings: &TextSettings) -> String {
    let metres = value * settings.metres_per_unit;
    signed(metres, settings.level_decimals).trim_start_matches('+').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(unit: LengthUnit, decimals: usize, plus: bool) -> TextSettings {
        TextSettings { metres_per_unit: 1.0, unit, decimals, plus, level_decimals: 2 }
    }

    #[test]
    fn a_number_is_written_in_metres_or_in_millimetres() {
        assert_eq!(label_text(0.5, &settings(LengthUnit::Metres, 2, false)), "0.50");
        assert_eq!(label_text(0.5, &settings(LengthUnit::Millimetres, 1, false)), "500.0");
    }

    #[test]
    fn a_positive_number_gets_a_plus_sign_only_when_asked() {
        assert_eq!(label_text(0.5, &settings(LengthUnit::Metres, 2, true)), "+0.50");
        assert_eq!(label_text(0.5, &settings(LengthUnit::Metres, 2, false)), "0.50");
        assert_eq!(label_text(-0.5, &settings(LengthUnit::Metres, 2, true)), "-0.50");
    }

    #[test]
    fn a_number_that_rounds_to_zero_never_gets_a_minus_sign() {
        assert_eq!(label_text(-0.001, &settings(LengthUnit::Metres, 2, true)), "0.00");
        assert_eq!(label_text(-0.0004, &settings(LengthUnit::Millimetres, 0, true)), "0");
    }

    #[test]
    fn the_number_is_in_the_units_of_the_drawing() {
        let settings = TextSettings { metres_per_unit: 0.001, ..settings(LengthUnit::Millimetres, 1, false) };
        // Twenty millimetres of drawing is twenty millimetres of difference.
        assert_eq!(label_text(20.0, &settings), "20.0");
    }

    #[test]
    fn the_levels_are_in_metres_and_never_have_a_plus_sign() {
        let settings = TextSettings { metres_per_unit: 0.001, ..settings(LengthUnit::Millimetres, 1, true) };
        // A hundred metres of drawing is a hundred metres of level.
        assert_eq!(level_text(100_000.0, &settings), "100.00");
        // The plus sign belongs to the difference only.
        assert_eq!(label_text(100_000.0, &settings), "+100000.0");
    }

    #[test]
    fn the_unit_of_the_difference_has_a_name() {
        assert_eq!(unit_name(&settings(LengthUnit::Metres, 2, false)), "m");
        assert_eq!(unit_name(&settings(LengthUnit::Millimetres, 2, false)), "mm");
    }
}
