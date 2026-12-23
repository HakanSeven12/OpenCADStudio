//! The mass table of one pair of surfaces: a row per section with its cut
//! and fill areas, the volumes from the section before, the running totals
//! and the mass ordinate (running cut less running fill).

use ocs_survey::conform::{signed, Align, Column, Report};

use super::job::{Job, Results};
use super::stations::Source;

/// The headings, in column order; the text report and the drawn table share
/// them. The curve correction columns come only when it was made.
fn columns(curve: bool) -> Vec<Column> {
    let mut c = vec![
        Column::new("Chainage", Align::Right),
        Column::new("Cut area", Align::Right),
        Column::new("Fill area", Align::Right),
        Column::new("Cut volume", Align::Right),
        Column::new("Fill volume", Align::Right),
    ];
    if curve {
        c.push(Column::new("Curve cut", Align::Right));
        c.push(Column::new("Curve fill", Align::Right));
    }
    c.extend([Column::new("Total cut", Align::Right), Column::new("Total fill", Align::Right), Column::new("Mass", Align::Right), Column::new("Note", Align::Left)]);
    c
}

/// The mass table of pair `k` of `job`. `shown` turns a raw chainage into the
/// one read on the alignment (after station equations); `header` comes first.
pub fn table(job: &Job, results: &Results, k: usize, shown: &dyn Fn(f64) -> f64, decimals: usize, header: Vec<(String, String)>) -> Report {
    let pair = &job.pairs[k];
    let fixed = |v: f64| format!("{v:.decimals$}");
    let mut rows = Vec::with_capacity(results.sections.len());
    let (mut total_cut, mut total_fill, mut correction_cut, mut correction_fill) = (0.0, 0.0, 0.0, 0.0);
    for (n, section) in results.sections.iter().enumerate() {
        let areas = &results.areas[k][n];
        let step = n.checked_sub(1).map(|m| results.steps[k][m]);
        if let Some(s) = step {
            total_cut += s.cut_total();
            total_fill += s.fill_total();
            correction_cut += s.cut_correction;
            correction_fill += s.fill_correction;
        }
        let volume = |v: Option<f64>| v.map(fixed).unwrap_or_default();
        let mut row = vec![fixed(shown(section.chainage)), fixed(areas.cut), fixed(areas.fill), volume(step.map(|s| s.cut_total())), volume(step.map(|s| s.fill_total()))];
        if job.curve {
            row.push(step.map(|s| signed(s.cut_correction, decimals)).unwrap_or_default());
            row.push(step.map(|s| signed(s.fill_correction, decimals)).unwrap_or_default());
        }
        let mut note = Vec::new();
        if job.stations.get(n).is_some_and(|s| s.source == Source::KeyPoint) {
            note.push("key point".to_string());
        }
        for g in &areas.gaps {
            note.push(format!("no {} from {} to {}", g.missing.join(", "), fixed(g.from), fixed(g.to)));
        }
        row.extend([fixed(total_cut), fixed(total_fill), signed(total_cut - total_fill, decimals), note.join("; ")]);
        rows.push(row);
    }
    let mut notes = vec![
        format!("Cut is where {} is below {}, fill where it is above.", pair.design, pair.base),
        format!("Total cut {} m3, total fill {} m3, net {} m3 (fill less cut).", fixed(total_cut), fixed(total_fill), signed(total_fill - total_cut, decimals)),
        "Volumes are end areas: the mean of the two areas times the distance along the alignment from the section before.".to_string(),
    ];
    if job.curve {
        notes.push(format!("Curve correction (included above): cut {} m3, fill {} m3.", signed(correction_cut, decimals), signed(correction_fill, decimals)));
    }
    if results.areas[k].iter().any(|a| !a.gaps.is_empty()) {
        notes.push("Where a surface is missing in a section that part is left out of its areas.".to_string());
    }
    Report { title: format!("Section volumes: {} to {}", pair.base, pair.design), header, columns: columns(job.curve), rows, statistics: Vec::new(), notes, breaks: Vec::new() }
}
