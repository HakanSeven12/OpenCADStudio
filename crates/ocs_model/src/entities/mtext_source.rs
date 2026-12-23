//! What an MTEXT string says, in the spelling the engine's parser keeps.
//!
//! The parser takes a code's value up to the next `;` and some letters for
//! codes that are plain text, so what follows an odd code could be lost. In
//! the format a number ends where its digits do, the `;` after it may be
//! missing, and a backslash before a letter that names no code is text.
//! (Every rule here was measured, in stroke and TrueType fonts alike.)

use std::borrow::Cow;
use std::fmt::Write;

use crate::text::lff;

/// What `%%c` draws: the font's own diameter sign, or else its `Ø`.
pub const DIAMETER: char = '\u{2205}';

/// The font name of a run that keeps the style's font and only turns its bold
/// or italic on; no font has it.
pub const STYLE_FONT: &str = "\u{E001}";

/// Limits of the width of a `\W`, the tracking of a `\T` and the slant of a
/// `\Q`: a value past them counts as the limit, none at all as the lowest.
const WIDTHS: [f64; 2] = [0.1, 10.0];
const TRACKINGS: [f64; 2] = [0.75, 4.0];
const MAX_OBLIQUE: f64 = 85.0;

/// Limits of the room a `\p` code leaves before and after a paragraph and
/// between its lines, as it is written: in letter heights or drawing units.
const ROOMS: [f64; 2] = [0.25, 4.0];

/// Past any drawing, and still a number once it is multiplied.
const MAX_INDENT: f64 = 1e9;

/// Added to a character of a stack that the parser would split it at or end
/// it with; see [`stack_half`].
const HIDDEN: u32 = 0xE000;

/// What the codes read so far leave in force, group by group.
#[derive(Clone)]
struct Scope {
    width: f64,
    tracking: f64,
    /// The font a `\f` (a TrueType family) or a `\F` (a font file) named last.
    family: Option<String>,
    font_file: bool,
    bold: bool,
    italic: bool,
}

/// Whether `ch` is nothing in a paragraph, not even room (measured): a carriage
/// return, as the line feed beside it is the break, the hyphens a word processor
/// writes as control characters, and those that a misread accent leaves.
fn is_silent(ch: char) -> bool {
    matches!(ch, '\r' | '\u{1C}'..='\u{1F}' | '\u{80}'..='\u{9F}')
}

/// `value` with each code spelled so that the parser reads it as the format
/// does, and with what is no code escaped. `style_width` is the width factor
/// of the text's style, which a relative `\W` multiplies: every `\W` comes out
/// absolute.
pub fn readable(value: &str, style_width: f32) -> Cow<'_, str> {
    if !value.contains(|ch| matches!(ch, '\\' | '%') || is_silent(ch)) {
        return Cow::Borrowed(value);
    }
    let mut out = String::with_capacity(value.len() + 16);
    let mut scope = Scope {
        width: f64::from(style_width),
        tracking: 1.0,
        family: None,
        font_file: false,
        bold: false,
        italic: false,
    };
    let mut outer: Vec<Scope> = Vec::new();
    let mut rest = value;
    while let Some(ch) = rest.chars().next() {
        let mut used = ch.len_utf8();
        match ch {
            _ if is_silent(ch) => {}
            '{' => {
                outer.push(scope.clone());
                out.push(ch);
            }
            '}' => {
                scope = outer.pop().unwrap_or(scope);
                out.push(ch);
            }
            '%' => match sign(rest) {
                Some(sign) => {
                    out.push(sign);
                    used = 3;
                }
                // Any other pair of percent signs is text.
                None if rest[1..].starts_with('%') => out.push_str("\\U+0025"),
                None => out.push(ch),
            },
            '\\' => used = code(rest, &mut scope, &mut out),
            _ => out.push(ch),
        }
        rest = &rest[used..];
    }
    Cow::Owned(out)
}

/// The sign that a `%%` code at the start of `text` draws.
fn sign(text: &str) -> Option<char> {
    match text.as_bytes() {
        [b'%', b'%', b'c' | b'C', ..] => Some(DIAMETER),
        [b'%', b'%', b'd' | b'D', ..] => Some('°'),
        [b'%', b'%', b'p' | b'P', ..] => Some('±'),
        _ => None,
    }
}

/// `value` for the parser to read as it is drawn, every code of it in its place:
/// percent signs that make no sign written as text, and font files (`\F`) named
/// with their extension, for the parser hands on the name alone and one without
/// an extension would pass for a typeface.
pub fn for_the_parser(value: &str) -> Cow<'_, str> {
    if !value.contains("\\F") && !value.contains("%%") {
        return Cow::Borrowed(value);
    }
    let mut out = String::with_capacity(value.len() + 16);
    let mut rest = value;
    while let Some(at) = rest.find(['\\', '%']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let mut used = 1;
        if rest.starts_with('%') {
            match sign(rest) {
                Some(_) => used = 3,
                None if rest[1..].starts_with('%') => {
                    out.push_str("\\U+0025");
                    rest = &rest[1..];
                    used = 0;
                }
                None => {}
            }
        } else {
            used += rest[1..].chars().next().map_or(0, char::len_utf8);
        }
        let (code, after) = rest.split_at(used);
        out.push_str(code);
        rest = after;
        if code == "\\F" {
            let end = rest.find([';', '|', ',']).unwrap_or(rest.len());
            let (name, after) = rest.split_at(end);
            out.push_str(name);
            if !name.trim().is_empty() && !name.contains('.') {
                out.push_str(".shx");
            }
            rest = after;
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// What the parser writes of a text read [`for_the_parser`]: it puts every font in
/// a `\f`, those of a file too.
pub fn font_files_written(value: String) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value.as_str();
    while let Some(at) = rest.find("\\f") {
        // The backslash of an escaped one is text.
        let escaped = rest[..at]
            .bytes()
            .rev()
            .take_while(|byte| *byte == b'\\')
            .count()
            % 2
            == 1;
        let name = rest[at + 2..].split([';', '|']).next().unwrap_or_default();
        out.push_str(&rest[..at]);
        out.push_str(if !escaped && lff::is_shx_name(name) {
            "\\F"
        } else {
            "\\f"
        });
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// Writes the code at the start of `text`, a backslash, and returns how many
/// bytes of `text` it takes.
fn code(text: &str, scope: &mut Scope, out: &mut String) -> usize {
    let literal = |out: &mut String| {
        out.push_str("\\\\");
        1
    };
    let Some(letter) = text[1..].chars().next() else {
        return literal(out);
    };
    let after = 1 + letter.len_utf8();
    let args = &text[after..];
    match letter {
        'W' => {
            let number = number(args, true);
            scope.width = number.over(scope.width, WIDTHS);
            let _ = write!(out, "\\W{};", scope.width as f32);
            after + number.used
        }
        'T' => {
            let number = number(args, true);
            scope.tracking = number.over(scope.tracking, TRACKINGS);
            let _ = write!(out, "\\T{};", scope.tracking);
            after + number.used
        }
        'H' => {
            let number = number(args, true);
            let fits = |height: &f64| *height > 0.0 && (*height as f32).is_finite();
            if let Some(height) = number.value.filter(fits) {
                let by = if number.factor { "x" } else { "" };
                let _ = write!(out, "\\H{height}{by};");
            }
            after + number.used
        }
        'Q' => {
            let number = number(args, false);
            if let Some(angle) = number.value {
                let _ = write!(out, "\\Q{};", angle.clamp(-MAX_OBLIQUE, MAX_OBLIQUE));
            }
            after + number.used
        }
        'A' => {
            let (value, used) = integer(args);
            if let Some(align) = value {
                let _ = write!(out, "\\A{};", if align < 3 { align } else { 0 });
            }
            after + used
        }
        'C' | 'c' => {
            let (value, used) = integer(args);
            if let Some(color) = value {
                let _ = write!(out, "\\{letter}{color};");
                // The parser takes a number that follows for a second colour.
                if args[used..].starts_with(|c: char| c.is_ascii_digit() || "+-;".contains(c)) {
                    out.push_str("{}");
                }
            }
            after + used
        }
        // A code of its own that draws nothing.
        'G' => after + integer(args).1,
        'B' | 'b' | 'I' | 'i' => {
            let on = letter.is_ascii_uppercase();
            let flag = match letter {
                'B' | 'b' => &mut scope.bold,
                _ => &mut scope.italic,
            };
            // Only a TrueType font has other faces.
            if std::mem::replace(flag, on) != on && !scope.font_file {
                let family = scope.family.as_deref().unwrap_or(STYLE_FONT);
                let (bold, italic) = (u8::from(scope.bold), u8::from(scope.italic));
                let _ = write!(out, "\\f{family}|b{bold}|i{italic};");
            }
            after
        }
        'f' | 'F' | 'p' => {
            let end = args.find(';').unwrap_or(args.len());
            let value = &args[..end];
            if !value.trim().is_empty() {
                match letter {
                    'p' => paragraph(value, out),
                    _ => font(letter == 'F', value, scope, out),
                }
            }
            (after + end + 1).min(text.len())
        }
        'S' => {
            let end = stack_end(args);
            stack(&args[..end], out);
            (after + end + 1).min(text.len())
        }
        'P' | 'N' | 'L' | 'l' | 'O' | 'o' | 'K' | 'k' | 'X' | '~' | '\\' | '{' | '}' | ';' => {
            out.push('\\');
            out.push(letter);
            after
        }
        'U' if unicode(args).is_some() => {
            out.push_str("\\U");
            after
        }
        'M' if args.starts_with('+') => {
            out.push_str("\\M");
            after
        }
        _ => literal(out),
    }
}

/// Writes a paragraph code with its numbers spelled out: one that is missing or
/// taken back (`\pi*;`) is zero, and those of a room keep to [`ROOMS`].
fn paragraph(value: &str, out: &mut String) {
    out.push_str("\\p");
    let mut rest = value;
    while let Some(letter) = rest.chars().next() {
        out.push(letter);
        rest = &rest[letter.len_utf8()..];
        let [least, most] = match letter {
            'i' => [-MAX_INDENT, MAX_INDENT],
            // Not past the edges of the column.
            'l' | 'r' => [0.0, MAX_INDENT],
            // After an `s` too: `sm`, `se` and `sa`.
            'a' | 'b' | 'm' | 'e' => ROOMS,
            // The letter of an alignment.
            'q' => {
                let kind = rest.chars().next().map_or(0, char::len_utf8);
                out.push_str(&rest[..kind]);
                rest = &rest[kind..];
                continue;
            }
            // A list of tab stops: an empty one takes them back, as `tz`.
            't' => {
                let ends = |c: char| !c.is_ascii_digit() && !".-,cCrRdDz".contains(c);
                let end = rest.find(ends).unwrap_or(rest.len());
                out.push_str(if end == 0 { "z" } else { &rest[..end] });
                rest = &rest[end..];
                continue;
            }
            _ => continue,
        };
        let number = number(rest, false);
        let _ = write!(out, "{}", number.value.unwrap_or(0.0).clamp(least, most));
        rest = &rest[number.used..];
    }
    out.push(';');
}

/// Writes a font code. `\f` names a TrueType family and always states its bold
/// and italic, which is how the layout knows it from the font file of a `\F`.
fn font(file: bool, value: &str, scope: &mut Scope, out: &mut String) {
    let (names, flags) = value.split_once('|').unwrap_or((value, ""));
    let (name, big) = names.split_once(',').unwrap_or((names, ""));
    let stated = |on: &str| {
        flags
            .split('|')
            .any(|flag| flag.trim().eq_ignore_ascii_case(on))
    };
    scope.family = Some(name.trim().to_string());
    scope.font_file = file;
    scope.bold = !file && stated("b1");
    scope.italic = !file && stated("i1");
    if file {
        // The parser takes an `N` right after `\F` for part of the code. A
        // file has a big font and no flags: a bold one would make a typeface
        // of it.
        let _ = write!(out, "\\F {}", name.trim());
        if !big.trim().is_empty() {
            let _ = write!(out, "|{}", big.trim());
        }
        out.push(';');
    } else {
        // The parser reads the flags in lower case only.
        let _ = write!(out, "\\f{names}|b{}", u8::from(scope.bold));
        for flag in flags
            .split('|')
            .map(str::trim)
            .filter(|flag| !flag.is_empty())
        {
            let flag = flag.to_ascii_lowercase();
            if !flag.starts_with('b') {
                let _ = write!(out, "|{flag}");
            }
        }
        out.push(';');
    }
}

/// A code's number, and how much of the text it takes.
struct Number {
    value: Option<f64>,
    /// Whether an `x` follows it: a factor on what is in force.
    factor: bool,
    used: usize,
}

impl Number {
    fn over(&self, current: f64, [low, high]: [f64; 2]) -> f64 {
        let value = self.value.unwrap_or(low);
        let value = if self.factor { current * value } else { value };
        value.clamp(low, high)
    }
}

/// How many of the bytes from `from` on are digits.
fn digits(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes().iter().skip(from);
    bytes.take_while(|byte| byte.is_ascii_digit()).count()
}

/// Reads blanks, a sign, digits, a fraction, an exponent, the `x` of a factor
/// and the `;`, which may be missing.
fn number(text: &str, factor: bool) -> Number {
    let bytes = text.as_bytes();
    let start = bytes.iter().take_while(|byte| **byte == b' ').count();
    let mut end = start + usize::from(matches!(bytes.get(start), Some(b'+' | b'-')));
    let whole = digits(text, end);
    end += whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits(text, end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return Number {
            value: None,
            factor: false,
            used: usize::from(text.starts_with(';')),
        };
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(text, end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    let value = text[start..end].parse().ok();
    let factor = factor && matches!(bytes.get(end), Some(b'x' | b'X'));
    end += usize::from(factor);
    end += usize::from(bytes.get(end) == Some(&b';'));
    Number {
        value,
        factor,
        used: end,
    }
}

/// As [`number`], digits only.
fn integer(text: &str) -> (Option<u32>, usize) {
    let start = text.len() - text.trim_start_matches(' ').len();
    let end = start + digits(text, start);
    let value = text[start..end].parse().ok();
    let end = if value.is_some() { end } else { 0 };
    (value, end + usize::from(text[end..].starts_with(';')))
}

/// The character that `+` and four hexadecimal digits name.
fn unicode(text: &str) -> Option<char> {
    let digits = text.strip_prefix('+')?.get(..4)?;
    let hex = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    char::from_u32(
        hex.then(|| u32::from_str_radix(digits, 16).ok())
            .flatten()?,
    )
}

/// Where the stack that `text` opens ends: at the first `;` with no backslash
/// before it.
fn stack_end(text: &str) -> usize {
    let mut escaped = false;
    text.char_indices()
        .find(|(_, ch)| {
            let end = *ch == ';' && !escaped;
            escaped = *ch == '\\' && !escaped;
            end
        })
        .map_or(text.len(), |(at, _)| at)
}

/// Writes the stack `expr` so that the parser splits it where the format does
/// and hands on every character of its halves.
fn stack(expr: &str, out: &mut String) {
    let mut sign_at = None;
    let mut halves = [String::new(), String::new()];
    let mut rest = expr;
    while let Some(ch) = rest.chars().next() {
        let mut used = ch.len_utf8();
        let half = &mut halves[usize::from(sign_at.is_some())];
        match ch {
            '\r' => {}
            '%' if sign(rest).is_some() => {
                half.extend(sign(rest));
                used = 3;
            }
            // A backslash makes text of any character, of a separator too.
            '\\' => match rest[1..].strip_prefix('U').and_then(unicode) {
                Some(ch) => {
                    half.push(ch);
                    used = 7;
                }
                None => {
                    if let Some(next) = rest[1..].chars().next() {
                        half.push(match next {
                            '/' | '#' | '^' | '~' | ';' => {
                                char::from_u32(HIDDEN + u32::from(next)).unwrap_or(next)
                            }
                            _ => next,
                        });
                        used += next.len_utf8();
                    }
                }
            },
            '/' | '#' | '^' | '~' if sign_at.is_none() => sign_at = Some(ch),
            _ => half.push(ch),
        }
        rest = &rest[used..];
    }
    let [upper, lower] = halves;
    // One half alone sits as the upper one of a stack without a rule does.
    let sign = sign_at.unwrap_or('^');
    // The parser drops a blank after `^`, which belongs to the lower half, and
    // the point after `~`, on which the halves line up; the layout takes that
    // one from the lower half.
    let kept = match sign {
        '^' if lower.starts_with(' ') => " ",
        '~' if !lower.is_empty() => ".",
        _ => "",
    };
    let _ = write!(out, "\\S{upper}{sign}{kept}{lower};");
}

/// A half of a stack as the text writes it, from what the parser hands on.
pub fn stack_half(text: &str) -> String {
    let shown = |ch: char| match u32::from(ch).checked_sub(HIDDEN).and_then(char::from_u32) {
        Some(hidden @ ('/' | '#' | '^' | '~' | ';')) => hidden,
        _ => ch,
    };
    text.chars().map(shown).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::mtext_format::parse_mtext;

    /// What the parser reads of `value`, a paragraph a line.
    fn text(value: &str) -> String {
        parse_mtext(&readable(value, 1.0), true)
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.spans.iter().map(|s| s.text.as_str()).collect())
            .collect::<Vec<String>>()
            .join("\n")
    }

    #[test]
    fn a_backslash_before_no_code_is_text() {
        for typed in [
            r"A\aB",
            r"A\tB;C",
            r"A\sB;C",
            r"A\wB;C",
            r"A\D1;C",
            r"A\-B",
            r"A\1B",
            r"A\",
            r"A\U+12;B",
            r"A\ B",
            r"A\n",
        ] {
            assert_eq!(text(typed), typed);
        }
    }

    #[test]
    fn a_number_ends_at_its_digits_and_its_semicolon_may_be_missing() {
        assert_eq!(text(r"A\C1B;C"), "AB;C");
        assert_eq!(text(r"A\H.5xB;C"), "AB;C");
        assert_eq!(text(r"A\HB;C"), "AB;C");
        assert_eq!(text(r"A\W0,5;B"), "A,5;B");
        assert_eq!(text(r"A\A1.5;B"), "A.5;B");
        assert_eq!(text(r"A\C1;25;B"), "A25;B");
        assert_eq!(text(r"A\Q5E-1;B\T 2 B\G1;C"), "AB BC");
        assert_eq!(text(r"A\fArial"), "A");
    }

    #[test]
    fn only_three_percent_codes_draw_a_sign() {
        assert_eq!(text("%%c%%C 5%%d%%p1"), "∅∅ 5°±1");
        for typed in ["50%", "50%%", "%%%", "%%%%", "%%u%%k", "%%65", "%%"] {
            assert_eq!(text(typed), typed);
        }
        assert_eq!(text("%%%dA"), "%%%dA".replace("%%d", "°"));
    }

    #[test]
    fn paragraph_codes_without_a_value_do_nothing() {
        assert_eq!(text(r"A\p;B"), "AB");
        assert_eq!(text("A\rB\r\nC"), "AB\nC");
        assert_eq!(text("A\u{1F}B\u{1E}C\u{8D}D"), "ABCD");
        assert_eq!(text(r"A\pi1;B\PC"), "AB\nC");
    }

    #[test]
    fn paragraph_codes_have_every_number_and_rooms_within_their_limits() {
        for (written, read) in [
            (r"\pxi-3,l3,qc,t3,c5,D.7;", r"\pxi-3,l3,qc,t3,c5,D.7;"),
            (r"\pa0.5,b1,sm1.5;", r"\pa0.5,b1,sm1.5;"),
            (r"\pi*,l*,r*,q*,s*,t*;", r"\pi0*,l0*,r0*,q*,s*,tz*;"),
            (r"\pi 1.50,l+2,r,t;", r"\pi1.5,l2,r0,tz;"),
            (r"\pi1e99,l-2,qr;", r"\pi1000000000,l0,qr;"),
            (r"\pxa0,b*,sm9;", r"\pxa0.25,b0.25*,sm4;"),
            (r"\pa-1,b100,se;", r"\pa0.25,b4,se0.25;"),
        ] {
            assert_eq!(readable(written, 1.0), read);
        }
    }

    #[test]
    fn widths_and_trackings_come_out_absolute_and_within_their_limits() {
        assert_eq!(readable(r"\W0.5x;A", 0.8), r"\W0.4;A");
        assert_eq!(readable(r"\W0.5;\W0.5x;A", 0.8), r"\W0.5;\W0.25;A");
        assert_eq!(readable(r"{\W0.5;A}\W2x;B", 0.8), r"{\W0.5;A}\W1.6;B");
        assert_eq!(readable(r"\W;A\W0;B\W12;C", 0.8), r"\W0.1;A\W0.1;B\W10;C");
        assert_eq!(
            readable(r"\T0.5;A\T5;B\T0.5x;C", 1.0),
            r"\T0.75;A\T4;B\T2;C"
        );
        assert_eq!(readable(r"\Q90;A\Q;B", 1.0), r"\Q85;AB");
        assert_eq!(readable(r"\H0;A\H-2;B\H1e99;C", 1.0), "ABC");
    }

    #[test]
    fn bold_and_italic_codes_name_a_face_of_the_font_in_force() {
        assert_eq!(
            readable(r"\fArial|b0|i0;A\BB\IC\bD\iE", 1.0),
            r"\fArial|b0|i0;A\fArial|b1|i0;B\fArial|b1|i1;C\fArial|b0|i1;D\fArial|b0|i0;E"
        );
        let style = readable(r"{\BA}B", 1.0);
        assert_eq!(style, format!("{{\\f{STYLE_FONT}|b1|i0;A}}B"));
        // A font file has one face.
        assert_eq!(readable(r"\Fromans|c0;A\BB", 1.0), r"\F romans;AB");
        assert_eq!(readable(r"\Ftxt, big|b1|i0|c0;A", 1.0), r"\F txt|big;A");
        // Only `\f` states a bold, which tells it from `\F`, and its flags are
        // read in either case.
        assert_eq!(readable(r"\fArial;A", 1.0), r"\fArial|b0;A");
        assert_eq!(
            readable(r"\fArial|I1|c0|B1|p34;A", 1.0),
            r"\fArial|b1|i1|c0|p34;A"
        );
    }

    /// Written again by the parser, a text keeps the font files it names.
    #[test]
    fn a_font_file_stays_one_when_its_text_is_written_again() {
        let written = |value: &str| {
            font_files_written(parse_mtext(&for_the_parser(value), true).to_mtext_string())
        };
        assert_eq!(
            written(r"\Fromans|c0;A\Fb;B"),
            r"{{\Fromans.shx|c0;A}{\Fb.shx;B}}"
        );
        assert_eq!(written(r"\Ftxt.shx;A"), r"{{\Ftxt.shx;A}}");
        assert_eq!(written(r"\fArial|b1;A"), r"{{\fArial|b1;A}}");
        assert_eq!(for_the_parser(r"C:\\Files;\Fa;"), r"C:\\Files;\Fa.shx;");
        assert_eq!(font_files_written(r"\\fa.shx;".into()), r"\\fa.shx;");
    }

    /// Percent signs that are text stay text.
    #[test]
    fn percent_signs_are_read_as_they_are_drawn() {
        for (value, shown) in [("50%%%% %%%d", "50%%%% %°"), ("5%%p%% 1%", "5±%% 1%")] {
            assert_eq!(text(value), shown);
            let read = parse_mtext(&for_the_parser(value), true);
            assert_eq!(read.to_plain_text(), shown);
            assert_eq!(text(&read.to_mtext_string()), shown);
        }
    }

    fn halves(value: &str) -> (String, String) {
        let doc = parse_mtext(&readable(value, 1.0), true);
        let stack = doc.paragraphs[0].spans[0].stacking.as_ref().unwrap();
        (stack_half(&stack.numerator), stack_half(&stack.denominator))
    }

    #[test]
    fn a_stack_keeps_every_character_of_its_halves() {
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(halves(r"\S1/2;"), pair("1", "2"));
        assert_eq!(halves(r"\S1^ 2;"), pair("1", " 2"));
        assert_eq!(halves(r"\S1^\ 2;"), pair("1", " 2"));
        assert_eq!(halves(r"\S^ ;"), pair("", " "));
        assert_eq!(halves(r"\S1\/2/3;"), pair("1/2", "3"));
        assert_eq!(halves(r"\S1\;2;"), pair("1;2", ""));
        assert_eq!(halves(r"\S%%c1/\U+00B52;"), pair("∅1", "µ2"));
        assert_eq!(halves(r"\S12;"), pair("12", ""));
        // The character after `~` is the one the halves line up on.
        assert_eq!(halves(r"\S1,5~,2,25;"), pair("1,5", ",2,25"));
        assert_eq!(text(r"A\S1/2B"), "A");
    }
}
