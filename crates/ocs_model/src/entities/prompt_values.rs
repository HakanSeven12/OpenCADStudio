//! Numbers written on the command line: a prompt's default (`<1'-6">`) and
//! the readouts a command prints beside it.
//!
//! Every value follows the drawing's own unit settings, so an architectural
//! drawing offers `<1'-6">` where a decimal one offers `<18.0000>`. Pressing
//! Enter takes the stored number, never this text, so the default shows in the
//! drawing's style even where that style is not the one typed back.
//!
//! The reference's prompts show every place LUPREC (AUPREC) asks for, whatever
//! DIMZIN says: zero suppression belongs to dimensions and the Properties
//! palette, not to the command line. These helpers apply that rule in one
//! place, so a command never formats a default by hand (`{:.4}`).
//!
//! The unit context is the per-thread one the app seeds from the active
//! drawing's header (see [`crate::entities::common::UnitContext`]).

use crate::entities::common::{
    format_angle, format_area, format_decimal, format_direction, format_length, with_all_places,
};

/// A length (a radius, a distance, a width) in the drawing's LUNITS / LUPREC.
pub fn length(value: f64) -> String {
    with_all_places(|| format_length(value))
}

/// An area at the drawing's LUPREC. Area stays a decimal even when lengths
/// are architectural or fractional.
pub fn area(value: f64) -> String {
    with_all_places(|| format_area(value))
}

/// An angular size (an included angle, a pattern angle given in radians) in
/// the drawing's AUNITS / AUPREC.
pub fn angle(value_rad: f64) -> String {
    with_all_places(|| format_angle(value_rad))
}

/// A world direction (a rotation, a bearing) counted from ANGBASE the way
/// ANGDIR runs, in the drawing's AUNITS / AUPREC.
pub fn direction(world_rad: f64) -> String {
    with_all_places(|| format_direction(world_rad))
}

/// A dimensionless number (a scale factor, a count of turns) at the drawing's
/// LUPREC, whatever its linear unit format.
pub fn decimal(value: f64) -> String {
    with_all_places(|| format_decimal(value))
}

/// `prompt` with `default` set before its closing colon, the way the
/// reference writes a default: `Specify outside diameter:` becomes
/// `Specify outside diameter <1.0000>:`. A full-width colon (CJK locales) is
/// kept; a prompt with no colon gets the default appended.
pub fn with_default(prompt: &str, default: &str) -> String {
    match prompt.char_indices().next_back() {
        Some((index, suffix @ (':' | '\u{ff1a}'))) => {
            format!("{} <{default}>{suffix}", prompt[..index].trim_end())
        }
        _ => format!("{} <{default}>", prompt.trim_end()),
    }
}
