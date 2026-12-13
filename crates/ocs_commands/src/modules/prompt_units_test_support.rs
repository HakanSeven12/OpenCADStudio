//! A drawing setup for tests of prompt defaults: each default must follow
//! the drawing's units, not a fixed number of decimal places.

use crate::entities::common::{set_unit_context, unit_context, UnitContext};

/// `prompt` in a drawing with architectural lengths to 1/4" (LUNITS 4,
/// LUPREC 2), angles in degrees, minutes and seconds (AUNITS 1, AUPREC 0)
/// and DIMZIN 0, which a dimension uses to drop zero inches (`1'`) but a
/// prompt default does not (`1'-0"`).
/// The thread's own unit settings come back afterwards.
pub(crate) fn in_drawing_units(prompt: impl FnOnce() -> String) -> String {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits: 4,
        luprec: 2,
        aunits: 1,
        auprec: 0,
        dimzin: 0,
        ..saved
    });
    let text = prompt();
    set_unit_context(saved);
    text
}

/// `text` without the Unicode isolation marks Fluent puts around each
/// argument (U+2068, U+2069), so a test can compare the plain text.
pub(crate) fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
        .collect()
}

/// `prompt` in the drawing of [`in_drawing_units`] with ANGBASE at 90°, so
/// a rotation default (counted from ANGBASE) differs from an angle default.
pub(crate) fn with_angbase_90(prompt: impl FnOnce() -> String) -> String {
    let saved = unit_context();
    set_unit_context(UnitContext {
        angbase: std::f64::consts::FRAC_PI_2,
        ..saved
    });
    let text = in_drawing_units(prompt);
    set_unit_context(saved);
    text
}
