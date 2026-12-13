//! The point conformance report (pits, piles, bolts, set-out points): each
//! as-built shot against the design point it is paired with, in plan and
//! in level.
//!
//! Shots are paired with design points by the nearest design point (in
//! plan or in 3D) within a search distance, by the shot's description
//! naming the design point's ID, or by description first and nearest for
//! the rest. Every shot is reported: a design point shot twice has two
//! rows.
//! The plan difference is judged as dE and dN, as chainage and offset
//! differences from an alignment, or as the radial (2D) distance; the
//! level difference against tolerances above and below, or not at all for
//! a plan-only check. Design points with no shot and shots with no design
//! point are listed at the end, never dropped.

use super::{signed, Align, Column, Report, Stats, Tolerance, Verdict, DIFF_DECIMALS};

pub use super::surface::Chainage;

/// A design point or an as-built shot.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub id: String,
    /// A shot's description: the design point's ID when the crew typed it
    /// (pairing by description).
    pub code: Option<String>,
    pub east: f64,
    pub north: f64,
    /// None when the point has no level.
    pub level: Option<f64>,
}

/// How shots are paired with design points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pairing {
    /// The nearest design point, within the search distance.
    Nearest,
    /// The design point whose ID is the shot's description, or its
    /// description's first word (case ignored).
    Description,
    /// By description; a shot whose description names no design point,
    /// the nearest within the search distance.
    DescriptionThenNearest,
}

/// How the plan difference is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// dE and dN, each against the plan tolerance (a square about the
    /// design point).
    EastNorth,
    /// Chainage and offset differences from an alignment, each against
    /// the plan tolerance.
    ChainageOffset,
    /// The 2D distance against the plan tolerance (a circle).
    Radial,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub pairing: Pairing,
    pub method: Method,
    /// Drawing units; 0 for no limit.
    pub search: f64,
    /// Nearest measured in 3D (in plan when a point has no level).
    pub three_d: bool,
    /// Millimetres, each way.
    pub plan: f64,
    /// Millimetres above and below; none for a plan-only check.
    pub level: Option<Tolerance>,
    /// Millimetres in a drawing unit.
    pub mm_per_unit: f64,
}

/// How a shot was paired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Description,
    Nearest,
}

/// A shot against its design point. Differences are as-built minus
/// design, in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Indexes into the design points and the shots.
    pub design: usize,
    pub shot: usize,
    pub by: By,
    pub de: f64,
    pub dn: f64,
    /// The design point's chainage and offset (drawing units), with
    /// [`Method::ChainageOffset`]; none off the ends of the alignment.
    pub chainage: Option<(f64, f64)>,
    /// Chainage and offset differences, with [`Method::ChainageOffset`]
    /// when both points have them.
    pub dch: Option<f64>,
    pub doff: Option<f64>,
    pub distance: f64,
    /// None when the level is not checked or a point has no level.
    pub dz: Option<f64>,
    /// What is past its tolerance, in the result column's words (`dE`,
    /// `HIGH`, `NO LEVEL` ...); empty when the shot is OK.
    pub faults: Vec<&'static str>,
}

impl Row {
    /// The result column: `OK`, or what is past its tolerance.
    pub fn result(&self) -> String {
        if self.faults.is_empty() {
            "OK".to_string()
        } else {
            self.faults.join(" ")
        }
    }

    pub fn ok(&self) -> bool {
        self.faults.is_empty()
    }
}

/// The pairs, and what was left unpaired.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    /// In design point order, then shot order.
    pub rows: Vec<Row>,
    /// Design points (indexes) with no shot.
    pub no_shot: Vec<usize>,
    /// Shots (indexes) with no design point.
    pub no_design: Vec<usize>,
}

/// Whether the shot's description names the design point `id`: the whole
/// description or its first word, case and blanks ignored.
fn names(code: Option<&str>, id: &str) -> bool {
    let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else { return false };
    let id = id.trim();
    code.eq_ignore_ascii_case(id) || code.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case(id))
}

/// How far apart `a` and `b` are: in plan, or in 3D when asked and both
/// have a level.
fn distance(a: &Point, b: &Point, three_d: bool) -> f64 {
    let plan = (a.east - b.east).hypot(a.north - b.north);
    match (three_d, a.level, b.level) {
        (true, Some(z0), Some(z1)) => plan.hypot(z1 - z0),
        _ => plan,
    }
}

/// The design point nearest `shot` among `candidates`; the first of equals.
fn nearest(design: &[Point], shot: &Point, three_d: bool, candidates: impl Iterator<Item = usize>) -> Option<(usize, f64)> {
    candidates
        .map(|d| (d, distance(&design[d], shot, three_d)))
        .fold(None, |best: Option<(usize, f64)>, (d, dist)| match best {
            Some((_, b)) if b <= dist => best,
            _ => Some((d, dist)),
        })
}

/// Pairs each shot with a design point as `settings` says, and compares
/// the two; `chainage` reads an alignment's chainage and offset (needed by
/// [`Method::ChainageOffset`]: without it, those rows say `NO CHAINAGE`).
pub fn check(design: &[Point], shots: &[Point], chainage: Option<Chainage<'_>>, settings: &Settings) -> Checked {
    let mut pairs: Vec<(usize, usize, By)> = Vec::new();
    let mut no_design = Vec::new();
    for (s, shot) in shots.iter().enumerate() {
        let three_d = settings.three_d;
        let by_code = match settings.pairing {
            Pairing::Description | Pairing::DescriptionThenNearest => {
                nearest(design, shot, three_d, (0..design.len()).filter(|&d| names(shot.code.as_deref(), &design[d].id)))
                    .map(|(d, _)| (d, By::Description))
            }
            Pairing::Nearest => None,
        };
        let found = by_code.or_else(|| match settings.pairing {
            Pairing::Nearest | Pairing::DescriptionThenNearest => nearest(design, shot, three_d, 0..design.len())
                .filter(|&(_, dist)| settings.search <= 0.0 || dist <= settings.search + 1e-9)
                .map(|(d, _)| (d, By::Nearest)),
            Pairing::Description => None,
        });
        match found {
            Some((d, by)) => pairs.push((d, s, by)),
            None => no_design.push(s),
        }
    }
    pairs.sort_by_key(|&(d, s, _)| (d, s));
    let no_shot = (0..design.len()).filter(|d| !pairs.iter().any(|p| p.0 == *d)).collect();

    let mm = settings.mm_per_unit;
    let read = |p: &Point| chainage.and_then(|c| c(p.east, p.north));
    let plan_tolerance = Tolerance { above: settings.plan, below: settings.plan };
    let rows = pairs
        .into_iter()
        .map(|(d, s, by)| {
            let (a, b) = (&design[d], &shots[s]);
            let de = (b.east - a.east) * mm;
            let dn = (b.north - a.north) * mm;
            let distance = de.hypot(dn);
            let mut faults = Vec::new();
            let (mut at, mut dch, mut doff) = (None, None, None);
            match settings.method {
                Method::EastNorth => {
                    for (v, word) in [(de, "dE"), (dn, "dN")] {
                        if Verdict::of(v, plan_tolerance) != Verdict::Within {
                            faults.push(word);
                        }
                    }
                }
                Method::Radial => {
                    if Verdict::of(distance, plan_tolerance) != Verdict::Within {
                        faults.push("2D");
                    }
                }
                Method::ChainageOffset => {
                    at = read(a);
                    match (at, read(b)) {
                        (Some((c0, o0)), Some((c1, o1))) => {
                            let (x, y) = ((c1 - c0) * mm, (o1 - o0) * mm);
                            dch = Some(x);
                            doff = Some(y);
                            for (v, word) in [(x, "dCh"), (y, "dOff")] {
                                if Verdict::of(v, plan_tolerance) != Verdict::Within {
                                    faults.push(word);
                                }
                            }
                        }
                        _ => faults.push("NO CHAINAGE"),
                    }
                }
            }
            let mut dz = None;
            if let Some(t) = settings.level {
                match (a.level, b.level) {
                    (Some(z0), Some(z1)) => {
                        let v = (z1 - z0) * mm;
                        dz = Some(v);
                        match Verdict::of(v, t) {
                            Verdict::Within => {}
                            verdict => faults.push(verdict.word()),
                        }
                    }
                    _ => faults.push("NO LEVEL"),
                }
            }
            Row { design: d, shot: s, by, de, dn, chainage: at, dch, doff, distance, dz, faults }
        })
        .collect();
    Checked { rows, no_shot, no_design }
}

/// What the report's header says besides the tolerances.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    /// What the design points and the shots are (a point group's name,
    /// `All other points`).
    pub design: String,
    pub shots: String,
    /// The alignment, with [`Method::ChainageOffset`].
    pub alignment: Option<String>,
    /// The drawing unit's mark (`m`).
    pub unit: String,
    pub reported_by: Option<String>,
}

/// The report of `checked`; coordinates and levels to `decimals`.
pub fn report(design: &[Point], shots: &[Point], checked: &Checked, header: &Header, settings: &Settings, decimals: usize) -> Report {
    let unit = |v: f64| {
        if header.unit.is_empty() {
            format!("{v:.decimals$}")
        } else {
            format!("{v:.decimals$} {}", header.unit)
        }
    };
    let rows = &checked.rows;
    let mut head = vec![
        ("Date".to_string(), header.date.clone()),
        ("Drawing".to_string(), header.drawing.clone()),
        ("Design points".to_string(), format!("{} ({} points)", header.design, design.len())),
        ("As-built points".to_string(), format!("{} ({} shots)", header.shots, shots.len())),
    ];
    let within = if settings.search > 0.0 { format!("within {}", unit(settings.search)) } else { "with no distance limit".to_string() };
    let nearest = format!("the nearest design point in {} {within}", if settings.three_d { "3D" } else { "plan" });
    let pairing = match settings.pairing {
        Pairing::Nearest => nearest,
        Pairing::Description => "the shot's description is the design point's ID".to_string(),
        Pairing::DescriptionThenNearest => format!("the shot's description is the design point's ID, else {nearest}"),
    };
    head.push(("Pairing".into(), pairing));
    let plan = settings.plan;
    let check = match settings.method {
        Method::EastNorth => format!("dE and dN, each +/-{plan:.1} mm"),
        Method::ChainageOffset => format!("chainage and offset differences, each +/-{plan:.1} mm"),
        Method::Radial => format!("radial (2D) distance, {plan:.1} mm"),
    };
    head.push(("Plan tolerance".into(), check));
    if let Some(a) = &header.alignment {
        head.push(("Alignment".into(), a.clone()));
    }
    head.push((
        "Level tolerance".into(),
        match settings.level {
            Some(t) => format!("+{:.1} mm above, -{:.1} mm below", t.above, t.below),
            None => "not checked (plan only)".into(),
        },
    ));
    if let Some(by) = header.reported_by.as_ref().filter(|b| !b.trim().is_empty()) {
        head.push(("Reported by".into(), by.trim().to_string()));
    }

    let by_chainage = settings.method == Method::ChainageOffset;
    let level = settings.level.is_some();
    let mut columns = vec![Column::new("Design", Align::Left), Column::new("As-built", Align::Left)];
    let mut right = vec!["Easting", "Northing"];
    if by_chainage {
        right.extend(["Chainage", "Offset", "dCh (mm)", "dOff (mm)"]);
    } else {
        right.extend(["dE (mm)", "dN (mm)"]);
    }
    right.push("2D (mm)");
    if level {
        right.extend(["Design Z", "As-built Z", "dZ (mm)"]);
    }
    columns.extend(right.into_iter().map(|h| Column::new(h, Align::Right)));
    columns.push(Column::new("Result", Align::Left));

    let number = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.decimals$}"));
    let mm = |v: Option<f64>| v.map_or_else(String::new, |v| signed(v, DIFF_DECIMALS));
    // One row of the table: the design point (or none), the shot (or
    // none), the row compared (or none) and the result.
    let line = |d: Option<&Point>, s: Option<&Point>, row: Option<&Row>, result: String| {
        let at = d.or(s).expect("a design point or a shot");
        let mut cells = vec![
            d.map_or_else(String::new, |p| p.id.clone()),
            s.map_or_else(String::new, |p| p.id.clone()),
            format!("{:.decimals$}", at.east),
            format!("{:.decimals$}", at.north),
        ];
        if by_chainage {
            let ch = row.and_then(|r| r.chainage);
            cells.extend([number(ch.map(|c| c.0)), number(ch.map(|c| c.1)), mm(row.and_then(|r| r.dch)), mm(row.and_then(|r| r.doff))]);
        } else {
            cells.extend([mm(row.map(|r| r.de)), mm(row.map(|r| r.dn))]);
        }
        cells.push(row.map_or_else(String::new, |r| format!("{:.1}", r.distance)));
        if level {
            cells.extend([number(d.and_then(|p| p.level)), number(s.and_then(|p| p.level)), mm(row.and_then(|r| r.dz))]);
        }
        cells.push(result);
        cells
    };
    let mut table: Vec<Vec<String>> = rows.iter().map(|r| line(Some(&design[r.design]), Some(&shots[r.shot]), Some(r), r.result())).collect();
    let mut breaks = Vec::new();
    if !checked.no_shot.is_empty() {
        breaks.push((table.len(), "design points with no shot".to_string()));
        table.extend(checked.no_shot.iter().map(|&d| line(Some(&design[d]), None, None, "NO SHOT".into())));
    }
    if !checked.no_design.is_empty() {
        breaks.push((table.len(), "shots with no design point".to_string()));
        table.extend(checked.no_design.iter().map(|&s| line(None, Some(&shots[s]), None, "NO DESIGN".into())));
    }

    let plan_tolerance = Tolerance { above: plan, below: plan };
    let stats = |what: &str, values: Vec<f64>, words: (&'static str, &'static str)| {
        (what.to_string(), Stats::of(&values, plan_tolerance).map(|s| s.worded(words.0, words.1)))
    };
    let mut statistics = match settings.method {
        Method::EastNorth => vec![
            stats("dE (mm, + east)", rows.iter().map(|r| r.de).collect(), ("Too far east", "Too far west")),
            stats("dN (mm, + north)", rows.iter().map(|r| r.dn).collect(), ("Too far north", "Too far south")),
        ],
        Method::ChainageOffset => vec![
            stats("dCh (mm, + ahead)", rows.iter().filter_map(|r| r.dch).collect(), ("Too far ahead", "Too far back")),
            stats("dOff (mm, + right)", rows.iter().filter_map(|r| r.doff).collect(), ("Too far right", "Too far left")),
        ],
        Method::Radial => vec![stats("2D distance (mm)", rows.iter().map(|r| r.distance).collect(), ("Too far", ""))],
    };
    if let Some(t) = settings.level {
        let dz: Vec<f64> = rows.iter().filter_map(|r| r.dz).collect();
        statistics.push(("dZ (mm, + high)".into(), Stats::of(&dz, t)));
    }

    let mut notes = Vec::new();
    let paired = |by: By| rows.iter().filter(|r| r.by == by).count();
    if settings.pairing == Pairing::DescriptionThenNearest {
        notes.push(format!(
            "{} shot(s) paired by description, {} by the nearest design point.",
            paired(By::Description),
            paired(By::Nearest)
        ));
    }
    let twice = (0..design.len()).filter(|d| rows.iter().filter(|r| r.design == *d).count() > 1).count();
    if twice > 0 {
        notes.push(format!("{twice} design point(s) shot more than once: each shot has its own row."));
    }
    notes.push(format!(
        "{} design point(s) with no shot; {} shot(s) with no design point.",
        checked.no_shot.len(),
        checked.no_design.len()
    ));
    if by_chainage {
        let none = rows.iter().filter(|r| r.dch.is_none()).count();
        if none > 0 {
            notes.push(format!("{none} pair(s) beyond the ends of the alignment: no chainage, not compared in plan."));
        }
    }
    if level {
        let none = rows.iter().filter(|r| r.dz.is_none()).count();
        if none > 0 {
            notes.push(format!("{none} pair(s) with no level on the design point or the shot: plan only."));
        }
    }
    notes.push(if by_chainage {
        "Easting / Northing are the design point's (the shot's when it has none); Chainage / Offset the design point's.".into()
    } else {
        "Easting / Northing are the design point's (the shot's when it has none).".into()
    });
    notes.push("Differences are as-built - design: + is east, north, ahead, right, high. A shot on the limit is inside.".into());

    Report {
        title: "Point conformance report".into(),
        header: head,
        columns,
        rows: table,
        statistics,
        notes,
        breaks,
    }
}

#[cfg(test)]
#[path = "point_tests.rs"]
mod tests;
