//! One formatter for a length in the drawing's linear units: scientific,
//! decimal, engineering, architectural and fractional, with DIMZIN's zero
//! suppression and the fraction form. The drawing's lengths (LUNITS, LUPREC)
//! and dimension text (DIMLUNIT, DIMDEC, DIMFRAC) fill a [`LengthStyle`].
//!
//! The two still differ in two rules, kept as fields so that each writes
//! what it wrote before this formatter: which units take DIMZIN's decimal
//! bits (4 and 8), and whether a fraction with no whole units shows the zero.

use crate::entities::common::UnitContext;
use crate::entities::dimension::{decimal_text, scientific_text};

/// How a fraction is written (DIMFRAC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fraction {
    /// Stacked horizontally in MTEXT (`\S1/2;`), DIMFRAC 0.
    Stacked,
    /// Stacked diagonally in MTEXT (`\S1#2;`), DIMFRAC 1.
    Diagonal,
    /// Inline text (`1/2`), DIMFRAC 2 and the drawing's lengths.
    Inline,
}

impl Fraction {
    pub fn from_dimfrac(dimfrac: i16) -> Self {
        match dimfrac {
            1 => Self::Diagonal,
            2 => Self::Inline,
            _ => Self::Stacked,
        }
    }
}

/// The settings that decide how a length is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LengthStyle {
    /// 1 scientific, 3 engineering, 4 architectural, 5 fractional; any other
    /// value is decimal.
    pub unit: i16,
    /// Decimal places, or for architectural and fractional units the power
    /// of two of the smallest fraction (4 is 1/16).
    pub precision: usize,
    /// DIMZIN: bits 1 and 2 choose the zero feet and inches, 4 drops a
    /// leading zero, 8 trailing zeros.
    pub zeros: i16,
    pub fraction: Fraction,
    /// Bits 4 and 8 apply to every unit with decimals (scientific, decimal,
    /// engineering) in dimension text; the drawing's lengths apply only
    /// bit 8, only to decimal units.
    pub decimal_zeros_in_every_unit: bool,
    /// A fractional length (unit 5) below one writes `0 1/2` in the
    /// drawing's lengths and `1/2` in dimension text. Architectural inches
    /// write `0 1/2"` in both.
    pub zero_before_fraction: bool,
    /// UNITMODE 1 in the drawing's lengths: feet, inches and fractions in the
    /// form they are typed (`1'5-1/2"`, `1'5.50"`, `17-1/2`), not the display
    /// form (`1'-5 1/2"`). Dimension text keeps the display form.
    pub input_form: bool,
}

impl LengthStyle {
    /// The drawing's lengths: LUNITS, LUPREC and DIMZIN.
    pub fn drawing(ctx: &UnitContext) -> Self {
        Self {
            unit: ctx.lunits,
            precision: ctx.luprec.clamp(0, 15) as usize,
            zeros: ctx.dimzin,
            fraction: Fraction::Inline,
            decimal_zeros_in_every_unit: false,
            zero_before_fraction: true,
            input_form: ctx.unitmode & 1 != 0,
        }
    }

    /// Dimension text: DIMLUNIT, DIMDEC, DIMFRAC and DIMZIN.
    pub fn dimension(unit: i16, precision: usize, dimfrac: i16, zeros: i16) -> Self {
        Self {
            unit,
            precision,
            zeros,
            fraction: Fraction::from_dimfrac(dimfrac),
            decimal_zeros_in_every_unit: true,
            zero_before_fraction: false,
            input_form: false,
        }
    }

    /// Alternate units: DIMALTU, DIMALTD and DIMALTZ. DIMALTU has no DIMFRAC:
    /// 4 and 5 are the stacked architectural and fractional forms, 6 and 7
    /// the inline ones.
    pub fn alternate(unit: i16, precision: usize, zeros: i16) -> Self {
        let (unit, dimfrac) = match unit {
            6 => (4, 2),
            7 => (5, 2),
            unit => (unit, 0),
        };
        Self::dimension(unit, precision, dimfrac, zeros)
    }
}

/// `value` written as `style` asks. A value that rounds to zero has no sign.
pub fn length_text(value: f64, style: &LengthStyle) -> String {
    let text = match style.unit {
        1 => scientific_text(value, style.precision),
        3 => engineering(value, style),
        4 => fraction_units(value, style, true),
        5 => fraction_units(value, style, false),
        _ => decimal_text(value, style.precision.min(15)),
    };
    let text = decimal_zeros(text, style);
    without_negative_zero(text)
}

/// DIMZIN's decimal bits: 8 drops trailing zeros, 4 a leading zero.
fn decimal_zeros(text: String, style: &LengthStyle) -> String {
    use crate::entities::dimension::apply_linear_zero_suppression;
    if style.decimal_zeros_in_every_unit {
        return apply_linear_zero_suppression(&text, style.zeros);
    }
    let decimal = !matches!(style.unit, 1 | 3 | 4 | 5);
    if !decimal || style.zeros & 8 == 0 || !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn engineering(value: f64, style: &LengthStyle) -> String {
    // Round before splitting, so inches that round up to a foot carry into
    // the feet instead of printing 2'-12.00".
    let precision = style.precision.min(15);
    let scale = 10f64.powi(precision as i32);
    let ticks = (value.abs() * scale).round();
    let per_foot = 12.0 * scale;
    let feet = (ticks / per_foot).trunc();
    let inches = (ticks - feet * per_foot) / scale;
    let inch_text = format!("{:.*}\"", precision, inches);
    feet_and_inches(sign(value), feet, inch_text, inches == 0.0, style)
}

/// Architectural (feet and fractional inches) and fractional lengths.
fn fraction_units(value: f64, style: &LengthStyle, feet_too: bool) -> String {
    // Round on the fraction grid first, in f64 so that a value past the
    // range of an integer count still reads.
    let denominator = 2f64.powi(style.precision.min(8) as i32);
    let ticks = (value.abs() * denominator).round();
    let (feet, rest) = if feet_too {
        let per_foot = 12.0 * denominator;
        ((ticks / per_foot).floor(), ticks.rem_euclid(per_foot))
    } else {
        (0.0, ticks)
    };
    let whole = (rest / denominator).floor();
    let fraction = fraction_text(rest - whole * denominator, denominator, style.fraction);
    // Architectural inches always show the zero (`0 1/2"`).
    let drop_zero = whole == 0.0 && !feet_too && !style.zero_before_fraction;
    let units = match (fraction.is_empty(), drop_zero) {
        (true, _) => format!("{whole:.0}"),
        (false, true) => fraction.clone(),
        (false, false) if style.input_form => format!("{whole:.0}-{fraction}"),
        (false, false) => format!("{whole:.0} {fraction}"),
    };
    if !feet_too {
        return format!("{}{units}", sign(value));
    }
    let inches_zero = whole == 0.0 && fraction.is_empty();
    feet_and_inches(sign(value), feet, format!("{units}\""), inches_zero, style)
}

/// `numerator/denominator` in lowest terms, in the form `form` asks; empty
/// for no fraction.
fn fraction_text(numerator: f64, denominator: f64, form: Fraction) -> String {
    let (mut n, mut d) = (numerator.round() as u64, denominator as u64);
    if n == 0 {
        return String::new();
    }
    while n.is_multiple_of(2) && d.is_multiple_of(2) {
        n /= 2;
        d /= 2;
    }
    match form {
        Fraction::Inline => format!("{n}/{d}"),
        Fraction::Stacked => format!("\\S{n}/{d};"),
        Fraction::Diagonal => format!("\\S{n}#{d};"),
    }
}

/// Feet and inches joined as DIMZIN's low two bits ask: 0 drops zero feet
/// and zero inches (`6"`, `1'`), 1 keeps both (`0'-6"`, `1'-0"`), 2 keeps
/// zero feet and drops zero inches, 3 drops zero feet and keeps zero inches.
/// A zero length keeps its inches (`0"`) unless only its feet are kept. The
/// input form joins feet and inches with no hyphen (`1'5"`).
fn feet_and_inches(
    sign: &str,
    feet: f64,
    inches: String,
    inches_zero: bool,
    style: &LengthStyle,
) -> String {
    let show_feet = feet != 0.0 || !matches!(style.zeros & 3, 0 | 3);
    let show_inches = !inches_zero || !matches!(style.zeros & 3, 0 | 2);
    let joiner = if style.input_form { "" } else { "-" };
    match (show_feet, show_inches) {
        (true, true) => format!("{sign}{feet:.0}'{joiner}{inches}"),
        (true, false) => format!("{sign}{feet:.0}'"),
        (false, _) => format!("{sign}{inches}"),
    }
}

fn sign(value: f64) -> &'static str {
    if value < 0.0 {
        "-"
    } else {
        ""
    }
}

/// Drop the sign from a written number whose digits all rounded to zero.
fn without_negative_zero(text: String) -> String {
    crate::entities::common::without_negative_zero(text)
}
