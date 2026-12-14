//! CONFORMSURFACE's command line (#4776): what its dialog writes and a
//! script types.
//!
//! `CONFORMSURFACE SURFACE "<name>" [ALIGNMENT "<name>"] [GROUP "<point
//! group>"] [DEPTH <d>] [ABOVE <mm>] [BELOW <mm>] [BY "<text>"] [FILE
//! "<report.txt>"]`. Without GROUP every COGO point is checked; without
//! DEPTH, ABOVE or BELOW the last values are used.

pub const NAME: &str = "CONFORMSURFACE";

/// What a CONFORMSURFACE line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub surface: Option<String>,
    pub alignment: Option<String>,
    /// A point group; none for all points.
    pub group: Option<String>,
    /// Drawing units below the design surface.
    pub depth: Option<f64>,
    /// Millimetres.
    pub above: Option<f64>,
    pub below: Option<f64>,
    pub reported_by: Option<String>,
    /// The text report's file; the CSV goes beside it.
    pub file: Option<String>,
}

/// The words of `text`: runs of non-blanks, or quoted runs (quotes
/// dropped).
pub(crate) fn words(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut word = String::new();
            loop {
                match chars.next() {
                    Some('"') => break,
                    Some(c) => word.push(c),
                    None => return Err("A quoted name is not closed.".to_string()),
                }
            }
            out.push(word);
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
            out.push(word);
        }
    }
    Ok(out)
}

pub(crate) fn number(keyword: &str, text: &str) -> Result<f64, String> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{keyword} needs a number, not \"{text}\"."))
}

/// Reads a CONFORMSURFACE line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let words = words(command_text)?;
    let mut request = Request::default();
    let mut rest = words.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        match key.as_str() {
            "SURFACE" => request.surface = Some(value),
            "ALIGNMENT" => request.alignment = Some(value),
            "GROUP" => request.group = Some(value),
            "DEPTH" => request.depth = Some(number(&key, &value)?),
            "ABOVE" | "BELOW" => {
                let v = number(&key, &value)?;
                if v < 0.0 {
                    return Err(format!("{key} is a tolerance in millimetres, 0 or more."));
                }
                if key == "ABOVE" {
                    request.above = Some(v);
                } else {
                    request.below = Some(v);
                }
            }
            "BY" => request.reported_by = Some(value),
            "FILE" => request.file = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\": SURFACE, ALIGNMENT, GROUP, DEPTH, ABOVE, BELOW, BY or FILE.")),
        }
    }
    Ok(request)
}

/// A name as the command line takes it: in quotes (a quote inside it
/// cannot be written and is dropped).
pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', ""))
}

/// A number as typed, without trailing zeros.
pub(crate) fn plain(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The CONFORMSURFACE line that asks for `request`.
pub fn command_line(request: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    if let Some(s) = &request.surface {
        push("SURFACE", quoted(s));
    }
    if let Some(a) = &request.alignment {
        push("ALIGNMENT", quoted(a));
    }
    if let Some(g) = &request.group {
        push("GROUP", quoted(g));
    }
    if let Some(d) = request.depth {
        push("DEPTH", plain(d));
    }
    if let Some(v) = request.above {
        push("ABOVE", plain(v));
    }
    if let Some(v) = request.below {
        push("BELOW", plain(v));
    }
    if let Some(b) = request.reported_by.as_ref().filter(|b| !b.trim().is_empty()) {
        push("BY", quoted(b.trim()));
    }
    if let Some(f) = &request.file {
        push("FILE", quoted(f));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back() {
        let request = Request {
            surface: Some("FSL design".into()),
            alignment: Some("MC01".into()),
            group: Some("Kerb shots".into()),
            depth: Some(0.43),
            above: Some(15.0),
            below: Some(10.0),
            reported_by: Some("A. Surveyor".into()),
            file: Some(r"C:\jobs\lot 1\report.txt".into()),
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"CONFORMSURFACE SURFACE "FSL design" ALIGNMENT "MC01" GROUP "Kerb shots" DEPTH 0.43 ABOVE 15 BELOW 10 BY "A. Surveyor" FILE "C:\jobs\lot 1\report.txt""#
        );
        assert_eq!(parse(&line), Ok(request));
    }

    #[test]
    fn only_the_surface_is_needed() {
        let r = parse("conformsurface surface Design").unwrap();
        assert_eq!(r.surface.as_deref(), Some("Design"));
        assert_eq!((r.alignment, r.group, r.depth, r.above), (None, None, None, None));
        assert_eq!(parse("CONFORMSURFACE"), Ok(Request::default()));
    }

    #[test]
    fn bad_lines_say_why() {
        assert!(parse("CONFORMSURFACE DEPTH").unwrap_err().contains("needs a value"));
        assert!(parse("CONFORMSURFACE DEPTH x").unwrap_err().contains("needs a number"));
        assert!(parse("CONFORMSURFACE ABOVE -5").unwrap_err().contains("0 or more"));
        assert!(parse("CONFORMSURFACE SURFACE \"open").unwrap_err().contains("not closed"));
        assert!(parse("CONFORMSURFACE COLOUR red").unwrap_err().contains("Unknown option"));
    }
}
