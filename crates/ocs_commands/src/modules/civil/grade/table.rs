//! The table of the work, as CSV and as text.
//!
//! Every gap is in the table: the chainage it starts at, the chainage it
//! ends at, and why it is there. A gap at the very end of a line has no
//! row after it to put the break before, so it is given at the end of the
//! table instead.

use ocs_survey::conform::{csv, text, Align, Column, Report};

use super::extend::{Extended, GradePoint};

/// The table of the work: the chainage, the side, the offset and the level
/// of the start line, the grade, the offset and the level of the new line,
/// and the difference to the string the grade met.
///
/// The numbers are given to `decimals` decimal places. Where the work
/// stopped and started again, the reason is given as well: the gap is
/// written as a line of its own before the row that follows it.
pub fn table(extended: &Extended, decimals: usize) -> String {
    let (report, end_gaps) = build(extended, decimals);
    let mut out = csv(&report);
    // A gap at the very end of a line has no row after it to put the
    // break before, so it is written at the end of the table.
    for gap in &end_gaps {
        let field = format!("# {gap}");
        out.push_str(&format!("{}\r\n", csv_field(&field)));
    }
    out
}

/// The table of the work as text, to read and to print.
pub fn report(extended: &Extended, decimals: usize) -> String {
    let (report, _) = build(extended, decimals);
    text(&report)
}

/// The report of the work, and the gaps at the very end of the lines.
fn build(extended: &Extended, decimals: usize) -> (Report, Vec<String>) {
    let mut report = Report {
        title: "Grade".to_string(),
        header: Vec::new(),
        columns: vec![
            Column::new("Chainage", Align::Right),
            Column::new("Side", Align::Left),
            Column::new("Start offset", Align::Right),
            Column::new("Start level", Align::Right),
            Column::new("Grade %", Align::Right),
            Column::new("New offset", Align::Right),
            Column::new("New level", Align::Right),
            Column::new("Difference", Align::Right),
        ],
        rows: Vec::new(),
        statistics: Vec::new(),
        notes: Vec::new(),
        breaks: Vec::new(),
    };
    let mut end_gaps: Vec<String> = Vec::new();
    // The checking step, and the note that a gap shorter than it may be
    // missed.
    if let Some(step) = extended.checking_step {
        report.header.push((
            "Checking step".to_string(),
            format!("{} m", number(step, decimals)),
        ));
        report.notes.push(format!(
            "a gap shorter than the checking step of {} m may be missed",
            number(step, decimals)
        ));
    }
    for line in &extended.lines {
        // The rows of this line, piece by piece: no row reaches over a
        // gap in the line.
        let first_row = report.rows.len();
        let mut chainages: Vec<f64> = Vec::new();
        for piece in &line.pieces {
            for point in &piece.points {
                chainages.push(point.chainage);
                report.rows.push(row(point, decimals));
            }
        }
        // A gap where the line stopped and started again, with the reason
        // in plain words, before the row that follows it.
        for gap in &line.gaps {
            let label = format!(
                "gap from {} to {}: {}",
                number(gap.from, decimals),
                number(gap.to, decimals),
                gap.reason
            );
            match chainages.iter().position(|c| *c >= gap.to) {
                Some(at) => {
                    if !report.breaks.iter().any(|(_, other)| other == &label) {
                        report.breaks.push((first_row + at, label));
                    }
                }
                None => {
                    // The gap is at the end of the line: there is no row
                    // after it to put the break before.
                    if !end_gaps.contains(&label) {
                        end_gaps.push(label.clone());
                        report.notes.push(label);
                    }
                }
            }
        }
    }
    // How far the straight line between two chainages is from the true
    // place, so that the user can see whether the chainages are too far
    // apart.
    for line in &extended.lines {
        let side = super::extend::side_word(line.side);
        if line.deviation.plan > 0.0 {
            report.notes.push(format!(
                "{side}: the straight line between two chainages is up to {} m from the true place in plan, at chainage {}",
                number(line.deviation.plan, decimals),
                number(line.deviation.plan_at, decimals)
            ));
        }
        if line.deviation.level > 0.0 {
            report.notes.push(format!(
                "{side}: the straight line between two chainages is up to {} m from the true place in level, at chainage {}",
                number(line.deviation.level, decimals),
                number(line.deviation.level_at, decimals)
            ));
        }
    }
    (report, end_gaps)
}

/// One row of the table.
fn row(point: &GradePoint, decimals: usize) -> Vec<String> {
    let difference = match point.difference {
        Some(value) => format!("{value:.decimals$}"),
        None => "-".to_string(),
    };
    vec![
        format!("{:.decimals$}", point.chainage),
        super::extend::side_word(point.side).to_string(),
        format!("{:.decimals$}", point.start_offset),
        format!("{:.decimals$}", point.start_level),
        format!("{:.decimals$}", point.grade),
        format!("{:.decimals$}", point.new_offset),
        format!("{:.decimals$}", point.new_level),
        difference,
    ]
}

/// A number to the decimals of the table.
fn number(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

/// One CSV field, quoted when it holds a comma, a quote or a line break.
///
/// The program's own CSV writer puts a break before a row, and a gap at
/// the very end of a line has no row after it, so that one is written
/// here. The writer's own quoting is not public, so it is done again.
fn csv_field(cell: &str) -> String {
    if cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}
