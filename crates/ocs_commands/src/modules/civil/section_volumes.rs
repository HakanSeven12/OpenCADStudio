//! SECTIONVOLUMES's command line (the panel builds the same line) and what
//! it draws: cross sections along an alignment through two or more
//! surfaces, the cut and fill areas in each, the end-area volumes between
//! them and the mass table (`super::sections`).
//!
//! `SECTIONVOLUMES ALIGNMENT "<name>" FROM "<surface>" TO "<surface>"
//! [FROM "<surface>" TO "<surface>" ..]
//! (INTERVAL <d> [START <ch>] [END <ch>] | GROUP "<sample line group>")
//! [KEYPOINTS YES|NO] [EXTRA <ch,ch,..>] [GAP <d>] [LEFT <d>] [RIGHT <d>]
//! [CURVE YES|NO] DECIMALS <n> [NAME "<name>"] [AT <x>,<y> HEIGHT <h>]
//! [CSV "<file.csv>"] [REPORT ONLY]`
//!
//! Each FROM .. TO pair is compared: fill where TO is above FROM. Every
//! surface named is cut. Chainages are typed as read on the alignment. A
//! sample line group gives its stations and its widths; LEFT and RIGHT,
//! when typed, stand instead of the widths. Nothing has a built-in
//! interval, width or gap: what is needed and not typed is said. Areas are
//! in square metres and volumes in cubic metres of drawing units.

use document::entities::{Line, Text, TextHorizontalAlignment, TextVerticalAlignment};
use document::types::Vector3;
use document::EntityType;

use super::conform::{number, words};
use super::sections::job::Pair;
use super::sections::section::Section;
use ocs_survey::conform::{Align, Report};

pub const NAME: &str = "SECTIONVOLUMES";

/// The XDATA application that marks what a run drew.
pub const APP: &str = "OCS_SECTIONVOLUMES";

pub const LAYER_LINES: &str = "SECTION-LINES";
pub const LAYER_TABLE: &str = "SECTION-TABLE";

/// The most sections a run cuts: past this the table is no longer read.
pub const MOST_SECTIONS: usize = 100_000;

/// Where the stations come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Stations {
    /// Every multiple of the interval between START and END (as read on the
    /// alignment; none for its ends).
    Interval { interval: f64, start: Option<f64>, end: Option<f64> },
    /// The stations of a sample line group.
    Group(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub alignment: String,
    pub pairs: Vec<Pair>,
    pub stations: Stations,
    pub key_points: bool,
    /// Extra chainages, as read on the alignment.
    pub extra: Vec<f64>,
    pub gap: f64,
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub curve: bool,
    pub decimals: usize,
    pub name: Option<String>,
    /// Where the table's top left corner goes, and its text height.
    pub table: Option<([f64; 2], f64)>,
    pub csv: Option<String>,
    pub report_only: bool,
}

impl Request {
    /// The run's name: what a later run with the same name replaces.
    pub fn run_name(&self) -> String {
        self.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{} sections", self.alignment))
    }

    /// The surfaces to cut, each once, in the order first named.
    pub fn surfaces(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in self.pairs.iter().flat_map(|p| [&p.base, &p.design]) {
            if !out.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                out.push(name.clone());
            }
        }
        out
    }

    /// The command line that makes this request (what the panel runs).
    pub fn line(&self) -> String {
        let quote = |s: &str| format!("\"{s}\"");
        let list = |v: &[f64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut out = vec![NAME.to_string(), "ALIGNMENT".into(), quote(&self.alignment)];
        for p in &self.pairs {
            out.extend(["FROM".into(), quote(&p.base), "TO".into(), quote(&p.design)]);
        }
        match &self.stations {
            Stations::Interval { interval, start, end } => {
                out.extend(["INTERVAL".into(), interval.to_string()]);
                out.extend(start.map(|s| format!("START {s}")));
                out.extend(end.map(|e| format!("END {e}")));
            }
            Stations::Group(group) => out.extend(["GROUP".into(), quote(group)]),
        }
        out.push(format!("KEYPOINTS {}", if self.key_points { "YES" } else { "NO" }));
        if !self.extra.is_empty() {
            out.push(format!("EXTRA {}", list(&self.extra)));
        }
        if self.gap > 0.0 {
            out.push(format!("GAP {}", self.gap));
        }
        out.extend(self.left.map(|l| format!("LEFT {l}")));
        out.extend(self.right.map(|r| format!("RIGHT {r}")));
        out.push(format!("CURVE {}", if self.curve { "YES" } else { "NO" }));
        out.push(format!("DECIMALS {}", self.decimals));
        out.extend(self.name.as_ref().map(|n| format!("NAME {}", quote(n))));
        if let Some(([x, y], h)) = self.table {
            out.push(format!("AT {x},{y} HEIGHT {h}"));
        }
        out.extend(self.csv.as_ref().map(|c| format!("CSV {}", quote(c))));
        if self.report_only {
            out.push("REPORT ONLY".into());
        }
        out.join(" ")
    }
}

pub(crate) fn list(keyword: &str, text: &str) -> Result<Vec<f64>, String> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| number(keyword, t)).collect()
}

pub(crate) fn positive(keyword: &str, text: &str) -> Result<f64, String> {
    Some(number(keyword, text)?).filter(|v| *v > 0.0).ok_or_else(|| format!("{keyword} is a positive number, not \"{text}\"."))
}

pub(crate) fn not_negative(keyword: &str, text: &str) -> Result<f64, String> {
    Some(number(keyword, text)?).filter(|v| *v >= 0.0).ok_or_else(|| format!("{keyword} is zero or more, not \"{text}\"."))
}

pub(crate) fn yes(keyword: &str, text: &str) -> Result<bool, String> {
    match text.to_ascii_uppercase().as_str() {
        "YES" => Ok(true),
        "NO" => Ok(false),
        _ => Err(format!("{keyword} is YES or NO, not \"{text}\".")),
    }
}

/// Reads a SECTIONVOLUMES line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let mut rest = words(command_text)?.into_iter().skip(1);
    let (mut alignment, mut from, mut pairs) = (None, None::<String>, Vec::new());
    let (mut interval, mut start, mut end, mut group) = (None, None, None, None);
    let (mut key_points, mut extra, mut gap, mut left, mut right, mut curve) = (false, Vec::new(), 0.0, None, None, false);
    let (mut decimals, mut name, mut at, mut height, mut csv, mut report_only) = (None, None, None, None, None, false);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        match key.as_str() {
            "ALIGNMENT" => alignment = Some(value),
            "FROM" if from.is_none() => from = Some(value),
            "FROM" => return Err("Each FROM is followed by its TO.".into()),
            "TO" => pairs.push(Pair { base: from.take().ok_or("Each TO follows its FROM.")?, design: value }),
            "INTERVAL" => interval = Some(positive(&key, &value)?),
            "START" => start = Some(number(&key, &value)?),
            "END" => end = Some(number(&key, &value)?),
            "GROUP" => group = Some(value),
            "KEYPOINTS" => key_points = yes(&key, &value)?,
            "EXTRA" => extra = list(&key, &value)?,
            "GAP" => gap = not_negative(&key, &value)?,
            "LEFT" => left = Some(not_negative(&key, &value)?),
            "RIGHT" => right = Some(not_negative(&key, &value)?),
            "CURVE" => curve = yes(&key, &value)?,
            "DECIMALS" => decimals = Some(value.trim().parse().ok().filter(|d| *d <= 6).ok_or("DECIMALS is 0 to 6.")?),
            "NAME" => name = Some(value),
            "AT" => {
                at = Some(match list(&key, &value)?[..] {
                    [x, y] => [x, y],
                    _ => return Err("AT is x,y.".into()),
                })
            }
            "HEIGHT" => height = Some(positive(&key, &value)?),
            "CSV" => csv = Some(value),
            "REPORT" if value.eq_ignore_ascii_case("ONLY") => report_only = true,
            _ => return Err(format!("Unknown option \"{keyword}\".")),
        }
    }
    let alignment = alignment.ok_or("Name the ALIGNMENT.")?;
    if from.is_some() || pairs.is_empty() {
        return Err("FROM and TO name each pair of surfaces to compare.".into());
    }
    let stations = match (interval, group) {
        (Some(interval), None) => Stations::Interval { interval, start, end },
        (None, Some(group)) if start.is_none() && end.is_none() => Stations::Group(group),
        (None, Some(_)) => return Err("A sample line group gives the stations: START and END go with INTERVAL.".into()),
        (Some(_), Some(_)) => return Err("Give INTERVAL or GROUP, not both.".into()),
        (None, None) => return Err("Give the INTERVAL between sections, or a sample line GROUP.".into()),
    };
    if matches!(stations, Stations::Interval { .. }) && (left.is_none() || right.is_none()) {
        return Err("LEFT and RIGHT are the section widths.".into());
    }
    let decimals = decimals.ok_or("DECIMALS is how many decimals the table shows.")?;
    let table = match (at, height) {
        (Some(at), Some(h)) => Some((at, h)),
        (None, None) => None,
        _ => return Err("AT and HEIGHT go together: where the table goes and its text height.".into()),
    };
    Ok(Request { alignment, pairs, stations, key_points, extra, gap, left, right, curve, decimals, name, table, csv, report_only })
}

/// The plan line of each section, on its layer.
pub fn section_lines(sections: &[Section]) -> Vec<EntityType> {
    sections
        .iter()
        .map(|s| {
            let [a, b] = s.ends;
            let mut line = Line::from_points(Vector3::new(a[0], a[1], 0.0), Vector3::new(b[0], b[1], 0.0));
            line.common.layer = LAYER_LINES.to_string();
            EntityType::Line(line)
        })
        .collect()
}

/// The reports as a table of texts, its top left corner at `at`, the text
/// `height` high: the title, the headings and a row each, columns wide
/// enough for their longest cell. One report follows another, a row apart.
pub fn table_texts(reports: &[Report], at: [f64; 2], height: f64) -> Vec<EntityType> {
    // Letters taken as this many heights wide, and a gap of two between
    // columns: the drawn width only has to keep the columns apart.
    const WIDTH: f64 = 0.8;
    let row = height * 1.6;
    let mut out = Vec::new();
    let mut y = at[1];
    for report in reports {
        let mut put = |value: &str, x: f64, y: f64, right: bool| {
            if value.is_empty() {
                return;
            }
            let mut t = Text::with_value(value, Vector3::new(x, y, 0.0)).with_height(height);
            t.common.layer = LAYER_TABLE.to_string();
            t.vertical_alignment = TextVerticalAlignment::Top;
            if right {
                t.horizontal_alignment = TextHorizontalAlignment::Right;
                t.alignment_point = Some(Vector3::new(x, y, 0.0));
            } else {
                t.vertical_alignment = TextVerticalAlignment::Top;
                t.alignment_point = Some(Vector3::new(x, y, 0.0));
            }
            out.push(EntityType::Text(t));
        };
        put(&report.title, at[0], y, false);
        y -= row * 1.5;
        let widths: Vec<f64> = report
            .columns
            .iter()
            .enumerate()
            .map(|(k, c)| report.rows.iter().map(|r| r.get(k).map_or(0, |v| v.chars().count())).max().unwrap_or(0).max(c.heading.chars().count()) as f64 * height * WIDTH)
            .collect();
        let mut x = at[0];
        let lefts: Vec<f64> = widths
            .iter()
            .map(|w| {
                let left = x;
                x += w + 2.0 * height;
                left
            })
            .collect();
        let cells = std::iter::once(report.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>()).chain(report.rows.iter().cloned());
        for cells in cells {
            for (k, value) in cells.iter().enumerate() {
                let (Some(left), Some(w), Some(c)) = (lefts.get(k), widths.get(k), report.columns.get(k)) else { continue };
                match c.align {
                    Align::Right => put(value, left + w, y, true),
                    Align::Left => put(value, *left, y, false),
                }
            }
            y -= row;
        }
        for note in &report.notes {
            put(note, at[0], y, false);
            y -= row;
        }
        y -= row;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "SECTIONVOLUMES ALIGNMENT \"Road A\" FROM \"Ground\" TO \"Design\" FROM \"Design\" TO \"Built\" INTERVAL 20 START 100 END 300 KEYPOINTS YES EXTRA 155,201.5 GAP 0.5 LEFT 15 RIGHT 12.5 CURVE YES DECIMALS 3 NAME \"Run 1\" AT 500000,6900000 HEIGHT 1.5 CSV \"out.csv\"";

    #[test]
    fn a_typed_line_reads_back_as_the_panel_writes_it() {
        let r = parse(LINE).unwrap();
        assert_eq!(r.pairs, [Pair { base: "Ground".into(), design: "Design".into() }, Pair { base: "Design".into(), design: "Built".into() }]);
        assert_eq!(r.surfaces(), ["Ground", "Design", "Built"]);
        assert_eq!(r.stations, Stations::Interval { interval: 20.0, start: Some(100.0), end: Some(300.0) });
        assert_eq!((r.left, r.right, r.gap, r.curve, r.decimals), (Some(15.0), Some(12.5), 0.5, true, 3));
        assert_eq!(r.table, Some(([500000.0, 6900000.0], 1.5)));
        assert_eq!(parse(&r.line()).unwrap(), r);
        assert_eq!(r.run_name(), "Run 1");
    }

    #[test]
    fn what_is_needed_and_missing_is_said() {
        let without = |word: &str| {
            let mut w = words(LINE).unwrap();
            let k = w.iter().position(|x| x == word).unwrap();
            w.drain(k..k + 2);
            parse(&w.iter().map(|x| if x.contains(' ') { format!("\"{x}\"") } else { x.clone() }).collect::<Vec<_>>().join(" "))
        };
        for needed in ["ALIGNMENT", "INTERVAL", "LEFT", "RIGHT", "DECIMALS", "HEIGHT"] {
            assert!(without(needed).is_err(), "{needed}");
        }
        assert!(parse("SECTIONVOLUMES ALIGNMENT A FROM G INTERVAL 10 LEFT 1 RIGHT 1 DECIMALS 2").is_err(), "a FROM with no TO");
        assert!(parse("SECTIONVOLUMES ALIGNMENT A FROM G TO D INTERVAL 0 LEFT 1 RIGHT 1 DECIMALS 2").is_err());
        assert!(parse("SECTIONVOLUMES ALIGNMENT A FROM G TO D INTERVAL 10 GROUP S DECIMALS 2").is_err());
        // A group gives the stations and the widths.
        let g = parse("SECTIONVOLUMES ALIGNMENT A FROM G TO D GROUP \"SL Collection\" DECIMALS 2").unwrap();
        assert_eq!((g.stations, g.left, g.right), (Stations::Group("SL Collection".into()), None, None));
    }
}
