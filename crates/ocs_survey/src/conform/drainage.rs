//! The drainage conformance report (pipes and pits): each as-built pipe
//! shot against the nearest design pipe line (a 3D string or a 2-point
//! line at invert level): its chainage along the pipe, how far it is off
//! the line square to it in plan, how far it is above or below the
//! line's level there, and the as-built grade from the shot before it
//! against the design grade over the same run.
//!
//! The grade is taken over at least [`MIN_RUN_M`] along the pipe: a shot
//! closer than that to the last one graded gets no grade, so two shots of
//! the same spot don't give a nonsense grade. Grades are in %, positive
//! falling along the pipe's drawn direction (the flow direction).
//!
//! Shots past either end of their pipe are flagged, never compared with
//! the end. Pits are compared centre to centre in [`super::drainage_pits`].

use super::string::{DesignString, Place};
pub use super::surface::Shot;
use super::{signed, Align, Column, Report, Stats, Tolerance, Verdict, DIFF_DECIMALS};

/// The shortest run along a pipe a grade is taken over, in metres.
pub const MIN_RUN_M: f64 = 1.0;

/// Grades (in %) are printed, and judged, to this many decimals.
pub const GRADE_DECIMALS: usize = 2;

/// How near counts as the same distance: a millionth of a drawing unit.
const EPS: f64 = 1e-6;

/// One design pipe: its name for the report and its line, drawn in the
/// flow direction, at invert level.
#[derive(Clone, Debug)]
pub struct Pipe {
    pub name: String,
    pub line: DesignString,
}

/// What the check is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How far a shot may be off the line in plan, either side, in mm.
    pub plan: f64,
    /// How far a shot may be above / below the design level, in mm.
    pub level: Tolerance,
    /// How far the as-built grade may be from the design grade, either
    /// way, in % (0.5 lets 0.50 % to 1.50 % on a 1.00 % pipe).
    pub grade: f64,
    /// How far above the invert the shots were taken (on top of the
    /// pipe, say), in drawing units; 0 for shots on the invert.
    pub height: f64,
    /// A shot further than this from every pipe (drawing units) is not
    /// matched to one: left out and counted.
    pub search: f64,
    /// Millimetres in one drawing unit (1000 in a metre drawing).
    pub mm_per_unit: f64,
}

impl Default for Settings {
    /// ±50 mm in plan, ±10 mm level, ±0.5 % grade, shots on the invert,
    /// 1 m search, a metre drawing.
    fn default() -> Self {
        Settings {
            plan: 50.0,
            level: Tolerance { above: 10.0, below: 10.0 },
            grade: 0.5,
            height: 0.0,
            search: 1.0,
            mm_per_unit: 1000.0,
        }
    }
}

impl Settings {
    /// [`MIN_RUN_M`] in drawing units.
    pub fn min_run(&self) -> f64 {
        MIN_RUN_M * 1000.0 / self.mm_per_unit
    }
}

/// The grade from an earlier shot on the same pipe to this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Grade {
    /// The point ID of the shot the grade is taken from.
    pub from: String,
    /// The run along the pipe between the two, in drawing units.
    pub run: f64,
    /// The as-built grade in %, + falling along the pipe.
    pub measured: f64,
    /// The design grade over the same run in %.
    pub design: f64,
    /// Above = steeper than design, below = flatter.
    pub verdict: Verdict,
}

impl Grade {
    /// As-built minus design, in %.
    pub fn diff(&self) -> f64 {
        self.measured - self.design
    }
}

/// One row of the report.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Which pipe (index into the pipes given).
    pub pipe: usize,
    pub id: String,
    pub east: f64,
    pub north: f64,
    pub place: Place,
    /// Chainage along the pipe from its start (see
    /// [`super::string::Located::along`]).
    pub along: f64,
    /// Off the line in millimetres, positive right of its direction; none
    /// past either end.
    pub offset_mm: Option<f64>,
    pub plan: Option<Verdict>,
    pub measured: Option<f64>,
    /// The design level of the shot: the invert plus the height.
    pub design: Option<f64>,
    /// Measured minus design, in millimetres.
    pub diff_mm: Option<f64>,
    pub level: Option<Verdict>,
    pub grade: Option<Grade>,
}

impl Row {
    /// The result column: `OK`, or what is wrong (`OFF LINE HIGH`,
    /// `FLAT`, `PAST END`).
    pub fn result(&self) -> String {
        match self.place {
            Place::PastStart => return "PAST START".into(),
            Place::PastEnd => return "PAST END".into(),
            Place::On => {}
        }
        let mut words = Vec::new();
        if matches!(self.plan, Some(Verdict::Above | Verdict::Below)) {
            words.push("OFF LINE");
        }
        match (self.measured, self.level) {
            (None, _) => words.push("NO LEVEL"),
            (_, Some(Verdict::Above)) => words.push("HIGH"),
            (_, Some(Verdict::Below)) => words.push("LOW"),
            _ => {}
        }
        if let Some(g) = &self.grade {
            let falls_back = super::printed_to(g.measured, GRADE_DECIMALS) < 0.0 && g.design > 0.0;
            match g.verdict {
                Verdict::Above => words.push("STEEP"),
                Verdict::Below if falls_back => words.push("BACK FALL"),
                Verdict::Below => words.push("FLAT"),
                Verdict::Within => {}
            }
        }
        if words.is_empty() {
            "OK".into()
        } else {
            words.join(" ")
        }
    }

    /// Nothing wrong with it.
    pub fn ok(&self) -> bool {
        self.result() == "OK"
    }
}

/// What a check found.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// Pipe by pipe in the order given, along each pipe.
    pub rows: Vec<Row>,
    /// Shots further than the search distance from every pipe: left out.
    pub unmatched: usize,
}

/// Checks each shot against the nearest pipe within the search distance
/// and grades each pipe's shots in order along it.
pub fn check(shots: &[Shot], pipes: &[Pipe], settings: &Settings) -> Checked {
    let mut checked = Checked { rows: Vec::new(), unmatched: 0 };
    let plan = Tolerance { above: settings.plan, below: settings.plan };
    for s in shots {
        // The nearest pipe; on a tie (a shot at a pit, on the end of one
        // pipe and the start of the next) the one it is square to.
        let mut best: Option<(usize, super::string::Located)> = None;
        for (k, pipe) in pipes.iter().enumerate() {
            let at = pipe.line.locate(s.east, s.north);
            let better = match &best {
                None => true,
                Some((_, b)) => {
                    at.distance < b.distance - EPS
                        || (at.distance <= b.distance + EPS && at.place == Place::On && b.place != Place::On)
                }
            };
            if better {
                best = Some((k, at));
            }
        }
        let Some((pipe, at)) = best.filter(|(_, at)| at.distance <= settings.search + EPS) else {
            checked.unmatched += 1;
            continue;
        };
        let offset_mm = at.offset.map(|o| o * settings.mm_per_unit);
        let design = at.level.map(|z| z + settings.height);
        let diff_mm = match (s.level, design) {
            (Some(m), Some(d)) => Some((m - d) * settings.mm_per_unit),
            _ => None,
        };
        checked.rows.push(Row {
            pipe,
            id: s.id.clone(),
            east: s.east,
            north: s.north,
            place: at.place,
            along: at.along,
            offset_mm,
            plan: offset_mm.map(|o| Verdict::of(o, plan)),
            measured: s.level,
            design,
            diff_mm,
            level: diff_mm.map(|d| Verdict::of(d, settings.level)),
            grade: None,
        });
    }
    checked.rows.sort_by(|a, b| a.pipe.cmp(&b.pipe).then(a.along.total_cmp(&b.along)));

    // Grades: from the last graded shot (or the pipe's first) to the next
    // one at least the minimum run further along.
    let grade_tolerance = Tolerance { above: settings.grade, below: settings.grade };
    let min_run = settings.min_run();
    let mut anchor: Option<usize> = None;
    for k in 0..checked.rows.len() {
        let row = &checked.rows[k];
        if anchor.is_some_and(|a| checked.rows[a].pipe != row.pipe) {
            anchor = None;
        }
        let (Place::On, Some(measured), Some(design)) = (row.place, row.measured, row.design) else {
            continue;
        };
        let Some(a) = anchor else {
            anchor = Some(k);
            continue;
        };
        let from = &checked.rows[a];
        let run = row.along - from.along;
        if run < min_run - EPS {
            continue;
        }
        let (Some(fm), Some(fd)) = (from.measured, from.design) else { continue };
        let measured_grade = (fm - measured) / run * 100.0;
        let design_grade = (fd - design) / run * 100.0;
        let grade = Grade {
            from: from.id.clone(),
            run,
            measured: measured_grade,
            design: design_grade,
            verdict: Verdict::of_to(measured_grade - design_grade, grade_tolerance, GRADE_DECIMALS),
        };
        checked.rows[k].grade = Some(grade);
        anchor = Some(k);
    }
    checked
}

/// What the header names; nothing is filled in that the user did not
/// give or the drawing does not hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    /// Where the design pipes came from (`Layer DRAIN-DESIGN, 4 pipes`).
    pub pipes: String,
    /// Which points: "All points" or a point group's name.
    pub points: String,
    /// The unit drawing lengths are in, after a number (`m`), if known.
    pub unit: String,
    pub reported_by: Option<String>,
}

/// The pipe's design grade end to end, in %, + falling along it.
fn pipe_grade(line: &DesignString) -> Option<f64> {
    let length = line.length();
    let start = line.locate(line.at(0.0).0[0], line.at(0.0).0[1]).level?;
    let (end_point, _) = line.at(length);
    let end = line.locate(end_point[0], end_point[1]).level?;
    (length > EPS).then(|| (start - end) / length * 100.0)
}

/// The finished pipe report of `checked`. Coordinates, levels and
/// chainages are written to `decimals`; differences in millimetres to
/// one decimal, grades in % to two.
pub fn report(checked: &Checked, pipes: &[Pipe], header: &Header, settings: &Settings, decimals: usize) -> Report {
    let rows = &checked.rows;
    let unit = |v: f64| {
        if header.unit.is_empty() {
            format!("{v:.decimals$}")
        } else {
            format!("{v:.decimals$} {}", header.unit)
        }
    };
    let mut head = vec![
        ("Date".to_string(), header.date.clone()),
        ("Drawing".to_string(), header.drawing.clone()),
        ("Design pipes".to_string(), header.pipes.clone()),
        ("Points".to_string(), format!("{} ({} shots listed)", header.points, rows.len())),
        ("Shots matched".to_string(), format!("to the nearest pipe within {}", unit(settings.search))),
    ];
    if settings.height != 0.0 {
        head.push(("Shots above invert".into(), unit(settings.height)));
    }
    head.push(("Tolerance plan".into(), format!("{:.1} mm either side of the line", settings.plan)));
    head.push((
        "Tolerance level".into(),
        format!("+{:.1} mm above, -{:.1} mm below", settings.level.above, settings.level.below),
    ));
    head.push((
        "Tolerance grade".into(),
        format!("{:.2} % either side of the design grade, taken over at least {:.1} m", settings.grade, MIN_RUN_M),
    ));
    if let Some(by) = header.reported_by.as_ref().filter(|b| !b.trim().is_empty()) {
        head.push(("Reported by".into(), by.trim().to_string()));
    }

    let mut columns = vec![Column::new("Pipe", Align::Left), Column::new("Point", Align::Left)];
    for h in ["Chainage", "Easting", "Northing", "Offset (mm)", "Measured", "Design", "Diff (mm)", "Grade %", "Design %"] {
        columns.push(Column::new(h, Align::Right));
    }
    columns.push(Column::new("Result", Align::Left));

    let number = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.decimals$}"));
    let mm = |v: Option<f64>| v.map_or_else(String::new, |v| signed(v, DIFF_DECIMALS));
    let pct = |v: Option<f64>| v.map_or_else(String::new, |v| signed(v, GRADE_DECIMALS));
    let table = rows
        .iter()
        .map(|r| {
            vec![
                pipes[r.pipe].name.clone(),
                r.id.clone(),
                format!("{:.decimals$}", r.along),
                format!("{:.decimals$}", r.east),
                format!("{:.decimals$}", r.north),
                mm(r.offset_mm),
                number(r.measured),
                number(r.design),
                mm(r.diff_mm),
                pct(r.grade.as_ref().map(|g| g.measured)),
                pct(r.grade.as_ref().map(|g| g.design)),
                r.result(),
            ]
        })
        .collect();

    let mut breaks = Vec::new();
    for (k, r) in rows.iter().enumerate() {
        if k == 0 || rows[k - 1].pipe != r.pipe {
            let pipe = &pipes[r.pipe];
            let grade = pipe_grade(&pipe.line).map_or_else(String::new, |g| format!("; design grade {} %", signed(g, GRADE_DECIMALS)));
            breaks.push((k, format!("pipe {}: {} long{grade}", pipe.name, unit(pipe.line.length()))));
        }
    }

    let offsets: Vec<f64> = rows.iter().filter_map(|r| r.offset_mm).collect();
    let diffs: Vec<f64> = rows.iter().filter_map(|r| r.diff_mm).collect();
    let grades: Vec<f64> = rows.iter().filter_map(|r| r.grade.as_ref().map(Grade::diff)).collect();

    let mut notes = Vec::new();
    let count = |p: Place| rows.iter().filter(|r| r.place == p).count();
    let (before, after) = (count(Place::PastStart), count(Place::PastEnd));
    if before + after > 0 {
        notes.push(format!("{before} shot(s) past the start and {after} past the end of their pipe: listed, not compared."));
    }
    let no_level = rows.iter().filter(|r| r.place == Place::On && r.measured.is_none()).count();
    if no_level > 0 {
        notes.push(format!("{no_level} shot(s) with no level: offset only."));
    }
    let unmatched_pipes = (0..pipes.len()).filter(|k| !rows.iter().any(|r| r.pipe == *k)).count();
    if unmatched_pipes > 0 {
        notes.push(format!("{unmatched_pipes} design pipe(s) with no shots."));
    }
    if checked.unmatched > 0 {
        notes.push(format!(
            "{} shot(s) further than {} from every pipe: left out.",
            checked.unmatched,
            unit(settings.search)
        ));
    }
    notes.push("Offset = square to the pipe line in plan: + right, - left of its drawn direction.".into());
    notes.push("Diff = measured - design: + is high, - is low. A shot on the limit is inside.".into());
    notes.push(format!(
        "Grade = from the last graded shot at least {MIN_RUN_M:.1} m back along the same pipe, + falling along the pipe's drawn (flow) direction. STEEP / FLAT = steeper / flatter than design past the tolerance; BACK FALL = falling the wrong way."
    ));

    Report {
        title: "Drainage conformance report: pipes".into(),
        header: head,
        columns,
        rows: table,
        statistics: vec![
            ("Offset from the pipe line (mm, + right, - left)".into(), Stats::of(&offsets, Tolerance { above: settings.plan, below: settings.plan }).map(|s| s.worded("Out to the right", "Out to the left"))),
            ("Level difference (mm)".into(), Stats::of(&diffs, settings.level)),
            (
                "Grade difference (%, as-built - design)".into(),
                Stats::of_to(&grades, Tolerance { above: settings.grade, below: settings.grade }, GRADE_DECIMALS)
                    .map(|s| s.worded("Too steep", "Too flat")),
            ),
        ],
        notes,
        breaks,
    }
}

#[cfg(test)]
#[path = "drainage_tests.rs"]
mod tests;
