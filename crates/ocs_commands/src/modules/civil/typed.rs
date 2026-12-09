//! Values typed at the civil command prompts, read with the typed-entry
//! reader: arithmetic everywhere, unit names where the value has a unit.

use crate::entities::entry::{parse_entry, EntryKind};

/// A length, elevation, station, offset or spacing, in drawing units
/// (`2m + 45cm`).
pub(super) fn length(text: &str) -> Option<f64> {
    crate::entities::common::parse_typed_length(text)
}

/// A grade or a slope ratio: arithmetic, no unit names.
pub(super) fn factor(text: &str) -> Option<f64> {
    parse_entry(text, EntryKind::Scalar).ok()
}

/// An angle in degrees. These prompts work in degrees whatever the drawing's
/// angle unit (their unit line says so), so a plain number stays degrees; an
/// angle unit name (`100g`, `45d30'`) converts.
pub(super) fn degrees(text: &str) -> Option<f64> {
    factor(text).or_else(|| crate::entities::common::parse_typed_angle(text).map(f64::to_degrees))
}

/// A whole number, negative allowed: each prompt gives its own message for a
/// value out of its range.
pub(super) fn whole(text: &str) -> Option<i64> {
    parse_entry(text, EntryKind::Count).ok().map(|n| n as i64)
}

/// A direction typed as degrees, minutes and seconds, spaced ("45 30 15.5").
/// One part alone reads as [`degrees`].
pub(super) fn spaced_dms(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    if let [one] = parts[..] {
        return degrees(one);
    }
    let parts: Vec<f64> = parts
        .iter()
        .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()?;
    match parts[..] {
        [d, m] => Some(d + m / 60.0),
        [d, m, s] => Some(d + m / 60.0 + s / 3600.0),
        _ => None,
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    use crate::modules::draw::draw::typed_units_tests::in_units;

    #[test]
    fn civil_values_read_units_and_arithmetic() {
        in_units(4, || {
            assert_eq!(length("1cm"), Some(10.0));
            assert_eq!(factor("=1/2"), Some(0.5));
            assert_eq!(factor("2m"), None);
            assert_eq!(whole("=2*3"), Some(6));
            assert_eq!(whole("-2"), Some(-2));
            assert_eq!(whole("2.5"), None);
        });
    }

    #[test]
    fn a_civil_angle_is_in_degrees_unless_it_names_a_unit() {
        // In a drawing that shows radians, a plain number is still degrees.
        let saved = unit_context();
        set_unit_context(UnitContext { aunits: 3, ..saved });
        let read = (
            degrees("45"),
            degrees("=90/2"),
            degrees("100g"),
            degrees("2m"),
            spaced_dms("45 30"),
            spaced_dms("=90/2"),
        );
        set_unit_context(saved);
        assert_eq!(read.0, Some(45.0));
        assert_eq!(read.1, Some(45.0));
        assert!((read.2.unwrap() - 90.0).abs() < 1e-9);
        assert_eq!(read.3, None);
        assert!((read.4.unwrap() - 45.5).abs() < 1e-12);
        assert_eq!(read.5, Some(45.0));
    }
}
