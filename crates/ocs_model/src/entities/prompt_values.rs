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

/// An area as a bare number, for a default that is typed back.
pub fn area_value(value: f64) -> String {
    with_all_places(|| crate::entities::common::format_area_value(value))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};

    /// Runs `f` under the given unit settings and restores the thread's own.
    fn under(ctx: UnitContext, f: impl FnOnce() -> String) -> String {
        let saved = unit_context();
        set_unit_context(ctx);
        let out = f();
        set_unit_context(saved);
        out
    }

    fn units(lunits: i16, luprec: i16, aunits: i16, auprec: i16, dimzin: i16) -> UnitContext {
        UnitContext {
            lunits,
            luprec,
            aunits,
            auprec,
            angbase: 0.0,
            angdir_cw: false,
            dimzin,
            insunits: 0,
            measurement: 1,
            unitmode: 0,
        }
    }

    #[test]
    fn decimal_lengths_keep_every_place_whatever_dimzin_says() {
        assert_eq!(under(units(2, 4, 0, 0, 8), || length(18.0)), "18.0000");
        assert_eq!(under(units(2, 2, 0, 0, 0), || length(2.5)), "2.50");
        assert_eq!(under(units(2, 4, 0, 0, 8), || decimal(1.0)), "1.0000");
    }

    #[test]
    fn imperial_lengths_follow_lunits() {
        assert_eq!(under(units(4, 4, 0, 0, 0), || length(18.0)), "1'-6\"");
        assert_eq!(under(units(4, 4, 0, 0, 0), || length(0.5)), "0 1/2\"");
        assert_eq!(under(units(5, 4, 0, 0, 0), || length(2.25)), "2 1/4");
        assert_eq!(under(units(3, 2, 0, 0, 0), || length(30.0)), "2'-6.00\"");
    }

    #[test]
    fn dimensionless_values_and_areas_stay_decimal_in_an_architectural_drawing() {
        assert_eq!(under(units(4, 4, 0, 0, 0), || decimal(2.5)), "2.5000");
        assert_eq!(under(units(4, 4, 0, 0, 8), || area_value(144.0)), "144.0000");
        assert_eq!(
            under(units(4, 4, 0, 0, 8), || area(144.0)),
            "144.0000 sq in (1.0000 sq ft)"
        );
    }

    /// The sum of no areas is `-0.0` in floating point (#6549).
    #[test]
    fn an_area_that_rounds_to_zero_has_no_sign() {
        for value in [-0.0, -1e-9] {
            assert_eq!(under(units(2, 4, 0, 0, 0), || area(value)), "0.0000");
            assert_eq!(under(units(4, 4, 0, 0, 0), || area(value)), "0.0000 sq in (0.0000 sq ft)");
        }
        assert_eq!(under(units(1, 4, 0, 0, 0), || area(-0.0)), "0.0000E+00");
        assert_eq!(under(units(2, 4, 0, 0, 0), || area(-2.5)), "-2.5000");
    }

    #[test]
    fn angles_follow_aunits_and_directions_follow_angbase() {
        let quarter = std::f64::consts::FRAC_PI_2;
        assert_eq!(under(units(2, 4, 0, 2, 8), || angle(quarter)), "90.00");
        assert_eq!(under(units(2, 4, 3, 2, 0), || angle(quarter)), "1.57r");
        let mut north_zero = units(2, 4, 0, 0, 0);
        north_zero.angbase = quarter;
        assert_eq!(under(north_zero, || direction(quarter)), "0");
    }

    #[test]
    fn the_thread_keeps_its_own_dimzin_afterwards() {
        let ctx = units(2, 4, 0, 0, 8);
        under(ctx, || {
            let _ = length(1.0);
            assert_eq!(unit_context().dimzin, 8);
            String::new()
        });
    }

    #[test]
    fn a_default_sits_before_the_closing_colon() {
        assert_eq!(
            with_default("DONUT  Specify outside diameter:", "1.0000"),
            "DONUT  Specify outside diameter <1.0000>:"
        );
        assert_eq!(
            with_default("外径を指定\u{ff1a}", "1"),
            "外径を指定 <1>\u{ff1a}"
        );
        assert_eq!(with_default("Radius", "2"), "Radius <2>");
    }
}
