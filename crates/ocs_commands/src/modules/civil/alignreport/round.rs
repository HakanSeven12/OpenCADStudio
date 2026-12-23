//! Rounding for the reports.
//!
//! A chainage that should read 20.000 must never read 19.999999, so every
//! number is rounded once, to the decimals the caller asks for, and then
//! printed with exactly that many decimals.

/// Rounds a value to `decimals` places, halves away from zero.
pub fn round_to(value: f64, decimals: usize) -> f64 {
    let factor = 10f64.powi(decimals as i32);
    (value * factor).round() / factor
}

/// Formats a value with exactly `decimals` places.
pub fn format_number(value: f64, decimals: usize) -> String {
    format!("{:.*}", decimals, round_to(value, decimals))
}

/// Pads text on the left, so numbers line up in a column.
pub fn pad_left(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{}{}", " ".repeat(width - len), text)
    }
}

/// Pads text on the right.
pub fn pad_right(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{}{}", text, " ".repeat(width - len))
    }
}
