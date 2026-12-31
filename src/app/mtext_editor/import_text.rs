//! Import Text: a text (.txt) or Rich Text (.rtf) file put in at the caret.
//!
//! A text file is read as UTF-8 or UTF-16 when it starts with a byte order
//! mark and in the system's ANSI code page otherwise; each line break is a
//! paragraph break, a tab stays a tab, and `\`, `{` and `}` are written as
//! `\\`, `\{` and `\}`. A Rich Text file keeps its paragraphs, tabs, bold
//! and italic (as the font's `|b1`/`|i1`), underline (`\L`), colours (an
//! index colour where the RGB is one, else a true colour), fonts (with
//! their character set and pitch) and sizes relative to the first one
//! (`\H2x;`).

/// The Windows character set of the system's ANSI code page (Turkish 162,
/// Cyrillic 204, …); 0 (Western) elsewhere.
pub(crate) fn system_charset() -> u8 {
    match ansi_code_page() {
        1250 => 238,
        1251 => 204,
        1253 => 161,
        1254 => 162,
        1255 => 177,
        1256 => 178,
        1257 => 186,
        1258 => 163,
        874 => 222,
        932 => 128,
        936 => 134,
        949 => 129,
        950 => 136,
        _ => 0,
    }
}

use crate::io::code_page_encoding;
use crate::sys::ansi_code_page;

/// The text of a text file's bytes.
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE.decode_without_bom_handling(rest).0.into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE.decode_without_bom_handling(rest).0.into_owned();
    }
    code_page_encoding(ansi_code_page())
        .decode_without_bom_handling(bytes)
        .0
        .into_owned()
}

/// A script or other command file: UTF-8 when it is valid UTF-8 (or has a
/// byte order mark), otherwise the system's ANSI code page, as files saved
/// by Windows editors for other CAD programs are (#4712).
pub(crate) fn decode_utf8_or_ansi(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.strip_prefix('\u{FEFF}').unwrap_or(text).to_string(),
        Err(_) => decode(bytes),
    }
}

/// Plain text as MTEXT source.
fn escape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\P");
            }
            '\n' => out.push_str("\\P"),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// The MTEXT source of a text or Rich Text file's bytes, by its extension.
pub(crate) fn file_source(path: &std::path::Path, bytes: &[u8]) -> String {
    let rtf = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rtf"))
        || bytes.starts_with(b"{\\rtf");
    if rtf {
        rtf_source(bytes)
    } else {
        escape(&marker_tabs(&decode(bytes)))
    }
}

/// A line that opens with a list marker and a space gets a tab for that
/// space, as a typed marker does (`1. a`, `b) c`, `- d`, `IV. e`).
fn marker_tabs(text: &str) -> String {
    text.split('\n')
        .map(|line| match line.split_once(' ') {
            Some((head, rest)) if is_list_marker(head) => format!("{head}\t{rest}"),
            _ => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A bullet sign, or parts split by `.` (each up to nine digits or up to six
/// letters of one case), closed by `.`, `:` or `)` or put in brackets.
fn is_list_marker(head: &str) -> bool {
    let mut chars = head.chars();
    if let (Some(sign), None) = (chars.next(), chars.next()) {
        return !sign.is_alphanumeric() && !matches!(sign, '>' | ':' | '.' | ')' | '(');
    }
    let body = match head.strip_prefix('(') {
        Some(inner) => inner.strip_suffix(')'),
        None => head.strip_suffix(['.', ':', ')']),
    };
    body.is_some_and(|body| {
        body.split('.').all(|part| {
            let n = part.len();
            (1..=9).contains(&n) && part.chars().all(|c| c.is_ascii_digit())
                || (1..=6).contains(&n)
                    && (part.chars().all(|c| c.is_ascii_lowercase())
                        || part.chars().all(|c| c.is_ascii_uppercase()))
        })
    })
}

#[cfg(test)]
#[test]
fn a_marker_and_a_space_open_a_line_with_a_tab() {
    // The reference's Import Text, file by file.
    for (line, want) in [
        ("BOM: x", "BOM:\tx"),
        ("a: b", "a:\tb"),
        ("a:  b", "a:\t b"),
        ("1) x", "1)\tx"),
        ("(a) x", "(a)\tx"),
        ("a.b: x", "a.b:\tx"),
        ("1.1. x", "1.1.\tx"),
        ("abcdef. x", "abcdef.\tx"),
        ("123456789. x", "123456789.\tx"),
        ("ab.cdef. x", "ab.cdef.\tx"),
        ("1234567890. x", "1234567890. x"),
        ("- x", "-\tx"),
        ("# x", "#\tx"),
        ("a b", "a b"),
        ("Hello: world", "Hello: world"),
        ("abcdefg. x", "abcdefg. x"),
        ("a1: x", "a1: x"),
        ("1.2 x", "1.2 x"),
        ("> x", "> x"),
        (": x", ": x"),
        ("p c: d", "p c: d"),
    ] {
        assert_eq!(marker_tabs(line), want, "{line}");
    }
}

/// One RTF group's character state.
#[derive(Clone, Debug, Default, PartialEq)]
struct RtfState {
    font: usize,
    size: u32,
    bold: bool,
    italic: bool,
    underline: bool,
    color: usize,
    /// `\ucN`: characters skipped after a `\u`.
    skip: usize,
    /// A destination whose text is not shown (font table, colour table,
    /// pictures, `\*` groups).
    hidden: bool,
}

/// The ACI index of an exact RGB of the first seven colours, else none.
fn aci_of(rgb: (u8, u8, u8)) -> Option<u16> {
    match rgb {
        (255, 0, 0) => Some(1),
        (255, 255, 0) => Some(2),
        (0, 255, 0) => Some(3),
        (0, 255, 255) => Some(4),
        (0, 0, 255) => Some(5),
        (255, 0, 255) => Some(6),
        (255, 255, 255) | (0, 0, 0) => Some(7),
        _ => None,
    }
}

struct RtfFont {
    name: String,
    charset: Option<u16>,
    pitch: u8,
}

/// Reads Rich Text into MTEXT source.
struct RtfReader {
    fonts: Vec<(usize, RtfFont)>,
    colors: Vec<Option<(u8, u8, u8)>>,
    stack: Vec<RtfState>,
    out: String,
    /// What the output is in now, written before each character as it changes.
    written: Option<RtfState>,
    base_size: Option<u32>,
    ansi: &'static encoding_rs::Encoding,
    pending_skip: usize,
    /// The table being read (`font`, `color`), with its unfinished entry.
    table: Option<&'static str>,
    font_entry: Option<(usize, RtfFont)>,
    rgb: (u8, u8, u8),
    rgb_set: bool,
}

/// A Rich Text file's text as MTEXT source.
fn rtf_source(bytes: &[u8]) -> String {
    let chars: Vec<char> = bytes.iter().map(|&b| char::from(b)).collect();
    RtfReader {
        fonts: Vec::new(),
        colors: Vec::new(),
        stack: vec![RtfState {
            skip: 1,
            ..Default::default()
        }],
        out: String::new(),
        written: None,
        base_size: None,
        ansi: code_page_encoding(ansi_code_page()),
        pending_skip: 0,
        table: None,
        font_entry: None,
        rgb: (0, 0, 0),
        rgb_set: false,
    }
    .read(&chars)
}

impl RtfReader {
    /// Write `c` in `state`, opening a new group when that is a change.
    fn emit(&mut self, state: &RtfState, c: &str) {
        if self.written.as_ref() != Some(state) {
            if self.written.is_some() {
                self.out.push('}');
            }
            self.out.push('{');
            if let Some((_, font)) = self.fonts.iter().find(|(n, _)| *n == state.font) {
                self.out.push_str(&format!(
                    "\\f{}|b{}|i{}|c{}|p{};",
                    font.name.trim(),
                    u8::from(state.bold),
                    u8::from(state.italic),
                    font.charset.unwrap_or_else(|| u16::from(system_charset())),
                    if font.pitch == 0 {
                        super::raw_tools::pitch_of(font.name.trim())
                    } else {
                        font.pitch
                    }
                ));
            }
            if state.underline {
                self.out.push_str("\\L");
            }
            if let Some(Some(rgb)) = self.colors.get(state.color).filter(|_| state.color > 0) {
                match aci_of(*rgb) {
                    Some(n) => self.out.push_str(&format!("\\C{n};")),
                    None => self.out.push_str(&format!(
                        "\\c{};",
                        u32::from(rgb.0) | (u32::from(rgb.1) << 8) | (u32::from(rgb.2) << 16)
                    )),
                }
            }
            if let (Some(base), size) = (self.base_size, state.size) {
                if size > 0 && size != base {
                    let factor = f64::from(size) / f64::from(base);
                    self.out.push_str(&format!(
                        "\\H{}x;",
                        super::raw_span::number((factor * 1e6).round() / 1e6)
                    ));
                }
            }
            self.written = Some(state.clone());
        }
        self.out.push_str(c);
    }

    /// Apply the control word `word` with its number.
    fn control_word(&mut self, word: &str, number: Option<i64>) {
        let Some(state) = self.stack.last_mut() else {
            return;
        };
        match word {
            "fonttbl" => {
                self.table = Some("font");
                state.hidden = true;
            }
            "colortbl" => {
                self.table = Some("color");
                state.hidden = true;
            }
            "stylesheet" | "info" | "pict" | "header" | "footer" | "listtable"
            | "listoverridetable" | "generator" => state.hidden = true,
            "ansicpg" => {
                if let Some(n) = number {
                    self.ansi = code_page_encoding(n as u32);
                }
            }
            "f" if self.table == Some("font") => {
                self.font_entry = Some((
                    number.unwrap_or(0) as usize,
                    RtfFont {
                        name: String::new(),
                        charset: None,
                        pitch: 0,
                    },
                ));
            }
            "froman" if self.table == Some("font") => {
                if let Some(f) = self.font_entry.as_mut() {
                    f.1.pitch = 18;
                }
            }
            "fswiss" if self.table == Some("font") => {
                if let Some(f) = self.font_entry.as_mut() {
                    f.1.pitch = 34;
                }
            }
            "fcharset" => {
                if let Some(f) = self.font_entry.as_mut() {
                    f.1.charset = number.map(|n| n as u16);
                }
            }
            "red" => {
                self.rgb.0 = number.unwrap_or(0) as u8;
                self.rgb_set = true;
            }
            "green" => {
                self.rgb.1 = number.unwrap_or(0) as u8;
                self.rgb_set = true;
            }
            "blue" => {
                self.rgb.2 = number.unwrap_or(0) as u8;
                self.rgb_set = true;
            }
            "f" => state.font = number.unwrap_or(0) as usize,
            "fs" => {
                state.size = number.unwrap_or(24) as u32;
                self.base_size.get_or_insert(state.size);
            }
            "b" => state.bold = number != Some(0),
            "i" => state.italic = number != Some(0),
            "ul" => state.underline = number != Some(0),
            "ulnone" => state.underline = false,
            "cf" => state.color = number.unwrap_or(0) as usize,
            "plain" => {
                state.bold = false;
                state.italic = false;
                state.underline = false;
                state.color = 0;
            }
            "uc" => state.skip = number.unwrap_or(1) as usize,
            "u" => {
                let state = state.clone();
                if let Some(c) = number
                    .map(|n| if n < 0 { n + 65536 } else { n })
                    .and_then(|n| char::from_u32(n as u32))
                {
                    if !state.hidden {
                        self.emit(&state, &escape(&c.to_string()));
                    }
                }
                self.pending_skip = state.skip;
            }
            "par" | "line" => {
                let state = state.clone();
                if !state.hidden {
                    self.emit(&state, "\\P");
                }
            }
            "tab" => {
                let state = state.clone();
                if !state.hidden {
                    self.emit(&state, "\t");
                }
            }
            _ => {}
        }
    }

    fn read(mut self, chars: &[char]) -> String {
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            match c {
                '{' => {
                    let mut next = self.stack.last().cloned().unwrap_or_default();
                    if chars.get(i + 1) == Some(&'\\') && chars.get(i + 2) == Some(&'*') {
                        next.hidden = true;
                    }
                    self.stack.push(next);
                    i += 1;
                }
                '}' => {
                    if let Some((n, font)) = self.font_entry.take() {
                        self.fonts.push((n, font));
                    }
                    self.stack.pop();
                    if self.stack.is_empty() {
                        break;
                    }
                    if self.table.is_some() && !self.stack.last().is_some_and(|s| s.hidden) {
                        self.table = None;
                    }
                    i += 1;
                }
                '\\' => {
                    let next = chars.get(i + 1).copied().unwrap_or(' ');
                    if matches!(next, '\\' | '{' | '}') {
                        let state = self.stack.last().cloned().unwrap_or_default();
                        if !state.hidden {
                            let s = escape(&next.to_string());
                            self.emit(&state, &s);
                        }
                        i += 2;
                        continue;
                    }
                    if next == '\'' {
                        let hex: String = chars.iter().skip(i + 2).take(2).collect();
                        i += 4;
                        if self.pending_skip > 0 {
                            self.pending_skip -= 1;
                            continue;
                        }
                        let state = self.stack.last().cloned().unwrap_or_default();
                        if let (Ok(byte), false) = (u8::from_str_radix(&hex, 16), state.hidden) {
                            let decoded = self.ansi.decode_without_bom_handling(&[byte]).0.into_owned();
                            if let Some(font) = self.font_entry.as_mut() {
                                font.1.name.push_str(&decoded);
                            } else {
                                self.emit(&state, &escape(&decoded));
                            }
                        }
                        continue;
                    }
                    // A control word and its number.
                    let mut k = i + 1;
                    while k < chars.len() && chars[k].is_ascii_alphabetic() {
                        k += 1;
                    }
                    let word: String = chars[i + 1..k].iter().collect();
                    let mut m = k;
                    if m < chars.len() && (chars[m] == '-' || chars[m].is_ascii_digit()) {
                        m += 1;
                        while m < chars.len() && chars[m].is_ascii_digit() {
                            m += 1;
                        }
                    }
                    let number: Option<i64> = chars[k..m].iter().collect::<String>().parse().ok();
                    if m < chars.len() && chars[m] == ' ' {
                        m += 1;
                    }
                    if word.is_empty() {
                        // `\*` and other symbols.
                        i = k + 1;
                        continue;
                    }
                    i = m;
                    if self.stack.is_empty() {
                        break;
                    }
                    self.control_word(&word, number);
                }
                '\r' | '\n' => i += 1,
                ';' if self.table == Some("color") => {
                    self.colors.push(self.rgb_set.then_some(self.rgb));
                    self.rgb = (0, 0, 0);
                    self.rgb_set = false;
                    i += 1;
                }
                ';' if self.table == Some("font") => {
                    if let Some(f) = self.font_entry.take() {
                        self.fonts.push(f);
                    }
                    i += 1;
                }
                c => {
                    i += 1;
                    if self.pending_skip > 0 {
                        self.pending_skip -= 1;
                        continue;
                    }
                    if let Some(font) = self.font_entry.as_mut() {
                        font.1.name.push(c);
                        continue;
                    }
                    let state = self.stack.last().cloned().unwrap_or_default();
                    if !state.hidden {
                        self.emit(&state, &escape(&c.to_string()));
                    }
                }
            }
        }
        if self.written.is_some() {
            self.out.push('}');
        }
        self.out
    }
}
