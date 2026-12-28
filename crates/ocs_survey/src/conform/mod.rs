//! Conformance reports: as-built shots against the design, shot by shot,
//! with how far each one is from it and whether it is inside the
//! tolerance (#4776).
//!
//! The shared engine is here: a [`Report`] of rows under a header, with
//! [`Stats`] in the footer, written out as fixed-width text ([`text`]) and
//! as CSV with the same rows ([`csv`]). Each kind of report builds its
//! rows; the pavement / surface report is [`surface`], the kerb / barrier
//! / edge line report [`string`], the pit / pile / set-out point report
//! [`point`], the pipe and pit report [`drainage`].

pub mod drainage;
pub mod drainage_pits;
pub mod point;
pub mod string;
pub mod surface;

/// What a shot may be off the design: above (high) and below (low), both
/// given as positive numbers in the report's difference unit
/// (millimetres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    pub above: f64,
    pub below: f64,
}

impl Default for Tolerance {
    /// ±15 mm.
    fn default() -> Self {
        Tolerance { above: 15.0, below: 15.0 }
    }
}

/// Where a difference sits against its tolerance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Above,
    Within,
    Below,
}

/// Differences are printed to this many decimals, and judged as printed:
/// a shot the report shows at +15.0 mm is inside a 15 mm tolerance.
pub const DIFF_DECIMALS: usize = 1;

/// `value` rounded to `decimals`.
fn printed_to(value: f64, decimals: usize) -> f64 {
    let scale = 10f64.powi(decimals as i32);
    (value * scale).round() / scale
}

impl Verdict {
    /// The verdict on `diff` (as-built minus design, positive is high),
    /// judged at the decimals the report prints; a shot on the limit is
    /// inside.
    pub fn of(diff: f64, tolerance: Tolerance) -> Verdict {
        Verdict::of_to(diff, tolerance, DIFF_DECIMALS)
    }

    /// The same, judged at `decimals` (a grade difference in % is printed
    /// to two).
    pub fn of_to(diff: f64, tolerance: Tolerance, decimals: usize) -> Verdict {
        let d = printed_to(diff, decimals);
        if d > printed_to(tolerance.above, decimals) {
            Verdict::Above
        } else if d < -printed_to(tolerance.below, decimals) {
            Verdict::Below
        } else {
            Verdict::Within
        }
    }

    /// The word the report's result column shows.
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Above => "HIGH",
            Verdict::Within => "OK",
            Verdict::Below => "LOW",
        }
    }
}

/// The footer statistics of one kind of difference.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub count: usize,
    pub mean: f64,
    /// Sample standard deviation (n - 1); none for a single value.
    pub sd: Option<f64>,
    pub min: f64,
    pub max: f64,
    pub above: usize,
    pub within: usize,
    pub below: usize,
    /// What the text report calls the counts above and below the
    /// tolerance (`Above tolerance`, `Below tolerance`); an empty one is
    /// left out (a distance is never below its tolerance).
    pub words: [&'static str; 2],
    /// The decimals the values are printed and judged to.
    pub decimals: usize,
}

impl Stats {
    /// The same statistics, with the counts above and below the tolerance
    /// called `above` and `below` (`Out past tolerance`, say).
    pub fn worded(mut self, above: &'static str, below: &'static str) -> Stats {
        self.words = [above, below];
        self
    }

    /// The statistics of `values` against `tolerance`; none when there are
    /// no values.
    pub fn of(values: &[f64], tolerance: Tolerance) -> Option<Stats> {
        Stats::of_to(values, tolerance, DIFF_DECIMALS)
    }

    /// The same, printed and judged to `decimals`.
    pub fn of_to(values: &[f64], tolerance: Tolerance, decimals: usize) -> Option<Stats> {
        if values.is_empty() {
            return None;
        }
        let n = values.len() as f64;
        let mean = values.iter().sum::<f64>() / n;
        let sd = (values.len() > 1)
            .then(|| (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt());
        let mut stats = Stats {
            count: values.len(),
            mean,
            sd,
            min: values.iter().copied().fold(f64::INFINITY, f64::min),
            max: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            above: 0,
            within: 0,
            below: 0,
            words: ["Above tolerance", "Below tolerance"],
            decimals,
        };
        for &v in values {
            match Verdict::of_to(v, tolerance, decimals) {
                Verdict::Above => stats.above += 1,
                Verdict::Within => stats.within += 1,
                Verdict::Below => stats.below += 1,
            }
        }
        Some(stats)
    }
}

/// How a column's cells line up in the text report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub heading: String,
    pub align: Align,
}

impl Column {
    pub fn new(heading: &str, align: Align) -> Column {
        Column { heading: heading.to_string(), align }
    }
}

/// A finished report: what both writers write.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub title: String,
    /// Label and value, in order: date, drawing, design objects,
    /// tolerances, who reported it.
    pub header: Vec<(String, String)>,
    pub columns: Vec<Column>,
    /// The cells of each row, formatted, one per column.
    pub rows: Vec<Vec<String>>,
    /// The footer statistics: what was measured and its statistics (none
    /// when nothing was).
    pub statistics: Vec<(String, Option<Stats>)>,
    /// Lines under the statistics.
    pub notes: Vec<String>,
    /// Breaks in the table: before the row at the index, a line with the
    /// text (a gap between runs of shots, say).
    pub breaks: Vec<(usize, String)>,
}

/// A signed number to `decimals`, with `+` before a positive one
/// (`+2.5`, `-0.4`, `0.0`).
pub fn signed(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    let zero = text.trim_start_matches('-').chars().all(|c| c == '0' || c == '.');
    if zero {
        text.trim_start_matches('-').to_string()
    } else if value > 0.0 {
        format!("+{text}")
    } else {
        text
    }
}

/// The report as fixed-width text, readable and printable as it is.
pub fn text(report: &Report) -> String {
    let mut out = String::new();
    out.push_str(&report.title);
    out.push('\n');
    out.push_str(&"=".repeat(report.title.chars().count()));
    out.push_str("\n\n");
    let label_width = report.header.iter().map(|(l, _)| l.chars().count()).max().unwrap_or(0);
    for (label, value) in &report.header {
        out.push_str(&format!("{label:<label_width$} : {value}\n"));
    }
    out.push('\n');

    let widths: Vec<usize> = report
        .columns
        .iter()
        .enumerate()
        .map(|(c, column)| {
            report
                .rows
                .iter()
                .filter_map(|r| r.get(c))
                .map(|cell| cell.chars().count())
                .chain([column.heading.chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<&str>| {
        let mut s = String::new();
        for (c, column) in report.columns.iter().enumerate() {
            let cell = cells.get(c).copied().unwrap_or("");
            let w = widths[c];
            if c > 0 {
                s.push_str("  ");
            }
            match column.align {
                Align::Left => s.push_str(&format!("{cell:<w$}")),
                Align::Right => s.push_str(&format!("{cell:>w$}")),
            }
        }
        s.trim_end().to_string()
    };
    let total = widths.iter().sum::<usize>() + 2 * widths.len().saturating_sub(1);
    out.push_str(&line(report.columns.iter().map(|c| c.heading.as_str()).collect()));
    out.push('\n');
    out.push_str(&"-".repeat(total));
    out.push('\n');
    for (r, row) in report.rows.iter().enumerate() {
        for (_, label) in report.breaks.iter().filter(|(at, _)| *at == r) {
            let mark = format!(".. {label} ");
            let fill = total.saturating_sub(mark.chars().count()).max(2);
            out.push_str(&mark);
            out.push_str(&".".repeat(fill));
            out.push('\n');
        }
        out.push_str(&line(row.iter().map(String::as_str).collect()));
        out.push('\n');
    }
    out.push_str(&"-".repeat(total));
    out.push('\n');

    for (what, stats) in &report.statistics {
        out.push('\n');
        out.push_str(what);
        out.push('\n');
        let Some(s) = stats else {
            out.push_str("  No shots compared.\n");
            continue;
        };
        let d = s.decimals;
        let rows = [
            ("Count", s.count.to_string()),
            ("Mean", signed(s.mean, d)),
            ("Standard deviation", s.sd.map_or_else(|| "-".to_string(), |v| format!("{v:.d$}"))),
            ("Minimum", signed(s.min, d)),
            ("Maximum", signed(s.max, d)),
            (s.words[0], s.above.to_string()),
            ("Within tolerance", s.within.to_string()),
            (s.words[1], s.below.to_string()),
        ];
        let vw = rows.iter().map(|(_, v)| v.chars().count()).max().unwrap_or(0);
        for (label, value) in rows.into_iter().filter(|(label, _)| !label.is_empty()) {
            out.push_str(&format!("  {label:<18}  {value:>vw$}\n"));
        }
    }
    if !report.notes.is_empty() {
        out.push('\n');
        for note in &report.notes {
            out.push_str(note);
            out.push('\n');
        }
    }
    out
}

/// One CSV field, quoted when it holds a comma, a quote or a line break.
pub fn csv_field(cell: &str) -> String {
    if cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

/// The report's table as CSV: the headings, then the same rows the text
/// report shows; a break is a line of one field, `# ` and its text.
pub fn csv(report: &Report) -> String {
    let mut out = String::new();
    let mut push = |cells: Vec<&str>| {
        out.push_str(&cells.into_iter().map(csv_field).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    };
    push(report.columns.iter().map(|c| c.heading.as_str()).collect());
    for (r, row) in report.rows.iter().enumerate() {
        for (_, label) in report.breaks.iter().filter(|(at, _)| *at == r) {
            let mark = format!("# {label}");
            push(vec![mark.as_str()]);
        }
        push(row.iter().map(String::as_str).collect());
    }
    out
}

/// The civil date (`yyyy-mm-dd`) `days` after 1970-01-01.
pub fn iso_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_count_the_limit_as_inside() {
        let t = Tolerance { above: 15.0, below: 10.0 };
        assert_eq!(Verdict::of(15.0, t), Verdict::Within);
        // 0.015 - 0.000 in floating point, as printed.
        assert_eq!(Verdict::of((100.015 - 100.0) * 1000.0, t), Verdict::Within);
        assert_eq!(Verdict::of(15.04, t), Verdict::Within);
        assert_eq!(Verdict::of(15.06, t), Verdict::Above);
        assert_eq!(Verdict::of(-10.0, t), Verdict::Within);
        assert_eq!(Verdict::of(-10.1, t), Verdict::Below);
        assert_eq!(Verdict::of(0.0, t), Verdict::Within);
    }

    /// Worked by hand: 4, -2, 10, -20, 3 against +-15.
    #[test]
    fn statistics_match_hand_values() {
        let s = Stats::of(&[4.0, -2.0, 10.0, -20.0, 3.0], Tolerance::default()).unwrap();
        assert_eq!(s.count, 5);
        // Sum -5, mean -1.
        assert!((s.mean - -1.0).abs() < 1e-12);
        // Squares about the mean: 25 + 1 + 121 + 361 + 16 = 524; 524 / 4 = 131.
        assert!((s.sd.unwrap() - 131f64.sqrt()).abs() < 1e-12);
        assert_eq!((s.min, s.max), (-20.0, 10.0));
        assert_eq!((s.above, s.within, s.below), (0, 4, 1));
        let one = Stats::of(&[7.0], Tolerance::default()).unwrap();
        assert_eq!(one.sd, None);
        assert_eq!(Stats::of(&[], Tolerance::default()), None);
    }

    #[test]
    fn signs_and_zero() {
        assert_eq!(signed(2.46, 1), "+2.5");
        assert_eq!(signed(-0.04, 1), "0.0");
        assert_eq!(signed(-3.0, 1), "-3.0");
        assert_eq!(signed(0.0, 3), "0.000");
    }

    fn sample() -> Report {
        Report {
            title: "Test report".into(),
            header: vec![("Date".into(), "2026-12-13".into()), ("Drawing".into(), "a, b.dwg".into())],
            columns: vec![Column::new("Point", Align::Left), Column::new("Diff", Align::Right)],
            rows: vec![vec!["1".into(), "+2.0".into()], vec!["PT,10".into(), "-12.4".into()]],
            statistics: vec![("Level difference (mm)".into(), Stats::of(&[2.0, -12.4], Tolerance::default()))],
            notes: vec!["1 shot off the surface.".into()],
            breaks: Vec::new(),
        }
    }

    #[test]
    fn the_text_report_lines_up() {
        let t = text(&sample());
        let expected = "\
Test report
===========

Date    : 2026-12-13
Drawing : a, b.dwg

Point   Diff
------------
1       +2.0
PT,10  -12.4
------------

Level difference (mm)
  Count                   2
  Mean                 -5.2
  Standard deviation   10.2
  Minimum             -12.4
  Maximum              +2.0
  Above tolerance         0
  Within tolerance        2
  Below tolerance         0

1 shot off the surface.
";
        assert_eq!(t, expected);
    }

    #[test]
    fn the_csv_has_the_same_rows() {
        assert_eq!(csv(&sample()), "Point,Diff\r\n1,+2.0\r\n\"PT,10\",-12.4\r\n");
    }

    #[test]
    fn breaks_and_worded_counts() {
        let mut r = sample();
        r.breaks = vec![(1, "gap 20.000 m".into())];
        r.statistics = vec![(
            "Offset (mm)".into(),
            Stats::of(&[2.0, -12.4], Tolerance::default()).map(|s| s.worded("Out past tolerance", "In past tolerance")),
        )];
        let t = text(&r);
        assert!(t.contains("1       +2.0\n.. gap 20.000 m ..\nPT,10  -12.4\n"), "{t}");
        assert!(t.contains("  Out past tolerance      0\n  Within tolerance        2\n  In past tolerance       0\n"), "{t}");
        assert_eq!(csv(&r), "Point,Diff\r\n1,+2.0\r\n# gap 20.000 m\r\n\"PT,10\",-12.4\r\n");
    }

    #[test]
    fn dates_from_days() {
        assert_eq!(iso_date(0), "1970-01-01");
        assert_eq!(iso_date(20_800), "2026-12-13");
        assert_eq!(iso_date(11_016), "2000-02-29");
    }
}
