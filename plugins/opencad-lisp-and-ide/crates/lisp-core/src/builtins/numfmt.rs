//! Number <-> text conversions behind rtos, angtos, distof, angtof, atof and atoi.
//!
//! Plain functions over `f64` so they can be tested without an environment; the
//! builtins in `string.rs` read the drawing's unit variables and pass them in.

use std::f64::consts::PI;

/// Zero-suppression settings taken from DIMZIN.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zeros {
    /// Bits 0-1: how zero feet and zero inches show in feet-inch formats.
    pub feet_inch: u8,
    /// Bit 2: drop the leading zero of a value below one (`.50`).
    pub leading: bool,
    /// Bit 3: drop trailing zeros of the decimals (`3.50` -> `3.5`).
    pub trailing: bool,
}

impl Zeros {
    pub fn from_dimzin(dimzin: i64) -> Self {
        Zeros {
            feet_inch: (dimzin & 3) as u8,
            leading: dimzin & 4 != 0,
            trailing: dimzin & 8 != 0,
        }
    }
}

/// Integer and fraction digits of `|v|`, read from its 15 significant digits so
/// a value like 1.005 rounds the way it reads, then rounded half up to `prec`
/// decimals.
fn decimal_digits(v: f64, prec: usize) -> (String, String) {
    let text = format!("{:.14e}", v.abs());
    let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let exp: i64 = exp.parse().unwrap_or(0);
    let point = exp + 1; // digits before the decimal point
    let (int, frac) = if point <= 0 {
        ("0".to_string(), format!("{}{}", "0".repeat((-point) as usize), digits))
    } else if point as usize >= digits.len() {
        (format!("{}{}", digits, "0".repeat(point as usize - digits.len())), String::new())
    } else {
        (digits[..point as usize].to_string(), digits[point as usize..].to_string())
    };
    round_digits(&int, &frac, prec)
}

/// Rounds the decimal `int.frac` half up to `prec` fraction digits.
fn round_digits(int: &str, frac: &str, prec: usize) -> (String, String) {
    let mut all: Vec<u8> = int.bytes().chain(frac.bytes().chain(std::iter::repeat(b'0')).take(prec)).collect();
    let round_up = frac.as_bytes().get(prec).is_some_and(|d| *d >= b'5');
    if round_up {
        let mut i = all.len();
        loop {
            if i == 0 {
                all.insert(0, b'1');
                break;
            }
            i -= 1;
            if all[i] == b'9' {
                all[i] = b'0';
            } else {
                all[i] += 1;
                break;
            }
        }
    }
    let split = all.len() - prec;
    let int: String = String::from_utf8_lossy(&all[..split]).trim_start_matches('0').to_string();
    let int = if int.is_empty() { "0".to_string() } else { int };
    (int, String::from_utf8_lossy(&all[split..]).to_string())
}

/// `int.frac` with the DIMZIN leading/trailing rules applied.
fn join_decimal(int: &str, frac: &str, zeros: Zeros) -> String {
    let frac = if zeros.trailing { frac.trim_end_matches('0') } else { frac };
    let int = if zeros.leading && int == "0" && !frac.is_empty() { "" } else { int };
    if frac.is_empty() { int.to_string() } else { format!("{int}.{frac}") }
}

fn is_zero(text: &str) -> bool {
    !text.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

fn signed(negative: bool, text: String) -> String {
    if negative && !is_zero(&text) { format!("-{text}") } else { text }
}

/// Scientific notation: `1.235E+03`.
fn scientific(v: f64, prec: usize) -> String {
    let text = format!("{:.14e}", v.abs());
    let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
    let mut exp: i64 = exp.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let (mut int, mut frac) = round_digits(&digits[..1], &digits[1..], prec);
    if int.len() > 1 {
        // 9.99 rounded up to 10.0: shift one place.
        exp += 1;
        frac = format!("{}{}", &int[1..], frac);
        frac.truncate(prec);
        int.truncate(1);
    }
    if v == 0.0 {
        exp = 0;
    }
    let body = if prec == 0 { int } else { format!("{int}.{frac}") };
    let sign = if exp < 0 { '-' } else { '+' };
    signed(v < 0.0, format!("{body}E{sign}{:02}", exp.abs()))
}

/// Decimal text with at most 16 significant integer+fraction digits; larger
/// values switch to scientific notation.
fn decimal(v: f64, prec: usize, zeros: Zeros) -> String {
    let int_digits = if v.abs() < 1.0 { 1 } else { v.abs().log10().floor() as usize + 1 };
    if int_digits > 16 {
        return scientific(v, prec);
    }
    let (int, frac) = decimal_digits(v, prec.min(16 - int_digits));
    signed(v < 0.0, join_decimal(&int, &frac, zeros))
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Whole number plus a reduced fraction with denominator 2^prec: `10 1/2`.
fn fraction_text(units: u64, denominator: u64) -> String {
    let whole = units / denominator;
    let numerator = units % denominator;
    if numerator == 0 {
        return whole.to_string();
    }
    let g = gcd(numerator, denominator);
    let part = format!("{}/{}", numerator / g, denominator / g);
    if whole == 0 { part } else { format!("{whole} {part}") }
}

/// Joins feet and inches by the DIMZIN feet/inch bits (0 = drop zero feet and
/// zero inches, 1 = show both, 2 = show zero feet, 3 = show zero inches).
fn feet_inches(feet: u64, inches: String, inches_zero: bool, zeros: Zeros) -> String {
    let show_feet = feet > 0 || matches!(zeros.feet_inch, 1 | 2);
    let show_inches = !inches_zero || matches!(zeros.feet_inch, 1 | 3) || feet == 0 && !show_feet;
    match (show_feet, show_inches) {
        (true, true) => format!("{feet}'-{inches}\""),
        (true, false) => format!("{feet}'"),
        (false, _) => format!("{inches}\""),
    }
}

/// rtos for modes 1-5 (1 scientific, 2 decimal, 3 engineering, 4 architectural,
/// 5 fractional).
pub fn rtos(v: f64, mode: i64, prec: usize, zeros: Zeros) -> Result<String, String> {
    if !v.is_finite() {
        return Err(format!("bad argument value: non-finite number: {v}"));
    }
    let prec = prec.min(16);
    let negative = v < 0.0;
    let a = v.abs();
    Ok(match mode {
        1 => scientific(v, prec),
        2 => decimal(v, prec, zeros),
        3 => {
            if a >= 1e15 {
                return Ok(scientific(v, prec));
            }
            let mut feet = (a / 12.0).floor() as u64;
            let (mut int, mut frac) = decimal_digits(a - feet as f64 * 12.0, prec);
            if int.parse::<u64>().unwrap_or(0) >= 12 {
                feet = feet.saturating_add(1);
                int = "0".into();
                frac = "0".repeat(frac.len());
            }
            let zero = is_zero(&int) && is_zero(&frac);
            signed(negative, feet_inches(feet, join_decimal(&int, &frac, zeros), zero, zeros))
        }
        4 => {
            if a >= 1e15 {
                return Ok(scientific(v, prec));
            }
            let denominator = 1u64 << prec.min(8);
            let mut feet = (a / 12.0).floor() as u64;
            let mut units = ((a - feet as f64 * 12.0) * denominator as f64 + 0.5).floor() as u64;
            if units >= 12 * denominator {
                feet = feet.saturating_add(1);
                units -= 12 * denominator;
            }
            let feet_shown = feet > 0 || matches!(zeros.feet_inch, 1 | 2);
            let inches = if feet_shown && units > 0 && units < denominator {
                format!("0 {}", fraction_text(units, denominator))
            } else {
                fraction_text(units, denominator)
            };
            signed(negative, feet_inches(feet, inches, units == 0, zeros))
        }
        5 => {
            if a >= 1e15 {
                return Ok(scientific(v, prec));
            }
            let denominator = 1u64 << prec.min(8);
            let units = (a * denominator as f64 + 0.5).floor() as u64;
            signed(negative, fraction_text(units, denominator))
        }
        _ => return Err(format!("bad argument value: rtos mode: {mode}")),
    })
}

/// Degrees as `45d50'12"`; the precision picks degrees, minutes, seconds, or
/// seconds with `prec - 4` decimals.
fn dms(deg: f64, prec: usize) -> String {
    match prec {
        0 => format!("{}d", (deg + 0.5).floor() as u64),
        1 | 2 => {
            let m = (deg * 60.0 + 0.5).floor() as u64;
            format!("{}d{}'", m / 60, m % 60)
        }
        _ => {
            let places = prec.saturating_sub(4).min(8) as u32;
            let scale = 10u64.pow(places);
            let units = (deg * 3600.0 * scale as f64 + 0.5).floor() as u64;
            let secs = units % (60 * scale);
            let m = units / (60 * scale);
            let sec_text = if places == 0 {
                secs.to_string()
            } else {
                format!("{}.{:0width$}", secs / scale, secs % scale, width = places as usize)
            };
            format!("{}d{}'{}\"", m / 60, m % 60, sec_text)
        }
    }
}

/// The angle measured from ANGBASE in the ANGDIR direction, in [0, 2pi).
pub fn relative_angle(rad: f64, angbase: f64, clockwise: bool) -> f64 {
    let a = if clockwise { angbase - rad } else { rad - angbase };
    a.rem_euclid(2.0 * PI)
}

/// angtos for modes 0-4 (0 degrees, 1 deg/min/sec, 2 grads, 3 radians,
/// 4 surveyor). `rad` is already relative to ANGBASE for modes 0-3.
pub fn angtos(rad: f64, mode: i64, prec: usize, zeros: Zeros) -> Result<String, String> {
    if !rad.is_finite() {
        return Err(format!("bad argument value: non-finite angle: {rad}"));
    }
    let prec = prec.min(16);
    let a = rad.rem_euclid(2.0 * PI);
    let plain = Zeros { feet_inch: 0, ..zeros };
    Ok(match mode {
        0 => decimal(a.to_degrees(), prec, plain),
        1 => dms(a.to_degrees(), prec),
        2 => format!("{}g", decimal(a * 200.0 / PI, prec, plain)),
        3 => format!("{}r", decimal(a, prec, plain)),
        4 => {
            let deg = a.to_degrees();
            let quarter = (deg / 90.0).round();
            if (deg - quarter * 90.0).abs() < 1e-9 {
                return Ok(["E", "N", "W", "S"][quarter as usize % 4].to_string());
            }
            let (ns, bearing, ew) = if deg < 90.0 {
                ("N", 90.0 - deg, "E")
            } else if deg < 180.0 {
                ("N", deg - 90.0, "W")
            } else if deg < 270.0 {
                ("S", 270.0 - deg, "W")
            } else {
                ("S", deg - 270.0, "E")
            };
            format!("{ns} {} {ew}", dms(bearing, prec))
        }
        _ => return Err(format!("bad argument value: angtos mode: {mode}")),
    })
}

/// A plain decimal number (sign, digits, point, exponent) and nothing else.
fn plain_number(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return None;
    }
    if !s.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `a/b`, both plain non-negative numbers and b not zero.
fn fraction(s: &str) -> Option<f64> {
    let (n, d) = s.trim().split_once('/')?;
    let (n, d) = (plain_number(n)?, plain_number(d)?);
    (n >= 0.0 && d > 0.0).then(|| n / d)
}

/// A number, a fraction `1/2` or a mixed number `1 1/2` / `1-1/2`.
fn mixed_number(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = plain_number(s).or_else(|| fraction(s)) {
        return Some(v);
    }
    let (negative, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    if let Some(v) = fraction(body) {
        return Some(if negative { -v } else { v });
    }
    let split = body.find([' ', '-'])?;
    let whole = plain_number(&body[..split])?;
    let part = fraction(&body[split + 1..])?;
    let v = whole + part;
    Some(if negative { -v } else { v })
}

/// distof: decimal and scientific text in every mode, fractions, and feet/inch
/// text (`1'-6 1/2"`) in modes 3 and 4.
pub fn distof(s: &str, mode: i64) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = mixed_number(s) {
        return Some(v);
    }
    if !matches!(mode, 3 | 4) {
        return None;
    }
    let (negative, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s),
    };
    let (feet, inches) = match body.split_once('\'') {
        Some((feet, rest)) => {
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('-').unwrap_or(rest);
            (plain_number(feet)?, rest)
        }
        None => (0.0, body),
    };
    let inches = inches.trim().strip_suffix('"').unwrap_or(inches.trim());
    let inches = if inches.trim().is_empty() { 0.0 } else { mixed_number(inches)? };
    if inches < 0.0 {
        return None;
    }
    let v = feet * 12.0 + inches;
    Some(if negative { -v } else { v })
}

/// Degrees from `45d30'15"` (the minute and second parts are optional).
fn dms_degrees(s: &str) -> Option<f64> {
    let (deg, rest) = s.split_once(['d', 'D'])?;
    let deg = if deg.trim().is_empty() { 0.0 } else { plain_number(deg)? };
    let (min, rest) = match rest.split_once('\'') {
        Some((m, r)) => (plain_number(m)?, r),
        None => (0.0, rest),
    };
    let rest = rest.trim();
    let sec = match rest.strip_suffix('"') {
        Some(sec) => plain_number(sec)?,
        None if rest.is_empty() => 0.0,
        None => return None,
    };
    let magnitude = deg.abs() + min / 60.0 + sec / 3600.0;
    Some(if deg.is_sign_negative() { -magnitude } else { magnitude })
}

/// An angle in radians from text: deg/min/sec, a number with a `g` or `r`
/// suffix, or a plain number in the unit of `mode`.
fn angle_value(s: &str, mode: i64) -> Option<f64> {
    let s = s.trim();
    if s.contains(['d', 'D', '\'', '"']) {
        return dms_degrees(s).map(f64::to_radians);
    }
    if let Some(g) = s.strip_suffix(['g', 'G']) {
        return plain_number(g).map(|g| g * PI / 200.0);
    }
    if let Some(r) = s.strip_suffix(['r', 'R']) {
        return plain_number(r);
    }
    let v = plain_number(s)?;
    Some(match mode {
        2 => v * PI / 200.0,
        3 => v,
        _ => v.to_radians(),
    })
}

/// A surveyor bearing (`N45d30'E`, `S 45d W`, or one of `N E S W`) as an
/// absolute angle in radians.
fn bearing(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("E") {
        return Some(0.0);
    }
    if trimmed.eq_ignore_ascii_case("N") {
        return Some(PI / 2.0);
    }
    if trimmed.eq_ignore_ascii_case("W") {
        return Some(PI);
    }
    if trimmed.eq_ignore_ascii_case("S") {
        return Some(1.5 * PI);
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let first = bytes[0].to_ascii_uppercase();
    let last = bytes[bytes.len() - 1].to_ascii_uppercase();
    if !matches!(first, b'N' | b'S') || !matches!(last, b'E' | b'W') {
        return None;
    }
    // `first` and `last` are single-byte ASCII letters, so indices `1` and `len - 1`
    // are guaranteed valid UTF-8 char boundaries.
    let inner = &trimmed[1..trimmed.len() - 1];
    let b = angle_value(inner, 0)?.to_degrees();
    let deg = match (first, last) {
        (b'N', b'E') => 90.0 - b,
        (b'N', _) => 90.0 + b,
        (b'S', b'W') => 270.0 - b,
        _ => 270.0 + b,
    };
    Some(deg.to_radians())
}

/// angtof without ANGBASE: the angle the text names, in radians. Surveyor
/// bearings are read in mode 4 and are absolute.
pub fn angtof(s: &str, mode: i64) -> Option<(f64, bool)> {
    if mode == 4 {
        if let Some(b) = bearing(s) {
            return Some((b.rem_euclid(2.0 * PI), true));
        }
    }
    angle_value(s, mode).map(|a| (a, false))
}

/// atof: the longest number at the start of the text, 0.0 when there is none.
pub fn atof(s: &str) -> f64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - digits_start;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        digits += i - frac_start;
    }
    if digits == 0 {
        return 0.0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    // A number too large for a real reads as 0, as in the reference.
    s[..i].parse().ok().filter(|v: &f64| v.is_finite()).unwrap_or(0.0)
}

/// atoi: the integer at the start of the text, clamped to 32 bits.
pub fn atoi(s: &str) -> i64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return 0;
    }
    let v: i128 = s[..i].parse().unwrap_or(if b[0] == b'-' { i128::MIN } else { i128::MAX });
    v.clamp(i32::MIN as i128, i32::MAX as i128) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const Z0: Zeros = Zeros { feet_inch: 0, leading: false, trailing: false };

    fn r(v: f64, mode: i64, prec: usize) -> String {
        rtos(v, mode, prec, Z0).unwrap()
    }

    fn z(dimzin: i64) -> Zeros {
        Zeros::from_dimzin(dimzin)
    }

    #[test]
    fn rtos_matches_the_reference() {
        assert_eq!(r(1234.5678, 2, 2), "1234.57");
        assert_eq!(r(1234.5678, 2, 0), "1235");
        assert_eq!(r(0.5, 2, 0), "1");
        assert_eq!(r(2.5, 2, 0), "3");
        assert_eq!(r(-2.5, 2, 0), "-3");
        assert_eq!(r(-0.004, 2, 2), "0.00");
        assert_eq!(r(1.005, 2, 2), "1.01");
        assert_eq!(r(1.015, 2, 2), "1.02");
        assert_eq!(r(1e-7, 2, 10), "0.0000001000");
        assert_eq!(r(1e14, 2, 2), "100000000000000.0");
        assert_eq!(r(1e15, 2, 2), "1000000000000000");
        assert_eq!(r(1e16, 2, 2), "1.00E+16");
        assert_eq!(r(1e20, 2, 2), "1.00E+20");
        assert_eq!(r(1.0, 2, 16), "1.000000000000000");
        assert_eq!(r(1234.5678, 1, 3), "1.235E+03");
        assert_eq!(r(-1234.5678, 1, 3), "-1.235E+03");
        assert_eq!(r(0.0, 1, 3), "0.000E+00");
        assert_eq!(r(1234.5678, 1, 0), "1E+03");
        assert_eq!(r(0.00012, 1, 2), "1.20E-04");
        assert_eq!(r(1234.5678, 3, 2), "102'-10.57\"");
        assert_eq!(r(-1234.5678, 3, 2), "-102'-10.57\"");
        assert_eq!(r(1234.5678, 3, 0), "102'-11\"");
        assert_eq!(r(12.0, 3, 2), "1'");
        assert_eq!(r(6.0, 3, 2), "6.00\"");
        assert_eq!(r(11.99, 3, 1), "1'");
        assert_eq!(r(1234.5678, 4, 2), "102'-10 1/2\"");
        assert_eq!(r(-1234.5678, 4, 2), "-102'-10 1/2\"");
        assert_eq!(r(1234.5678, 4, 0), "102'-11\"");
        assert_eq!(r(1234.5678, 4, 8), "102'-10 145/256\"");
        assert_eq!(r(12.0, 4, 2), "1'");
        assert_eq!(r(6.0, 4, 2), "6\"");
        assert_eq!(r(0.25, 4, 2), "1/4\"");
        assert_eq!(r(11.99, 4, 2), "1'");
        assert_eq!(r(1234.5678, 5, 2), "1234 1/2");
        assert_eq!(r(-1234.5678, 5, 2), "-1234 1/2");
        assert_eq!(r(1234.5678, 5, 0), "1235");
        assert_eq!(r(1234.5678, 5, 8), "1234 145/256");
        assert_eq!(r(0.25, 5, 2), "1/4");
        assert_eq!(r(3.0, 5, 2), "3");
        assert!(rtos(1.0, 6, 2, Z0).is_err());
        assert!(rtos(1.0, 0, 2, Z0).is_err());
    }

    #[test]
    fn rtos_follows_dimzin() {
        assert_eq!(rtos(3.0, 2, 2, z(8)).unwrap(), "3");
        assert_eq!(rtos(0.5, 2, 2, z(8)).unwrap(), "0.5");
        assert_eq!(rtos(0.0, 2, 2, z(8)).unwrap(), "0");
        assert_eq!(rtos(0.5, 2, 2, z(4)).unwrap(), ".50");
        assert_eq!(rtos(0.0, 2, 2, z(4)).unwrap(), ".00");
        assert_eq!(rtos(0.5, 2, 2, z(12)).unwrap(), ".5");
        assert_eq!(rtos(1.25, 1, 3, z(12)).unwrap(), "1.250E+00");
        assert_eq!(rtos(12.0, 3, 2, z(1)).unwrap(), "1'-0.00\"");
        assert_eq!(rtos(6.5, 3, 2, z(1)).unwrap(), "0'-6.50\"");
        assert_eq!(rtos(6.5, 3, 2, z(2)).unwrap(), "0'-6.50\"");
        assert_eq!(rtos(12.0, 3, 2, z(2)).unwrap(), "1'");
        assert_eq!(rtos(12.0, 3, 2, z(3)).unwrap(), "1'-0.00\"");
        assert_eq!(rtos(6.5, 3, 2, z(3)).unwrap(), "6.50\"");
        assert_eq!(rtos(0.5, 3, 2, z(4)).unwrap(), ".50\"");
        assert_eq!(rtos(6.5, 3, 2, z(8)).unwrap(), "6.5\"");
        assert_eq!(rtos(12.0, 4, 2, z(1)).unwrap(), "1'-0\"");
        assert_eq!(rtos(0.5, 4, 2, z(1)).unwrap(), "0'-0 1/2\"");
        assert_eq!(rtos(18.0, 4, 2, z(0)).unwrap(), "1'-6\"");
        assert_eq!(rtos(0.5, 5, 2, z(1)).unwrap(), "1/2");
    }

    #[test]
    fn angtos_matches_the_reference() {
        let a = |v: f64, m: i64, p: usize| angtos(v, m, p, Z0).unwrap();
        assert_eq!(a(0.785398, 0, 2), "45.00");
        assert_eq!(a(0.785398, 0, 0), "45");
        assert_eq!(a(0.785398, 1, 0), "45d");
        assert_eq!(a(0.785398, 1, 1), "45d0'");
        assert_eq!(a(0.785398, 1, 2), "45d0'");
        assert_eq!(a(0.785398, 1, 3), "45d0'0\"");
        assert_eq!(a(0.785398, 1, 5), "45d0'0.0\"");
        assert_eq!(a(0.785398, 1, 6), "44d59'59.97\"");
        assert_eq!(a(0.8, 1, 4), "45d50'12\"");
        assert_eq!(a(0.8, 1, 8), "45d50'11.8450\"");
        assert_eq!(a(0.785398, 2, 2), "50.00g");
        assert_eq!(a(0.785398, 2, 0), "50g");
        assert_eq!(a(0.785398, 3, 2), "0.79r");
        assert_eq!(a(-7.0, 3, 4), "5.5664r");
        assert_eq!(a(0.785398, 4, 2), "N 45d0' E");
        assert_eq!(a(0.8, 4, 4), "N 44d9'48\" E");
        assert_eq!(a(0.8, 4, 0), "N 44d E");
        assert_eq!(a(2.0, 4, 2), "N 24d35' W");
        assert_eq!(a(3.5, 4, 2), "S 69d28' W");
        assert_eq!(a(5.0, 4, 2), "S 16d29' E");
        assert_eq!(a(0.0, 4, 2), "E");
        assert_eq!(a(PI / 2.0, 4, 2), "N");
        assert_eq!(a(PI, 4, 2), "W");
        assert_eq!(a(1.5 * PI, 4, 2), "S");
        assert_eq!(a(-0.785398, 0, 2), "315.00");
        assert_eq!(a(7.0, 0, 4), "41.0705");
        assert_eq!(a(2.0 * PI, 0, 2), "0.00");
        assert_eq!(a(1.0, 0, 9), "57.295779513");
        assert_eq!(angtos(0.785398, 0, 2, z(8)).unwrap(), "45");
        assert_eq!(angtos(0.1, 3, 3, z(12)).unwrap(), ".1r");
        assert_eq!(relative_angle(1.5, 1.0, false), 0.5);
        assert_eq!(angtos(relative_angle(1.5, 1.0, true), 0, 2, Z0).unwrap(), "331.35");
        assert!(angtos(1.0, 5, 2, Z0).is_err());
    }

    #[test]
    fn distof_reads_every_unit_format() {
        assert_eq!(distof("1'-6\"", 4), Some(18.0));
        assert_eq!(distof("1'6\"", 4), Some(18.0));
        assert_eq!(distof("1'-6", 4), Some(18.0));
        assert_eq!(distof("6\"", 4), Some(6.0));
        assert_eq!(distof("1'", 4), Some(12.0));
        assert_eq!(distof("1'-6 1/2\"", 4), Some(18.5));
        assert_eq!(distof("1'-6.5\"", 3), Some(18.5));
        assert_eq!(distof("-1'-6\"", 4), Some(-18.0));
        assert_eq!(distof("18", 4), Some(18.0));
        assert_eq!(distof("1 1/2", 5), Some(1.5));
        assert_eq!(distof("1-1/2", 5), Some(1.5));
        assert_eq!(distof("1/2", 2), Some(0.5));
        assert_eq!(distof("1.2E+03", 1), Some(1200.0));
        assert_eq!(distof("1.5e3", 2), Some(1500.0));
        assert_eq!(distof(" 12.5 ", 2), Some(12.5));
        assert_eq!(distof("1'6\"", 2), None);
        assert_eq!(distof("12.5x", 2), None);
        assert_eq!(distof("", 2), None);
        assert_eq!(distof("abc", 2), None);
        assert_eq!(distof("1/0", 5), None);
        assert_eq!(distof("-1/2", 5), Some(-0.5));
    }

    #[test]
    fn angtof_reads_every_angle_format() {
        let a = |s: &str, m: i64| angtof(s, m).map(|(v, _)| (v * 1e5).round() / 1e5);
        assert_eq!(a("45", 0), Some(0.7854));
        assert_eq!(a("45d30'", 1), Some(0.79412));
        assert_eq!(a("45d30'", 0), Some(0.79412));
        assert_eq!(a("45.5", 1), Some(0.79412));
        assert_eq!(a("45d30'15\"", 1), Some(0.7942));
        assert_eq!(a("45d", 1), Some(0.7854));
        assert_eq!(a("50", 2), Some(0.7854));
        assert_eq!(a("50g", 2), Some(0.7854));
        assert_eq!(a("0.5", 3), Some(0.5));
        assert_eq!(a("0.5r", 3), Some(0.5));
        assert_eq!(a("N45dE", 4), Some(0.7854));
        assert_eq!(a("N 45d E", 4), Some(0.7854));
        assert_eq!(a("N45d30'E", 4), Some(0.77667));
        assert_eq!(a("S45dW", 4), Some(3.92699));
        assert_eq!(a("N", 4), Some(1.5708));
        assert_eq!(a("E", 4), Some(0.0));
        assert_eq!(a("W", 4), Some(3.14159));
        assert_eq!(a("S", 4), Some(4.71239));
        assert_eq!(a("45", 4), Some(0.7854));
        assert_eq!(a("abc", 0), None);
        assert_eq!(a("45x", 0), None);
    }

    #[test]
    fn atof_and_atoi_read_the_leading_number() {
        assert_eq!(atof("12abc"), 12.0);
        assert_eq!(atof(".5"), 0.5);
        assert_eq!(atof("-1e3"), -1000.0);
        assert_eq!(atof("1e"), 1.0);
        assert_eq!(atof("1.5.5"), 1.5);
        assert_eq!(atof("  -2.5x"), -2.5);
        assert_eq!(atof("+3"), 3.0);
        assert_eq!(atof("1,5"), 1.0);
        assert_eq!(atof("e5"), 0.0);
        assert_eq!(atof(""), 0.0);
        assert_eq!(atoi("12.7"), 12);
        assert_eq!(atoi(" 42"), 42);
        assert_eq!(atoi("x1"), 0);
        assert_eq!(atoi("-12abc"), -12);
        assert_eq!(atoi("+5"), 5);
        assert_eq!(atoi("3e2"), 3);
        assert_eq!(atoi("99999999999"), 2147483647);
        assert_eq!(atoi(""), 0);
    }

    #[test]
    fn non_finite_huge_precision_and_non_ascii_bearing_do_not_panic() {
        assert!(rtos(f64::INFINITY, 1, 2, Z0).is_err());
        assert!(rtos(f64::NAN, 1, 2, Z0).is_err());
        assert!(rtos(f64::INFINITY, 2, 2, Z0).is_err());
        assert!(angtos(f64::INFINITY, 0, 2, Z0).is_err());
        assert!(angtos(f64::NAN, 0, 2, Z0).is_err());

        assert!(rtos(1e25, 4, 0, Z0).is_ok());
        assert!(rtos(1e25, 3, 2, Z0).is_ok());
        assert!(rtos(1e25, 5, 2, Z0).is_ok());
        assert_eq!(rtos(1.0, 1, usize::MAX / 2, Z0).unwrap(), "1.0000000000000000E+00");

        assert_eq!(angtof("\u{017F}45E", 4), None);
        assert_eq!(angtof("N45\u{00B0}", 4), None);
    }
}
