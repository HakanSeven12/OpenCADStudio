//! CONFORMSTRING's command line (#4776): what its dialog writes and a
//! script types.
//!
//! `CONFORMSTRING STRING "<name>" [ALIGNMENT "<name>"] [GROUP "<point
//! group>"] [ROAD LEFT|RIGHT|ALIGNMENT] [DEPTH <d>] [IN <mm>] [OUT <mm>]
//! [ABOVE <mm>] [BELOW <mm>] [START <ch>] [END <ch>] [GAP <d>] [SEARCH
//! <d>] [BY "<text>"] [FILE "<report.txt>"]`. The string is a feature
//! line's name or a 3D polyline's handle. Without GROUP every COGO point
//! is checked; without DEPTH, IN, OUT, ABOVE, BELOW or GAP the last values
//! are used. GAP 0 draws no gap lines; SEARCH 0 (or none) lists every
//! shot.

use super::conform::{number, plain, quoted, words};

pub const NAME: &str = "CONFORMSTRING";

/// Which side of the string the road is on: a shot that way is IN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Road {
    Left,
    Right,
    /// The side the alignment is on.
    Alignment,
}

impl Road {
    pub fn word(self) -> &'static str {
        match self {
            Road::Left => "LEFT",
            Road::Right => "RIGHT",
            Road::Alignment => "ALIGNMENT",
        }
    }
}

/// What a CONFORMSTRING line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub string: Option<String>,
    pub alignment: Option<String>,
    /// A point group; none for all points.
    pub group: Option<String>,
    pub road: Option<Road>,
    /// Drawing units below the design string (negative above).
    pub depth: Option<f64>,
    /// Millimetres.
    pub inward: Option<f64>,
    pub outward: Option<f64>,
    pub above: Option<f64>,
    pub below: Option<f64>,
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// Drawing units.
    pub gap: Option<f64>,
    pub search: Option<f64>,
    pub reported_by: Option<String>,
    /// The text report's file; the CSV goes beside it.
    pub file: Option<String>,
}

/// Reads a CONFORMSTRING line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let words = words(command_text)?;
    let mut request = Request::default();
    let mut rest = words.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        let positive = |key: &str, value: &str| -> Result<f64, String> {
            let v = number(key, value)?;
            if v < 0.0 {
                return Err(format!("{key} is 0 or more."));
            }
            Ok(v)
        };
        match key.as_str() {
            "STRING" => request.string = Some(value),
            "ALIGNMENT" => request.alignment = Some(value),
            "GROUP" => request.group = Some(value),
            "ROAD" => {
                request.road = Some(match value.to_ascii_uppercase().as_str() {
                    "LEFT" | "L" => Road::Left,
                    "RIGHT" | "R" => Road::Right,
                    "ALIGNMENT" | "A" => Road::Alignment,
                    _ => return Err(format!("ROAD is LEFT, RIGHT or ALIGNMENT, not \"{value}\".")),
                })
            }
            "DEPTH" => request.depth = Some(number(&key, &value)?),
            "IN" => request.inward = Some(positive(&key, &value)?),
            "OUT" => request.outward = Some(positive(&key, &value)?),
            "ABOVE" => request.above = Some(positive(&key, &value)?),
            "BELOW" => request.below = Some(positive(&key, &value)?),
            "START" => request.start = Some(number(&key, &value)?),
            "END" => request.end = Some(number(&key, &value)?),
            "GAP" => request.gap = Some(positive(&key, &value)?),
            "SEARCH" => request.search = Some(positive(&key, &value)?),
            "BY" => request.reported_by = Some(value),
            "FILE" => request.file = Some(value),
            _ => {
                return Err(format!(
                    "Unknown option \"{keyword}\": STRING, ALIGNMENT, GROUP, ROAD, DEPTH, IN, OUT, ABOVE, BELOW, START, END, GAP, SEARCH, BY or FILE."
                ))
            }
        }
    }
    if let (Some(a), Some(b)) = (request.start, request.end) {
        if b < a {
            return Err("END is a chainage after START.".to_string());
        }
    }
    Ok(request)
}

/// The CONFORMSTRING line that asks for `request`.
pub fn command_line(request: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    let names = [("STRING", &request.string), ("ALIGNMENT", &request.alignment), ("GROUP", &request.group)];
    for (key, value) in names {
        if let Some(v) = value {
            push(key, quoted(v));
        }
    }
    if let Some(r) = request.road {
        push("ROAD", r.word().to_string());
    }
    let numbers = [
        ("DEPTH", request.depth),
        ("IN", request.inward),
        ("OUT", request.outward),
        ("ABOVE", request.above),
        ("BELOW", request.below),
        ("START", request.start),
        ("END", request.end),
        ("GAP", request.gap),
        ("SEARCH", request.search),
    ];
    for (key, value) in numbers {
        if let Some(v) = value {
            push(key, plain(v));
        }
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
            string: Some("KB 01".into()),
            alignment: Some("MC01".into()),
            group: Some("Kerb shots".into()),
            road: Some(Road::Alignment),
            depth: Some(-0.15),
            inward: Some(20.0),
            outward: Some(25.0),
            above: Some(10.0),
            below: Some(12.5),
            start: Some(120.0),
            end: Some(480.5),
            gap: Some(15.0),
            search: Some(1.0),
            reported_by: Some("A. Surveyor".into()),
            file: Some(r"C:\jobs\lot 1\kerb.txt".into()),
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"CONFORMSTRING STRING "KB 01" ALIGNMENT "MC01" GROUP "Kerb shots" ROAD ALIGNMENT DEPTH -0.15 IN 20 OUT 25 ABOVE 10 BELOW 12.5 START 120 END 480.5 GAP 15 SEARCH 1 BY "A. Surveyor" FILE "C:\jobs\lot 1\kerb.txt""#
        );
        assert_eq!(parse(&line), Ok(request));
    }

    #[test]
    fn only_the_string_is_needed() {
        let r = parse("conformstring string 2F1 road r").unwrap();
        assert_eq!((r.string.as_deref(), r.road), (Some("2F1"), Some(Road::Right)));
        assert_eq!((r.inward, r.start, r.gap), (None, None, None));
        assert_eq!(parse("CONFORMSTRING"), Ok(Request::default()));
    }

    #[test]
    fn bad_lines_say_why() {
        assert!(parse("CONFORMSTRING IN").unwrap_err().contains("needs a value"));
        assert!(parse("CONFORMSTRING OUT x").unwrap_err().contains("needs a number"));
        assert!(parse("CONFORMSTRING IN -5").unwrap_err().contains("0 or more"));
        assert!(parse("CONFORMSTRING ROAD up").unwrap_err().contains("LEFT, RIGHT or ALIGNMENT"));
        assert!(parse("CONFORMSTRING START 50 END 10").unwrap_err().contains("after START"));
        assert!(parse("CONFORMSTRING COLOUR red").unwrap_err().contains("Unknown option"));
    }
}
