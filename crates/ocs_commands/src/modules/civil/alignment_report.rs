//! ALIGNMENTREPORT's command line: what its panel writes and a script types.
//!
//! `ALIGNMENTREPORT ALIGNMENT "<name>" [PROFILE "<name>"] DECIMALS <n>
//! SECONDS <n> [INTERVAL <d> [LEFT "<d>[@<%>] ..."] [RIGHT "<d>[@<%>] ..."]]
//! [TEXT "<file.txt>"] [CSV "<file.csv>"] [POINTS YES]`
//!
//! DECIMALS are the places of lengths, coordinates and levels, SECONDS the
//! places of the seconds of a bearing. INTERVAL asks for the set-out table:
//! a station every INTERVAL along the alignment and at every key point;
//! LEFT and RIGHT are the offsets, each with its crossfall in percent after
//! `@` (positive falls away from the centre line), or none, at the level of
//! the centre line. Nothing here has a built-in value: what is not typed is
//! not in the report, and a value the report needs is asked for. POINTS YES
//! adds a COGO point at every point of the set-out table, on the layer new
//! points go on.

use super::alignreport::report::ReportOptions;
use super::alignreport::setout::{Offset, SetoutSpec};
use super::conform::{number, plain, quoted, words};

pub const NAME: &str = "ALIGNMENTREPORT";

/// The most decimals a report writes: past that the numbers say nothing a
/// double keeps.
pub const MOST_DECIMALS: usize = 9;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub alignment: Option<String>,
    pub profile: Option<String>,
    pub decimals: Option<usize>,
    pub seconds: Option<usize>,
    pub interval: Option<f64>,
    pub left: Vec<Offset>,
    pub right: Vec<Offset>,
    pub text: Option<String>,
    pub csv: Option<String>,
    pub points: bool,
}

fn yes(key: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_uppercase().as_str() {
        "YES" | "Y" => Ok(true),
        "NO" | "N" => Ok(false),
        _ => Err(format!("{key} is YES or NO, not \"{value}\".")),
    }
}

fn places(key: &str, value: &str) -> Result<usize, String> {
    let v = number(key, value)?;
    if v < 0.0 || v.fract() != 0.0 || v > MOST_DECIMALS as f64 {
        return Err(format!("{key} is a whole number from 0 to {MOST_DECIMALS}."));
    }
    Ok(v as usize)
}

/// Offsets as typed: distances (more than 0), each with `@` and a crossfall
/// in percent if it has one, apart by spaces or commas.
pub fn offsets(key: &str, text: &str) -> Result<Vec<Offset>, String> {
    let mut out = Vec::new();
    for item in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|s| !s.is_empty()) {
        let (distance, crossfall) = match item.split_once('@') {
            Some((d, c)) => (d, Some(number(key, c)?)),
            None => (item, None),
        };
        let distance = number(key, distance)?;
        if distance <= 0.0 {
            return Err(format!("{key}: an offset is more than 0 (left and right say the side)."));
        }
        out.push(Offset { distance, crossfall_percent: crossfall });
    }
    Ok(out)
}

/// The offsets as the command line writes them.
pub fn offsets_text(offsets: &[Offset]) -> String {
    offsets
        .iter()
        .map(|o| match o.crossfall_percent {
            Some(c) => format!("{}@{}", plain(o.distance), plain(c)),
            None => plain(o.distance),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads an ALIGNMENTREPORT line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let words = words(command_text)?;
    let mut r = Request::default();
    let mut rest = words.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        match key.as_str() {
            "ALIGNMENT" => r.alignment = Some(value),
            "PROFILE" => r.profile = Some(value),
            "DECIMALS" => r.decimals = Some(places(&key, &value)?),
            "SECONDS" => r.seconds = Some(places(&key, &value)?),
            "INTERVAL" => {
                let v = number(&key, &value)?;
                if v <= 0.0 {
                    return Err(format!("{key} is more than 0."));
                }
                r.interval = Some(v);
            }
            "LEFT" => r.left = offsets(&key, &value)?,
            "RIGHT" => r.right = offsets(&key, &value)?,
            "TEXT" => r.text = Some(value),
            "CSV" => r.csv = Some(value),
            "POINTS" => r.points = yes(&key, &value)?,
            _ => return Err(format!("{key} is not a word ALIGNMENTREPORT knows.")),
        }
    }
    Ok(r)
}

/// The ALIGNMENTREPORT line that asks for `r`.
pub fn command_line(r: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    let text = |v: &Option<String>| v.as_ref().map(|s| quoted(s));
    let fields: [(&str, Option<String>); 10] = [
        ("ALIGNMENT", text(&r.alignment)),
        ("PROFILE", text(&r.profile)),
        ("DECIMALS", r.decimals.map(|d| d.to_string())),
        ("SECONDS", r.seconds.map(|d| d.to_string())),
        ("INTERVAL", r.interval.map(plain)),
        ("LEFT", (!r.left.is_empty()).then(|| quoted(&offsets_text(&r.left)))),
        ("RIGHT", (!r.right.is_empty()).then(|| quoted(&offsets_text(&r.right)))),
        ("TEXT", text(&r.text)),
        ("CSV", text(&r.csv)),
        ("POINTS", r.points.then(|| "YES".to_string())),
    ];
    for (key, value) in fields {
        if let Some(value) = value {
            push(key, value);
        }
    }
    line
}

impl Request {
    /// What the report is written with; what it needs and is not given is
    /// said, one thing at a time, in the order the panel asks for it.
    pub fn options(&self) -> Result<ReportOptions, String> {
        if self.alignment.is_none() {
            return Err(crate::t!("Choose the alignment.").into_owned());
        }
        let decimals = self.decimals.ok_or_else(|| crate::t!("Type the decimals for lengths, coordinates and levels.").into_owned())?;
        let bearing_decimals = self.seconds.ok_or_else(|| crate::t!("Type the decimals for the seconds of a bearing.").into_owned())?;
        let setout = match self.interval {
            Some(interval) => Some(SetoutSpec { interval, left: self.left.clone(), right: self.right.clone(), profile: self.profile.clone() }),
            None if !self.left.is_empty() || !self.right.is_empty() || self.points => {
                return Err(crate::t!("Type the interval of the set-out table.").into_owned());
            }
            None => None,
        };
        Ok(ReportOptions { decimals, bearing_decimals, setout })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_as_it_was_written() {
        let r = Request {
            alignment: Some("Road A".into()),
            profile: Some("Design 1".into()),
            decimals: Some(3),
            seconds: Some(1),
            interval: Some(12.5),
            left: vec![Offset { distance: 3.5, crossfall_percent: Some(3.0) }, Offset { distance: 7.0, crossfall_percent: None }],
            right: vec![Offset { distance: 3.5, crossfall_percent: Some(-2.5) }],
            text: Some("D:/out/report.txt".into()),
            csv: Some("D:/out/report.csv".into()),
            points: true,
        };
        let line = command_line(&r);
        assert_eq!(line, "ALIGNMENTREPORT ALIGNMENT \"Road A\" PROFILE \"Design 1\" DECIMALS 3 SECONDS 1 INTERVAL 12.5 LEFT \"3.5@3 7\" RIGHT \"3.5@-2.5\" TEXT \"D:/out/report.txt\" CSV \"D:/out/report.csv\" POINTS YES");
        assert_eq!(parse(&line).unwrap(), r);
    }

    #[test]
    fn what_the_report_needs_is_asked_for() {
        let mut r = Request::default();
        assert!(r.options().unwrap_err().contains("alignment"));
        r.alignment = Some("Road A".into());
        assert!(r.options().unwrap_err().contains("decimals for lengths"));
        r.decimals = Some(3);
        assert!(r.options().unwrap_err().contains("seconds"));
        r.seconds = Some(0);
        // No interval: the geometry report only.
        assert_eq!(r.options().unwrap().setout, None);
        // Offsets or points without an interval: the interval is asked for.
        r.left = offsets("LEFT", "5").unwrap();
        assert!(r.options().unwrap_err().contains("interval"));
        r.interval = Some(20.0);
        let spec = r.options().unwrap().setout.unwrap();
        assert_eq!(spec.interval, 20.0);
        assert!(spec.right.is_empty());
    }

    #[test]
    fn wrong_values_are_refused() {
        assert!(parse("ALIGNMENTREPORT DECIMALS 2.5").is_err());
        assert!(parse("ALIGNMENTREPORT DECIMALS -1").is_err());
        assert!(parse("ALIGNMENTREPORT DECIMALS 10").is_err());
        assert!(parse("ALIGNMENTREPORT INTERVAL 0").is_err());
        assert!(parse("ALIGNMENTREPORT LEFT \"-5\"").is_err());
        assert!(parse("ALIGNMENTREPORT LEFT \"5@x\"").is_err());
        assert!(parse("ALIGNMENTREPORT POINTS MAYBE").is_err());
        assert!(parse("ALIGNMENTREPORT COLOUR RED").is_err());
        assert!(parse("ALIGNMENTREPORT INTERVAL").is_err());
        // Offsets apart by commas or spaces.
        assert_eq!(offsets("LEFT", "3.5@2, 7 10.5").unwrap().len(), 3);
        assert!(offsets("LEFT", "").unwrap().is_empty());
    }
}
