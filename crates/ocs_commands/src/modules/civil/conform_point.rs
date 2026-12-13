//! CONFORMPOINT's command line (#4776): what its dialog writes and a
//! script types.
//!
//! `CONFORMPOINT DESIGN "<point group>" | DESIGNLAYER "<layer>" [ASBUILT
//! "<point group>" | ASBUILTLAYER "<layer>"] [PAIR
//! NEAREST|DESC|DESCNEAREST] [SEARCH <d>] [DISTANCE 2D|3D] [CHECK
//! RADIAL|EN|CHOFF] [ALIGNMENT
//! "<name>"] [PLAN <mm>] [LEVEL ON|OFF] [ABOVE <mm>] [BELOW <mm>] [BY
//! "<text>"] [FILE "<report.txt>"]`. Without ASBUILT or ASBUILTLAYER the
//! shots are every COGO point not among the design points; without PAIR, SEARCH, DISTANCE,
//! CHECK, PLAN, LEVEL, ABOVE or BELOW the last values are used. SEARCH 0 is
//! no limit. DESC pairs a shot with the design point its description
//! names.

use super::conform::{number, plain, quoted, words};

pub const NAME: &str = "CONFORMPOINT";

/// Where a side's COGO points are: a point group or a layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Group(String),
    Layer(String),
}

/// How shots are paired with design points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    /// The nearest design point.
    Nearest,
    /// The design point the shot's description names.
    Description,
    /// By description, else the nearest.
    DescriptionNearest,
}

impl Pair {
    pub const ALL: [Pair; 3] = [Pair::Nearest, Pair::Description, Pair::DescriptionNearest];

    pub fn word(self) -> &'static str {
        match self {
            Pair::Nearest => "NEAREST",
            Pair::Description => "DESC",
            Pair::DescriptionNearest => "DESCNEAREST",
        }
    }

    pub fn from_word(word: &str) -> Option<Pair> {
        match word.to_ascii_uppercase().as_str() {
            "NEAREST" | "N" => Some(Pair::Nearest),
            "DESC" | "DESCRIPTION" | "D" => Some(Pair::Description),
            "DESCNEAREST" | "DESC-NEAREST" | "BOTH" => Some(Pair::DescriptionNearest),
            _ => None,
        }
    }
}

/// How the plan difference is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Radial,
    EastNorth,
    ChainageOffset,
}

impl Check {
    pub const ALL: [Check; 3] = [Check::Radial, Check::EastNorth, Check::ChainageOffset];

    pub fn word(self) -> &'static str {
        match self {
            Check::Radial => "RADIAL",
            Check::EastNorth => "EN",
            Check::ChainageOffset => "CHOFF",
        }
    }

    pub fn from_word(word: &str) -> Option<Check> {
        match word.to_ascii_uppercase().as_str() {
            "RADIAL" | "R" | "2D" => Some(Check::Radial),
            "EN" | "DEDN" => Some(Check::EastNorth),
            "CHOFF" | "CH" => Some(Check::ChainageOffset),
            _ => None,
        }
    }
}

/// What a CONFORMPOINT line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// The design points.
    pub design: Option<Source>,
    /// The shots; none for every point not among the design points.
    pub asbuilt: Option<Source>,
    pub pair: Option<Pair>,
    /// Drawing units; 0 for no limit.
    pub search: Option<f64>,
    /// Nearest measured in 3D rather than in plan.
    pub three_d: Option<bool>,
    pub check: Option<Check>,
    pub alignment: Option<String>,
    /// Millimetres.
    pub plan: Option<f64>,
    /// Whether the level is checked.
    pub level: Option<bool>,
    pub above: Option<f64>,
    pub below: Option<f64>,
    pub reported_by: Option<String>,
    /// The text report's file; the CSV goes beside it.
    pub file: Option<String>,
}

/// Reads a CONFORMPOINT line (its first word the command).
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
            "DESIGN" | "DESIGNLAYER" | "ASBUILT" | "ASBUILTLAYER" => {
                let source = if key.ends_with("LAYER") { Source::Layer(value) } else { Source::Group(value) };
                let (side, words) = if key.starts_with("DESIGN") {
                    (&mut request.design, "DESIGN or DESIGNLAYER")
                } else {
                    (&mut request.asbuilt, "ASBUILT or ASBUILTLAYER")
                };
                if side.is_some() {
                    return Err(format!("give {words} once."));
                }
                *side = Some(source);
            }
            "PAIR" => {
                request.pair =
                    Some(Pair::from_word(&value).ok_or_else(|| format!("PAIR is NEAREST, DESC or DESCNEAREST, not \"{value}\"."))?)
            }
            "SEARCH" => request.search = Some(positive(&key, &value)?),
            "DISTANCE" => {
                request.three_d = Some(match value.to_ascii_uppercase().as_str() {
                    "2D" => false,
                    "3D" => true,
                    _ => return Err(format!("DISTANCE is 2D or 3D, not \"{value}\".")),
                })
            }
            "CHECK" => {
                request.check =
                    Some(Check::from_word(&value).ok_or_else(|| format!("CHECK is RADIAL, EN or CHOFF, not \"{value}\"."))?)
            }
            "ALIGNMENT" => request.alignment = Some(value),
            "PLAN" => request.plan = Some(positive(&key, &value)?),
            "LEVEL" => {
                request.level = Some(match value.to_ascii_uppercase().as_str() {
                    "ON" | "YES" | "Y" => true,
                    "OFF" | "NO" | "N" => false,
                    _ => return Err(format!("LEVEL is ON or OFF, not \"{value}\".")),
                })
            }
            "ABOVE" => request.above = Some(positive(&key, &value)?),
            "BELOW" => request.below = Some(positive(&key, &value)?),
            "BY" => request.reported_by = Some(value),
            "FILE" => request.file = Some(value),
            _ => {
                return Err(format!(
                    "Unknown option \"{keyword}\": DESIGN, DESIGNLAYER, ASBUILT, ASBUILTLAYER, PAIR, SEARCH, DISTANCE, CHECK, ALIGNMENT, PLAN, LEVEL, ABOVE, BELOW, BY or FILE."
                ))
            }
        }
    }
    Ok(request)
}

/// The CONFORMPOINT line that asks for `request`.
pub fn command_line(request: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    for (key, value) in [("DESIGN", &request.design), ("ASBUILT", &request.asbuilt)] {
        match value {
            Some(Source::Group(v)) => push(key, quoted(v)),
            Some(Source::Layer(v)) => push(&format!("{key}LAYER"), quoted(v)),
            None => {}
        }
    }
    if let Some(p) = request.pair {
        push("PAIR", p.word().to_string());
    }
    if let Some(v) = request.search {
        push("SEARCH", plain(v));
    }
    if let Some(three_d) = request.three_d {
        push("DISTANCE", if three_d { "3D" } else { "2D" }.to_string());
    }
    if let Some(c) = request.check {
        push("CHECK", c.word().to_string());
    }
    if let Some(a) = &request.alignment {
        push("ALIGNMENT", quoted(a));
    }
    if let Some(v) = request.plan {
        push("PLAN", plain(v));
    }
    if let Some(on) = request.level {
        push("LEVEL", if on { "ON" } else { "OFF" }.to_string());
    }
    for (key, value) in [("ABOVE", request.above), ("BELOW", request.below)] {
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
            design: Some(Source::Group("Design pits".into())),
            asbuilt: Some(Source::Layer("PIT SHOTS".into())),
            pair: Some(Pair::DescriptionNearest),
            search: Some(0.5),
            three_d: Some(true),
            check: Some(Check::ChainageOffset),
            alignment: Some("MC01".into()),
            plan: Some(10.0),
            level: Some(true),
            above: Some(10.0),
            below: Some(12.5),
            reported_by: Some("A. Surveyor".into()),
            file: Some(r"C:\jobs\lot 1\pits.txt".into()),
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"CONFORMPOINT DESIGN "Design pits" ASBUILTLAYER "PIT SHOTS" PAIR DESCNEAREST SEARCH 0.5 DISTANCE 3D CHECK CHOFF ALIGNMENT "MC01" PLAN 10 LEVEL ON ABOVE 10 BELOW 12.5 BY "A. Surveyor" FILE "C:\jobs\lot 1\pits.txt""#
        );
        assert_eq!(parse(&line), Ok(request));
    }

    #[test]
    fn short_words_read() {
        let r = parse("conformpoint design Pits pair desc distance 2d check en level off").unwrap();
        assert_eq!((r.design, r.pair, r.check, r.level), (Some(Source::Group("Pits".into())), Some(Pair::Description), Some(Check::EastNorth), Some(false)));
        assert_eq!(parse("CONFORMPOINT designlayer DRN").unwrap().design, Some(Source::Layer("DRN".into())));
        assert_eq!(r.three_d, Some(false));
        assert_eq!((r.asbuilt, r.plan, r.search), (None, None, None));
        assert_eq!(parse("CONFORMPOINT"), Ok(Request::default()));
    }

    #[test]
    fn bad_lines_say_why() {
        assert!(parse("CONFORMPOINT PLAN").unwrap_err().contains("needs a value"));
        assert!(parse("CONFORMPOINT PLAN x").unwrap_err().contains("needs a number"));
        assert!(parse("CONFORMPOINT SEARCH -1").unwrap_err().contains("0 or more"));
        assert!(parse("CONFORMPOINT PAIR name").unwrap_err().contains("NEAREST, DESC or DESCNEAREST"));
        assert!(parse("CONFORMPOINT DISTANCE 4D").unwrap_err().contains("2D or 3D"));
        assert!(parse("CONFORMPOINT CHECK box").unwrap_err().contains("RADIAL, EN or CHOFF"));
        assert!(parse("CONFORMPOINT LEVEL maybe").unwrap_err().contains("ON or OFF"));
        assert!(parse("CONFORMPOINT COLOUR red").unwrap_err().contains("Unknown option"));
        assert!(parse("CONFORMPOINT DESIGN a DESIGNLAYER b").unwrap_err().contains("DESIGN or DESIGNLAYER once"));
    }
}
