//! The conversation of a review note, as the plain text of its COMMENT attribute.
//!
//! Each entry starts with a header line `Author, YYYY-MM-DD:` and entries are
//! separated by one blank line. Other programs edit this text by hand, so the
//! reading is tolerant: text that does not match the form is kept as an entry
//! with no author, never dropped or rewritten.

/// One entry of a conversation: its header and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub author: Option<String>,
    pub date: Option<String>,
    pub body: String,
}

/// The author and date of a header line, or `None` when the line is text.
fn header(line: &str) -> Option<(&str, &str)> {
    let head = line.trim_end().strip_suffix(':')?;
    let (author, date) = head.rsplit_once(", ")?;
    let iso = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    (iso && !author.trim().is_empty()).then_some((author.trim(), date))
}

/// The body lines without the blank lines that separate entries.
fn body(lines: &[&str]) -> String {
    lines.join("\n").trim_matches('\n').to_string()
}

/// The entries of a conversation, in order.
pub fn parse(text: &str) -> Vec<Entry> {
    let text = text.replace("\r\n", "\n");
    let mut entries = Vec::new();
    let mut head: Option<(String, String)> = None;
    let mut lines: Vec<&str> = Vec::new();
    let mut close = |head: Option<(String, String)>, lines: &[&str]| {
        let body = body(lines);
        match head {
            Some((author, date)) => entries.push(Entry {
                author: Some(author),
                date: Some(date),
                body,
            }),
            // Text with no header is kept unless it is only blank.
            None if !body.trim().is_empty() => entries.push(Entry {
                author: None,
                date: None,
                body,
            }),
            None => {}
        }
    };
    for line in text.split('\n') {
        if let Some((author, date)) = header(line) {
            close(head.take(), &lines);
            lines.clear();
            head = Some((author.to_string(), date.to_string()));
        } else {
            lines.push(line);
        }
    }
    close(head, &lines);
    entries
}

/// The conversation with one more entry at its end.
pub fn append(text: &str, author: &str, date: &str, body: &str) -> String {
    let body = body.replace("\r\n", "\n");
    let entry = format!("{author}, {date}:\n{}", body.trim_end());
    match text.trim_end() {
        "" => entry,
        earlier => format!("{earlier}\n\n{entry}"),
    }
}

/// The MTEXT value of plain text: the code characters escaped, line breaks as
/// paragraph breaks.
pub fn mtext_from_plain(plain: &str) -> String {
    let mut mtext = String::with_capacity(plain.len() + 8);
    for c in plain.replace("\r\n", "\n").chars() {
        match c {
            '\\' => mtext.push_str("\\\\"),
            '{' => mtext.push_str("\\{"),
            '}' => mtext.push_str("\\}"),
            '\n' => mtext.push_str("\\P"),
            _ => mtext.push(c),
        }
    }
    mtext
}

/// The plain text of a COMMENT attribute. The embedded MTEXT is what DWG 2018
/// and DXF keep for a multiline attribute; without it, the single-line value
/// of an older DWG still holds the paragraph codes as literal text.
pub fn plain_from_attribute(value: &str, embedded_mtext: Option<&str>) -> String {
    plain_from_mtext(embedded_mtext.unwrap_or(value))
}

/// MTEXT without its formatting codes. Unknown codes stay as typed.
fn plain_from_mtext(mtext: &str) -> String {
    let mut plain = String::with_capacity(mtext.len());
    let mut chars = mtext.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                Some('P' | 'N') => plain.push('\n'),
                Some('~') => plain.push(' '),
                Some(escaped @ ('\\' | '{' | '}')) => plain.push(escaped),
                // Codes with an argument up to `;`: colour, height, width,
                // tracking, oblique angle, font, alignment, paragraph.
                Some('C' | 'c' | 'H' | 'W' | 'T' | 'Q' | 'F' | 'f' | 'A' | 'p') => {
                    chars.by_ref().find(|&next| next == ';');
                }
                // A stacked fraction `\Sa^b;` reads as `a/b`.
                Some('S') => {
                    for next in chars.by_ref() {
                        match next {
                            ';' => break,
                            '^' | '#' | '/' => plain.push('/'),
                            _ => plain.push(next),
                        }
                    }
                }
                // Switches without an argument: underline, overline, strike.
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') => {}
                Some(other) => {
                    plain.push('\\');
                    plain.push(other);
                }
                None => plain.push('\\'),
            },
            _ => plain.push(c),
        }
    }
    plain
}
