//! SURFACETIE: batters from a base string down or up to a target surface,
//! kept live.
//!
//! Batters start along the base string (a 3D polyline, feature line or
//! survey figure) at every interval and at every vertex, square to the
//! string, on one side or both. Each goes down at the fill grade where the
//! string is above the target surface and up at the cut grade where it is
//! below, until it meets the surface: its daylight point
//! (`batter_daylight`, on the exact line cut of the surface). At a corner
//! on the outside of the turn the batters fan round the vertex (round
//! corners) or run on until they meet (square corners: one batter along the
//! corner's bisector, at the grade that keeps both faces at their grade).
//! On the inside of a turn one batter runs along the bisector, where the
//! two faces meet, and the daylight string's loops past it are cut off.
//!
//! The daylight strings (and the batter lines, when asked for) are 3D
//! polylines in an anonymous block drawn by one reference at the origin. The
//! reference keeps the base string, the target surface and the settings
//! (XDATA [`SURFACE_TIE_APP`]); when either changes, the block's polylines
//! are worked out again, and so is the tie's own TIN surface, when it has
//! one. EXPLODE leaves the plain 3D polylines, for export. A station whose
//! batter finds no daylight is left out, the daylight string breaks there,
//! and the report lists it.

use document::classes::aec::civil as c3d;
use document::entities::{Block, BlockEnd, ExtendedEntityData, Insert, Polyline3D};
use document::tables::BlockRecord;
use document::types::{Vector2, Vector3};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use ocs_model::entities::civil::{drawing_point, engine_point, engine_tin};

/// The application name under which a tie keeps what it is made from.
pub const SURFACE_TIE_APP: &str = "OCS_SURFACETIE";

/// The XDATA record's first value: what the reference is.
const KIND: &str = "SURFACETIE";

/// Below this cosine of half a corner's turn (a turn of more than about
/// 157°) a square corner is fanned instead: its batter would run on too far.
const MITRE_MIN: f64 = 0.2;

/// Chainages closer than this are one place.
pub(crate) const SAME: f64 = 1e-9;

/// The most batters in one corner's fan.
const FAN_MAX: usize = 360;

/// Which side of the base string, looking along it, the batters go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TieSide {
    Left,
    Right,
    Both,
}

/// How the batters go round the outside of a corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corners {
    /// A fan of batters round the vertex.
    Round,
    /// The two faces run on until they meet.
    Square,
}

/// How a tie is worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TieSettings {
    pub side: TieSide,
    /// Rise per unit of plan distance in cut, and fall in fill (1 in 4 is 0.25).
    pub cut_grade: f64,
    pub fill_grade: f64,
    /// Plan distance between batters along the base string.
    pub interval: f64,
    pub corners: Corners,
    /// The chainages the batters start and stop at: along the base string,
    /// or along the alignment when the tie has one. `None`: its start or end.
    pub start: Option<f64>,
    pub stop: Option<f64>,
    /// The longest a batter runs in plan.
    pub max_distance: f64,
    /// Whether the batter lines are drawn too.
    pub batter_lines: bool,
}

/// What a tie is worked out from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TieLink {
    pub base: Handle,
    pub target: Handle,
    /// The alignment the start and stop chainages are measured along.
    pub alignment: Option<Handle>,
    /// The tie's own TIN surface (base string, daylight strings and batter
    /// lines), when it has one.
    pub surface: Option<Handle>,
    pub settings: TieSettings,
}

/// The slope as typed: `1 in 4`, `4:1` (horizontal to vertical) or `25%`.
/// Returns the grade (0.25 for each of those).
pub fn parse_slope(text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase();
    let number = |s: &str| {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    let grade = if let Some(percent) = text.strip_suffix('%') {
        number(percent)? / 100.0
    } else if let Some((rise, run)) = text.split_once(" in ") {
        number(rise)? / number(run)?
    } else if let Some((run, rise)) = text.split_once(':') {
        number(rise)? / number(run)?
    } else {
        return None;
    };
    (grade.is_finite() && grade > 0.0).then_some(grade)
}

/// The tie a reference keeps, if it is one.
pub fn link_of(entity: &EntityType) -> Option<TieLink> {
    let EntityType::Insert(_) = entity else {
        return None;
    };
    let record = entity
        .common()
        .extended_data
        .records()
        .iter()
        .find(|record| record.application_name == SURFACE_TIE_APP)?;
    let mut values = record.values.iter();
    match values.next()? {
        XDataValue::String(kind) if kind == KIND => {}
        _ => return None,
    }
    let mut handle = || match values.next() {
        Some(XDataValue::Handle(h)) => Some(*h),
        _ => None,
    };
    let (base, target, alignment, surface) = (handle()?, handle()?, handle()?, handle()?);
    let mut integer = || match values.next() {
        Some(XDataValue::Integer16(v)) => Some(*v),
        _ => None,
    };
    let (side, flags) = (integer()?, integer()?);
    let mut real = || match values.next() {
        Some(XDataValue::Real(v)) => Some(*v),
        _ => None,
    };
    let (cut_grade, fill_grade, interval, start, stop, max_distance) =
        (real()?, real()?, real()?, real()?, real()?, real()?);
    let side = match side {
        0 => TieSide::Left,
        1 => TieSide::Right,
        _ => TieSide::Both,
    };
    let some = |h: Handle| (h != Handle::NULL).then_some(h);
    Some(TieLink {
        base,
        target,
        alignment: some(alignment),
        surface: some(surface),
        settings: TieSettings {
            side,
            cut_grade,
            fill_grade,
            interval,
            corners: if flags & 1 != 0 {
                Corners::Square
            } else {
                Corners::Round
            },
            start: (flags & 8 != 0).then_some(start),
            stop: (flags & 16 != 0).then_some(stop),
            max_distance,
            batter_lines: flags & 2 != 0,
        },
    })
}

fn xdata_of(link: &TieLink) -> Vec<XDataValue> {
    let s = &link.settings;
    let flags = i16::from(s.corners == Corners::Square)
        | if s.batter_lines { 2 } else { 0 }
        | if s.start.is_some() { 8 } else { 0 }
        | if s.stop.is_some() { 16 } else { 0 };
    let side = match s.side {
        TieSide::Left => 0,
        TieSide::Right => 1,
        TieSide::Both => 2,
    };
    vec![
        XDataValue::String(KIND.into()),
        XDataValue::Handle(link.base),
        XDataValue::Handle(link.target),
        XDataValue::Handle(link.alignment.unwrap_or(Handle::NULL)),
        XDataValue::Handle(link.surface.unwrap_or(Handle::NULL)),
        XDataValue::Integer16(side),
        XDataValue::Integer16(flags),
        XDataValue::Real(s.cut_grade),
        XDataValue::Real(s.fill_grade),
        XDataValue::Real(s.interval),
        XDataValue::Real(s.start.unwrap_or(0.0)),
        XDataValue::Real(s.stop.unwrap_or(0.0)),
        XDataValue::Real(s.max_distance),
    ]
}

/// Why a station has no daylight point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The batter does not reach the surface.
    OffSurface,
    /// The batter has not met the surface by the maximum distance or the
    /// surface's edge.
    NotReached,
    /// The batter passes the ground where the surface has a gap.
    InGap,
}

/// A station without a daylight point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissingStation {
    pub side: TieSide,
    /// Its chainage along the base string.
    pub chainage: f64,
    pub why: Missing,
}

/// One batter: where it starts and where it daylights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Batter {
    /// Its chainage along the base string.
    pub chainage: f64,
    pub base: Vector3,
    pub daylight: Vector3,
}

/// A daylight string and the batters along it.
#[derive(Clone, Debug, PartialEq)]
pub struct DaylightString {
    pub side: TieSide,
    pub points: Vec<Vector3>,
    pub closed: bool,
    /// The batters whose daylight points the string holds.
    pub batters: Vec<Batter>,
    /// The base string under it, from its first batter to its last.
    pub base: Vec<Vector3>,
}

/// A tie worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tie {
    pub strings: Vec<DaylightString>,
    pub missing: Vec<MissingStation>,
    /// Stations tried (a corner's fan counts each batter).
    pub stations: usize,
    /// Batters cut off where the daylight string looped past the inside of
    /// a corner.
    pub trimmed: usize,
}

/// A station to start batters from: one batter, or a fan round a corner.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Spec {
    /// A batter along `direction` (unit, in plan), its grades times `scale`;
    /// `valley` on the inside of a corner, where its two faces meet.
    Ray {
        chainage: f64,
        base: Vector3,
        direction: Vector2,
        scale: f64,
        valley: bool,
    },
    /// Batters turning from `from` (unit) through `turn` radians.
    Fan {
        chainage: f64,
        base: Vector3,
        from: Vector2,
        turn: f64,
    },
}

impl Spec {
    pub(crate) fn chainage(&self) -> f64 {
        match self {
            Spec::Ray { chainage, .. } | Spec::Fan { chainage, .. } => *chainage,
        }
    }

    pub(crate) fn base(&self) -> Vector3 {
        match self {
            Spec::Ray { base, .. } | Spec::Fan { base, .. } => *base,
        }
    }
}

/// A straight piece of the base string.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Segment {
    pub(crate) a: Vector3,
    pub(crate) b: Vector3,
    /// The chainage at `a`, and the plan length.
    pub(crate) from: f64,
    pub(crate) length: f64,
    /// Unit tangent in plan.
    pub(crate) tangent: Vector2,
}

impl Segment {
    pub(crate) fn at(&self, chainage: f64) -> Vector3 {
        let t = ((chainage - self.from) / self.length).clamp(0.0, 1.0);
        lerp(self.a, self.b, t)
    }
}

pub(crate) fn lerp(a: Vector3, b: Vector3, t: f64) -> Vector3 {
    Vector3::new(
        a.x + t * (b.x - a.x),
        a.y + t * (b.y - a.y),
        a.z + t * (b.z - a.z),
    )
}

pub(crate) fn rotate(v: Vector2, angle: f64) -> Vector2 {
    let (s, c) = angle.sin_cos();
    Vector2::new(c * v.x - s * v.y, s * v.x + c * v.y)
}

/// The base string's straight pieces (repeated points dropped), and whether
/// it closes (its last point on its first).
pub(crate) fn segments(points: &[Vector3]) -> (Vec<Segment>, bool) {
    let mut kept: Vec<Vector3> = Vec::with_capacity(points.len());
    for p in points {
        if kept
            .last()
            .is_none_or(|q: &Vector3| (p.x - q.x).hypot(p.y - q.y) > SAME)
        {
            kept.push(*p);
        }
    }
    let closed = kept.len() >= 4 && {
        let (f, l) = (kept[0], kept[kept.len() - 1]);
        (f.x - l.x).hypot(f.y - l.y) <= 1e-6
    };
    let mut out = Vec::new();
    let mut from = 0.0;
    for w in kept.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = (b.x - a.x).hypot(b.y - a.y);
        out.push(Segment {
            a,
            b,
            from,
            length,
            tangent: Vector2::new((b.x - a.x) / length, (b.y - a.y) / length),
        });
        from += length;
    }
    (out, closed)
}

/// The plan normal on `side` (Left or Right) of a tangent.
pub(crate) fn normal(tangent: Vector2, side: TieSide) -> Vector2 {
    match side {
        TieSide::Left => Vector2::new(-tangent.y, tangent.x),
        _ => Vector2::new(tangent.y, -tangent.x),
    }
}

/// The stations on one side, in order along the string. `keep` says
/// whether a chainage is in range; `ends` are the range's own ends on the
/// base string (stations are added there).
pub(crate) fn stations(
    segments: &[Segment],
    closed: bool,
    side: TieSide,
    settings: &TieSettings,
    ends: &[f64],
    keep: &dyn Fn(f64, Vector3) -> bool,
) -> Vec<Spec> {
    let mut out: Vec<Spec> = Vec::new();
    let n = segments.len();
    let ray = |chainage: f64, base: Vector3, direction: Vector2| Spec::Ray {
        chainage,
        base,
        direction,
        scale: 1.0,
        valley: false,
    };
    for (k, s) in segments.iter().enumerate() {
        let n_out = normal(s.tangent, side);
        if k > 0 || closed {
            let p = segments[if k > 0 { k - 1 } else { n - 1 }];
            let n_in = normal(p.tangent, side);
            let turn =
                (n_in.x * n_out.y - n_in.y * n_out.x).atan2(n_in.x * n_out.x + n_in.y * n_out.y);
            let half = (turn / 2.0).cos();
            let convex = n_in.x * s.tangent.x + n_in.y * s.tangent.y < 0.0;
            if turn.abs() < 1e-9 {
                out.push(ray(s.from, s.a, n_out));
            } else if convex && (settings.corners == Corners::Round || half < MITRE_MIN) {
                out.push(Spec::Fan {
                    chainage: s.from,
                    base: s.a,
                    from: n_in,
                    turn,
                });
            } else {
                let (x, y) = (n_in.x + n_out.x, n_in.y + n_out.y);
                let l = x.hypot(y);
                let direction = if l > 1e-12 {
                    Vector2::new(x / l, y / l)
                } else {
                    n_out
                };
                out.push(Spec::Ray {
                    chainage: s.from,
                    base: s.a,
                    direction,
                    scale: half.max(MITRE_MIN),
                    valley: !convex,
                });
            }
        } else {
            out.push(ray(s.from, s.a, n_out));
        }
        // Every interval, strictly between the vertices.
        let mut m = (s.from / settings.interval).floor() + 1.0;
        while m * settings.interval < s.from + s.length - SAME {
            let c = m * settings.interval;
            if c > s.from + SAME {
                out.push(ray(c, s.at(c), n_out));
            }
            m += 1.0;
        }
        if k + 1 == n && !closed {
            out.push(ray(s.from + s.length, s.b, n_out));
        }
    }
    for &c in ends {
        if out.iter().any(|spec| (spec.chainage() - c).abs() <= SAME) {
            continue;
        }
        if let Some(s) = segments
            .iter()
            .find(|s| c >= s.from - SAME && c <= s.from + s.length + SAME)
        {
            out.push(ray(c, s.at(c), normal(s.tangent, side)));
        }
    }
    // A stable sort: a fan keeps its batters' order.
    out.sort_by(|a, b| a.chainage().total_cmp(&b.chainage()));
    out.retain(|spec| keep(spec.chainage(), spec.base()));
    out
}

/// One batter tried.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tried {
    pub(crate) chainage: f64,
    pub(crate) base: Vector3,
    pub(crate) outcome: ocs_tin::BatterOutcome,
    /// The direction of a batter along an inside corner's valley.
    pub(crate) valley: Option<Vector2>,
}

pub(crate) fn batter(
    target: &ocs_tin::TriangleCut,
    base: Vector3,
    direction: Vector2,
    scale: f64,
    settings: &TieSettings,
) -> Result<ocs_tin::BatterOutcome, String> {
    let grades = ocs_tin::Batter {
        cut_grade: settings.cut_grade * scale,
        fill_grade: settings.fill_grade * scale,
        max_distance: settings.max_distance,
    };
    let direction = ocs_tin::Vector2::new(direction.x, direction.y);
    ocs_tin::batter_daylight(target, engine_point(base), direction, &grades).map_err(|e| e.0)
}

/// Every batter of one side, a fan's spread out at about the interval
/// along its daylight.
fn try_side(
    target: &ocs_tin::TriangleCut,
    specs: &[Spec],
    settings: &TieSettings,
) -> Result<Vec<Tried>, String> {
    let mut out = Vec::new();
    for spec in specs {
        match *spec {
            Spec::Ray {
                chainage,
                base,
                direction,
                scale,
                valley,
            } => out.push(Tried {
                chainage,
                base,
                outcome: batter(target, base, direction, scale, settings)?,
                valley: valley.then_some(direction),
            }),
            Spec::Fan {
                chainage,
                base,
                from,
                turn,
            } => {
                let first = batter(target, base, from, 1.0, settings)?;
                let reach = first
                    .daylight()
                    .map_or(settings.max_distance, |d| d.distance);
                let count =
                    ((turn.abs() * reach / settings.interval).ceil() as usize).clamp(1, FAN_MAX);
                out.push(Tried {
                    chainage,
                    base,
                    outcome: first,
                    valley: None,
                });
                for k in 1..=count {
                    let direction = rotate(from, turn * k as f64 / count as f64);
                    out.push(Tried {
                        chainage,
                        base,
                        outcome: batter(target, base, direction, 1.0, settings)?,
                        valley: None,
                    });
                }
            }
        }
    }
    Ok(out)
}

pub(crate) fn refused(error: document::error::DxfError) -> String {
    match error {
        document::error::DxfError::Parse(message) => message,
        error => error.to_string(),
    }
}

/// The plan crossing of segments `p q` and `r s`, as the fractions along
/// each, when they cross.
pub(crate) fn crossing(p: Vector3, q: Vector3, r: Vector3, s: Vector3) -> Option<(f64, f64)> {
    let (dx, dy, ex, ey) = (q.x - p.x, q.y - p.y, s.x - r.x, s.y - r.y);
    let den = dx * ey - dy * ex;
    if den.abs() < 1e-18 {
        return None;
    }
    let (fx, fy) = (r.x - p.x, r.y - p.y);
    let t = (fx * ey - fy * ex) / den;
    let u = (fx * dy - fy * dx) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// Cuts the loops out of a daylight string: where a piece crosses a later
/// one, the points between go and the crossing takes their place. Each
/// point carries the batter it is the daylight of (`None` at a crossing).
/// Returns how many batters went.
pub(crate) fn untangle(points: &mut Vec<(Option<usize>, Vector3)>, window: usize) -> usize {
    // Pieces that only touch (one's end on the other) are not a loop.
    let inside = |t: f64| t > 1e-9 && t < 1.0 - 1e-9;
    let mut gone = 0;
    let mut i = 0;
    while i + 3 < points.len() {
        let last = (i + window).min(points.len() - 1);
        let found = (i + 2..last).find_map(|j| {
            crossing(points[i].1, points[i + 1].1, points[j].1, points[j + 1].1)
                .filter(|&(t, u)| inside(t) && inside(u))
                .map(|(t, _)| (j, t))
        });
        match found {
            Some((j, t)) => {
                let x = lerp(points[i].1, points[i + 1].1, t);
                gone += points[i + 1..=j]
                    .iter()
                    .filter(|(b, _)| b.is_some())
                    .count();
                points.splice(i + 1..=j, [(None, x)]);
            }
            None => i += 1,
        }
    }
    gone
}

/// Which batters cross the valley of an inside corner near them (the line
/// along which its two faces meet, from the vertex to its daylight point):
/// past it they would run into the other face.
pub(crate) fn crosses_a_valley(
    tried: &[Tried],
    settings: &TieSettings,
    total: f64,
    closed: bool,
) -> Vec<bool> {
    let valleys: Vec<(f64, Vector3, Vector3)> = tried
        .iter()
        .filter_map(|t| {
            let direction = t.valley?;
            let end = t.outcome.daylight().map_or_else(
                || {
                    Vector3::new(
                        t.base.x + direction.x * settings.max_distance,
                        t.base.y + direction.y * settings.max_distance,
                        t.base.z,
                    )
                },
                |d| drawing_point(d.position),
            );
            Some((t.chainage, t.base, end))
        })
        .collect();
    let reach = 2.0 * settings.max_distance + settings.interval;
    let apart = |a: f64, b: f64| {
        let d = (a - b).abs();
        if closed {
            d.min(total - d)
        } else {
            d
        }
    };
    tried
        .iter()
        .map(|t| {
            let Some(d) = t.outcome.daylight().filter(|_| t.valley.is_none()) else {
                return false;
            };
            valleys.iter().any(|(c, v, e)| {
                apart(t.chainage, *c) <= reach
                    && crossing(t.base, drawing_point(d.position), *v, *e)
                        .is_some_and(|(along, on)| along > 1e-6 && along < 1.0 - 1e-6 && on > 1e-6)
            })
        })
        .collect()
}

/// The base string from chainage `from` to `to` (each in it).
pub(crate) fn base_between(segments: &[Segment], from: f64, to: f64) -> Vec<Vector3> {
    let mut out = Vec::new();
    for s in segments {
        let (a, b) = (s.from, s.from + s.length);
        if b < from - SAME || a > to + SAME {
            continue;
        }
        if out.is_empty() {
            out.push(s.at(from.max(a)));
        }
        if b <= to + SAME {
            out.push(s.b);
        } else {
            out.push(s.at(to));
        }
    }
    out.dedup_by(|p, q| (p.x - q.x).hypot(p.y - q.y) <= SAME);
    out
}

/// Works out the tie of base string `points` to the surface `target`.
/// `keep` says whether a station (chainage along the base string, point)
/// is in range; `ends` are the base string chainages the range ends at.
pub fn work_out(
    points: &[Vector3],
    target: &ocs_tin::TriangleCut,
    settings: &TieSettings,
    ends: &[f64],
    keep: &dyn Fn(f64, Vector3) -> bool,
) -> Result<Tie, String> {
    let (segments, closed) = segments(points);
    let Some(total) = segments.last().map(|s| s.from + s.length) else {
        return Err("the base string has no length".into());
    };
    let whole = ends.is_empty();
    let sides: &[TieSide] = match settings.side {
        TieSide::Both => &[TieSide::Left, TieSide::Right],
        TieSide::Left => &[TieSide::Left],
        TieSide::Right => &[TieSide::Right],
    };
    let window = 4 * (settings.max_distance / settings.interval).ceil().min(1e6) as usize + 8;
    let mut tie = Tie::default();
    for &side in sides {
        let specs = stations(&segments, closed, side, settings, ends, keep);
        let tried = try_side(target, &specs, settings)?;
        tie.stations += tried.len();
        let crosses = crosses_a_valley(&tried, settings, total, closed);
        tie.trimmed += crosses.iter().filter(|c| **c).count();
        // The runs of batters with a daylight point.
        let missing_before = tie.missing.len();
        let mut runs: Vec<Vec<usize>> = Vec::new();
        let mut run: Vec<usize> = Vec::new();
        for (k, t) in tried.iter().enumerate() {
            if crosses[k] {
                continue;
            }
            match t.outcome {
                ocs_tin::BatterOutcome::Daylight(_) => run.push(k),
                other => {
                    let why = match other {
                        ocs_tin::BatterOutcome::OffSurface => Missing::OffSurface,
                        ocs_tin::BatterOutcome::InGap { .. } => Missing::InGap,
                        _ => Missing::NotReached,
                    };
                    tie.missing.push(MissingStation {
                        side,
                        chainage: t.chainage,
                        why,
                    });
                    if !run.is_empty() {
                        runs.push(std::mem::take(&mut run));
                    }
                }
            }
        }
        // A closed string round the whole way: the run ends where it began.
        let ring = closed
            && whole
            && runs.is_empty()
            && !run.is_empty()
            && tie.missing.len() == missing_before;
        if !run.is_empty() {
            if closed && whole && !runs.is_empty() && runs[0].first() == Some(&0) {
                let first = runs.remove(0);
                run.extend(first);
            }
            runs.push(run);
        }
        for run in runs {
            let mut points: Vec<(Option<usize>, Vector3)> = run
                .iter()
                .map(|&k| {
                    (
                        Some(k),
                        tried[k]
                            .outcome
                            .daylight()
                            .map_or(Vector3::ZERO, |d| drawing_point(d.position)),
                    )
                })
                .collect();
            if ring {
                points.push(points[0]);
            }
            tie.trimmed += untangle(&mut points, window);
            if ring {
                points.pop();
            }
            let batters: Vec<Batter> = points
                .iter()
                .filter_map(|(k, p)| {
                    k.map(|k| Batter {
                        chainage: tried[k].chainage,
                        base: tried[k].base,
                        daylight: *p,
                    })
                })
                .collect();
            // Batters meeting at one daylight point (round a corner's valley) give it once.
            points.dedup_by(|p, q| {
                (p.1.x - q.1.x).hypot(p.1.y - q.1.y) <= SAME && (p.1.z - q.1.z).abs() <= SAME
            });
            let base = if ring {
                let mut b: Vec<Vector3> = segments.iter().map(|s| s.a).collect();
                b.push(segments[0].a);
                b
            } else {
                let (from, to) = (tried[run[0]].chainage, tried[run[run.len() - 1]].chainage);
                let mut b = if to >= from {
                    base_between(&segments, from, to)
                } else {
                    [
                        base_between(&segments, from, f64::INFINITY),
                        base_between(&segments, 0.0, to),
                    ]
                    .concat()
                };
                b.dedup_by(|p, q| (p.x - q.x).hypot(p.y - q.y) <= SAME);
                b
            };
            tie.strings.push(DaylightString {
                side,
                points: points.into_iter().map(|(_, p)| p).collect(),
                closed: ring,
                batters,
                base,
            });
        }
    }
    Ok(tie)
}

/// The plan area of a ring (signed: positive anticlockwise).
pub(crate) fn area(ring: &[Vector3]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| ring[i].x * ring[(i + 1) % n].y - ring[(i + 1) % n].x * ring[i].y)
        .sum::<f64>()
        / 2.0
}

/// The definitions of the tie's TIN surface: the base string, the daylight
/// strings and the batter lines as breaklines, the area of each string
/// shown and the rest hidden.
pub fn surface_definitions(tie: &Tie) -> Vec<c3d::TinDefinition> {
    surface_definitions_with(tie, Vec::new())
}

/// [`surface_definitions`] with more graded faces, each given as the rings
/// of one grading: each ring a breakline, the rings' area shown with the
/// tie's (a ring inside another one of the same grading its inside, as a
/// closed grading's footprint inside its daylight).
pub fn surface_definitions_with(tie: &Tie, faces: Vec<Vec<Vec<Vector3>>>) -> Vec<c3d::TinDefinition> {
    let (mut breaklines, areas) = lines_and_areas(tie, faces);
    breaklines.retain(|l| l.len() >= 2);
    if breaklines.is_empty() {
        return Vec::new();
    }
    let mut out = vec![definition(
        c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, tin_lines(breaklines)),
        "Tie strings",
    )];
    // The first area bounds the surface, its inside (a closed grading's)
    // hidden; every other one shows in one boundary: a surface holds 31
    // definitions, a group many gradings. A closed one shows as its ring
    // alone, its outline run on round its inside and back (the inside test
    // counts crossings), so its inside stays as it was and the faces show
    // in any order, also one inside another's inside.
    let boundary = |boundary_type, polylines: Vec<Vec<Vector3>>, name| definition(c3d::TinOperation::Boundary { boundary_type, non_destructive: false, lines: tin_lines(polylines) }, name);
    let mut areas = areas.into_iter();
    if let Some((outer, hole)) = areas.next() {
        out.push(boundary(c3d::TinBoundaryType::Outer, vec![outer], "Tie area"));
        out.extend(hole.map(|hole| boundary(c3d::TinBoundaryType::Hide, vec![hole], "Tie hole")));
    }
    let shown: Vec<Vec<Vector3>> = areas.map(|(outer, hole)| hole.map_or_else(|| outer.clone(), |hole| ring_round(&outer, &hole))).collect();
    if !shown.is_empty() {
        out.push(boundary(c3d::TinBoundaryType::Show, shown, "Tie area"));
    }
    out
}

/// The projections of one grading: those at its ends and corners, then the
/// others.
pub type ProjectedString = (Vec<[Vector3; 2]>, Vec<[Vector3; 2]>);

/// The definitions a grading group's surface keeps once it no longer
/// follows the group (measured, the application's detached surface): each
/// grading's end and corner projections (`legs`, given per grading with
/// its other projections) and its other projections as two breaklines;
/// then every area's rings as breaklines, the first area's outline as the
/// outer boundary, its inside hidden, each other area shown in a boundary
/// of its own, all non-destructive. Built again from these alone, the
/// surface keeps its faces.
pub fn detached_definitions(tie: &Tie, faces: Vec<Vec<Vec<Vector3>>>, projections: Vec<ProjectedString>) -> Vec<c3d::TinDefinition> {
    let (_, areas) = lines_and_areas(tie, faces);
    let segments = |v: Vec<[Vector3; 2]>| v.into_iter().map(|[a, b]| vec![a, b]).collect::<Vec<_>>();
    let mut out = Vec::new();
    // A tie's own string: its first and last batter (open) are its legs.
    let worked: Vec<ProjectedString> = tie
        .strings
        .iter()
        .map(|s| {
            let mut all: Vec<[Vector3; 2]> = s.batters.iter().map(|b| [b.base, b.daylight]).collect();
            let legs = match (s.closed, all.len()) {
                (false, 2..) => {
                    let first = all.remove(0);
                    std::iter::once(first).chain(all.pop()).collect()
                }
                _ => Vec::new(),
            };
            (legs, all)
        })
        .collect();
    for (legs, others) in worked.into_iter().chain(projections) {
        let breaklines = |v, name| definition(c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, tin_lines(segments(v))), name);
        out.push(breaklines(legs, "Legs"));
        out.push(breaklines(others, "Projection lines"));
    }
    let names: Vec<String> = (0..areas.len()).map(|k| if k == 0 { "Outer Boundary".into() } else { format!("Secondary Boundary: {}", k + 1) }).collect();
    let line = |ring: &Vec<Vector3>, name: &str| definition(c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, tin_lines(vec![ring.clone()])), name);
    let boundary = |boundary_type, ring: &Vec<Vector3>, name: &str| definition(c3d::TinOperation::Boundary { boundary_type, non_destructive: true, lines: tin_lines(vec![ring.clone()]) }, name);
    // Measured: each area shows as its outline alone (the application
    // takes no outline run round its inside), then every inside is hidden.
    let holes: Vec<(&Vec<Vector3>, String)> = areas.iter().filter_map(|a| a.1.as_ref()).enumerate().map(|(k, h)| (h, format!("Hole Hide: {}", k + 1))).collect();
    out.extend(holes.iter().map(|(h, name)| line(h, name)));
    for ((outer, _), name) in areas.iter().zip(&names) {
        out.push(line(outer, name));
    }
    for (k, ((outer, _), name)) in areas.iter().zip(&names).enumerate() {
        out.push(boundary(if k == 0 { c3d::TinBoundaryType::Outer } else { c3d::TinBoundaryType::Show }, outer, name));
    }
    out.extend(holes.iter().map(|(h, name)| boundary(c3d::TinBoundaryType::Hide, h, name)));
    // An area lying in another's inside (a grading graded inside a closed
    // footprint) shows again.
    let within = |ring: &Vec<Vector3>| holes.iter().any(|(h, _)| !std::ptr::eq(*h, ring) && ring.iter().all(|p| inside_ring(h, *p)));
    for ((outer, _), name) in areas.iter().zip(&names).skip(1).filter(|((outer, _), _)| within(outer)) {
        out.push(boundary(c3d::TinBoundaryType::Show, outer, name));
    }
    out.retain(|d| match &d.operation {
        c3d::TinOperation::Breaklines(_, l) => !l.polylines.is_empty(),
        _ => true,
    });
    out
}

/// Measured: a detached surface keeps each line as an object whose source
/// is gone (null), the line itself kept with the definition; the
/// application refuses more than 31 definitions holding lines of their own.
pub fn as_detached(d: &mut c3d::TinDefinition) {
    if let c3d::TinOperation::Breaklines(_, l) | c3d::TinOperation::Boundary { lines: l, .. } = &mut d.operation {
        l.objects = l.polylines.len() as u32;
        d.sources = vec![0; l.polylines.len()];
    }
}

fn tin_lines(polylines: Vec<Vec<Vector3>>) -> c3d::TinLines {
    c3d::TinLines { objects: 0, polylines, mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 }
}

fn definition(operation: c3d::TinOperation, name: &str) -> c3d::TinDefinition {
    c3d::TinDefinition { operation, id: [0; 16], texts: vec![name.into()], sources: Vec::new() }
}

/// An outline and the inside it leaves out.
type OutlinedArea = (Vec<Vector3>, Option<Vec<Vector3>>);

/// The tie's strings and the faces' rings as breaklines, and the areas
/// they bound, each an outline with the inside it leaves out.
fn lines_and_areas(tie: &Tie, faces: Vec<Vec<Vec<Vector3>>>) -> (Vec<Vec<Vector3>>, Vec<OutlinedArea>) {
    let mut breaklines = Vec::new();
    let mut areas: Vec<OutlinedArea> = Vec::new();
    for s in &tie.strings {
        breaklines.push(s.base.clone());
        let mut daylight = s.points.clone();
        if s.closed {
            daylight.push(daylight[0]);
        }
        breaklines.push(daylight.clone());
        breaklines.extend(s.batters.iter().map(|b| vec![b.base, b.daylight]));
        if s.closed {
            let (outer, inner) = if area(&s.base).abs() >= area(&daylight).abs() {
                (s.base.clone(), daylight)
            } else {
                (daylight, s.base.clone())
            };
            areas.push((outer, Some(inner)));
        } else {
            let mut ring = s.base.clone();
            ring.extend(s.points.iter().rev());
            areas.push((ring, None));
        }
    }
    for mut rings in faces {
        breaklines.extend(rings.iter().cloned());
        rings.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
        // A ring the grading gives twice (graded inside, the inside face
        // runs round the daylight ring the other way) is one.
        let same = |a: &[Vector3], b: &[Vector3]| a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| (p.x - q.x).hypot(p.y - q.y) < 1e-9));
        let mut k = 1;
        while k < rings.len() {
            if rings[..k].iter().any(|r| same(r, &rings[k])) {
                rings.remove(k);
            } else {
                k += 1;
            }
        }
        while !rings.is_empty() {
            let outer = rings.remove(0);
            let hole = rings.iter().position(|r| r.iter().all(|p| inside_ring(&outer, *p))).map(|k| rings.remove(k));
            areas.push((outer, hole));
        }
    }
    (breaklines, areas)
}

/// Whether `p` is inside `ring` (crossings counted; on its outline counts).
pub(super) fn inside_ring(ring: &[Vector3], p: Vector3) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.x - p.x).hypot(a.y - p.y) < 1e-9 {
            return true;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// A ring's area as one outline: `outer` round, on to the point of
/// `inner` nearest its start, `inner` round and back.
/// ponytail: the step across is to the nearest point, not checked against
/// either outline; a deeply hollowed ring may need another.
fn ring_round(outer: &[Vector3], inner: &[Vector3]) -> Vec<Vector3> {
    let open = |r: &[Vector3]| -> Vec<Vector3> {
        match r {
            [first, .., last] if first.x == last.x && first.y == last.y => r[..r.len() - 1].to_vec(),
            _ => r.to_vec(),
        }
    };
    let (outer, inner) = (open(outer), open(inner));
    let Some(&start) = outer.first() else { return inner };
    let far = |p: &Vector3| (p.x - start.x).hypot(p.y - start.y);
    let k = (0..inner.len()).min_by(|i, j| far(&inner[*i]).total_cmp(&far(&inner[*j]))).unwrap_or(0);
    let mut ring = outer.clone();
    ring.push(start);
    ring.extend(inner[k..].iter().chain(&inner[..k]).copied());
    ring.push(inner[k]);
    ring.push(start);
    ring
}

pub(crate) fn arch(entity: &EntityType) -> Option<&document::classes::ToolsetEntity> {
    match entity {
        EntityType::Extended(x) => match &x.data {
            ExtendedEntityData::Civil(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// The 3D points of a base string: a 3D polyline (closed: ending on its
/// first point), a feature line or a survey figure.
pub fn base_points(document: &Document, entity: &EntityType) -> Option<Vec<Vector3>> {
    let points = match entity {
        EntityType::Polyline3D(p) => {
            let mut v: Vec<Vector3> = p.vertices.iter().map(|v| v.position).collect();
            if p.is_closed() && v.len() > 2 {
                v.push(v[0]);
            }
            v
        }
        _ => {
            let a = arch(entity)?;
            match a.dxf_name.as_str() {
                "AECC_FEATURE_LINE" => {
                    let container = a.feature_line_container()?;
                    let document::objects::ObjectType::Civil(o) =
                        document.objects.get(&Handle::new(container))?
                    else {
                        return None;
                    };
                    let topology = o.topology()?;
                    let index = match ocs_model::entities::civil::feature_line_edge_at(a, &topology) {
                        Some(index) => index,
                        None => o.site_members().iter().position(|h| *h == entity.common().handle.value())?,
                    };
                    topology.edge_points(index)
                }
                "AECC_SVFIGURE" => a.survey_figure_geometry()?.vertices,
                _ => return None,
            }
        }
    };
    (points.len() >= 2).then_some(points)
}

/// Whether an entity can be a tie's base string.
pub fn is_base_string(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Polyline3D(_))
        || arch(entity)
            .is_some_and(|a| matches!(a.dxf_name.as_str(), "AECC_FEATURE_LINE" | "AECC_SVFIGURE"))
}

/// An alignment's chainage at a plan point: its start station plus the
/// distance along it to the point's foot (curves measured along their arc).
struct Stationing {
    start: f64,
    /// Chord points with the chainage of each and the arc length of the
    /// chord after it.
    chords: Vec<(Vector2, f64, f64)>,
}

impl Stationing {
    fn of(document: &Document, alignment: Handle) -> Option<Stationing> {
        let a = arch(document.get_entity(alignment)?)?;
        if a.dxf_name != "AECC_ALIGNMENT" {
            return None;
        }
        let start = a.alignment_start_station().unwrap_or(0.0);
        let mut chords: Vec<(Vector2, f64, f64)> = Vec::new();
        let mut at = start;
        for (_, curvature, points) in a.alignment_pieces_with_curvature() {
            let radius = (curvature.abs() > 1e-12).then(|| 1.0 / curvature.abs());
            for w in points.windows(2) {
                let chord = (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
                if chord <= SAME {
                    continue;
                }
                let arc = radius.map_or(chord, |r| 2.0 * r * (chord / (2.0 * r)).min(1.0).asin());
                chords.push((w[0], at, arc));
                at += arc;
                chords.push((w[1], at, 0.0));
            }
        }
        (chords.len() >= 2).then_some(Stationing { start, chords })
    }

    /// The chainage of the nearest point of the alignment to `p`.
    fn chainage(&self, p: Vector3) -> f64 {
        let mut best = (f64::INFINITY, self.start);
        for w in self.chords.windows(2) {
            let ((a, c, arc), (b, _, _)) = (w[0], w[1]);
            if arc <= 0.0 {
                continue;
            }
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            let d = (a.x + t * dx - p.x).hypot(a.y + t * dy - p.y);
            if d < best.0 {
                best = (d, c + t * arc);
            }
        }
        best.1
    }
}

/// The target surface ready for many cuts.
fn target_of(document: &Document, target: Handle) -> Result<ocs_tin::TriangleCut, String> {
    let entity = document
        .get_entity(target)
        .ok_or("the target surface is gone")?;
    arch(entity)
        .filter(|a| a.dxf_name == "AECC_TIN_SURFACE")
        .ok_or("the target is not a TIN surface")?;
    let surface = engine_tin(document, target).ok_or("the target is not a TIN surface")?;
    surface.cutter().map_err(|e| e.0)
}

/// Works out the tie that `link` describes from the drawing as it is now.
pub fn work_out_link(document: &Document, link: &TieLink) -> Result<Tie, String> {
    let base = document
        .get_entity(link.base)
        .ok_or("the base string is gone")?;
    let points = base_points(document, base).ok_or("the base string cannot be read")?;
    let target = target_of(document, link.target)?;
    let s = &link.settings;
    let (lo, hi) = (
        s.start.unwrap_or(f64::NEG_INFINITY),
        s.stop.unwrap_or(f64::INFINITY),
    );
    match link.alignment {
        Some(alignment) => {
            let stationing =
                Stationing::of(document, alignment).ok_or("the alignment cannot be read")?;
            let keep =
                |_: f64, p: Vector3| (lo - SAME..=hi + SAME).contains(&stationing.chainage(p));
            work_out(&points, &target, s, &[], &keep)
        }
        None => {
            let ends: Vec<f64> = [s.start, s.stop].into_iter().flatten().collect();
            let keep = |c: f64, _: Vector3| (lo - SAME..=hi + SAME).contains(&c);
            work_out(&points, &target, s, &ends, &keep)
        }
    }
}

/// What a tie holds, for the command's report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TieReport {
    pub stations: usize,
    pub strings: usize,
    pub missing: Vec<MissingStation>,
    pub trimmed: usize,
    /// The tie's TIN surface, when it has one.
    pub surface: Option<Handle>,
}

impl TieReport {
    fn of(tie: &Tie, surface: Option<Handle>) -> TieReport {
        TieReport {
            stations: tie.stations,
            strings: tie.strings.len(),
            missing: tie.missing.clone(),
            trimmed: tie.trimmed,
            surface,
        }
    }
}

/// The daylight strings (and the batter lines, when asked for) as 3D
/// polylines in block `record`, on `layer`.
pub(crate) fn fill(
    document: &mut Document,
    record: Handle,
    layer: &str,
    tie: &Tie,
    batter_lines: bool,
) -> Result<(), String> {
    let mut add = |points: Vec<Vector3>, closed: bool| {
        let mut polyline = Polyline3D::from_points(points);
        if closed {
            polyline.close();
        }
        polyline.common.owner_handle = record;
        polyline.common.layer = layer.to_string();
        document
            .add_entity(EntityType::Polyline3D(Box::new(polyline)))
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    for s in &tie.strings {
        if s.points.len() >= 2 {
            add(s.points.clone(), s.closed)?;
        }
    }
    if batter_lines {
        for b in tie.strings.iter().flat_map(|s| &s.batters) {
            if (b.base.x - b.daylight.x).hypot(b.base.y - b.daylight.y) > SAME {
                add(vec![b.base, b.daylight], false)?;
            }
        }
    }
    Ok(())
}

/// A surface name not taken: `Surface tie 1`, `Surface tie 2` ...
fn free_surface_name(document: &Document) -> String {
    let taken: Vec<String> = document
        .entities()
        .filter_map(|e| {
            arch(e)
                .filter(|a| a.dxf_name == "AECC_TIN_SURFACE")
                .and_then(|a| a.surface_name())
        })
        .collect();
    (1..)
        .map(|n| format!("Surface tie {n}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_default()
}

/// Adds the live tie that `link` describes on `layer` (its own TIN surface
/// too when `surface`): the strings in a new anonymous block and one
/// reference to it. Returns the reference and what it holds. Refused
/// (nothing added) when the base string or the surface cannot be read, or a
/// setting is out of range.
pub fn create(
    document: &mut Document,
    mut link: TieLink,
    layer: &str,
    surface: bool,
) -> Result<(Handle, TieReport), String> {
    let s = &link.settings;
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if !(positive(s.cut_grade)
        && positive(s.fill_grade)
        && positive(s.interval)
        && positive(s.max_distance))
    {
        return Err("the slopes, the interval and the maximum distance must be more than 0".into());
    }
    if matches!((s.start, s.stop), (Some(a), Some(b)) if b < a) {
        return Err("the end chainage is before the start chainage".into());
    }
    let tie = work_out_link(document, &link)?;
    let name = crate::scene::assoc_array::next_anonymous_name(document);
    let record = document.allocate_handle();
    let marker = document.allocate_handle();
    let end = document.allocate_handle();
    let mut block_record = BlockRecord::new(name.clone());
    block_record.handle = record;
    block_record.block_entity_handle = marker;
    block_record.block_end_handle = end;
    block_record.flags.anonymous = true;
    document
        .block_records
        .add(block_record)
        .map_err(|e| e.to_string())?;
    let mut block = Block::new(&name, Vector3::ZERO);
    block.common.handle = marker;
    block.common.owner_handle = record;
    document
        .add_entity(EntityType::Block(Box::new(block)))
        .map_err(|e| e.to_string())?;
    let mut block_end = BlockEnd::new();
    block_end.common.handle = end;
    block_end.common.owner_handle = record;
    document
        .add_entity(EntityType::BlockEnd(block_end))
        .map_err(|e| e.to_string())?;
    fill(document, record, layer, &tie, link.settings.batter_lines)?;
    if surface {
        let props = c3d::SurfaceProperties {
            name: free_surface_name(document),
            layer: Some(layer.to_string()),
            ..c3d::SurfaceProperties::default()
        };
        link.surface = Some(
            c3d::add_tin_surface_with_properties(
                document,
                &props,
                &surface_definitions(&tie),
                false,
            )
            .map_err(refused)?,
        );
    }
    let mut insert = Insert::new(name, Vector3::ZERO);
    insert.common.layer = layer.to_string();
    let handle = document
        .add_entity(EntityType::Insert(Box::new(insert)))
        .map_err(|e| e.to_string())?;
    if let Some(record) = document
        .block_records
        .iter_mut()
        .find(|r| r.handle == record)
    {
        record.insert_handles.push(handle);
    }
    crate::entities::dispatch::set_entity_xdata(
        document,
        handle,
        SURFACE_TIE_APP,
        Some(xdata_of(&link)),
    );
    Ok((handle, TieReport::of(&tie, link.surface)))
}

/// The block record a reference draws.
pub(crate) fn record_of(document: &Document, insert: Handle) -> Option<Handle> {
    let Some(EntityType::Insert(insert)) = document.get_entity(insert) else {
        return None;
    };
    document
        .block_records
        .iter()
        .find(|r| r.name == insert.block_name)
        .map(|r| r.handle)
}

/// Works the tie that reference `insert` keeps out again from its base
/// string and surface as they are now, puts its strings in its block in
/// place of the old ones (on the reference's layer) and rebuilds its TIN
/// surface, if it still has one. Refused, the old strings kept, when
/// `insert` is no tie or an input is gone.
pub fn update(document: &mut Document, insert: Handle) -> Result<TieReport, String> {
    let entity = document.get_entity(insert).ok_or("the tie is gone")?;
    let link = link_of(entity).ok_or("not a surface tie")?;
    let layer = entity.common().layer.clone();
    let record = record_of(document, insert).ok_or("the tie's block is gone")?;
    let tie = work_out_link(document, &link)?;
    let old: Vec<Handle> = document
        .block_records
        .iter()
        .find(|r| r.handle == record)
        .map(|r| r.entity_handles.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|h| matches!(document.get_entity(*h), Some(EntityType::Polyline3D(_))))
        .collect();
    for handle in old {
        document.remove_entity(handle);
    }
    fill(document, record, &layer, &tie, link.settings.batter_lines)?;
    let surface = link.surface.filter(|h| {
        document
            .get_entity(*h)
            .and_then(arch)
            .is_some_and(|a| a.dxf_name == "AECC_TIN_SURFACE")
    });
    if let Some(h) = surface {
        c3d::set_tin_surface_definitions(document, h, &surface_definitions(&tie), false)
            .map_err(refused)?;
        ocs_model::entities::civil::refresh_elevation_ranges(document, h);
    }
    Ok(TieReport::of(&tie, surface))
}

impl crate::scene::Scene {
    /// Work out again every surface tie whose base string, target surface
    /// or alignment is among `changes`, so it follows them. Returns the
    /// references it updated, and their TIN surfaces.
    pub fn refresh_surface_ties(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        if changes.is_empty() || !self.session.document.app_ids.contains(SURFACE_TIE_APP) {
            return Vec::new();
        }
        let changed: rustc_hash::FxHashSet<Handle> = changes
            .iter()
            .filter(|(_, kind)| !matches!(kind, crate::scene::ChangeKind::Removed))
            .map(|(handle, _)| *handle)
            .collect();
        if changed.is_empty() {
            return Vec::new();
        }
        let linked: Vec<Handle> = self
            .session
            .document
            .entities()
            .filter_map(|entity| {
                let link = link_of(entity)?;
                let handle = entity.common().handle;
                let inputs = [Some(link.base), Some(link.target), link.alignment];
                (!changed.contains(&handle) && inputs.iter().flatten().any(|h| changed.contains(h)))
                    .then_some(handle)
            })
            .collect();
        if linked.is_empty() {
            return Vec::new();
        }
        // The strings are rebuilt outside the entity delta.
        self.session.poison_undo_recording();
        let mut updated = Vec::new();
        for insert in linked {
            if let Ok(report) = update(&mut self.session.document, insert) {
                updated.push((insert, crate::scene::ChangeKind::Modified));
                if let Some(surface) = report.surface {
                    updated.push((surface, crate::scene::ChangeKind::Modified));
                }
            }
        }
        if !updated.is_empty() {
            self.bump_geometry();
        }
        updated
    }
}

#[cfg(test)]
#[path = "surface_tie_tests.rs"]
mod tests;
