//! The `%%` signs of a single-line text: a degree, a line along the letters, a
//! character by its number. (Measured, in stroke and TrueType fonts alike.)

use crate::text::lff::Deco;

/// What one piece of a text puts in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Char(char),
    /// Starts a line along the letters, or ends the one that runs.
    Line(Deco),
}

/// Reads the two percent signs `text` starts with and what comes after them:
/// the sign they make, and how many bytes it takes. Percent signs that make
/// none are left out, and what follows them stays.
fn read(text: &str) -> (Option<Sign>, usize) {
    let rest = &text[2..];
    let sign = match rest.bytes().next().map(|b| b.to_ascii_lowercase()) {
        Some(b'd') => Sign::Char('°'),
        Some(b'p') => Sign::Char('±'),
        // The text fonts keep their diameter sign as an empty set.
        Some(b'c') => Sign::Char('∅'),
        Some(b'%') => Sign::Char('%'),
        Some(b'u') => Sign::Line(Deco::Under),
        Some(b'o') => Sign::Line(Deco::Over),
        Some(b'k') => Sign::Line(Deco::Strike),
        Some(b'0'..=b'9') => {
            let digits = rest.bytes().take(3).take_while(u8::is_ascii_digit).count();
            let number = rest[..digits].parse().ok();
            let ch = number.filter(|&n: &u32| n > 0).and_then(char::from_u32);
            return (ch.map(Sign::Char), 2 + digits);
        }
        _ => return (None, 2),
    };
    (Some(sign), 3)
}

/// The characters of a text and the lines along it, in order.
pub struct Signs<'a>(pub &'a str);

impl Iterator for Signs<'_> {
    type Item = Sign;

    fn next(&mut self) -> Option<Sign> {
        loop {
            let ch = self.0.chars().next()?;
            let (sign, len) = if self.0.starts_with("%%") {
                read(self.0)
            } else {
                (Some(Sign::Char(ch)), ch.len_utf8())
            };
            self.0 = &self.0[len..];
            if sign.is_some() {
                return sign;
            }
        }
    }
}

/// The value of a single-line text that shows `text` as it is.
pub fn spelled(text: &str) -> String {
    let text = if text.contains("%%") || text.contains("%∅") {
        text.replace('%', "%%%")
    } else {
        text.to_string()
    };
    text.replace('∅', "%%c")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// `text` with its lines spelled as `_` (under), `^` (over) and `-` (strike).
    fn marked(text: &str) -> String {
        let spell = |sign| match sign {
            Sign::Char(ch) => ch,
            Sign::Line(Deco::Under) => '_',
            Sign::Line(Deco::Over) => '^',
            Sign::Line(Deco::Strike) => '-',
        };
        Signs(text).map(spell).collect()
    }

    #[rstest]
    #[case("45%%d %%P0.1 %%c20", "45° ±0.1 ∅20")]
    #[case("%%uA%%u %%OB%%k", "_A_ ^B-")]
    // A percent sign is written with three, and two that make no sign go.
    #[case("50%", "50%")]
    #[case("50%%%", "50%")]
    #[case("%%%%", "%%")]
    #[case("%%%%%", "%")]
    #[case("%%%c", "%c")]
    #[case("%%%%c", "%%c")]
    #[case("%%%%%c", "%∅")]
    #[case("%%zA", "zA")]
    #[case("%%áA", "áA")]
    #[case("%% A", " A")]
    #[case("A%%", "A")]
    // Up to three digits are a character's number.
    #[case("%%65", "A")]
    #[case("%%065", "A")]
    #[case("%%2161", "Ø1")]
    #[case("%%256", "Ā")]
    #[case("%%0A", "A")]
    fn percent_signs_read_as_the_format_does(#[case] text: &str, #[case] shown: &str) {
        assert_eq!(marked(text), shown);
    }

    /// Every character comes back as it was, whatever signs it would make.
    #[rstest]
    #[case("50% A", "50% A")]
    #[case("%%c", "%%%%%%c")]
    #[case("5%∅", "5%%%%%c")]
    #[case("∅20 ±1°", "%%c20 ±1°")]
    fn spelled_text_reads_as_it_is(#[case] text: &str, #[case] value: &str) {
        assert_eq!(spelled(text), value);
        assert_eq!(marked(value), text);
    }
}
