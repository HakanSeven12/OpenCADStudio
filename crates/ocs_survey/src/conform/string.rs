//! The string conformance report (kerb, barrier, edge line): each
//! as-built shot against a design string (a 3D polyline or a feature
//! line): its chainage, how far it is off the string square to it in plan
//! (signed, IN toward the road and OUT away from it) and how far it is
//! above or below the string's level there, less a depth.
//!
//! Shots past either end of the string are flagged as such, never given
//! an offset to the end vertex. Runs of shots further apart than a gap
//! distance are separated by a line in the table.

use super::{signed, Align, Column, Report, Stats, Tolerance, Verdict, DIFF_DECIMALS};
pub use super::surface::{Chainage, Shot};

use std::f64::consts::TAU;

/// One vertex of a design string.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub east: f64,
    pub north: f64,
    pub level: f64,
    /// The bulge of the piece from this vertex to the next: 0 for a
    /// straight, the tangent of a quarter of the arc's angle otherwise,
    /// positive anticlockwise.
    pub bulge: f64,
}

#[derive(Clone, Copy, Debug)]
enum Piece {
    Straight,
    /// Centre, radius, the angle of the start from the centre, and the
    /// signed sweep (positive anticlockwise).
    Arc { centre: [f64; 2], radius: f64, start: f64, sweep: f64 },
}

/// A piece of the string, in coordinates relative to the string's
/// origin so survey coordinates keep their precision.
#[derive(Clone, Copy, Debug)]
struct Segment {
    a: [f64; 2],
    b: [f64; 2],
    za: f64,
    zb: f64,
    /// Chainage along the string at `a`.
    from: f64,
    length: f64,
    piece: Piece,
}

/// How near counts as on: a millionth of a drawing unit.
const EPS: f64 = 1e-6;

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn norm(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}

/// The offset of `d` (from a point on the string) square to direction
/// `t` (a unit vector): positive right, negative left.
fn right_of(t: [f64; 2], d: [f64; 2]) -> f64 {
    t[1] * d[0] - t[0] * d[1]
}

impl Segment {
    /// The unit direction of travel `s` along the piece.
    fn tangent(&self, s: f64) -> [f64; 2] {
        match self.piece {
            Piece::Straight => {
                let d = sub(self.b, self.a);
                [d[0] / self.length, d[1] / self.length]
            }
            Piece::Arc { radius, start, sweep, .. } => {
                let phi = start + sweep.signum() * s / radius;
                let k = sweep.signum();
                [-k * phi.sin(), k * phi.cos()]
            }
        }
    }

    /// The point `s` along the piece.
    fn point(&self, s: f64) -> [f64; 2] {
        match self.piece {
            Piece::Straight => {
                let t = self.tangent(0.0);
                [self.a[0] + t[0] * s, self.a[1] + t[1] * s]
            }
            Piece::Arc { centre, radius, start, sweep } => {
                let phi = start + sweep.signum() * s / radius;
                [centre[0] + radius * phi.cos(), centre[1] + radius * phi.sin()]
            }
        }
    }

    fn level(&self, s: f64) -> f64 {
        self.za + (self.zb - self.za) * (s / self.length)
    }

    /// Where `p` is square to the piece: how far along it, and its offset
    /// (positive right); none when it is not square to it.
    fn foot(&self, p: [f64; 2]) -> Option<(f64, f64)> {
        match self.piece {
            Piece::Straight => {
                let t = self.tangent(0.0);
                let s = dot(sub(p, self.a), t);
                if s < -EPS || s > self.length + EPS {
                    return None;
                }
                let s = s.clamp(0.0, self.length);
                Some((s, right_of(t, sub(p, self.point(s)))))
            }
            Piece::Arc { centre, radius, start, sweep } => {
                let d = sub(p, centre);
                let r = norm(d);
                let k = sweep.signum();
                if r < EPS {
                    // At the centre every point of the arc is as near: take
                    // its start, so a lone arc still places the shot.
                    return Some((0.0, -k * radius));
                }
                let mut angle = (k * (d[1].atan2(d[0]) - start)).rem_euclid(TAU);
                if angle > TAU - EPS / radius {
                    angle = 0.0;
                }
                let s = angle * radius;
                if s > self.length + EPS {
                    return None;
                }
                // Anticlockwise, the centre is on the left: outside it is right.
                Some((s.min(self.length), k * (r - radius)))
            }
        }
    }
}

/// A design string: straights and arcs in plan, its level graded evenly
/// along each piece.
#[derive(Clone, Debug)]
pub struct DesignString {
    origin: [f64; 2],
    segments: Vec<Segment>,
    closed: bool,
}

/// Where a shot is along the string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Square to the string (or off a bend between two pieces).
    On,
    /// Before its start.
    PastStart,
    /// After its end.
    PastEnd,
}

/// What [`DesignString::locate`] finds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Located {
    pub place: Place,
    /// Chainage along the string from its start; past the start it is
    /// negative, past the end more than the length, measured along the
    /// end's direction.
    pub along: f64,
    /// Offset from the string, positive right of its direction; none past
    /// either end.
    pub offset: Option<f64>,
    /// The string's level there; none past either end.
    pub level: Option<f64>,
    /// The plan distance to the string (to the end vertex past an end).
    pub distance: f64,
}

impl DesignString {
    /// The string through `vertices` (a closed one returns to the first);
    /// none without two vertices apart in plan.
    pub fn new(vertices: &[Vertex], closed: bool) -> Option<DesignString> {
        let first = vertices.first()?;
        let origin = [first.east, first.north];
        let mut points: Vec<Vertex> = Vec::new();
        for v in vertices {
            match points.last_mut() {
                Some(last) if (v.east - last.east).hypot(v.north - last.north) < EPS => last.bulge = v.bulge,
                _ => points.push(*v),
            }
        }
        if closed && points.len() > 2 {
            let (a, b) = (points[0], points[points.len() - 1]);
            if (a.east - b.east).hypot(a.north - b.north) >= EPS {
                points.push(Vertex { bulge: 0.0, ..a });
            }
        }
        let mut segments = Vec::new();
        let mut from = 0.0;
        for w in points.windows(2) {
            let a = [w[0].east - origin[0], w[0].north - origin[1]];
            let b = [w[1].east - origin[0], w[1].north - origin[1]];
            let chord = norm(sub(b, a));
            let bulge = w[0].bulge;
            let (piece, length) = if bulge.abs() < 1e-12 || !bulge.is_finite() {
                (Piece::Straight, chord)
            } else {
                let sweep = 4.0 * bulge.atan();
                let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let left = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
                let h = chord / 2.0 * (1.0 - bulge * bulge) / (2.0 * bulge);
                let centre = [mid[0] + left[0] * h, mid[1] + left[1] * h];
                let start = (a[1] - centre[1]).atan2(a[0] - centre[0]);
                (Piece::Arc { centre, radius, start, sweep }, radius * sweep.abs())
            };
            segments.push(Segment { a, b, za: w[0].level, zb: w[1].level, from, length, piece });
            from += length;
        }
        (!segments.is_empty()).then_some(DesignString { origin, segments, closed: closed && points.len() > 3 })
    }

    /// Its length in plan.
    pub fn length(&self) -> f64 {
        self.segments.last().map_or(0.0, |s| s.from + s.length)
    }

    /// The point (easting, northing) and unit direction at `along`
    /// (clamped to the string).
    pub fn at(&self, along: f64) -> ([f64; 2], [f64; 2]) {
        let along = along.clamp(0.0, self.length());
        let seg = self.segments.iter().find(|s| along <= s.from + s.length).unwrap_or(&self.segments[self.segments.len() - 1]);
        let p = seg.point(along - seg.from);
        ([p[0] + self.origin[0], p[1] + self.origin[1]], seg.tangent(along - seg.from))
    }

    /// Where the shot at (`east`, `north`) is along the string.
    pub fn locate(&self, east: f64, north: f64) -> Located {
        let p = [east - self.origin[0], north - self.origin[1]];
        // (distance, along, offset, level)
        let mut best: Option<(f64, f64, f64, f64)> = None;
        let mut consider = |c: (f64, f64, f64, f64)| {
            if best.is_none_or(|b| c.0 < b.0 - 1e-12) {
                best = Some(c);
            }
        };
        for seg in &self.segments {
            if let Some((s, offset)) = seg.foot(p) {
                consider((offset.abs(), seg.from + s, offset, seg.level(s)));
            }
        }
        // Off a bend: the vertex between two pieces is the nearest point,
        // on the outside of the bend.
        let n = self.segments.len();
        let joints = if self.closed { 0..n } else { 1..n };
        for j in joints {
            let (inp, out) = (&self.segments[(j + n - 1) % n], &self.segments[j]);
            let d = sub(p, out.a);
            let (t0, t1) = (inp.tangent(inp.length), out.tangent(0.0));
            let mut t = [t0[0] + t1[0], t0[1] + t1[1]];
            if norm(t) < 1e-9 {
                t = t0;
            }
            let t = [t[0] / norm(t), t[1] / norm(t)];
            let distance = norm(d);
            let side = right_of(t, d);
            consider((distance, out.from, if side < 0.0 { -distance } else { distance }, out.za));
        }
        if !self.closed {
            let (first, last) = (&self.segments[0], &self.segments[n - 1]);
            let start_d = sub(p, first.a);
            let before = dot(start_d, first.tangent(0.0));
            if before < -EPS && best.is_none_or(|b| norm(start_d) < b.0 - 1e-12) {
                return Located { place: Place::PastStart, along: before, offset: None, level: None, distance: norm(start_d) };
            }
            let end_d = sub(p, last.b);
            let after = dot(end_d, last.tangent(last.length));
            if after > EPS && best.is_none_or(|b| norm(end_d) < b.0 - 1e-12) {
                return Located { place: Place::PastEnd, along: self.length() + after, offset: None, level: None, distance: norm(end_d) };
            }
        }
        let (distance, along, offset, level) = best.expect("a string's shot is square to a piece, off a bend or past an end");
        Located { place: Place::On, along, offset: Some(offset), level: Some(level), distance }
    }
}

/// Which side of the string, looking along its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Where the road is, from the string: a shot that way is IN, the
/// other way OUT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadSide {
    Left,
    Right,
    /// The side the alignment is on.
    FromAlignment,
}

/// How far a shot may be off the string in plan, in millimetres: toward
/// the road (in) and away from it (out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sideways {
    pub inward: f64,
    pub outward: f64,
}

impl Default for Sideways {
    /// ±20 mm.
    fn default() -> Self {
        Sideways { inward: 20.0, outward: 20.0 }
    }
}

/// Where an offset sits against its tolerance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InOut {
    In,
    Within,
    Out,
}

/// How to check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How far below the design string the measured point is, in drawing
    /// units (negative above: -0.150 for a top 150 mm above the string).
    pub depth: f64,
    /// Above and below, in millimetres.
    pub level: Tolerance,
    pub sideways: Sideways,
    pub road: RoadSide,
    /// Only shots from this chainage (the alignment's, else the string's).
    pub start: Option<f64>,
    /// Only shots up to this chainage.
    pub end: Option<f64>,
    /// Runs of shots further apart than this along the string (drawing
    /// units) are separated in the table; 0 for none.
    pub gap: f64,
    /// Shots further than this from the string (drawing units) are not
    /// this string's: left out. None to list every shot.
    pub search: Option<f64>,
    /// Millimetres in one drawing unit (1000 in a metre drawing).
    pub mm_per_unit: f64,
}

/// One row of the report.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub east: f64,
    pub north: f64,
    pub place: Place,
    /// Chainage along the string (see [`Located::along`]).
    pub along: f64,
    /// The chainage the report shows: the alignment's when one is given
    /// (none where the shot is not square to it), else `along`.
    pub chainage: Option<f64>,
    /// Off the string in millimetres, positive right of its direction.
    pub offset_mm: Option<f64>,
    pub sideways: Option<InOut>,
    pub measured: Option<f64>,
    /// The design level here: the string's level less the depth.
    pub design: Option<f64>,
    /// Measured minus design, in millimetres.
    pub diff_mm: Option<f64>,
    pub level: Option<Verdict>,
}

impl Row {
    /// The result column: `OK`, or what is wrong (`OUT HIGH`, `PAST END`).
    pub fn result(&self) -> String {
        match self.place {
            Place::PastStart => return "PAST START".into(),
            Place::PastEnd => return "PAST END".into(),
            Place::On => {}
        }
        let mut words = Vec::new();
        match self.sideways {
            Some(InOut::In) => words.push("IN"),
            Some(InOut::Out) => words.push("OUT"),
            _ => {}
        }
        match (self.measured, self.level) {
            (None, _) => words.push("NO LEVEL"),
            (_, Some(Verdict::Above)) => words.push("HIGH"),
            (_, Some(Verdict::Below)) => words.push("LOW"),
            _ => {}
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
    /// In order along the string (along the alignment's chainage when the
    /// string runs against it).
    pub rows: Vec<Row>,
    /// Where the road is, as used.
    pub road: Side,
    /// With an alignment: whether the string runs against its chainage
    /// (none when the string is not square to it where looked at).
    pub against: Option<bool>,
    /// Shots outside the start / end chainages: left out.
    pub outside_limits: usize,
    /// Shots further than the search distance from the string: left out.
    pub beyond_search: usize,
}

/// The side the alignment is on from the string, and whether the string
/// runs against the alignment's chainage; none when the string is not
/// square to the alignment where it is looked at.
fn alignment_side(string: &DesignString, chainage: Chainage<'_>) -> Option<(Side, bool)> {
    let length = string.length();
    let side = [0.5, 0.25, 0.75, 0.1, 0.9].iter().find_map(|f| {
        let (p, t) = string.at(length * f);
        let right = [t[1], -t[0]];
        let here = chainage(p[0], p[1])?.1;
        let step = (length * 0.01).clamp(1e-3, 0.5);
        let there = chainage(p[0] + right[0] * step, p[1] + right[1] * step)?.1;
        Some(if there.abs() > here.abs() { Side::Left } else { Side::Right })
    })?;
    let ch = |f: f64| {
        let (p, _) = string.at(length * f);
        chainage(p[0], p[1]).map(|c| c.0)
    };
    let against = match (ch(0.25), ch(0.75)) {
        (Some(a), Some(b)) => b < a,
        _ => false,
    };
    Some((side, against))
}

/// Checks each shot against `string`, less the depth; with an alignment,
/// `chainage` gives each shot's chainage and offset from it.
pub fn check(shots: &[Shot], string: &DesignString, chainage: Option<Chainage<'_>>, settings: &Settings) -> Checked {
    let from_alignment = chainage.and_then(|c| alignment_side(string, c));
    let road = match settings.road {
        RoadSide::Left => Side::Left,
        RoadSide::Right => Side::Right,
        RoadSide::FromAlignment => from_alignment.map_or(Side::Left, |s| s.0),
    };
    let against = from_alignment.is_some_and(|s| s.1);
    // Offsets are + right; a tolerance on them, above being right.
    let tolerance = match road {
        Side::Left => Tolerance { above: settings.sideways.outward, below: settings.sideways.inward },
        Side::Right => Tolerance { above: settings.sideways.inward, below: settings.sideways.outward },
    };

    let mut checked = Checked { rows: Vec::new(), road, against: from_alignment.map(|s| s.1), outside_limits: 0, beyond_search: 0 };
    for s in shots {
        let at = string.locate(s.east, s.north);
        if settings.search.is_some_and(|d| at.distance > d + EPS) {
            checked.beyond_search += 1;
            continue;
        }
        let shown = match chainage {
            Some(f) => f(s.east, s.north).map(|c| c.0),
            None => Some(at.along),
        };
        let inside = |ch: Option<f64>| match ch {
            Some(ch) => settings.start.is_none_or(|a| ch >= a - EPS) && settings.end.is_none_or(|b| ch <= b + EPS),
            None => settings.start.is_none() && settings.end.is_none(),
        };
        if !inside(shown) {
            checked.outside_limits += 1;
            continue;
        }
        let offset_mm = at.offset.map(|o| o * settings.mm_per_unit);
        let sideways = offset_mm.map(|o| match (Verdict::of(o, tolerance), road) {
            (Verdict::Within, _) => InOut::Within,
            (Verdict::Above, Side::Left) | (Verdict::Below, Side::Right) => InOut::Out,
            _ => InOut::In,
        });
        let design = at.level.map(|z| z - settings.depth);
        let diff_mm = match (s.level, design) {
            (Some(m), Some(d)) => Some((m - d) * settings.mm_per_unit),
            _ => None,
        };
        checked.rows.push(Row {
            id: s.id.clone(),
            east: s.east,
            north: s.north,
            place: at.place,
            along: at.along,
            chainage: shown,
            offset_mm,
            sideways,
            measured: s.level,
            design,
            diff_mm,
            level: diff_mm.map(|d| Verdict::of(d, settings.level)),
        });
    }
    checked.rows.sort_by(|a, b| a.along.total_cmp(&b.along));
    if against {
        checked.rows.reverse();
    }
    checked
}

/// What the header names; nothing is filled in that the user did not
/// give or the drawing does not hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    /// The design string's name (a feature line's name, or what the
    /// polyline is).
    pub string: String,
    pub alignment: Option<String>,
    /// Which points: "All points" or a point group's name.
    pub points: String,
    /// The unit drawing lengths are in, after a number (`m`), if known.
    pub unit: String,
    pub reported_by: Option<String>,
}

/// The finished report of `checked`, against a string `length` long.
/// Coordinates, levels and chainages are written to `decimals`;
/// differences in millimetres to one decimal.
pub fn report(checked: &Checked, length: f64, header: &Header, settings: &Settings, decimals: usize) -> Report {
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
        ("Design string".to_string(), format!("{} ({} long)", header.string, unit(length))),
    ];
    match &header.alignment {
        Some(a) => {
            head.push(("Alignment".into(), a.clone()));
            head.push(("Chainage".into(), "along the alignment".into()));
            let direction = match checked.against {
                Some(false) => "with the alignment (chainage rising along the string)",
                Some(true) => "against the alignment (chainage falling along the string); rows in chainage order",
                None => "not found (the string is not square to the alignment)",
            };
            head.push(("String direction".into(), direction.into()));
        }
        None => head.push(("Chainage".into(), "along the string, from its start".into())),
    }
    let side = match checked.road {
        Side::Left => "left",
        Side::Right => "right",
    };
    let from = if settings.road == RoadSide::FromAlignment && header.alignment.is_some() { ", from the alignment" } else { "" };
    head.push(("Road side".into(), format!("{side} of the string{from} (IN is toward the road)")));
    head.push(("Points".into(), format!("{} ({} shots listed)", header.points, rows.len())));
    if settings.start.is_some() || settings.end.is_some() {
        let ch = |v: Option<f64>| v.map_or_else(|| "-".to_string(), |v| format!("{v:.decimals$}"));
        head.push(("Checked from / to".into(), format!("{} to {}", ch(settings.start), ch(settings.end))));
    }
    if let Some(d) = settings.search {
        head.push(("Search distance".into(), unit(d)));
    }
    head.push(("Depth below design".into(), unit(settings.depth)));
    head.push((
        "Tolerance in / out".into(),
        format!("-{:.1} mm in, +{:.1} mm out", settings.sideways.inward, settings.sideways.outward),
    ));
    head.push((
        "Tolerance level".into(),
        format!("+{:.1} mm above, -{:.1} mm below", settings.level.above, settings.level.below),
    ));
    if settings.gap > 0.0 {
        head.push(("Gap between runs".into(), unit(settings.gap)));
    }
    if let Some(by) = header.reported_by.as_ref().filter(|b| !b.trim().is_empty()) {
        head.push(("Reported by".into(), by.trim().to_string()));
    }

    let mut columns = vec![Column::new("Point", Align::Left)];
    for h in ["Chainage", "Easting", "Northing", "Offset (mm)", "Measured", "Design", "Diff (mm)"] {
        columns.push(Column::new(h, Align::Right));
    }
    columns.push(Column::new("Result", Align::Left));

    let number = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.decimals$}"));
    let mm = |v: Option<f64>| v.map_or_else(String::new, |v| signed(v, DIFF_DECIMALS));
    let table = rows
        .iter()
        .map(|r| {
            vec![
                r.id.clone(),
                number(r.chainage),
                format!("{:.decimals$}", r.east),
                format!("{:.decimals$}", r.north),
                mm(r.offset_mm),
                number(r.measured),
                number(r.design),
                mm(r.diff_mm),
                r.result(),
            ]
        })
        .collect();

    let mut breaks = Vec::new();
    if settings.gap > 0.0 {
        for (k, w) in rows.windows(2).enumerate() {
            let apart = (w[1].along - w[0].along).abs();
            if apart > settings.gap + EPS {
                breaks.push((k + 1, format!("gap of {} along the string", unit(apart))));
            }
        }
    }

    let offsets: Vec<f64> = rows.iter().filter_map(|r| r.offset_mm).collect();
    let tolerance = match checked.road {
        Side::Left => Tolerance { above: settings.sideways.outward, below: settings.sideways.inward },
        Side::Right => Tolerance { above: settings.sideways.inward, below: settings.sideways.outward },
    };
    let (right, left) = match checked.road {
        Side::Left => ("Out past tolerance", "In past tolerance"),
        Side::Right => ("In past tolerance", "Out past tolerance"),
    };
    let diffs: Vec<f64> = rows.iter().filter_map(|r| r.diff_mm).collect();

    let mut notes = Vec::new();
    let count = |p: Place| rows.iter().filter(|r| r.place == p).count();
    let (before, after) = (count(Place::PastStart), count(Place::PastEnd));
    if before + after > 0 {
        notes.push(format!("{before} shot(s) past the start and {after} past the end of the string: listed, not compared."));
    }
    let no_level = rows.iter().filter(|r| r.place == Place::On && r.measured.is_none()).count();
    if no_level > 0 {
        notes.push(format!("{no_level} shot(s) with no level: offset only."));
    }
    if header.alignment.is_some() {
        let none = rows.iter().filter(|r| r.chainage.is_none()).count();
        if none > 0 {
            notes.push(format!("{none} shot(s) beyond the ends of the alignment: no chainage."));
        }
    }
    if checked.outside_limits > 0 {
        notes.push(format!("{} shot(s) outside the chainages checked: left out.", checked.outside_limits));
    }
    if checked.beyond_search > 0 {
        notes.push(format!("{} shot(s) further than the search distance from the string: left out.", checked.beyond_search));
    }
    notes.push(
        "Offset = square to the string in plan: + right, - left of its direction. IN is toward the road, OUT away from it."
            .into(),
    );
    notes.push("Diff = measured - design: + is high, - is low. A shot on the limit is inside.".into());

    Report {
        title: "String conformance report".into(),
        header: head,
        columns,
        rows: table,
        statistics: vec![
            (
                "Offset from the string (mm, + right, - left)".into(),
                Stats::of(&offsets, tolerance).map(|s| s.worded(right, left)),
            ),
            ("Level difference (mm)".into(), Stats::of(&diffs, settings.level)),
        ],
        notes,
        breaks,
    }
}

#[cfg(test)]
#[path = "string_tests.rs"]
mod tests;
