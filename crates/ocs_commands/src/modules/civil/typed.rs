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
