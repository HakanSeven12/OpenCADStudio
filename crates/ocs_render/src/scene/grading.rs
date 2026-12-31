//! Gradings of the Create Gradings pallet: a footprint (feature line) graded
//! on one side to a target (a surface, an elevation, a relative elevation or
//! a distance), kept live like a surface tie.
//!
//! Projections start at every vertex of the footprint, square to it; on the
//! outside of a turn they fan round the vertex (a rounded daylight corner),
//! on the inside one projection runs along the bisector at the grade that
//! keeps both faces at their grade and the target line's loops past it are
//! cut off — the stations, fans and untangling of [`super::surface_tie`].
//! Between vertices the faces are planar, so there are no stations there.
//!
//! A grading is one reference to an anonymous block holding its target
//! line(s) and projection lines as 3D polylines; the reference keeps the
//! footprint, the grading group, the criteria name and the settings (XDATA
//! [`GRADING_APP`]) and is worked out again when its footprint or target
//! surface changes. An infill is a reference of its own, its block holding
//! the closed boundary of the area it fills. A group's automatic surface
//! keeps its group (and the volume base surface) in XDATA of its own and is
//! rebuilt from the group's members whenever one of them changes.

use document::classes::aec::civil as c3d;
use document::entities::{Block, BlockEnd, Insert, Polyline3D};
use document::tables::BlockRecord;
use document::types::{Vector2, Vector3};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use ocs_model::entities::civil::{drawing_point, engine_tin, metres_per_unit};

use super::surface_tie::{self as tie, Corners, Spec as Station, TieSettings, TieSide, Tried, SAME};

/// The application name under which a grading, an infill and a grading
/// group's surface link keep what they are made from.
pub const GRADING_APP: &str = "OCS_GRADING";

/// The XDATA record's first value: what the reference (or surface) is.
const GRADING: &str = "GRADING";
const INFILL: &str = "INFILL";
const GROUP_SURFACE: &str = "GROUPSURFACE";
const GROUP_BASE: &str = "GROUPBASE";

/// A group's tessellation when it has none of its own: projections every
/// 10 units along a footprint and every 3° round a corner (measured: the
/// Create Grading Group defaults).
pub const TESSELLATION: (f64, f64) = (10.0, 3.0 * std::f64::consts::PI / 180.0);

/// Plan points closer than this are one point when areas are traced.
const NEAR: f64 = 1e-6;

/// Which side of the footprint, looking along it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// What a grading projects to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A TIN surface: up at the cut grade where the footprint is below it,
    /// down at the fill grade where above.
    Surface(Handle),
    /// An absolute elevation, with the cut and fill grades.
    Elevation(f64),
    /// A height above (negative: below) the footprint, at `Spec::grade`.
    RelativeElevation(f64),
    /// A plan distance, at `Spec::grade` — a positive grade rises away from
    /// the footprint, a negative one falls (measured: 10 m at 2.00:1 ends
    /// 5 m higher, at -2.00:1 5 m lower).
    Distance(f64),
    /// Between two gradings of the footprint's side (the one ending at the
    /// range's start, the one starting at its end): the projections' run
    /// and rise go from the first's last to the second's first along the
    /// range (measured: the target line joins the two straight).
    Transition(Handle, Handle),
    /// From (chainage, plan run, rise) to (chainage, plan run, rise),
    /// between by chainage: Create Transition's Points piece and the two
    /// pieces it splits a grading into (measured: the target line joins
    /// the values straight).
    // ponytail: the ends are kept as worked out when made; a target that
    // follows the footprint's elevations (elevation, surface) does not
    // follow a later edit of them.
    Ramp([f64; 3], [f64; 3]),
}

/// How a grading is worked out. Grades are rise over run (2.00:1 is 0.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub target: Target,
    pub cut_grade: f64,
    pub fill_grade: f64,
    pub grade: f64,
    pub side: Side,
    /// The chainages along the footprint the grading runs between; `None`
    /// for its entire length.
    pub range: Option<(f64, f64)>,
}

/// A grading: its footprint, the grading group record it belongs to, the
/// criteria name it was made with, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub footprint: Handle,
    pub group: Handle,
    pub criteria: String,
    pub spec: Spec,
    /// Each slope (cut, fill, the one) shown as a grade, not a slope.
    pub grades: [bool; 3],
    /// The grading's cut and fill styles.
    pub styles: [String; 2],
    /// Where a grading record opened as this grading kept its center
    /// marker (and its second face's, if it kept one), with the daylight
    /// it stood for: the markers stay there (and a record written again
    /// keeps them) while the grading's daylight is that one.
    pub anchor: Option<([f64; 3], Option<[f64; 3]>, Vec<[f64; 3]>)>,
    /// The handles the grading's record held when it was opened as this
    /// grading: written again, the record takes them back.
    pub kept: Option<c3d::create::GradingHandles>,
}

/// An infill: its group, the closed boundary of the area it fills
/// (corners in order, the first not repeated) and its style's name (empty
/// in infills kept before it was).
#[derive(Clone, Debug, PartialEq)]
pub struct Infill {
    pub group: Handle,
    pub boundary: Vec<Vector3>,
    pub style: String,
}

/// The values of an entity's [`GRADING_APP`] record.
fn values_of(entity: &EntityType) -> Option<&[XDataValue]> {
    entity
        .common()
        .extended_data
        .records()
        .iter()
        .find(|record| record.application_name == GRADING_APP)
        .map(|record| record.values.as_slice())
}

/// Reads XDATA values in order.
struct Reader<'a>(std::slice::Iter<'a, XDataValue>);

impl Reader<'_> {
    fn string(&mut self) -> Option<String> {
        match self.0.next()? {
            XDataValue::String(s) => Some(s.clone()),
            _ => None,
        }
    }
    /// The next handle; anything else is left to read.
    fn handle(&mut self) -> Option<Handle> {
        match self.0.clone().next()? {
            XDataValue::Handle(h) => {
                self.0.next();
                Some(*h)
            }
            _ => None,
        }
    }
    fn integer(&mut self) -> Option<i16> {
        match self.0.next()? {
            XDataValue::Integer16(v) => Some(*v),
            _ => None,
        }
    }
    fn real(&mut self) -> Option<f64> {
        match self.0.next()? {
            XDataValue::Real(v) => Some(*v),
            _ => None,
        }
    }
    /// The next point; anything else is left to read.
    fn point(&mut self) -> Option<[f64; 3]> {
        match self.0.clone().next()? {
            XDataValue::Point3D(p) => {
                self.0.next();
                Some([p.x, p.y, p.z])
            }
            _ => None,
        }
    }
}

/// The reference's record, its kind checked, ready to read past the kind.
fn record<'a>(entity: &'a EntityType, kind: &str) -> Option<Reader<'a>> {
    let EntityType::Insert(_) = entity else {
        return None;
    };
    kept(entity, kind)
}

/// `entity`'s record of these tools (a reference's or a drawing record's
/// that keeps one), its kind checked, ready to read past the kind.
fn kept<'a>(entity: &'a EntityType, kind: &str) -> Option<Reader<'a>> {
    let mut r = Reader(values_of(entity)?.iter());
    (r.string()? == kind).then_some(r)
}

/// The link a grading reference keeps (`None` when `entity` is not one).
pub fn link_of(entity: &EntityType) -> Option<Link> {
    link_in(record(entity, GRADING)?)
}

/// The link a grading record keeps (see [`write_real_gradings`]).
fn record_link_of(entity: &EntityType) -> Option<Link> {
    tie::arch(entity).filter(|a| a.dxf_name == "AECC_GRADING")?;
    link_in(kept(entity, GRADING)?)
}

fn link_in(mut r: Reader<'_>) -> Option<Link> {
    let (footprint, group, criteria) = (r.handle()?, r.handle()?, r.string()?);
    let (kind, surface, value) = (r.integer()?, r.handle()?, r.real()?);
    let (cut_grade, fill_grade, grade) = (r.real()?, r.real()?, r.real()?);
    let (side, ranged, lo, hi) = (r.integer()?, r.integer()?, r.real()?, r.real()?);
    // Kept since the grading's formats and styles came: older ones read
    // as slopes without styles.
    let grades = r.integer().unwrap_or(0);
    let styles = [r.string().unwrap_or_default(), r.string().unwrap_or_default()];
    let to = r.handle().unwrap_or(Handle::NULL);
    let target = match kind {
        0 => Target::Surface(surface),
        1 => Target::Elevation(value),
        2 => Target::RelativeElevation(value),
        4 => Target::Transition(surface, to),
        5 => {
            let mut v = [0.0; 6];
            for x in &mut v {
                *x = r.real()?;
            }
            Target::Ramp([v[0], v[1], v[2]], [v[3], v[4], v[5]])
        }
        _ => Target::Distance(value),
    };
    // Kept since an opened record's marker stays: its point, then the
    // daylight's.
    let anchor = r.point().map(|at| (at, std::iter::from_fn(|| r.point()).collect::<Vec<_>>()));
    // Kept since a record written again takes its handles back: the
    // copy's, the grading's, then the feature lines'.
    let kept = r.handle().zip(r.handle()).map(|(copy, grading)| c3d::create::GradingHandles { copy, grading, lines: std::iter::from_fn(|| r.handle()).collect() });
    // The second face's marker last, after a 2.
    let second = if r.integer() == Some(2) { r.point() } else { None };
    let anchor = anchor.map(|(at, day)| (at, second, day));
    Some(Link {
        footprint,
        group,
        criteria,
        spec: Spec {
            target,
            cut_grade,
            fill_grade,
            grade,
            side: if side == 0 { Side::Left } else { Side::Right },
            range: (ranged != 0).then_some((lo, hi)),
        },
        grades: [grades & 1 != 0, grades & 2 != 0, grades & 4 != 0],
        styles,
        anchor,
        kept,
    })
}

fn xdata_of(link: &Link) -> Vec<XDataValue> {
    let s = &link.spec;
    let (kind, surface, value, to) = match s.target {
        Target::Surface(h) => (0, h, 0.0, Handle::NULL),
        Target::Elevation(e) => (1, Handle::NULL, e, Handle::NULL),
        Target::RelativeElevation(d) => (2, Handle::NULL, d, Handle::NULL),
        Target::Distance(d) => (3, Handle::NULL, d, Handle::NULL),
        Target::Transition(a, b) => (4, a, 0.0, b),
        Target::Ramp(..) => (5, Handle::NULL, 0.0, Handle::NULL),
    };
    let grades = link.grades.iter().enumerate().fold(0i16, |bits, (k, g)| if *g { bits | 1 << k } else { bits });
    let (lo, hi) = s.range.unwrap_or((0.0, 0.0));
    vec![
        XDataValue::String(GRADING.into()),
        XDataValue::Handle(link.footprint),
        XDataValue::Handle(link.group),
        XDataValue::String(link.criteria.clone()),
        XDataValue::Integer16(kind),
        XDataValue::Handle(surface),
        XDataValue::Real(value),
        XDataValue::Real(s.cut_grade),
        XDataValue::Real(s.fill_grade),
        XDataValue::Real(s.grade),
        XDataValue::Integer16(i16::from(s.side == Side::Right)),
        XDataValue::Integer16(i16::from(s.range.is_some())),
        XDataValue::Real(lo),
        XDataValue::Real(hi),
        XDataValue::Integer16(grades),
        XDataValue::String(link.styles[0].clone()),
        XDataValue::String(link.styles[1].clone()),
        XDataValue::Handle(to),
    ]
    .into_iter()
    .chain(match s.target {
        Target::Ramp(a, b) => a.into_iter().chain(b).map(XDataValue::Real).collect(),
        _ => Vec::new(),
    })
    .chain(link.anchor.iter().flat_map(|(at, _, day)| std::iter::once(at).chain(day)).map(|p| XDataValue::Point3D(Vector3::new(p[0], p[1], p[2]))))
    .chain(link.kept.iter().flat_map(|k| [k.copy, k.grading].into_iter().chain(k.lines.iter().copied())).map(XDataValue::Handle))
    .chain(link.anchor.iter().filter_map(|a| a.1).flat_map(|p| [XDataValue::Integer16(2), XDataValue::Point3D(Vector3::new(p[0], p[1], p[2]))]))
    .collect()
}

/// The cut and fill style names of a drawing's grading or infill record,
/// from its site's references (an infill's fill style empty); `None` for
/// another entity.
pub fn record_styles(document: &Document, grading: Handle) -> Option<[String; 2]> {
    let name = |h: u64| match document.objects.get(&Handle::new(h)) {
        Some(document::objects::ObjectType::Civil(a)) => a.decode().strings.first().cloned().unwrap_or_default(),
        _ => String::new(),
    };
    document.objects.iter().filter(|(_, o)| matches!(o, document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURE_STYLE")).find_map(|(h, _)| {
        c3d::create::site_grading_styles(document, *h).into_iter().find(|w| w[0] == grading.value()).map(|w| [name(w[1]), name(w[2])])
    })
}

/// What each grading record group `group` still keeps (a grading made
/// elsewhere, not taken back) was made with, in the group's order: its
/// criteria's name, its cut style's name and its target surface (when the
/// record reads as one graded to a surface). An infill's record, which has
/// no criteria, is left out.
pub fn record_uses(document: &Document, group: Handle) -> Vec<(String, String, Option<Handle>)> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return Vec::new() };
    let Some(c3d::GradingGroupRecord::Group(g)) = a.grading_group() else { return Vec::new() };
    let name = |h: Handle| match document.objects.get(&h) {
        Some(document::objects::ObjectType::Civil(a)) => a.decode().strings.into_iter().next(),
        _ => None,
    };
    g.references
        .iter()
        .map(|h| Handle::new(*h))
        .filter(|h| document.get_entity(*h).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_GRADING"))
        .filter_map(|h| {
            let criteria = c3d::create::grading_criteria_of(document, h).and_then(name)?;
            let style = record_styles(document, h).map(|s| s[0].clone()).unwrap_or_default();
            let target = c3d::create::grade_to_distance_of(document, h).and_then(|g| match g.target {
                c3d::create::GradeTarget::Surface { surface, .. } => Some(surface),
                _ => None,
            });
            Some((criteria, style, target))
        })
        .collect()
}

/// The drawing's grading or infill record whose faces hold `p` (a face's
/// own grading, which has no style, left out).
pub fn record_at(document: &Document, p: [f64; 2]) -> Option<Handle> {
    let holds = |h: Handle| c3d::create::grading_face_rings(document, h).is_some_and(|rings| rings.iter().filter(|r| in_polygon(&ring_points(r, 0.5, None), p)).count() % 2 == 1);
    let sites = document.objects.iter().filter(|(_, o)| matches!(o, document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURE_STYLE"));
    sites.flat_map(|(h, _)| c3d::create::site_grading_styles(document, *h)).map(|w| Handle::new(w[0])).find(|h| !h.is_null() && holds(*h))
}

/// The infill a reference keeps (`None` when `entity` is not one).
pub fn infill_of(entity: &EntityType) -> Option<Infill> {
    infill_in(record(entity, INFILL)?)
}

/// The group, the boundary's points and, after them, the style.
fn infill_in(mut r: Reader<'_>) -> Option<Infill> {
    let group = r.handle()?;
    let (mut boundary, mut style) = (Vec::new(), None);
    for v in r.0 {
        match v {
            XDataValue::Point3D(p) => boundary.push(*p),
            XDataValue::String(s) => style = style.or_else(|| Some(s.clone())),
            _ => {}
        }
    }
    (boundary.len() >= 3).then_some(Infill { group, boundary, style: style.unwrap_or_default() })
}

/// The values an infill keeps (see [`infill_in`]).
fn infill_values(infill: &Infill) -> Vec<XDataValue> {
    let mut values = vec![XDataValue::String(INFILL.into()), XDataValue::Handle(infill.group)];
    values.extend(infill.boundary.iter().copied().map(XDataValue::Point3D));
    values.push(XDataValue::String(infill.style.clone()));
    values
}

/// The footprint's straight pieces, read from the drawing.
fn footprint_segments(document: &Document, footprint: Handle) -> Option<(Vec<tie::Segment>, bool)> {
    let points = footprint_points(document, document.get_entity(footprint)?)?;
    let (segments, closed) = tie::segments(&points);
    (!segments.is_empty()).then_some((segments, closed))
}

/// The piece of `segments` nearest `point`, and the chainage of its foot.
fn nearest(segments: &[tie::Segment], point: [f64; 2]) -> Option<(&tie::Segment, f64)> {
    segments
        .iter()
        .map(|s| {
            let t = ((point[0] - s.a.x) * s.tangent.x + (point[1] - s.a.y) * s.tangent.y)
                .clamp(0.0, s.length);
            let d = (s.a.x + t * s.tangent.x - point[0]).hypot(s.a.y + t * s.tangent.y - point[1]);
            (s, s.from + t, d)
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(s, c, _)| (s, c))
}

/// The side of `footprint` that `pick` lies on.
pub fn side_of(document: &Document, footprint: Handle, pick: [f64; 2]) -> Option<Side> {
    let (segments, _) = footprint_segments(document, footprint)?;
    let (s, _) = nearest(&segments, pick)?;
    let cross = s.tangent.x * (pick[1] - s.a.y) - s.tangent.y * (pick[0] - s.a.x);
    Some(if cross > 0.0 { Side::Left } else { Side::Right })
}

/// Where the gradings of `footprint` that project to a surface turn
/// between cut and fill: the chainages (with the footprint's elevation)
/// where the footprint crosses their surface, within their range
/// (measured: the elevation editor lists them as read-only points, gone
/// with the grading).
pub fn cut_fill_points(document: &Document, footprint: Handle) -> Vec<(f64, f64)> {
    let Some((segments, _)) = footprint_segments(document, footprint) else { return Vec::new() };
    let mut out: Vec<(f64, f64)> = document.entities().filter_map(link_of).filter(|l| l.footprint == footprint).flat_map(|l| surface_crossings(document, &segments, &l)).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup_by(|a, b| (a.0 - b.0).abs() < SAME);
    out
}

/// The [`crossings`] of a grading with the surface it projects to; none for
/// another target.
fn surface_crossings(document: &Document, segments: &[tie::Segment], link: &Link) -> Vec<(f64, f64)> {
    let Target::Surface(surface) = link.spec.target else { return Vec::new() };
    let cut = engine_tin(document, surface).and_then(|t| t.cutter().ok());
    cut.map_or(Vec::new(), |cut| crossings(&cut, segments, link.spec.range))
}

/// Where the footprint `segments` passes through the surface `cut`
/// (chainage and the footprint's elevation), within `range`: from above it
/// to below or back. Off the surface nothing is crossed.
fn crossings(cut: &ocs_tin::TriangleCut, segments: &[tie::Segment], range: Option<(f64, f64)>) -> Vec<(f64, f64)> {
    let (lo, hi) = range.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
    let line: Vec<ocs_tin::Vector2> = segments.iter().map(|s| s.a).chain(segments.last().map(|s| s.b)).map(|p| ocs_tin::Vector2::new(p.x, p.y)).collect();
    let mut out = Vec::new();
    // The ground is even between two points of a run, which has one at
    // every vertex of the footprint: so is the height above it.
    for run in cut.cut(&line).unwrap_or_default() {
        let mut k = 0;
        let mut before: Option<(f64, f64)> = None;
        // Where the footprint came onto the ground, not yet through it.
        let mut on: Option<f64> = None;
        for p in run {
            while k + 1 < segments.len() && p.chainage > segments[k + 1].from {
                k += 1;
            }
            let d = segments[k].at(p.chainage).z - p.position.z;
            if d.abs() < 1e-9 {
                on.get_or_insert(p.chainage);
                continue;
            }
            if let Some((c0, d0)) = before.filter(|b| b.1.signum() != d.signum()) {
                let c = on.unwrap_or(c0 + d0 / (d0 - d) * (p.chainage - c0));
                if (lo..=hi).contains(&c) {
                    let k = segments.iter().rposition(|s| s.from <= c).unwrap_or(0);
                    out.push((c, segments[k].at(c).z));
                }
            }
            before = Some((p.chainage, d));
            on = None;
        }
    }
    out
}

/// The chainage along `footprint` nearest `point` (for Apply to entire
/// length? No).
pub fn chainage_of(document: &Document, footprint: Handle, point: [f64; 2]) -> Option<f64> {
    let (segments, _) = footprint_segments(document, footprint)?;
    nearest(&segments, point).map(|(_, c)| c)
}

/// The footprint passing within `tolerance` of the plan `point`, the
/// nearest first (a typed point at "Select the feature:").
pub fn footprint_at(document: &Document, point: [f64; 2], tolerance: f64) -> Option<Handle> {
    document
        .entities()
        .filter(|e| is_footprint(e))
        .filter_map(|e| {
            let h = e.common().handle;
            let (segments, _) = footprint_segments(document, h)?;
            let (s, c) = nearest(&segments, point)?;
            let foot = s.at(c);
            let d = (foot.x - point[0]).hypot(foot.y - point[1]);
            (d <= tolerance).then_some((h, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(h, _)| h)
}

/// Whether `entity` can be graded from: a feature line or a lot line.
pub fn is_footprint(entity: &EntityType) -> bool {
    tie::arch(entity).is_some_and(|a| matches!(a.dxf_name.as_str(), "AECC_FEATURE_LINE" | "AECC_PARCEL_SEGMENT"))
}

/// A footprint's points with their elevations: a feature line's, or a lot
/// line's run in its site's topology (the edge carrying its edge id).
fn footprint_points(document: &Document, entity: &EntityType) -> Option<Vec<Vector3>> {
    let Some(edge) = tie::arch(entity).and_then(|a| a.parcel_segment_edge()) else {
        return tie::base_points(document, entity);
    };
    let handle = entity.common().handle.value();
    let points = document.objects.values().find_map(|o| match o {
        document::objects::ObjectType::Civil(a) if a.site_members().contains(&handle) => {
            let topology = a.topology()?;
            let index = topology.edge_ids.iter().position(|e| *e == edge)?;
            Some(topology.edge_points(index))
        }
        _ => None,
    })?;
    (points.len() >= 2).then_some(points)
}

/// What the projections run to, ready for many projections.
enum Aim {
    /// A TIN surface, and a plan distance past which no projection looks.
    Tin(ocs_tin::TriangleCut, f64),
    Elevation(f64),
    Relative(f64),
    Distance(f64),
    /// A transition: (chainage, plan run, rise) of its first projection and
    /// of its last, in between by chainage.
    Between([f64; 3], [f64; 3]),
}

/// The target surface `surface` made ready, its reach covering the
/// surface and the footprint `points`.
fn tin_aim(document: &Document, surface: Handle, points: &[Vector3]) -> Result<Aim, String> {
    tie::arch(document.get_entity(surface).ok_or("the target surface is gone")?)
        .filter(|a| a.dxf_name == "AECC_TIN_SURFACE")
        .ok_or("the target is not a TIN surface")?;
    let tin = engine_tin(document, surface).ok_or("the target is not a TIN surface")?;
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in tin.vertices.iter().map(|v| (v.x, v.y)).chain(points.iter().map(|p| (p.x, p.y))) {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let reach = (x1 - x0).hypot(y1 - y0) + 1.0;
    Ok(Aim::Tin(tin.cutter().map_err(|e| e.0)?, reach))
}

/// The projection from `base` along `direction` (unit, in plan), its
/// grades times `scale` (an inside corner's bisector).
fn project(
    aim: &Aim,
    spec: &Spec,
    settings: &TieSettings,
    chainage: f64,
    base: Vector3,
    direction: Vector2,
    scale: f64,
) -> Result<ocs_tin::BatterOutcome, String> {
    // Rise and plan run of the projection.
    let (rise, run) = match *aim {
        Aim::Tin(ref cut, _) => return tie::batter(cut, base, direction, scale, settings),
        Aim::Elevation(e) => {
            let rise = e - base.z;
            let grade = if rise > 0.0 { spec.cut_grade } else { spec.fill_grade };
            (rise, rise.abs() / (grade * scale))
        }
        // Measured: it rises only for a rise and an up slope; a fall or a
        // down slope (or both) falls.
        Aim::Relative(d) => (if d > 0.0 && spec.grade > 0.0 { d } else { -d.abs() }, d.abs() / (spec.grade.abs() * scale)),
        // The plan distance square to the faces: along a bisector it is
        // longer, the fall the same.
        Aim::Distance(d) => (spec.grade * d, d / scale),
        Aim::Between(a, b) => {
            let t = if (b[0] - a[0]).abs() > SAME { ((chainage - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0) } else { 0.0 };
            (a[2] + t * (b[2] - a[2]), (a[1] + t * (b[1] - a[1])) / scale)
        }
    };
    let side = if rise > 1e-12 {
        ocs_tin::BatterSide::Cut
    } else if rise < -1e-12 {
        ocs_tin::BatterSide::Fill
    } else {
        ocs_tin::BatterSide::OnSurface
    };
    Ok(ocs_tin::BatterOutcome::Daylight(ocs_tin::Daylight {
        position: ocs_tin::Vector3::new(base.x + direction.x * run, base.y + direction.y * run, base.z + rise),
        distance: run,
        side,
    }))
}

/// Every projection of the stations, a corner's fan spread every
/// `fan_step` radians.
fn try_all(aim: &Aim, spec: &Spec, settings: &TieSettings, stations: &[Station], fan_step: f64) -> Result<Vec<Tried>, String> {
    let mut out = Vec::new();
    for station in stations {
        match *station {
            Station::Ray { chainage, base, direction, scale, valley } => out.push(Tried {
                chainage,
                base,
                outcome: project(aim, spec, settings, chainage, base, direction, scale)?,
                valley: valley.then_some(direction),
            }),
            Station::Fan { chainage, base, from, turn } => {
                let count = ((turn.abs() / fan_step).ceil() as usize).max(1);
                let shot = |t: f64| project(aim, spec, settings, chainage, base, tie::rotate(from, turn * t), 1.0);
                let mut fan = (0..=count).map(|k| shot(k as f64 / count as f64).map(|o| (k as f64 / count as f64, o))).collect::<Result<Vec<_>, _>>()?;
                if let Aim::Tin(ref cut, _) = *aim {
                    let ray = |t: f64| tie::rotate(from, turn * t);
                    fan = corner_elevations(cut, fan, &shot, (base.x, base.y), &ray, (turn.abs() / fan_step).max(1e-9))?;
                }
                out.extend(fan.into_iter().map(|(_, outcome)| Tried { chainage, base, outcome, valley: None }));
            }
        }
    }
    Ok(out)
}

/// A corner's fan reaching a surface the way the target line is kept
/// (measured on a pad's corner arcs, and the volumes they give):
/// - the fan's two ends, and a point where the target line crosses an
///   edge of the surface's triangles, stay on the surface;
/// - between two of those the target line is an arc through both, fitted
///   to the projections in between; its points lie where rays spread
///   evenly round the corner meet the arc, one fewer piece than the fan's
///   angle step asks for (29 over a right angle at 3°, 14 over half);
/// - their elevations lie on a straight grade between the two, by the
///   length along the target line.
/// `fan` holds each projection's share of the turn; `ray` turns a share
/// into a direction from the corner `corner`, `pieces` is the turn over
/// the fan's angle step.
fn corner_elevations(
    cut: &ocs_tin::TriangleCut,
    fan: Vec<(f64, ocs_tin::BatterOutcome)>,
    shot: &dyn Fn(f64) -> Result<ocs_tin::BatterOutcome, String>,
    corner: (f64, f64),
    ray: &dyn Fn(f64) -> Vector2,
    pieces: f64,
) -> Result<Vec<(f64, ocs_tin::BatterOutcome)>, String> {
    let at = |o: &ocs_tin::BatterOutcome| match o {
        ocs_tin::BatterOutcome::Daylight(d) => Some(d.position),
        _ => None,
    };
    if fan.len() < 3 || fan.iter().any(|(_, o)| at(o).is_none()) {
        return Ok(fan);
    }
    let plan = |p: ocs_tin::Vector3| ocs_tin::Vector2::new(p.x, p.y);
    // Whether the plan segment a-b crosses a triangle edge between its ends.
    let crosses = |a: ocs_tin::Vector3, b: ocs_tin::Vector3| -> bool {
        let length = (b.x - a.x).hypot(b.y - a.y);
        cut.cut(&[plan(a), plan(b)]).is_ok_and(|runs| runs.iter().flatten().any(|s| s.chainage > 1e-6 && s.chainage < length - 1e-6))
    };
    let p: Vec<ocs_tin::Vector3> = fan.iter().filter_map(|(_, o)| at(o)).collect();
    let n = fan.len();
    // The points kept on the surface: the ends, a projection on an edge,
    // and where the target line crosses one between two projections.
    let mut keys: Vec<(f64, ocs_tin::BatterOutcome)> = vec![fan[0].clone()];
    for k in 0..n - 1 {
        if k > 0 {
            // A point on an edge: a short piece across it crosses the edge.
            let (a, b) = (p[k - 1], p[k + 1]);
            let l = (b.x - a.x).hypot(b.y - a.y).max(1e-12);
            let (ux, uy) = ((b.x - a.x) / l * 1e-4, (b.y - a.y) / l * 1e-4);
            if crosses(ocs_tin::Vector3::new(p[k].x - ux, p[k].y - uy, 0.0), ocs_tin::Vector3::new(p[k].x + ux, p[k].y + uy, 0.0)) {
                keys.push(fan[k].clone());
                continue;
            }
        }
        if !crosses(p[k], p[k + 1]) {
            continue;
        }
        // Where the target line meets the edge, to a fine share of the turn.
        let (mut lo, mut hi) = (fan[k].0, fan[k + 1].0);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            match at(&shot(mid)?) {
                Some(q) if crosses(p[k], q) => hi = mid,
                Some(_) => lo = mid,
                None => break,
            }
        }
        let t = 0.5 * (lo + hi);
        let o = shot(t)?;
        if at(&o).is_some() {
            keys.push((t, o));
        }
    }
    keys.push(fan[n - 1].clone());
    let mut out = vec![keys[0].clone()];
    for w in keys.windows(2) {
        let ((t0, o0), (t1, o1)) = (&w[0], &w[1]);
        let (Some(a), Some(b)) = (at(o0), at(o1)) else { return Ok(fan) };
        let count = (((t1 - t0) * pieces - 1e-9).ceil() as usize).saturating_sub(1).max(1);
        let share = |j: usize| t0 + (t1 - t0) * j as f64 / count as f64;
        let mut inner = Vec::new();
        for j in 1..count {
            match at(&shot(share(j))?) {
                Some(q) => inner.push(q),
                None => return Ok(fan),
            }
        }
        let arc = fit_arc((a.x, a.y), (b.x, b.y), &inner.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>());
        let placed: Vec<(f64, f64)> = inner
            .iter()
            .enumerate()
            .map(|(j, q)| {
                let u = ray(share(j + 1));
                arc.and_then(|(c, r)| ray_on_circle(corner, (u.x, u.y), c, r)).unwrap_or((q.x, q.y))
            })
            .collect();
        // The length along the target line to each point, and in all.
        let mut along = vec![0.0];
        let mut last = (a.x, a.y);
        for &p in placed.iter().chain(std::iter::once(&(b.x, b.y))) {
            along.push(along[along.len() - 1] + (p.0 - last.0).hypot(p.1 - last.1));
            last = p;
        }
        let total = along[along.len() - 1].max(1e-12);
        let side = match o0 {
            ocs_tin::BatterOutcome::Daylight(d) => d.side,
            _ => return Ok(fan),
        };
        for (j, &(x, y)) in placed.iter().enumerate() {
            let z = a.z + (b.z - a.z) * along[j + 1] / total;
            let j = j + 1;
            out.push((
                share(j),
                ocs_tin::BatterOutcome::Daylight(ocs_tin::Daylight {
                    position: ocs_tin::Vector3::new(x, y, z),
                    distance: (x - corner.0).hypot(y - corner.1),
                    side,
                }),
            ));
        }
        out.push((*t1, o1.clone()));
    }
    Ok(out)
}

/// The circle through `a` and `b` lying closest to `points` (least squares
/// of their distances from it): its centre and radius.
fn fit_arc(a: (f64, f64), b: (f64, f64), points: &[(f64, f64)]) -> Option<((f64, f64), f64)> {
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    if points.is_empty() || l < 1e-9 {
        return None;
    }
    let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let n = (-(b.1 - a.1) / l, (b.0 - a.0) / l);
    let circle = |s: f64| ((m.0 + s * n.0, m.1 + s * n.1), (l * l / 4.0 + s * s).sqrt());
    let cost = |s: f64| {
        let (c, r) = circle(s);
        points.iter().map(|p| ((p.0 - c.0).hypot(p.1 - c.1) - r).powi(2)).sum::<f64>()
    };
    // The centre lies on the chord's bisector; golden-section search along it.
    let (mut lo, mut hi) = (-1e3 * l, 1e3 * l);
    let g = 0.5 * (5f64.sqrt() - 1.0);
    for _ in 0..200 {
        let (x1, x2) = (hi - g * (hi - lo), lo + g * (hi - lo));
        if cost(x1) < cost(x2) {
            hi = x2;
        } else {
            lo = x1;
        }
    }
    Some(circle(0.5 * (lo + hi)))
}

/// Where the ray from `from` along `u` leaves the circle (`c`, `r`).
fn ray_on_circle(from: (f64, f64), u: (f64, f64), c: (f64, f64), r: f64) -> Option<(f64, f64)> {
    let (fx, fy) = (from.0 - c.0, from.1 - c.1);
    let k = fx * u.0 + fy * u.1;
    let d = k * k - (fx * fx + fy * fy - r * r);
    let t = -k + d.max(0.0).sqrt();
    (d >= -1e-9 && t > 0.0).then(|| (from.0 + t * u.0, from.1 + t * u.1))
}

/// Where a projection starts.
#[derive(Clone, Copy, Debug)]
struct Foot {
    chainage: f64,
    base: Vector3,
}

/// A run of projections that reach the target: the target line's points in
/// order, each with the foot of its projection (`None` where a loop was cut
/// off), and whether it goes round a closed footprint.
struct Run {
    points: Vec<(Option<Foot>, Vector3)>,
    ring: bool,
}

/// A grading worked out.
struct Graded {
    segments: Vec<tie::Segment>,
    runs: Vec<Run>,
}

/// The footprint from chainage `from` to `to`, round its end when `to`
/// comes before `from` (on a closed footprint).
fn path(segments: &[tie::Segment], from: f64, to: f64) -> Vec<Vector3> {
    let mut out = if to >= from - SAME {
        tie::base_between(segments, from, to)
    } else {
        [
            tie::base_between(segments, from, f64::INFINITY),
            tie::base_between(segments, 0.0, to),
        ]
        .concat()
    };
    out.dedup_by(|p, q| (p.x - q.x).hypot(p.y - q.y) <= SAME);
    out
}

impl Run {
    fn feet(&self) -> impl Iterator<Item = (usize, Foot)> + '_ {
        self.points.iter().enumerate().filter_map(|(k, (f, _))| f.map(|f| (k, f)))
    }

    /// The footprint under the run, from its first projection to its last.
    fn base(&self, segments: &[tie::Segment]) -> Vec<Vector3> {
        if self.ring {
            // Through every foot too: a destructive hide boundary keeps a
            // triangle with a corner on its edge but not at its vertex.
            let mut at: Vec<(f64, Vector3)> = segments.iter().map(|s| (s.from, s.a)).chain(self.feet().map(|(_, f)| (f.chainage, f.base))).collect();
            at.sort_by(|p, q| p.0.total_cmp(&q.0));
            let mut b: Vec<Vector3> = at.into_iter().map(|(_, p)| p).collect();
            b.dedup_by(|p, q| (p.x - q.x).hypot(p.y - q.y) <= SAME);
            if b.len() > 1 && (b[0].x - b[b.len() - 1].x).hypot(b[0].y - b[b.len() - 1].y) <= SAME {
                b.pop();
            }
            b.push(b[0]);
            return b;
        }
        let mut feet = self.feet();
        match (feet.next(), feet.last()) {
            (Some((_, a)), Some((_, b))) => path(segments, a.chainage, b.chainage),
            (Some((_, a)), None) => vec![a.base],
            _ => Vec::new(),
        }
    }

    /// The target line's points, a point met twice in a row given once.
    fn target(&self) -> Vec<Vector3> {
        let mut out: Vec<Vector3> = self.points.iter().map(|(_, p)| *p).collect();
        out.dedup_by(|p, q| (p.x - q.x).hypot(p.y - q.y) <= SAME && (p.z - q.z).abs() <= SAME);
        out
    }

    /// The faces between consecutive projections: the footprint between
    /// their feet and the target line back between their ends.
    fn faces(&self, segments: &[tie::Segment]) -> Vec<[Vector3; 3]> {
        let feet: Vec<(usize, Foot)> = self.feet().collect();
        let mut pairs: Vec<((usize, Foot), (usize, Foot))> = feet.windows(2).map(|w| (w[0], w[1])).collect();
        if self.ring && feet.len() >= 2 {
            pairs.push((feet[feet.len() - 1], feet[0]));
        }
        let mut out = Vec::new();
        for ((i, a), (j, b)) in pairs {
            let mut ring = path(segments, a.chainage, b.chainage);
            let back: Vec<Vector3> = if j > i {
                self.points[i..=j].iter().map(|(_, p)| *p).collect()
            } else {
                self.points[i..].iter().chain(&self.points[..=j]).map(|(_, p)| *p).collect()
            };
            ring.extend(back.into_iter().rev());
            out.extend(triangulate(&ring));
        }
        out
    }
}

/// The settings the surface tie's stations and checks read.
fn settings_of(spec: &Spec, reach: f64, interval: f64) -> TieSettings {
    TieSettings {
        side: match spec.side {
            Side::Left => TieSide::Left,
            Side::Right => TieSide::Right,
        },
        cut_grade: spec.cut_grade,
        fill_grade: spec.fill_grade,
        interval,
        corners: Corners::Round,
        start: None,
        stop: None,
        max_distance: reach,
        batter_lines: true,
    }
}

/// Refused unless the grades and the target suit each other.
fn check(spec: &Spec) -> Result<(), String> {
    let positive = |v: f64| v.is_finite() && v > 0.0;
    match spec.target {
        Target::Surface(_) | Target::Elevation(_) if !(positive(spec.cut_grade) && positive(spec.fill_grade)) => {
            Err("the cut and fill slopes must be more than 0".into())
        }
        Target::Elevation(e) if !e.is_finite() => Err("the target elevation is not a number".into()),
        Target::RelativeElevation(d) if !(d.is_finite() && spec.grade.is_finite() && spec.grade != 0.0) => {
            Err("the relative elevation must be a number and the slope other than 0".into())
        }
        Target::Distance(d) if !(positive(d) && spec.grade.is_finite()) => {
            Err("the distance must be more than 0 and the slope a number".into())
        }
        Target::Transition(..) | Target::Ramp(..) if spec.range.is_none() => Err("a transition runs between two chainages".into()),
        Target::Ramp(a, b) if !a.iter().chain(&b).all(|v| v.is_finite()) => Err("the transition's values are not numbers".into()),
        _ => match spec.range {
            Some((lo, hi)) if !(lo.is_finite() && hi.is_finite()) || hi < lo => {
                Err("the end chainage is before the start chainage".into())
            }
            _ => Ok(()),
        },
    }
}

/// (chainage, plan run, rise) of the last projection of grading
/// `grading` (`last`) or of its first: where a transition meets it.
fn end_of(document: &Document, grading: Handle, last: bool) -> Result<[f64; 3], String> {
    let link = document.get_entity(grading).and_then(link_of).ok_or("a grading the transition runs between is gone")?;
    if matches!(link.spec.target, Target::Transition(..)) {
        return Err("a transition runs between two gradings, not transitions".into());
    }
    projection_end(document, &link, last)
}

/// (chainage, plan run, rise) of the last projection (`last`) or the
/// first of the grading `link` describes.
fn projection_end(document: &Document, link: &Link, last: bool) -> Result<[f64; 3], String> {
    let graded = work_out(document, link)?;
    let ends = graded.runs.iter().flat_map(|r| r.points.iter()).filter_map(|(f, p)| f.map(|f| (f, *p)));
    let pick = |a: &(Foot, Vector3), b: &(Foot, Vector3)| a.0.chainage.total_cmp(&b.0.chainage);
    let (foot, p) = if last { ends.max_by(pick) } else { ends.min_by(pick) }.ok_or("a grading the transition runs between has no projection")?;
    Ok([foot.chainage, (p.x - foot.base.x).hypot(p.y - foot.base.y), p.z - foot.base.z])
}

/// Works out the grading `link` describes from the drawing as it is now.
fn work_out(document: &Document, link: &Link) -> Result<Graded, String> {
    check(&link.spec)?;
    let footprint = document.get_entity(link.footprint).ok_or("the footprint is gone")?;
    let points = footprint_points(document, footprint).ok_or("the footprint cannot be read")?;
    let (segments, closed) = tie::segments(&points);
    let total = segments.last().map(|s| s.from + s.length).ok_or("the footprint has no length")?;
    let s = &link.spec;
    let aim = match s.target {
        Target::Surface(h) => tin_aim(document, h, &points)?,
        Target::Elevation(e) => Aim::Elevation(e),
        Target::RelativeElevation(d) => Aim::Relative(d),
        Target::Distance(d) => Aim::Distance(d),
        Target::Transition(a, b) => Aim::Between(end_of(document, a, true)?, end_of(document, b, false)?),
        Target::Ramp(a, b) => Aim::Between(a, b),
    };
    let reach = match aim {
        Aim::Tin(_, reach) => reach,
        _ => total,
    };
    let tessellation = tessellation_of(document, link.group);
    let settings = settings_of(s, reach, tessellation.0);
    let (lo, hi) = s.range.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
    let mut ends: Vec<f64> = s.range.map(|(a, b)| vec![a, b]).unwrap_or_default();
    // Where the footprint passes through the target surface (cut turns to
    // fill) a projection of no length stands (measured: the face rings
    // meet the footprint there).
    if let Aim::Tin(cut, _) = &aim {
        ends.extend(crossings(cut, &segments, s.range).into_iter().map(|c| c.0));
    }
    let keep = |c: f64, _: Vector3| (lo - SAME..=hi + SAME).contains(&c);
    let stations = tie::stations(&segments, closed, settings.side, &settings, &ends, &keep);
    let tried = try_all(&aim, s, &settings, &stations, tessellation.1)?;
    let crosses = tie::crosses_a_valley(&tried, &settings, total, closed);
    // The runs of projections that reach the target.
    let (mut runs, mut run, mut broken): (Vec<Vec<usize>>, Vec<usize>, bool) = (Vec::new(), Vec::new(), false);
    for (k, t) in tried.iter().enumerate() {
        if crosses[k] {
            continue;
        }
        if t.outcome.daylight().is_some() {
            run.push(k);
        } else {
            broken = true;
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
        }
    }
    let whole = s.range.is_none();
    // A closed footprint graded the whole way round: the run ends where it began.
    let ring = closed && whole && !broken && runs.is_empty() && !run.is_empty();
    if !run.is_empty() {
        if closed && whole && !runs.is_empty() && runs[0].first() == Some(&0) {
            let first = runs.remove(0);
            run.extend(first);
        }
        runs.push(run);
    }
    if runs.is_empty() {
        return Err("no projection of the grading reaches its target".into());
    }
    let window = tried.len() + 8;
    let runs = runs
        .into_iter()
        .map(|run| {
            let mut points: Vec<(Option<usize>, Vector3)> = run
                .iter()
                .map(|&k| (Some(k), tried[k].outcome.daylight().map_or(Vector3::ZERO, |d| drawing_point(d.position))))
                .collect();
            if ring {
                points.push(points[0]);
            }
            tie::untangle(&mut points, window);
            if ring {
                points.pop();
            }
            Run {
                points: points
                    .into_iter()
                    .map(|(k, p)| (k.map(|k| Foot { chainage: tried[k].chainage, base: tried[k].base }), p))
                    .collect(),
                ring,
            }
        })
        .collect();
    Ok(Graded { segments, runs })
}

impl Graded {
    /// As the surface tie's strings: the target lines and projections the
    /// block draws and the group surface is built from.
    fn strings(&self) -> tie::Tie {
        let strings = self
            .runs
            .iter()
            .map(|run| tie::DaylightString {
                side: TieSide::Left,
                points: run.target(),
                closed: run.ring,
                batters: run
                    .points
                    .iter()
                    .filter_map(|(f, p)| f.map(|f| tie::Batter { chainage: f.chainage, base: f.base, daylight: *p }))
                    .collect(),
                base: run.base(&self.segments),
            })
            .collect();
        tie::Tie { strings, ..tie::Tie::default() }
    }

    fn faces(&self) -> Vec<[Vector3; 3]> {
        self.runs.iter().flat_map(|run| run.faces(&self.segments)).collect()
    }
}

/// Twice the signed plan area of triangle `a b c` (positive anticlockwise).
fn cross(a: Vector3, b: Vector3, c: Vector3) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Surface `surface`'s elevation at each plan point (`None` off it).
pub fn surface_elevations(document: &Document, surface: Handle, points: &[[f64; 2]]) -> Vec<Option<f64>> {
    let faces: Vec<[Vector3; 3]> =
        engine_tin(document, surface).map(|t| t.drawn_triangles()).unwrap_or_default().iter().map(|t| t.map(|v| Vector3::new(v.x, v.y, v.z))).collect();
    points
        .iter()
        .map(|p| {
            let t = faces.iter().find(|t| in_triangle(*p, t))?;
            let q = Vector3::new(p[0], p[1], 0.0);
            let area = cross(t[0], t[1], t[2]);
            let (a, b) = (cross(q, t[1], t[2]) / area, cross(t[0], q, t[2]) / area);
            Some(a * t[0].z + b * t[1].z + (1.0 - a - b) * t[2].z)
        })
        .collect()
}

/// Surface `surface`'s triangle edges in plan (each once).
pub fn surface_edges(document: &Document, surface: Handle) -> Vec<([f64; 2], [f64; 2])> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for t in engine_tin(document, surface).map(|t| t.drawn_triangles()).unwrap_or_default() {
        for k in 0..3 {
            let (a, b) = ([t[k].x, t[k].y], [t[(k + 1) % 3].x, t[(k + 1) % 3].y]);
            let (a, b) = if (a[0], a[1]) <= (b[0], b[1]) { (a, b) } else { (b, a) };
            if seen.insert([a[0].to_bits(), a[1].to_bits(), b[0].to_bits(), b[1].to_bits()]) {
                out.push((a, b));
            }
        }
    }
    out
}

/// Whether plan point `p` is in triangle `t` (on its edges too).
fn in_triangle(p: [f64; 2], t: &[Vector3; 3]) -> bool {
    let p = Vector3::new(p[0], p[1], 0.0);
    let s = cross(t[0], t[1], t[2]).signum();
    let eps = 1e-12;
    s != 0.0
        && cross(t[0], t[1], p) * s >= -eps
        && cross(t[1], t[2], p) * s >= -eps
        && cross(t[2], t[0], p) * s >= -eps
}

/// Triangles covering the plan polygon `ring` (by clipping ears), each
/// corner one of its points: a face between projections, or an infill
/// (the TIN of its boundary points).
fn triangulate(ring: &[Vector3]) -> Vec<[Vector3; 3]> {
    let mut p: Vec<Vector3> = Vec::with_capacity(ring.len());
    for q in ring {
        if p.last().is_none_or(|l: &Vector3| (l.x - q.x).hypot(l.y - q.y) > SAME) {
            p.push(*q);
        }
    }
    while p.len() > 1 && (p[0].x - p[p.len() - 1].x).hypot(p[0].y - p[p.len() - 1].y) <= SAME {
        p.pop();
    }
    let sign = tie::area(&p).signum();
    if p.len() < 3 || tie::area(&p).abs() <= 1e-12 {
        return Vec::new();
    }
    let eps = 1e-12;
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    while idx.len() > 3 {
        let m = idx.len();
        let corner = |k: usize| (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
        let ear = (0..m).find(|&k| {
            let (a, b, c) = corner(k);
            let t = [p[a], p[b], p[c]];
            cross(t[0], t[1], t[2]) * sign > eps
                && idx.iter().all(|&q| {
                    let same = |r: usize| (p[q].x - p[r].x).hypot(p[q].y - p[r].y) <= SAME;
                    same(a) || same(b) || same(c) || !in_triangle([p[q].x, p[q].y], &t)
                })
        });
        match ear {
            Some(k) => {
                let (a, b, c) = corner(k);
                out.push([p[a], p[b], p[c]]);
                idx.remove(k);
            }
            // Only straight corners left without an ear: drop the flattest.
            None => {
                let k = (0..m)
                    .min_by(|&x, &y| {
                        let f = |k: usize| {
                            let (a, b, c) = corner(k);
                            cross(p[a], p[b], p[c]).abs()
                        };
                        f(x).total_cmp(&f(y))
                    })
                    .unwrap_or(0);
                idx.remove(k);
            }
        }
    }
    if let [a, b, c] = idx[..] {
        if cross(p[a], p[b], p[c]) * sign > eps {
            out.push([p[a], p[b], p[c]]);
        }
    }
    out
}

/// A new anonymous block: its name and record.
fn new_block(document: &mut Document) -> Result<(String, Handle), String> {
    let name = crate::scene::assoc_array::next_anonymous_name(document);
    let record = document.allocate_handle();
    let marker = document.allocate_handle();
    let end = document.allocate_handle();
    let mut block_record = BlockRecord::new(name.clone());
    block_record.handle = record;
    block_record.block_entity_handle = marker;
    block_record.block_end_handle = end;
    block_record.flags.anonymous = true;
    document.block_records.add(block_record).map_err(|e| e.to_string())?;
    let mut block = Block::new(&name, Vector3::ZERO);
    block.common.handle = marker;
    block.common.owner_handle = record;
    document.add_entity(EntityType::Block(Box::new(block))).map_err(|e| e.to_string())?;
    let mut block_end = BlockEnd::new();
    block_end.common.handle = end;
    block_end.common.owner_handle = record;
    document.add_entity(EntityType::BlockEnd(block_end)).map_err(|e| e.to_string())?;
    Ok((name, record))
}

/// One reference to block `name` at the origin on `layer`, keeping `values`.
fn place(document: &mut Document, name: String, record: Handle, layer: &str, values: Vec<XDataValue>) -> Result<Handle, String> {
    let mut insert = Insert::new(name, Vector3::ZERO);
    insert.common.layer = layer.to_string();
    let handle = document.add_entity(EntityType::Insert(Box::new(insert))).map_err(|e| e.to_string())?;
    if let Some(r) = document.block_records.iter_mut().find(|r| r.handle == record) {
        r.insert_handles.push(handle);
    }
    crate::entities::dispatch::set_entity_xdata(document, handle, GRADING_APP, Some(values));
    Ok(handle)
}

/// The plan Daylight Line and Projection Lines components of grading style
/// `name`: shown, layer and colour (`None` when the style or its
/// components do not read).
fn style_looks(document: &Document, name: &str) -> Option<[c3d::ParcelStyleComponent; 2]> {
    let plan = c3d::grading_style_settings(document, style_named(document, name)?)?.lists.into_iter().next()?;
    // Components: center marker, daylight line, projection lines, ...
    Some([plan.get(1)?.clone(), plan.get(2)?.clone()])
}

fn style_named(document: &Document, name: &str) -> Option<Handle> {
    document.objects.iter().find_map(|(h, o)| match o {
        document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_GRADING_STYLE" && a.decode().strings.first().is_some_and(|s| s == name) => Some(*h),
        _ => None,
    })
}

/// The center marker of grading style `name`: its plan component and its
/// size (`None` when the style does not read).
fn style_marker(document: &Document, name: &str) -> Option<(c3d::ParcelStyleComponent, ocs_model::entities::proxy_graphics::MarkerSize)> {
    let style = style_named(document, name)?;
    let plan = c3d::grading_style_settings(document, style)?.lists.into_iter().next()?;
    Some((plan.first()?.clone(), ocs_model::entities::civil::grading_marker_size(document, style)?))
}

/// Where a grading's center marker stands: its first face's label point
/// (measured: a face split into cut and fill keeps the marker in its
/// first part), between the footprint's and the face's mean elevations.
fn marker_point(run: &Run, segments: &[tie::Segment]) -> Option<Vector3> {
    let feet: Vec<(usize, Foot)> = run.feet().collect();
    let (first, _) = *feet.first()?;
    // The first part ends where the target line comes back to its foot.
    let end = feet.iter().skip(1).find(|(k, f)| {
        let p = run.points[*k].1;
        (f.base.x - p.x).hypot(f.base.y - p.y) <= SAME && (f.base.z - p.z).abs() <= SAME
    });
    let mut base = match (run.ring, end) {
        (_, Some((_, f))) => path(segments, feet[0].1.chainage, f.chainage),
        (true, None) => run.base(segments),
        (false, None) => path(segments, feet[0].1.chainage, feet.last()?.1.chainage),
    };
    let last = end.map_or(run.points.len() - 1, |(k, _)| *k);
    let target: Vec<Vector3> = run.points[first..=last].iter().map(|(_, p)| *p).collect();
    let rings: Vec<Vec<[f64; 2]>> = if run.ring && end.is_none() {
        base.pop();
        vec![base.iter().map(|p| [p.x, p.y]).collect(), target.iter().map(|p| [p.x, p.y]).collect()]
    } else {
        vec![base.iter().chain(target.iter().rev()).map(|p| [p.x, p.y]).collect()]
    };
    let [x, y] = label_point(&rings)?;
    let mean = |v: &mut dyn Iterator<Item = f64>| {
        let (s, n) = v.fold((0.0, 0), |(s, n), z| (s + z, n + 1));
        s / n.max(1) as f64
    };
    let foot = mean(&mut base.iter().map(|p| p.z));
    let face = mean(&mut base.iter().chain(&target).map(|p| p.z));
    Some(Vector3::new(x, y, (foot + face) / 2.0))
}

/// Where the center marker of the grading `link` describes stands, the way
/// its record holds it: the point an opened record kept while the daylight
/// is still the one it stood for, else for a grading the drawing's records
/// can hold (see [`distance_record`]) by the records' own rule where it is
/// known, else [`marker_point`].
fn anchor_of(link: &Link, graded: &Graded) -> Option<[f64; 3]> {
    let ruled = daylight_of(graded).and_then(|day| {
        kept_anchor(link, &day).map(|k| k.0).or_else(|| {
            let footprint = footprint_of(graded);
            // Straight gradings to an elevation or a relative elevation
            // keep the rule too (measured); their corners are not known.
            match (link.spec.target, link.spec.range) {
                (Target::Distance(_), None) => distance_anchor(&footprint, &day),
                (Target::Elevation(_) | Target::RelativeElevation(_), None) if footprint.len() == 2 => distance_anchor(&footprint, &day),
                _ => None,
            }
        })
    });
    ruled.or_else(|| {
        let run = graded.runs.first()?;
        let p = marker_point(run, &graded.segments)?;
        // A closed grading's record keeps it at the mean elevation of its
        // footprint's corners and its daylight's points.
        let z = match (run.ring, link.spec.target, link.spec.range, daylight_of(graded)) {
            (true, Target::Distance(_), None, Some(day)) => {
                let foot = footprint_of(graded);
                let all: Vec<f64> = foot[1..].iter().chain(&day).map(|q| q[2]).collect();
                all.iter().sum::<f64>() / all.len() as f64
            }
            _ => p.z,
        };
        Some([p.x, p.y, z])
    })
}

/// The footprint's points of a worked-out grading.
fn footprint_of(graded: &Graded) -> Vec<[f64; 3]> {
    let segments = &graded.segments;
    segments.first().map(|s| s.a).into_iter().chain(segments.iter().map(|s| s.b)).map(|p| [p.x, p.y, p.z]).collect()
}

/// The records' rule for where the center marker of a grading by Grade to
/// Distance stands, from its footprint's and daylight's points (as
/// [`daylight_of`] gives them): a straight grading's at its face's middle,
/// a corner's on the last segment's face, at the measured elevations.
/// `None` for other forms.
// ponytail: four of the six corner stages; a 90° outside corner and a
// sharp inside one put it elsewhere (their rule not found).
fn distance_anchor(footprint: &[[f64; 3]], daylight: &[[f64; 3]]) -> Option<[f64; 3]> {
    let foot = footprint.first()?[2];
    let mean = |q: [[f64; 3]; 4], i: usize| (q[0][i] + q[1][i] + q[2][i] + q[3][i]) / 4.0;
    match (footprint, daylight) {
        ([a, b], [d, c]) => {
            let q = [*a, *b, *c, *d];
            Some([mean(q, 0), mean(q, 1), (foot + mean(q, 2)) / 2.0])
        }
        ([_, p, b], [_, rest @ .., c]) => {
            let (q2, w) = match rest {
                // The inside: the last face runs back from the daylight's
                // end by the segment's length.
                [_] => ([c[0] - (b[0] - p[0]), c[1] - (b[1] - p[1]), c[2]], 1.0 / 3.0),
                [_, q2] => (*q2, 3.0 / 7.0),
                _ => return None,
            };
            let q = [*p, *b, *c, q2];
            Some([mean(q, 0), mean(q, 1), foot + (c[2] - foot) * w])
        }
        _ => None,
    }
}

/// The marker point `link` kept, while `daylight` is the one it stood for.
fn kept_anchor(link: &Link, daylight: &[[f64; 3]]) -> Option<([f64; 3], Option<[f64; 3]>)> {
    let (at, second, day) = link.anchor.as_ref()?;
    // A record made elsewhere solves its daylight to a few millionths, and
    // a closed one may give its start again at its end.
    let near = |p: &[f64; 3], q: &[f64; 3]| p.iter().zip(q).all(|(a, b)| (a - b).abs() <= 1e-3);
    let open = |d: &[[f64; 3]]| match d {
        [first, .., last] if near(first, last) => d.len() - 1,
        _ => d.len(),
    };
    let (n, m) = (open(day), open(daylight));
    let same = n == m && day[..n].iter().zip(&daylight[..m]).all(|(p, q)| near(p, q));
    same.then_some((*at, *second))
}

/// A face's label point: from the middle of its extents, slid along the
/// vertical, then the horizontal line through it to the deepest point
/// (farthest from the face's edges) nearest that middle; the horizontal
/// one only when deeper (measured on graded faces: an L or a stepped
/// strip takes the vertical line's point where both reach as deep).
fn label_point(rings: &[Vec<[f64; 2]>]) -> Option<[f64; 2]> {
    let edges = || rings.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])));
    let depth = |p: [f64; 2]| {
        let mut inside = false;
        let mut near = f64::INFINITY;
        for (a, b) in edges() {
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                inside = !inside;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            near = near.min((a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1]));
        }
        if inside { near } else { -1.0 }
    };
    let (lo, hi) = rings.iter().flatten().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
    if !lo[0].is_finite() {
        return None;
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let scale = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).max(1.0);
    let mut best: Option<(f64, [f64; 2])> = None;
    for axis in [1, 0] {
        let at = |t: f64| if axis == 0 { [c[0] + t, c[1]] } else { [c[0], c[1] + t] };
        let (from, to) = (lo[axis] - c[axis], hi[axis] - c[axis]);
        let n = 1024;
        let step = (to - from) / n as f64;
        let samples: Vec<(f64, f64)> = (0..=n).map(|i| from + step * i as f64).map(|t| (t, depth(at(t)))).collect();
        let m = samples.iter().max_by(|x, y| x.1.total_cmp(&y.1)).map_or(0.0, |m| m.0);
        let (mut a, mut b) = (m - step, m + step);
        for _ in 0..100 {
            let (m1, m2) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if depth(at(m1)) < depth(at(m2)) { a = m1 } else { b = m2 }
        }
        let peak = (a + b) / 2.0;
        let top = depth(at(peak)).max(samples.iter().map(|s| s.1).fold(f64::NEG_INFINITY, f64::max));
        if top <= 0.0 {
            continue;
        }
        let tol = 1e-6 * scale;
        let t = if depth(c) >= top - tol {
            0.0
        } else {
            samples
                .iter()
                .filter(|s| s.1 >= top - tol)
                .min_by(|x, y| (x.0.abs(), -x.0.signum()).partial_cmp(&(y.0.abs(), -y.0.signum())).unwrap())
                .map_or(peak, |s| s.0)
        };
        if best.is_none_or(|b| top > b.0 + 1e-9 * scale) {
            best = Some((top, at(t)));
        }
    }
    best.map(|b| b.1)
}

/// The grading's lines in block `record`: its target lines and
/// projections. Measured: a piece on the cut side (its target above its
/// foot) draws with the cut style's Daylight Line or Projection Lines
/// component, on the fill side with the fill style's; a hidden component
/// draws nothing. Without a style that reads, on `layer` by layer.
fn draw(document: &mut Document, record: Handle, layer: &str, link: &Link, graded: &Graded) -> Result<(), String> {
    let looks = [style_looks(document, &link.styles[0]), style_looks(document, &link.styles[1])];
    let mut lines: Vec<(Vec<Vector3>, bool, bool, usize)> = Vec::new();
    let mut first_cut = None;
    for run in &graded.runs {
        // Each point's rise above its foot (a point without one: the last).
        let mut rise = 0.0;
        let points: Vec<(Vector3, f64)> = run
            .points
            .iter()
            .map(|(f, p)| {
                if let Some(f) = f {
                    rise = p.z - f.base.z;
                }
                (*p, rise)
            })
            .collect();
        let n = points.len();
        let ends = if run.ring { n } else { n.saturating_sub(1) };
        // The target line in pieces of one side: a segment goes with the
        // end standing further from its foot.
        let mut pieces: Vec<(bool, Vec<Vector3>)> = Vec::new();
        for i in 0..ends {
            let (a, b) = (points[i], points[(i + 1) % n]);
            if (a.0.x - b.0.x).hypot(a.0.y - b.0.y) <= SAME && (a.0.z - b.0.z).abs() <= SAME {
                continue;
            }
            let cut = if a.1.abs() >= b.1.abs() { a.1 > 0.0 } else { b.1 > 0.0 };
            match pieces.last_mut() {
                Some((c, line)) if *c == cut && line.last() == Some(&a.0) => line.push(b.0),
                _ => pieces.push((cut, vec![a.0, b.0])),
            }
        }
        let whole = run.ring && pieces.len() == 1;
        first_cut = first_cut.or(pieces.first().map(|p| p.0));
        for (cut, mut line) in pieces {
            if whole {
                line.pop();
            }
            lines.push((line, whole, cut, 0));
        }
        // Measured: a projection line is drawn at each end of the grading
        // and where the footprint turns (a corner's fan only at its first
        // and last ray), not at the stations between. A ring has no ends:
        // its last station is one between.
        let feet: Vec<(Foot, Vector3)> = run.points.iter().filter_map(|(f, p)| f.map(|f| (f, *p))).collect();
        let vertex = |c: f64| graded.segments.iter().any(|s| (s.from - c).abs() <= SAME || (s.from + s.length - c).abs() <= SAME);
        for (k, &(f, p)) in feet.iter().enumerate() {
            let shared = |j: Option<usize>| j.and_then(|j| feet.get(j)).is_some_and(|g| (g.0.chainage - f.chainage).abs() <= SAME);
            let end = !run.ring && (k == 0 || k + 1 == feet.len());
            let turn = vertex(f.chainage) && !(shared(k.checked_sub(1)) && shared(Some(k + 1)));
            if (end || turn) && (f.base.x - p.x).hypot(f.base.y - p.y) > SAME {
                lines.push((vec![f.base, p], false, p.z > f.base.z, 1));
            }
        }
    }
    for (points, closed, cut, component) in lines {
        let look = looks[usize::from(!cut)].as_ref().map(|l| &l[component]);
        if look.is_some_and(|l| !l.visible) {
            continue;
        }
        let mut polyline = Polyline3D::from_points(points);
        if closed {
            polyline.close();
        }
        polyline.common.owner_handle = record;
        polyline.common.layer = look.and_then(|l| document.layers.iter().find(|y| y.handle == l.layer)).map_or_else(|| layer.to_string(), |y| y.name.clone());
        if let Some(l) = look {
            polyline.common.color = l.color;
        }
        document.add_entity(EntityType::Polyline3D(Box::new(polyline))).map_err(|e| e.to_string())?;
    }
    // The center marker: its first part's style's (cut or fill, measured:
    // a grading down to an elevation shows the fill style's), at its size.
    let at = anchor_of(link, graded).map(|p| Vector3::new(p[0], p[1], p[2]));
    let style = if first_cut == Some(false) && !link.styles[1].is_empty() { &link.styles[1] } else { &link.styles[0] };
    match at {
        Some(at) => draw_marker(document, record, layer, at, style),
        None => Ok(()),
    }
}

/// Puts the center marker of grading style `style` at `at` in the block
/// `record` (nothing when the style hides it).
fn draw_marker(document: &mut Document, record: Handle, layer: &str, at: Vector3, style: &str) -> Result<(), String> {
    let Some((look, size)) = style_marker(document, style) else { return Ok(()) };
    if !look.visible {
        return Ok(());
    }
    use ocs_model::entities::proxy_graphics::{MarkerSize, MARKER};
    let scale = match size {
        MarkerSize::Screen(_) => 1.0,
        MarkerSize::World(s) => s,
    };
    let mut polyline = Polyline3D::from_points(MARKER.iter().map(|[x, y]| Vector3::new(at.x + x * scale, at.y + y * scale, at.z)).collect());
    polyline.common.owner_handle = record;
    polyline.common.layer = document.layers.iter().find(|y| y.handle == look.layer).map_or_else(|| layer.to_string(), |y| y.name.clone());
    polyline.common.color = look.color;
    let handle = document.add_entity(EntityType::Polyline3D(Box::new(polyline))).map_err(|e| e.to_string())?;
    if let MarkerSize::Screen(percent) = size {
        let app = ocs_model::entities::point::SCREEN_MARKER_APP;
        crate::entities::dispatch::set_entity_xdata(document, handle, app, Some(vec![XDataValue::Real(f64::from(percent))]));
    }
    Ok(())
}

/// Adds the grading `link` describes on `layer`. Returns its reference.
/// Refused (nothing added) with an English message.
pub fn create(document: &mut Document, link: Link, layer: &str) -> Result<Handle, String> {
    let group = link.group;
    let handle = make(document, link, layer)?;
    rebuild(document, group)?;
    Ok(handle)
}

/// [`create`] without building the group's surface again.
fn make(document: &mut Document, link: Link, layer: &str) -> Result<Handle, String> {
    let graded = work_out(document, &link)?;
    let (name, record) = new_block(document)?;
    draw(document, record, layer, &link, &graded)?;
    place(document, name, record, layer, xdata_of(&link))
}

/// Works the grading `insert` keeps out again and puts its lines in its
/// block in place of the old ones. Refused, the old lines kept, when it is
/// no grading or an input is gone.
fn update(document: &mut Document, insert: Handle) -> Result<(), String> {
    let entity = document.get_entity(insert).ok_or("the grading is gone")?;
    let link = link_of(entity).ok_or("not a grading")?;
    let layer = entity.common().layer.clone();
    let record = tie::record_of(document, insert).ok_or("the grading's block is gone")?;
    let graded = work_out(document, &link)?;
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
    draw(document, record, &layer, &link, &graded)
}

/// The lines that close areas of `group`: whole footprints, target lines
/// and projection lines of its gradings, and its infills' boundaries.
fn group_lines(document: &Document, group: Handle) -> Vec<Vec<Vector3>> {
    // The faces of the group's records bound an infill too (measured: an
    // infill picked inside a pad the drawing keeps as a record, i1).
    let spacing = infill_spacing(document, group);
    let mut out: Vec<Vec<Vector3>> = group_record_rings(document, group).iter().map(|r| infill_points(r, spacing)).collect();
    for member in members_of(document, group) {
        let Some(entity) = document.get_entity(member) else { continue };
        if let Some(link) = link_of(entity) {
            if let Some(points) = document.get_entity(link.footprint).and_then(|f| footprint_points(document, f)) {
                out.push(points);
            }
            let Ok(graded) = work_out(document, &link) else { continue };
            for s in graded.strings().strings {
                let mut target = s.points.clone();
                if s.closed {
                    target.push(target[0]);
                }
                out.push(target);
                out.extend(s.batters.iter().map(|b| vec![b.base, b.daylight]));
            }
        } else if let Some(infill) = infill_of(entity) {
            let mut ring = infill.boundary.clone();
            ring.push(ring[0]);
            out.push(ring);
        }
    }
    out
}

/// The lines of `lines` inside `ring` that run in from its outline, one
/// after another (a line wholly inside, touching no outline, is left out).
fn spurs_in(ring: &[Vector3], lines: &[Vec<Vector3>]) -> Vec<(Vector3, Vector3)> {
    let near = |p: Vector3, a: Vector3, b: Vector3| {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length2 = dx * dx + dy * dy;
        let t = if length2 > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length2).clamp(0.0, 1.0) } else { 0.0 };
        (a.x + t * dx - p.x).hypot(a.y + t * dy - p.y) <= NEAR
    };
    let on_outline = |p: Vector3| (0..ring.len()).any(|i| near(p, ring[i], ring[(i + 1) % ring.len()]));
    let mut inside: Vec<(Vector3, Vector3)> = lines
        .iter()
        .flat_map(|l| l.windows(2).map(|w| (w[0], w[1])))
        .filter(|(a, b)| {
            let m = (*a + *b) * 0.5;
            !on_outline(m) && in_polygon(ring, [m.x, m.y])
        })
        .collect();
    let same = |p: Vector3, q: Vector3| (p.x - q.x).hypot(p.y - q.y) <= NEAR;
    let mut reached: Vec<Vector3> = Vec::new();
    let mut out = Vec::new();
    loop {
        let Some(k) = inside.iter().position(|(a, b)| [a, b].iter().any(|p| on_outline(**p) || reached.iter().any(|r| same(*r, **p)))) else { break };
        let (a, b) = inside.swap_remove(k);
        reached.extend([a, b]);
        out.push((a, b));
    }
    out
}

/// Where an infill's center marker stands: the middle of the piece of the
/// vertical line through the middle of its extents that holds that
/// middle, else of the horizontal one's, else of the longest piece of
/// either (measured: i1, v1 to v5; `spurs` part its area as its outline
/// does).
/// ponytail: of equal longest pieces the last (upper, then east) is taken;
/// the records' choice there is not known (v4 takes the lower).
fn infill_mark(ring: &[Vector3], spurs: &[(Vector3, Vector3)]) -> [f64; 2] {
    let (lo, hi) = ring.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p.x), lo[1].min(p.y)], [hi[0].max(p.x), hi[1].max(p.y)]));
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let segments: Vec<(Vector3, Vector3)> = (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).chain(spurs.iter().copied()).collect();
    // The pieces inside of the line `axis` (0 the vertical) through `c`.
    let pieces = |axis: usize| -> Vec<(f64, f64)> {
        let across = axis;
        let get = |p: Vector3| if across == 0 { [p.x, p.y] } else { [p.y, p.x] };
        let mut cuts = Vec::new();
        let mut lying = Vec::new();
        for &(a, b) in &segments {
            let (a, b) = (get(a), get(b));
            if (a[0] - c[across]).abs() <= NEAR && (b[0] - c[across]).abs() <= NEAR {
                cuts.extend([a[1], b[1]]);
                lying.push((a[1].min(b[1]), a[1].max(b[1])));
            } else if (a[0] > c[across]) != (b[0] > c[across]) {
                cuts.push(a[1] + (c[across] - a[0]) / (b[0] - a[0]) * (b[1] - a[1]));
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() <= NEAR);
        let point = |t: f64| if across == 0 { [c[0], t] } else { [t, c[1]] };
        cuts.windows(2)
            .map(|w| (w[0], w[1]))
            .filter(|(a, b)| {
                let m = (a + b) / 2.0;
                in_polygon(ring, point(m)) && !lying.iter().any(|(l, h)| *l <= m && m <= *h)
            })
            .collect()
    };
    let (vertical, horizontal) = (pieces(0), pieces(1));
    let mark = |axis: usize, (a, b): (f64, f64)| if axis == 0 { [c[0], (a + b) / 2.0] } else { [(a + b) / 2.0, c[1]] };
    if let Some(p) = vertical.iter().find(|(a, b)| *a < c[1] - NEAR && c[1] + NEAR < *b) {
        return mark(0, *p);
    }
    if let Some(p) = horizontal.iter().find(|(a, b)| *a < c[0] - NEAR && c[0] + NEAR < *b) {
        return mark(1, *p);
    }
    vertical
        .iter()
        .map(|p| (0, *p))
        .chain(horizontal.iter().map(|p| (1, *p)))
        .max_by(|x, y| (x.1 .1 - x.1 .0).total_cmp(&(y.1 .1 - y.1 .0)))
        .map_or(c, |(axis, p)| mark(axis, p))
}

/// Whether plan point `p` is inside polygon `ring` (even-odd).
fn in_polygon(ring: &[Vector3], p: [f64; 2]) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.y > p[1]) != (b.y > p[1]) && p[0] < a.x + (p[1] - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// The smallest area round `pick` that `lines` close: its corners in order,
/// anticlockwise. The lines are cut where they cross or touch, and every
/// face of the plan they make is traced, keeping the area on its left.
// ponytail: O(n²) crossing tests and node search, fine for a grading group's
// few hundred line pieces; islands inside an area are not cut out of it.
fn region_round(lines: &[Vec<Vector3>], pick: [f64; 2]) -> Option<Vec<Vector3>> {
    let segs: Vec<(Vector3, Vector3)> = lines
        .iter()
        .flat_map(|l| l.windows(2).map(|w| (w[0], w[1])))
        .filter(|(a, b)| (b.x - a.x).hypot(b.y - a.y) > NEAR)
        .collect();
    let mut nodes: Vec<Vector3> = Vec::new();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut known = std::collections::HashSet::new();
    for (i, &(a, b)) in segs.iter().enumerate() {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length2 = dx * dx + dy * dy;
        let mut cuts = vec![0.0, 1.0];
        for (j, &(c, d)) in segs.iter().enumerate() {
            if i == j {
                continue;
            }
            if let Some((t, _)) = tie::crossing(a, b, c, d) {
                cuts.push(t);
            }
            // An end on this piece (pieces that lie along each other).
            for e in [c, d] {
                let t = ((e.x - a.x) * dx + (e.y - a.y) * dy) / length2;
                if (0.0..=1.0).contains(&t) && (a.x + t * dx - e.x).hypot(a.y + t * dy - e.y) <= NEAR {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        let ids: Vec<usize> = cuts
            .iter()
            .map(|&t| {
                let p = tie::lerp(a, b, t);
                nodes.iter().position(|q| (q.x - p.x).hypot(q.y - p.y) <= NEAR).unwrap_or_else(|| {
                    nodes.push(p);
                    nodes.len() - 1
                })
            })
            .collect();
        for w in ids.windows(2) {
            let e = (w[0].min(w[1]), w[0].max(w[1]));
            if e.0 != e.1 && known.insert(e) {
                edges.push(e);
            }
        }
    }
    // Half edges: 2k along edge k, 2k + 1 back; each node's sorted by angle.
    let half: Vec<(usize, usize)> = edges.iter().flat_map(|&(u, v)| [(u, v), (v, u)]).collect();
    let angle = |k: usize| {
        let (u, v) = half[k];
        (nodes[v].y - nodes[u].y).atan2(nodes[v].x - nodes[u].x)
    };
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (k, h) in half.iter().enumerate() {
        out[h.0].push(k);
    }
    for o in &mut out {
        o.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
    }
    // After u -> v, the edge out of v next clockwise from v -> u.
    let next = |k: usize| {
        let o = &out[half[k].1];
        let at = o.iter().position(|&x| x == k ^ 1).unwrap_or(0);
        o[(at + o.len() - 1) % o.len()]
    };
    let mut seen = vec![false; half.len()];
    let mut best: Option<(f64, Vec<usize>)> = None;
    for start in 0..half.len() {
        let (mut ring, mut k) = (Vec::new(), start);
        while !seen[k] {
            seen[k] = true;
            ring.push(half[k].0);
            k = next(k);
        }
        if ring.len() < 3 {
            continue;
        }
        let points: Vec<Vector3> = ring.iter().map(|&n| nodes[n]).collect();
        let area = tie::area(&points);
        if area > 1e-9 && in_polygon(&points, pick) && best.as_ref().is_none_or(|(b, _)| area < *b) {
            best = Some((area, ring));
        }
    }
    let (_, mut ring) = best?;
    // Lines running into the area and back (spurs) are no part of its edge.
    let mut i = 0;
    while ring.len() > 3 && i < ring.len() {
        let n = ring.len();
        if ring[(i + n - 1) % n] == ring[(i + 1) % n] {
            let (a, b) = (i, (i + 1) % n);
            ring.remove(a.max(b));
            ring.remove(a.min(b));
            i = 0;
        } else {
            i += 1;
        }
    }
    Some(ring.into_iter().map(|n| nodes[n]).collect())
}

/// Adds an infill to `group` over the closed area round `pick` that the
/// group's footprints and target lines bound. `Ok(None)`: no closed area
/// there (measured: the command then ends without a message).
pub fn add_infill(document: &mut Document, group: Handle, pick: [f64; 2], layer: &str, style: &str) -> Result<Option<Handle>, String> {
    // Graded or filled already: nothing to fill. A record's faces (an
    // infill record's among them) by their rings, so the hole a closed
    // footprint's grading leaves (an area it surrounds) stays free.
    let spacing = infill_spacing(document, group);
    let in_record = group_record_rings(document, group).iter().filter(|r| in_polygon(&infill_points(r, spacing), pick)).count() % 2 == 1;
    if in_record || member_faces(document, group).iter().any(|t| in_triangle(pick, t)) {
        return Ok(None);
    }
    // The site's lines bound it too (measured: a feature line across a
    // pad's top parts the area an infill fills there, v3).
    let site = site_lines(document, group);
    let mut lines = group_lines(document, group);
    lines.extend(site.iter().cloned());
    let Some(boundary) = region_round(&lines, pick) else {
        // An area an arc bounds that its chords do not close is not filled
        // on the arc's chord alone; said rather than ending without a word.
        if in_arc_face(document, group, pick) {
            return Err("The area has an arc edge: an infill cannot fill it yet.".into());
        }
        return Ok(None);
    };
    place_infill(document, &Infill { group, boundary, style: style.to_string() }, layer).map(Some)
}

/// The reference that draws `infill` on `layer`: its outline and marker.
fn place_infill(document: &mut Document, infill: &Infill, layer: &str) -> Result<Handle, String> {
    let boundary = &infill.boundary;
    let (name, record) = new_block(document)?;
    let mut polyline = Polyline3D::from_points(boundary.clone());
    polyline.close();
    polyline.common.owner_handle = record;
    polyline.common.layer = layer.to_string();
    document.add_entity(EntityType::Polyline3D(Box::new(polyline))).map_err(|e| e.to_string())?;
    // ponytail: the marker at the outline's mean elevation, not the face's there.
    let z = boundary.iter().map(|p| p.z).sum::<f64>() / boundary.len() as f64;
    let [x, y] = infill_mark(boundary, &spurs_in(boundary, &site_lines(document, infill.group)));
    draw_marker(document, record, layer, Vector3::new(x, y, z), &infill.style)?;
    let handle = place(document, name, record, layer, infill_values(infill))?;
    rebuild(document, infill.group)?;
    Ok(handle)
}

/// The face rings of the gradings and infills `group`'s record keeps as
/// records (each point with the bulge of the segment that leaves it), a
/// circle's two nodes (and the first again) among them.
fn group_record_rings(document: &Document, group: Handle) -> Vec<Vec<([f64; 3], f64)>> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return Vec::new() };
    let Some(c3d::GradingGroupRecord::Group(g)) = a.grading_group() else { return Vec::new() };
    g.references
        .iter()
        .map(|h| Handle::new(*h))
        .filter(|h| document.get_entity(*h).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_GRADING"))
        .flat_map(|h| {
            // A grading graded inside gives its daylight ring twice (its
            // inside face runs round it the other way): once here.
            let mut rings: Vec<Vec<([f64; 3], f64)>> = Vec::new();
            for ring in c3d::create::grading_face_rings(document, h).unwrap_or_default() {
                let nodes = |r: &[([f64; 3], f64)]| {
                    let mut n: Vec<(i64, i64)> = r[1..].iter().map(|(p, _)| ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64)).collect();
                    n.sort_unstable();
                    n
                };
                if !ring.is_empty() && !rings.iter().any(|r| nodes(r) == nodes(&ring)) {
                    rings.push(ring);
                }
            }
            rings
        })
        .collect()
}

/// Whether `pick` lies in a graph face of `group`'s site that an arc
/// bounds (the face's sides, arcs cut in an infill's chords, crossed an odd
/// number of times by a ray from it).
fn in_arc_face(document: &Document, group: Handle, pick: [f64; 2]) -> bool {
    let Some(document::objects::ObjectType::Civil(o)) = group_site(document, group).and_then(|h| document.objects.get(&h)) else { return false };
    let Some(t) = o.topology() else { return false };
    let spacing = infill_spacing(document, group);
    // Every side: its points (an arc's in chords), its faces, whether an arc.
    let mut sides: Vec<(Vec<Vector3>, (i32, i32), bool)> = Vec::new();
    for (k, edge) in t.edges.iter().enumerate() {
        let closed = t.edge_flags.get(k).is_some_and(|f| f & 1 != 0) && edge.len() > 2;
        let wrap = closed.then(|| (edge[edge.len() - 1], edge[0]));
        let pairs = edge.windows(2).map(|w| (w[0], w[1])).chain(wrap);
        for (a, b) in pairs {
            let ring = [([a.point.x, a.point.y, a.z], a.bulge), ([b.point.x, b.point.y, b.z], 0.0)];
            sides.push((infill_points(&ring, spacing), a.faces, a.bulge != 0.0));
        }
    }
    let mut arc_faces: Vec<i32> = sides.iter().filter(|s| s.2).flat_map(|s| [s.1 .0, s.1 .1]).filter(|f| *f > 1).collect();
    arc_faces.sort_unstable();
    arc_faces.dedup();
    arc_faces.into_iter().any(|f| {
        let crossings: usize = sides
            .iter()
            .filter(|s| s.1 .0 == f || s.1 .1 == f)
            .flat_map(|s| s.0.windows(2))
            .filter(|w| (w[0].y > pick[1]) != (w[1].y > pick[1]) && pick[0] < w[0].x + (pick[1] - w[0].y) / (w[1].y - w[0].y) * (w[1].x - w[0].x))
            .count();
        crossings % 2 == 1
    })
}

/// The site container of `group`'s gradings.
fn group_site(document: &Document, group: Handle) -> Option<Handle> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let Some(c3d::GradingGroupRecord::Group(g)) = a.grading_group() else { return None };
    document
        .objects
        .iter()
        .filter(|(_, o)| matches!(o, document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURE_STYLE"))
        .find(|(h, _)| c3d::site_gradings(document, **h).iter().any(|s| g.references.contains(&s.grading.value())))
        .map(|(h, _)| *h)
}

/// The segments of the site that holds `group`'s record gradings, its
/// arcs in an infill's chords (none when it holds none).
fn site_lines(document: &Document, group: Handle) -> Vec<Vec<Vector3>> {
    let Some(document::objects::ObjectType::Civil(o)) = group_site(document, group).and_then(|h| document.objects.get(&h)) else { return Vec::new() };
    let Some(topology) = o.topology() else { return Vec::new() };
    let spacing = infill_spacing(document, group);
    let piece = |w: &[c3d::TopologyVertex]| infill_points(&[([w[0].point.x, w[0].point.y, w[0].z], w[0].bulge), ([w[1].point.x, w[1].point.y, w[1].z], 0.0)], spacing);
    topology.edges.iter().flat_map(|e| e.windows(2).map(piece).collect::<Vec<_>>()).collect()
}

/// The spacing an infill cuts arcs by: `group`'s tessellation spacing
/// (measured: also the one a group without a surface keeps).
// ponytail: a group keeping none takes 10, the application's default.
fn infill_spacing(document: &Document, group: Handle) -> f64 {
    group_settings(document, group).map(|s| s.spacing).filter(|s| *s > 0.0).unwrap_or(10.0)
}

/// A ring's points (each with the bulge of the segment leaving it), its
/// arcs in the even chords an infill takes: as many as the arc's length
/// over `spacing`, rounded up (measured: a quarter of radius 10 in 2 at a
/// spacing of 10 or 15, in 4 at 4; a half of radius 15 in 5, 12 and 4).
fn infill_points(ring: &[([f64; 3], f64)], spacing: f64) -> Vec<Vector3> {
    let mut points = Vec::with_capacity(ring.len());
    for (i, &(a, bulge)) in ring.iter().enumerate() {
        points.push(Vector3::new(a[0], a[1], a[2]));
        let Some(&(b, _)) = ring.get(i + 1) else { break };
        let Some(arc) = ocs_geom::geom2d::BulgeArc::from_bulge([a[0], a[1]], [b[0], b[1]], bulge) else { continue };
        let n = (arc.radius * arc.sweep.abs() / spacing).ceil().max(1.0) as usize;
        points.extend((1..n).map(|k| {
            let t = k as f64 / n as f64;
            let (sin, cos) = (arc.start_angle + arc.sweep * t).sin_cos();
            Vector3::new(arc.center[0] + arc.radius * cos, arc.center[1] + arc.radius * sin, a[2] + (b[2] - a[2]) * t)
        }));
    }
    points
}

/// The gradings and infills of `group`.
pub fn members_of(document: &Document, group: Handle) -> Vec<Handle> {
    document
        .entities()
        .filter(|e| link_of(e).is_some_and(|l| l.group == group) || infill_of(e).is_some_and(|i| i.group == group))
        .map(|e| e.common().handle)
        .collect()
}

/// The group a grading or an infill belongs to.
fn group_of(entity: &EntityType) -> Option<Handle> {
    link_of(entity).map(|l| l.group).or_else(|| infill_of(entity).map(|i| i.group))
}

/// Removes the reference `member`, its block and the block's contents.
fn remove_member(document: &mut Document, member: Handle) {
    let Some(EntityType::Insert(insert)) = document.get_entity(member) else {
        return;
    };
    let name = insert.block_name.clone();
    document.remove_entity(member);
    if let Some(record) = document.block_records.remove(&name) {
        let mut owned = record.entity_handles.clone();
        owned.push(record.block_entity_handle);
        owned.push(record.block_end_handle);
        for handle in owned {
            if !handle.is_null() {
                document.remove_entity(handle);
            }
        }
    }
}

/// Gives grading `insert` the link `link` and works it out again; the
/// group it leaves and the one it joins are rebuilt. Refused, nothing
/// changed, when the grading cannot be worked out so.
pub fn set_link(document: &mut Document, insert: Handle, link: Link) -> Result<(), String> {
    let old = document.get_entity(insert).and_then(link_of).ok_or("not a grading")?;
    work_out(document, &link)?;
    let group = link.group;
    crate::entities::dispatch::set_entity_xdata(document, insert, GRADING_APP, Some(xdata_of(&link)));
    update(document, insert)?;
    rebuild(document, group)?;
    if old.group != group {
        rebuild(document, old.group)?;
    }
    Ok(())
}

/// Draws again every grading with style `name` (its components changed).
pub fn restyle(document: &mut Document, name: &str) -> Result<(), String> {
    let gradings: Vec<Handle> = document.entities().filter(|e| link_of(e).is_some_and(|l| l.styles.iter().any(|s| s == name))).map(|e| e.common().handle).collect();
    gradings.into_iter().try_for_each(|g| update(document, g))
}

/// Moves a grading or an infill to `group`.
pub fn move_to_group(document: &mut Document, member: Handle, group: Handle) -> Result<(), String> {
    let entity = document.get_entity(member).ok_or("the grading is gone")?;
    if let Some(link) = link_of(entity) {
        return set_link(document, member, Link { group, ..link });
    }
    let infill = infill_of(entity).ok_or("not a grading or an infill")?;
    crate::entities::dispatch::set_entity_xdata(document, member, GRADING_APP, Some(infill_values(&Infill { group, ..infill.clone() })));
    rebuild(document, group)?;
    rebuild(document, infill.group).map(|_| ())
}

/// (chainage, plan run, rise) of the projection `link`'s values make at
/// `chainage` (a ramp's own values at its ends).
pub fn values_at(document: &Document, link: &Link, chainage: f64) -> Result<[f64; 3], String> {
    if let Target::Ramp(a, b) = link.spec.target {
        let t = if (b[0] - a[0]).abs() > SAME { ((chainage - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0) } else { 0.0 };
        return Ok([chainage, a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])]);
    }
    let at = Link { spec: Spec { range: Some((chainage, chainage)), ..link.spec }, ..link.clone() };
    projection_end(document, &at, false)
}

/// The footprint's length along its chainages, and whether it closes.
fn footprint_length(document: &Document, footprint: Handle) -> Option<(f64, bool)> {
    let points = footprint_points(document, document.get_entity(footprint)?)?;
    let (segments, closed) = tie::segments(&points);
    segments.last().map(|s| (s.from + s.length, closed))
}

/// The chainages the gradings on `side` of `footprint` run between,
/// with their gradings, in order.
fn side_ranges(document: &Document, footprint: Handle, side: Side, total: f64) -> Vec<(Handle, f64, f64)> {
    let mut ranges: Vec<(Handle, f64, f64)> = document
        .entities()
        .filter_map(|e| {
            let l = link_of(e)?;
            let (lo, hi) = l.spec.range.unwrap_or((0.0, total));
            (l.footprint == footprint && l.spec.side == side).then_some((e.common().handle, lo, hi))
        })
        .collect();
    ranges.sort_by(|a, b| a.1.total_cmp(&b.1));
    ranges
}

/// Whether a side of `footprint` has a gap between two gradings
/// (measured: Create Transition then asks for the location in the gap,
/// else straight for the side; a closed footprint's gradings bound the
/// gap across its start).
pub fn has_gap(document: &Document, footprint: Handle) -> bool {
    let Some((total, closed)) = footprint_length(document, footprint) else { return false };
    [Side::Left, Side::Right].into_iter().any(|side| {
        let ranges = side_ranges(document, footprint, side, total);
        let Some(first) = ranges.first() else { return false };
        let mut reached = first.2;
        for r in &ranges[1..] {
            if r.1 > reached + SAME {
                return true;
            }
            reached = f64::max(reached, r.2);
        }
        closed && (first.1 > SAME || reached < total - SAME)
    })
}

/// The grading on `side` of `footprint` whose range holds `chainage`.
pub fn grading_round(document: &Document, footprint: Handle, side: Side, chainage: f64) -> Option<Handle> {
    let (total, _) = footprint_length(document, footprint)?;
    side_ranges(document, footprint, side, total).into_iter().find(|r| r.1 - SAME <= chainage && chainage <= r.2 + SAME).map(|r| r.0)
}

/// The gradings on `side` of `footprint` ending before `chainage` (the
/// nearest, with its end) and starting after it (with its start).
pub fn neighbours(document: &Document, footprint: Handle, side: Side, chainage: f64) -> (Option<(Handle, f64)>, Option<(Handle, f64)>) {
    let Some((total, _)) = footprint_length(document, footprint) else { return (None, None) };
    let ranges = side_ranges(document, footprint, side, total);
    let before = ranges.iter().filter(|r| r.2 <= chainage + SAME).max_by(|a, b| a.2.total_cmp(&b.2)).map(|r| (r.0, r.2));
    let after = ranges.iter().filter(|r| r.1 >= chainage - SAME).min_by(|a, b| a.1.total_cmp(&b.1)).map(|r| (r.0, r.1));
    (before, after)
}

/// Create Transition's start inside a grading: the grading on `side` of
/// `footprint` round `chainage` is split there into two ramps, from its
/// values at its start to `values` at `chainage` and on to its values at
/// its end (measured). Returns the pieces made; none when no grading
/// runs there.
pub fn split_at(document: &mut Document, footprint: Handle, side: Side, values: [f64; 3], layer: &str) -> Result<Vec<Handle>, String> {
    let (total, _) = footprint_length(document, footprint).ok_or("the footprint cannot be read")?;
    let Some(grading) = grading_round(document, footprint, side, values[0]) else { return Ok(Vec::new()) };
    let link = document.get_entity(grading).and_then(link_of).ok_or("not a grading")?;
    let (lo, hi) = link.spec.range.unwrap_or((0.0, total));
    let (first, last) = (values_at(document, &link, lo)?, values_at(document, &link, hi)?);
    let piece = |from: [f64; 3], to: [f64; 3]| Link { spec: Spec { target: Target::Ramp(from, to), range: Some((from[0], to[0])), ..link.spec }, ..link.clone() };
    let pieces: Vec<Link> = [(first, values), (values, last)].into_iter().filter(|(a, b)| b[0] - a[0] > SAME).map(|(a, b)| piece(a, b)).collect();
    // Each piece is worked out before the grading goes.
    for p in &pieces {
        work_out(document, p)?;
    }
    remove_member(document, grading);
    let mut made = Vec::new();
    for p in pieces {
        made.push(create(document, p, layer)?);
    }
    rebuild(document, link.group)?;
    Ok(made)
}

/// Whether a grading already runs on `side` of `footprint`.
pub fn side_graded(document: &Document, footprint: Handle, side: Side) -> bool {
    document.entities().filter_map(link_of).any(|l| l.footprint == footprint && l.spec.side == side)
}

/// The gap on `side` of `footprint` round `chainage`: the grading ending
/// before it, the one starting after it, and the chainages between.
pub fn gap_at(document: &Document, footprint: Handle, side: Side, chainage: f64) -> Option<(Handle, Handle, f64, f64)> {
    let ranged: Vec<(Handle, f64, f64)> = document
        .entities()
        .filter_map(|e| {
            let l = link_of(e)?;
            let (lo, hi) = l.spec.range?;
            (l.footprint == footprint && l.spec.side == side && !matches!(l.spec.target, Target::Transition(..))).then_some((e.common().handle, lo, hi))
        })
        .collect();
    let before = ranged.iter().filter(|r| r.2 <= chainage + SAME).max_by(|a, b| a.2.total_cmp(&b.2))?;
    let after = ranged.iter().filter(|r| r.1 >= chainage - SAME).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (before.2 < after.1 - SAME).then_some((before.0, after.0, before.2, after.1))
}

/// Removes a grading or an infill (and rebuilds its group's surface).
pub fn delete(document: &mut Document, member: Handle) -> Result<(), String> {
    let group = document
        .get_entity(member)
        .and_then(group_of)
        .ok_or("not a grading or an infill")?;
    remove_member(document, member);
    rebuild(document, group).map(|_| ())
}

/// The name the drawing's own grading records give as their writer.
const WRITER: &str = "OpenCAD Studio";

/// The drawing's own record of the grading `link` describes, when it is one
/// the drawing's records can hold: along a whole footprint, to a distance or
/// a relative elevation with one style, or to an elevation or a surface with
/// its cut and fill styles. The criteria and styles are found by name.
fn distance_record(document: &Document, link: &Link, layer: &str) -> Option<c3d::create::GradeToDistance> {
    let (cut, fill, grade) = (link.spec.cut_grade.abs(), link.spec.fill_grade.abs(), link.spec.grade);
    let target = match link.spec.target {
        Target::Distance(distance) => c3d::create::GradeTarget::Distance { distance, slope: grade },
        // A rise at a down slope falls (see `Aim::Relative`), and the record's
        // slope has no sign: such a grading is written as the fall it is.
        Target::RelativeElevation(relative) => c3d::create::GradeTarget::Relative { relative: if grade < 0.0 { -relative.abs() } else { relative }, slope: grade.abs() },
        Target::Elevation(elevation) => c3d::create::GradeTarget::Elevation { elevation, cut, fill },
        Target::Surface(surface) => c3d::create::GradeTarget::Surface { surface, cut, fill },
        _ => return None,
    };
    let cut_fill = matches!(target, c3d::create::GradeTarget::Elevation { .. } | c3d::create::GradeTarget::Surface { .. });
    if !cut_fill && !link.styles[1].is_empty() && link.styles[1] != link.styles[0] {
        return None;
    }
    // A grading's own criteria copy is named by a number, so the name finds
    // the criteria of a set.
    let named = |class: &str, name: &str| {
        document.objects.iter().find_map(|(h, o)| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == class && a.decode().strings.first().is_some_and(|s| s == name) => Some(*h),
            _ => None,
        })
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let graded = work_out(document, link).ok()?;
    let mut day = daylight_of(&graded)?;
    let mut anchor = anchor_of(link, &graded)?;
    let mut second_anchor = None;
    // A straight footprint crossing its surface: the daylight meets the
    // footprint there, parting the grading in a face either side, each
    // with its marker at its label point.
    // ponytail: a marker's elevation is its face's mean (the records' rule
    // not found).
    if let ([segment], [first, last], [(c, _)]) = (&graded.segments[..], &day.clone()[..], &surface_crossings(document, &graded.segments, link)[..]) {
        let m = segment.at(*c);
        let (a, m, b) = ([segment.a.x, segment.a.y, segment.a.z], [m.x, m.y, m.z], [segment.b.x, segment.b.y, segment.b.z]);
        let mark = |face: [[f64; 3]; 3]| label_point(&[face.iter().map(|p| [p[0], p[1]]).collect()]).map(|[x, y]| [x, y, face.iter().map(|p| p[2]).sum::<f64>() / 3.0]);
        day = vec![*first, m, *last];
        anchor = kept_anchor(link, &day).map(|k| k.0).or_else(|| mark([a, m, *first]))?;
        second_anchor = Some(mark([m, b, *last])?);
    }
    // The second marker an opened record kept stays too.
    if let Some((_, Some(second))) = kept_anchor(link, &day) {
        second_anchor = Some(second);
    }
    Some(c3d::create::GradeToDistance {
        anchor,
        second_anchor,
        feature_line: link.footprint,
        group: link.group,
        criteria: named("AECC_GRADING_CRITERIA", &link.criteria)?,
        style: named("AECC_GRADING_STYLE", &link.styles[0])?,
        fill_style: match cut_fill {
            true => named("AECC_GRADING_STYLE", if link.styles[1].is_empty() { &link.styles[0] } else { &link.styles[1] })?,
            false => Handle::NULL,
        },
        left: link.spec.side == Side::Left,
        target,
        daylight: day,
        layer: layer.to_string(),
        user: std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default(),
        now,
        utc_offset: (crate::entities::field::utc_offset_days_at(now.floor() as i64) * 86_400.0).round() as i32,
        product: WRITER.into(),
        range: link.spec.range.map(|(from, to)| [from, to]),
    })
}

/// The daylight's points of a worked-out grading, from across its
/// footprint's start to across its end: its first and last projections,
/// and between them each corner's in order (the faces' meeting point on
/// the inside of the turn, the ends of the arc round its outside). A
/// corner it cannot tell gives fewer points, which the record writer
/// refuses, so the grading stays a block reference.
fn daylight_of(graded: &Graded) -> Option<Vec<[f64; 3]>> {
    if let [run] = &graded.runs[..] {
        if run.ring {
            return ring_daylight(&graded.segments, run);
        }
    }
    let ends = || graded.runs.iter().flat_map(|r| r.points.iter()).filter_map(|(f, p)| f.map(|f| (f.chainage, *p)));
    let first = ends().min_by(|a, b| a.0.total_cmp(&b.0))?.1;
    let last = ends().max_by(|a, b| a.0.total_cmp(&b.0))?.1;
    let mut points = vec![first];
    if let ([_, corners @ ..], [run]) = (&graded.segments[..], &graded.runs[..]) {
        // A corner's points: the projections from it, and a crossing where
        // a loop was cut off (the nearest corner's).
        let nearest = |p: &Vector3| (0..corners.len()).min_by(|i, j| {
            let d = |k: usize| (corners[k].a.x - p.x).hypot(corners[k].a.y - p.y);
            d(*i).total_cmp(&d(*j))
        });
        let mut at: Vec<Vec<Vector3>> = vec![Vec::new(); corners.len()];
        for (f, p) in &run.points {
            let k = match f {
                Some(f) => corners.iter().position(|s| (f.chainage - s.from).abs() <= SAME),
                None => nearest(p),
            };
            if let Some(k) = k {
                at[k].push(*p);
            }
        }
        for mut corner in at {
            corner.dedup_by(|p, q| (p.x - q.x).hypot(p.y - q.y) <= SAME);
            match corner[..] {
                [m] => points.push(m),
                [q1, .., q2] => points.extend([q1, q2]),
                [] => {}
            }
        }
    }
    points.push(last);
    Some(points.iter().map(|p| [p.x, p.y, p.z]).collect())
}

/// The daylight's points of a grading round a closed footprint, from across
/// its start round to it: the start corner's first (the end of its arc on
/// the first segment's side, or the faces' meeting point), each other
/// corner's in order, and the start arc's other end last.
fn ring_daylight(segments: &[tie::Segment], run: &Run) -> Option<Vec<[f64; 3]>> {
    let total = segments.last().map(|s| s.from + s.length)?;
    let nearest = |p: &Vector3| (0..segments.len()).min_by(|i, j| {
        let d = |k: usize| (segments[k].a.x - p.x).hypot(segments[k].a.y - p.y);
        d(*i).total_cmp(&d(*j))
    });
    let mut at: Vec<Vec<Vector3>> = vec![Vec::new(); segments.len()];
    for (f, p) in &run.points {
        let k = match f {
            Some(f) if (f.chainage - total).abs() <= SAME => Some(0),
            Some(f) => segments.iter().position(|s| (f.chainage - s.from).abs() <= SAME),
            None => nearest(p),
        };
        if let Some(k) = k {
            if !at[k].iter().any(|q| (q.x - p.x).hypot(q.y - p.y) <= SAME) {
                at[k].push(*p);
            }
        }
    }
    // The start's arc ends: across from the first segment and the last.
    let a = segments[0].a;
    let across = |t: Vector2| move |q: &&Vector3| ((q.x - a.x) * t.x + (q.y - a.y) * t.y).abs();
    let start = &at[0];
    let (first, last) = match start[..] {
        [] => return None,
        [m] => (m, None),
        _ => {
            let by = |t: Vector2| *start.iter().min_by(|p, q| across(t)(p).total_cmp(&across(t)(q))).unwrap();
            (by(segments[0].tangent), Some(by(segments.last()?.tangent)))
        }
    };
    let mut points = vec![first];
    for corner in &at[1..] {
        match corner[..] {
            [m] => points.push(m),
            [q1, .., q2] => points.extend([q1, q2]),
            [] => {}
        }
    }
    points.extend(last);
    Some(points.iter().map(|p| [p.x, p.y, p.z]).collect())
}

/// Writes, in the copy of a drawing a DWG save writes, each grading the
/// drawing's own records can hold as such a record in place of its block
/// reference (see [`distance_record`]); the record keeps the grading's
/// link, so [`adopt_real_gradings`] makes it a grading of these tools again
/// when the drawing is opened. A grading the records cannot hold (or that
/// the record writer refuses) stays a block reference, and so do the
/// other gradings of its group.
pub fn write_real_gradings(document: &mut Document) {
    write_grading_records(document);
    write_infill_records(document);
    write_group_sites(document);
    let left = document.entities().filter(|e| link_of(e).is_some() || infill_of(e).is_some()).count();
    LEFT_AS_BLOCKS.set(left);
}

/// Gives each grading group that names no site (written before groups
/// kept theirs) the site its gradings grade in, or the drawing's one site:
/// the application lists a group under the site its record names, and
/// under none without one.
fn write_group_sites(document: &mut Document) {
    let parcel = |document: &Document, h: u64| {
        document.get_entity(Handle::new(h)).and_then(tie::arch).filter(|a| a.dxf_name == "AECC_PARCEL").map(|a| a.parcel_site().unwrap_or(h))
    };
    let sites: Vec<Handle> = document
        .entities()
        .filter(|e| tie::arch(e).is_some_and(|a| a.dxf_name == "AECC_PARCEL" && a.parcel_site().is_none()))
        .map(|e| e.common().handle)
        .collect();
    let siteless: Vec<Handle> = document
        .objects
        .iter()
        .filter(|(_, o)| matches!(o, document::objects::ObjectType::Civil(a) if matches!(a.grading_group(), Some(c3d::GradingGroupRecord::Group(g)) if g.parcel.is_none())))
        .map(|(h, _)| *h)
        .collect();
    // A grading of these tools grades from a footprint its site's container
    // lists (the container is owned by the site).
    let listed = |document: &Document, footprint: Handle| {
        document.objects.values().find_map(|o| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURE_STYLE" && a.site_members().contains(&footprint.value()) => parcel(document, a.owner.value()),
            _ => None,
        })
    };
    for group in siteless {
        let graded = members_of(document, group).into_iter().find_map(|m| {
            let entity = document.get_entity(m)?;
            match tie::arch(entity).and_then(|a| a.grading()) {
                Some(g) => parcel(document, g.parcel),
                None => link_of(entity).and_then(|l| listed(document, l.footprint)),
            }
        });
        let site = graded.map(Handle::new).or(match sites.as_slice() {
            [one] => Some(*one),
            _ => None,
        });
        if let Some(site) = site {
            // A record the writer refuses stays as it was.
            let _ = c3d::create::set_grading_group_site(document, group, site);
        }
    }
}

thread_local! {
    /// How many gradings and infills the last write on this thread left as
    /// blocks, their records refused.
    static LEFT_AS_BLOCKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many gradings and infills `save` writes as blocks: it runs whole on
/// the calling thread, so the count is its own, whatever another tab or an
/// autosave writes meanwhile.
pub fn count_left_as_blocks<T>(save: impl FnOnce() -> T) -> (T, usize) {
    LEFT_AS_BLOCKS.set(0);
    (save(), LEFT_AS_BLOCKS.take())
}

/// The gradings' part of [`write_real_gradings`].
fn write_grading_records(document: &mut Document) {
    let mut gradings: Vec<(Handle, Link, String)> = document
        .entities()
        .filter(|e| matches!(e, EntityType::Insert(_)))
        .filter_map(|e| link_of(e).map(|l| (e.common().handle, l, e.common().layer.clone())))
        .collect();
    // In the order they were made (a removal reorders the drawing's
    // entities): a site's container lists its gradings in the order they
    // were added.
    gradings.sort_by_key(|g| g.0.value());
    whole_groups(document, &gradings, |g| g.1.group, |document, (insert, link, layer)| {
        let record = distance_record(document, link, layer).ok_or(())?;
        let real = c3d::create::add_grading_to_distance_as(document, &record, link.kept.as_ref()).map_err(|_| ())?;
        remove_member(document, *insert);
        // A record that reads back as this grading on its own keeps no
        // link: one opened from the drawing and left as it was is written
        // as it came.
        let plain = |l: &Link| Link { anchor: None, kept: None, ..l.clone() };
        if made_link(document, real).is_none_or(|(_, read, _)| plain(&read) != plain(link)) {
            crate::entities::dispatch::set_entity_xdata(document, real, GRADING_APP, Some(xdata_of(link)));
        }
        Ok(())
    });
    // One the writer refused stays a block that keeps no handles of the
    // record it was taken back from once none of them is in the drawing: a
    // handle to nothing is a fault in the drawing.
    let left: Vec<(Handle, Link)> = document
        .entities()
        .filter(|e| matches!(e, EntityType::Insert(_)))
        .filter_map(|e| link_of(e).filter(|l| l.kept.is_some()).map(|l| (e.common().handle, l)))
        .collect();
    for (insert, link) in left {
        let gone = link.kept.as_ref().is_some_and(|k| [k.copy, k.grading].iter().chain(&k.lines).all(|h| document.get_entity(*h).is_none()));
        if gone {
            crate::entities::dispatch::set_entity_xdata(document, insert, GRADING_APP, Some(xdata_of(&Link { kept: None, ..link })));
        }
    }
}

/// The infills' part of [`write_real_gradings`]: each infill of a group
/// whose gradings are all records now becomes the drawing's infill record
/// of the face it fills, keeping the infill (and its layer, after it) for
/// [`adopt_real_gradings`]. One the record writer refuses stays a
/// reference.
fn write_infill_records(document: &mut Document) {
    let mut infills: Vec<(Handle, Infill, String)> = document.entities().filter_map(|e| infill_of(e).map(|i| (e.common().handle, i, e.common().layer.clone()))).collect();
    // In the order they were made: the group lists its infills so.
    infills.sort_by_key(|i| i.0.value());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    for (insert, infill, layer) in infills {
        if document.entities().any(|e| matches!(e, EntityType::Insert(_)) && link_of(e).is_some_and(|l| l.group == infill.group)) {
            continue;
        }
        let style = document.objects.iter().find_map(|(h, o)| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_GRADING_STYLE" && a.decode().strings.first().is_some_and(|s| *s == infill.style) => Some(*h),
            _ => None,
        });
        // A point inside the area: its first triangle's middle.
        let (Some(style), Some(t)) = (style, triangulate(&infill.boundary).into_iter().next()) else { continue };
        let pick = [(t[0].x + t[1].x + t[2].x) / 3.0, (t[0].y + t[1].y + t[2].y) / 3.0];
        let record = c3d::create::GradeInfill {
            group: infill.group,
            style,
            pick,
            now,
            utc_offset: (crate::entities::field::utc_offset_days_at(now.floor() as i64) * 86_400.0).round() as i32,
            product: WRITER.into(),
        };
        let before = document.clone();
        match c3d::create::add_grading_infill(document, &record) {
            Ok(real) => {
                remove_member(document, insert);
                let mut values = infill_values(&infill);
                values.push(XDataValue::String(layer));
                crate::entities::dispatch::set_entity_xdata(document, real, GRADING_APP, Some(values));
            }
            Err(_) => *document = before,
        }
    }
}

/// Runs `each` on every grading in turn, the gradings of one `unit`
/// (their group) all or none: when one fails, the drawing goes back and
/// the rest run again without its unit, so no group is left part records,
/// part gradings of these tools.
fn whole_groups(document: &mut Document, gradings: &[(Handle, Link, String)], unit: impl Fn(&(Handle, Link, String)) -> Handle, mut each: impl FnMut(&mut Document, &(Handle, Link, String)) -> Result<(), ()>) {
    let mut left_out: Vec<Handle> = Vec::new();
    loop {
        let before = document.clone();
        let failed = gradings.iter().filter(|g| !left_out.contains(&unit(g))).find(|g| each(document, g).is_err());
        let Some(failed) = failed else { return };
        *document = before;
        left_out.push(unit(failed));
    }
}

/// Makes each grading record of the drawing that keeps a link of these
/// tools (written by [`write_real_gradings`]) a grading of these tools
/// again: the record is taken back and the grading made from its link. A
/// record that is no longer the one written (the grading was changed
/// elsewhere) stays the drawing's record, and so do the other records of
/// its group. A record made elsewhere in the form these records hold (see
/// [`made_link`]) is taken the same way, on its own: one that does not
/// take back stays the drawing's record.
pub fn adopt_real_gradings(document: &mut Document) {
    adopt_gradings_from(document, 0);
}

/// [`adopt_real_gradings`] for the grading records from handle `from` on
/// (the infills only from the first).
fn adopt_gradings_from(document: &mut Document, from: u64) {
    // The infill records first (their elements stand among the gradings'):
    // each taken back and drawn as the infill it keeps, on its layer; the
    // record stays its face's. One that does not take back stays a record.
    let mut infills: Vec<(Handle, Infill, String)> = document
        .entities()
        .filter(|e| tie::arch(e).is_some_and(|a| a.dxf_name == "AECC_GRADING"))
        .filter_map(|e| {
            let infill = infill_in(kept(e, INFILL)?)?;
            let layer = kept(e, INFILL)?.0.filter_map(|v| if let XDataValue::String(s) = v { Some(s.clone()) } else { None }).nth(1).unwrap_or_else(|| "0".into());
            Some((e.common().handle, infill, layer))
        })
        .collect();
    // In their group's order, taken back from the last, and drawn again
    // from the first: saved again, they are written in the same order.
    let member_at = |document: &Document, i: &(Handle, Infill, String)| match document.objects.get(&i.1.group) {
        Some(document::objects::ObjectType::Civil(a)) => match a.grading_group() {
            Some(c3d::GradingGroupRecord::Group(g)) => g.references.iter().position(|h| *h == i.0.value()).unwrap_or(usize::MAX),
            _ => usize::MAX,
        },
        _ => usize::MAX,
    };
    infills.retain(|_| from == 0);
    infills.sort_by_cached_key(|i| member_at(document, i));
    let (start, mut back) = (document.clone(), Vec::new());
    for (real, infill, layer) in infills.into_iter().rev() {
        let before = document.clone();
        match c3d::create::remove_grading_infill(document, real) {
            Ok(()) => {
                crate::entities::dispatch::set_entity_xdata(document, real, GRADING_APP, None);
                back.push((infill, layer));
            }
            Err(_) => *document = before,
        }
    }
    // One that cannot be drawn leaves them all records, as they were.
    for (infill, layer) in back.into_iter().rev() {
        if place_infill(document, &infill, &layer).is_err() {
            *document = start;
            break;
        }
    }
    let mut records: Vec<(Handle, Link, String)> = document
        .entities()
        .filter_map(|e| record_link_of(e).map(|l| (e.common().handle, l, e.common().layer.clone())))
        .collect();
    let made: Vec<(Handle, Link, String)> = document
        .entities()
        .filter(|e| tie::arch(e).is_some_and(|a| a.dxf_name == "AECC_GRADING") && kept(e, GRADING).is_none())
        .filter_map(|e| made_link(document, e.common().handle))
        .collect();
    let own: Vec<Handle> = made.iter().map(|r| r.0).collect();
    records.extend(made);
    records.retain(|r| r.0.value() >= from);
    if records.is_empty() {
        return;
    }
    // Last written first: a record is taken back only while it is the
    // last its site's container gave.
    records.sort_by_key(|r| std::cmp::Reverse(r.0.value()));
    let before = document.clone();
    let mut taken: Vec<(Handle, Link, String)> = Vec::new();
    whole_groups(document, &records, |r| if own.contains(&r.0) { r.0 } else { r.1.group }, |document, (real, link, layer)| {
        let read = c3d::create::grade_to_distance_of(document, *real);
        // A record made elsewhere is taken back as it reads (its daylight
        // solved to its own digits); one these tools wrote, as they would
        // write it now, so a changed one stays.
        let record = match read.clone().filter(|_| own.contains(real)) {
            Some(g) => g,
            None => distance_record(document, link, layer).ok_or(())?,
        };
        // The marker stays where the record kept it.
        let anchor = read.map(|g| (g.anchor, g.second_anchor, g.daylight));
        let kept = c3d::create::remove_grading_to_distance_keeping(document, *real, &record).map_err(|_| ())?;
        taken.push((*real, Link { anchor, kept: Some(kept), ..link.clone() }, layer.clone()));
        Ok(())
    });
    // Made again in the order the records were written, so a save writes
    // them back in it. A pass that went back leaves its records in place.
    taken.retain(|t| document.get_entity(t.0).is_none());
    taken.sort_by_key(|t| t.0.value());
    taken.dedup_by_key(|t| t.0);
    // The same grading: the group's surface stays as it is.
    // ponytail: one grading that does not make again keeps every record.
    if !taken.into_iter().all(|(_, link, layer)| make(document, link, &layer).is_ok()) {
        *document = before;
    }
}

/// The link of a grading record made elsewhere from a feature line, as the
/// drawing keeps it (its criteria, cut and fill styles, side, target and
/// slopes), with its layer; `None` for any other record.
fn made_link(document: &Document, grading: Handle) -> Option<(Handle, Link, String)> {
    let g = c3d::create::grade_to_distance_of(document, grading)?;
    let name = |h: Handle| match document.objects.get(&h) {
        Some(document::objects::ObjectType::Civil(a)) => a.decode().strings.into_iter().next(),
        _ => None,
    };
    let link = Link {
        footprint: g.feature_line,
        group: g.group,
        criteria: name(g.criteria)?,
        spec: {
            let (target, cut, fill, grade) = match g.target {
                c3d::create::GradeTarget::Distance { distance, slope } => (Target::Distance(distance), slope, slope, slope),
                c3d::create::GradeTarget::Relative { relative, slope } => (Target::RelativeElevation(relative), slope, slope, slope),
                c3d::create::GradeTarget::Elevation { elevation, cut, fill } => (Target::Elevation(elevation), cut, fill, cut),
                c3d::create::GradeTarget::Surface { surface, cut, fill } => (Target::Surface(surface), cut, fill, cut),
            };
            Spec { target, cut_grade: cut, fill_grade: fill, grade, side: if g.left { Side::Left } else { Side::Right }, range: g.range.map(|[from, to]| (from, to)) }
        },
        // ponytail: shown as slopes; the criteria's slope format keys are
        // not read yet.
        grades: [false; 3],
        styles: [name(g.style)?, if g.fill_style == Handle::NULL { String::new() } else { name(g.fill_style)? }],
        anchor: None,
        kept: None,
    };
    Some((grading, link, g.layer))
}

/// The group's tessellation spacing and angle (radians), kept with its
/// automatic surface (or in a group record, unless its automatic surface
/// creation is off: a record's surface is cut by the record's angle,
/// measured); [`TESSELLATION`] without one.
pub fn tessellation_of(document: &Document, group: Handle) -> (f64, f64) {
    document
        .entities()
        .filter_map(values_of)
        .find_map(|values| match values {
            [XDataValue::String(kind), XDataValue::Handle(g), _, XDataValue::Real(s), XDataValue::Real(a)] if kind == GROUP_SURFACE && *g == group => {
                Some((*s, *a))
            }
            _ => None,
        })
        .or_else(|| group_settings(document, group).filter(|s| s.automatic_surface != Some(false)).map(|s| (s.spacing, s.angle)))
        .unwrap_or(TESSELLATION)
}

/// The settings the group's record keeps (description aside).
pub fn group_settings(document: &Document, group: Handle) -> Option<c3d::GradingGroupSettings> {
    match document.objects.get(&group) {
        Some(document::objects::ObjectType::Civil(a)) => match a.grading_group()? {
            c3d::GradingGroupRecord::Group(g) => g.settings,
            _ => None,
        },
        _ => None,
    }
}

/// The group's automatic surface and its volume base surface.
pub fn group_surfaces(document: &Document, group: Handle) -> (Option<Handle>, Option<Handle>) {
    let (mut surface, mut base, mut listed) = (None, None, None);
    for e in document.entities() {
        let Some(values) = values_of(e) else { continue };
        match values {
            [XDataValue::String(kind), XDataValue::Handle(g), XDataValue::Handle(b), ..] if kind == GROUP_SURFACE && *g == group => {
                surface = Some(e.common().handle);
                base = (*b != Handle::NULL).then_some(*b);
            }
            [XDataValue::String(kind), groups @ ..] if kind == GROUP_BASE && groups.contains(&XDataValue::Handle(group)) => {
                listed = Some(e.common().handle);
            }
            _ => {}
        }
    }
    // A group no link speaks for keeps its surfaces in its record.
    let (surface, base) = if surface.is_some() || listed.is_some() { (surface, base.or(listed)) } else { (record_surface(document, group), record_base(document, group)) };
    let base = base.filter(|b| document.get_entity(*b).is_some());
    (surface, base)
}

/// The volume base surface the group's own record keeps: the TIN surface it
/// references that is not made from its gradings.
fn record_base(document: &Document, group: Handle) -> Option<Handle> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let c3d::GradingGroupRecord::Group(g) = a.grading_group()? else { return None };
    let tin = |h: &Handle| document.get_entity(*h).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_TIN_SURFACE");
    match g.settings.as_ref().and_then(|s| s.volume_base) {
        Some(false) => return None,
        // The record's last reference is its base.
        Some(true) => return g.references.last().map(|h| Handle::new(*h)).filter(tin),
        None => {}
    }
    let own = record_surface(document, group);
    g.references
        .iter()
        .map(|h| Handle::new(*h))
        .filter(|h| Some(*h) != own)
        .find(tin)
}

/// Links `surface` to `group` as its automatic surface (and `base` as its
/// volume base surface), then builds it from the group's members.
pub fn set_group_surfaces(
    document: &mut Document,
    group: Handle,
    surface: Option<Handle>,
    base: Option<Handle>,
    tessellation: (f64, f64),
) -> Result<(), String> {
    // A group whose record keeps its automatic surface, or that no link
    // speaks for, keeps its surfaces in its own record, the automatic
    // surface made from the group (measured: turned off, it is deleted or
    // kept as a surface of its own and the base stays; turned on again, a
    // new surface).
    let own = record_surface(document, group);
    let recorded = own.filter(|_| surface.is_none());
    let linked = document.entities().filter_map(values_of).any(|v| match v {
        [XDataValue::String(k), XDataValue::Handle(g), ..] if k == GROUP_SURFACE => *g == group,
        [XDataValue::String(k), groups @ ..] if k == GROUP_BASE => groups.contains(&XDataValue::Handle(group)),
        _ => false,
    });
    let switches = group_settings(document, group).and_then(|s| s.automatic_surface).filter(|_| own.is_some() || !linked);
    let kind_on = |document: &Document, h: Handle| {
        document.get_entity(h).and_then(values_of).and_then(|v| match v.first() {
            Some(XDataValue::String(k)) => Some(k.clone()),
            _ => None,
        })
    };
    if let Some(s) = surface {
        tie::arch(document.get_entity(s).ok_or("the surface is gone")?)
            .filter(|a| a.dxf_name == "AECC_TIN_SURFACE")
            .ok_or("the surface is not a TIN surface")?;
        let (own, _) = group_surfaces(document, group);
        if kind_on(document, s).is_some() && own != Some(s) {
            return Err("the surface already belongs to another grading group".into());
        }
    }
    if let Some(b) = base {
        engine_tin(document, b).ok_or("the base is not a surface")?;
        if surface.is_none() && (recorded == Some(b) || kind_on(document, b).is_some_and(|k| k != GROUP_BASE)) {
            return Err("the base surface is the surface of a grading group".into());
        }
    }
    // Unlink what the group had: a link left behind would speak before the
    // record.
    let linked: Vec<(Handle, Vec<XDataValue>)> = document
        .entities()
        .filter_map(|e| Some((e.common().handle, values_of(e)?.to_vec())))
        .collect();
    for (h, values) in linked {
        match values.first() {
            Some(XDataValue::String(k)) if k == GROUP_SURFACE && values.get(1) == Some(&XDataValue::Handle(group)) => {
                crate::entities::dispatch::set_entity_xdata(document, h, GRADING_APP, None);
            }
            Some(XDataValue::String(k)) if k == GROUP_BASE && values.contains(&XDataValue::Handle(group)) => {
                let kept: Vec<XDataValue> = values.into_iter().filter(|v| *v != XDataValue::Handle(group)).collect();
                crate::entities::dispatch::set_entity_xdata(document, h, GRADING_APP, (kept.len() > 1).then_some(kept));
            }
            _ => {}
        }
    }
    if let Some(on) = switches {
        if let Some(s) = surface.filter(|s| Some(*s) != own) {
            c3d::create::set_tin_surface_grading_group(document, s, group).map_err(tie::refused)?;
        }
        if surface != own || on != surface.is_some() || base != record_base(document, group) {
            c3d::create::set_grading_group_surfaces(document, group, surface, base).map_err(tie::refused)?;
        }
        // A surface another one takes the place of; one only turned off is
        // the caller's to erase or keep.
        if let Some(old) = own.filter(|o| surface.is_some_and(|s| s != *o)) {
            document.remove_entity(old);
        }
        // The base is not one of the surface's definitions.
        return if surface.is_some() && surface != own { rebuild(document, group).map(|_| ()) } else { Ok(()) };
    }
    match (surface, base) {
        (Some(s), b) => {
            let values = vec![
                XDataValue::String(GROUP_SURFACE.into()),
                XDataValue::Handle(group),
                XDataValue::Handle(b.unwrap_or(Handle::NULL)),
                XDataValue::Real(tessellation.0),
                XDataValue::Real(tessellation.1),
            ];
            crate::entities::dispatch::set_entity_xdata(document, s, GRADING_APP, Some(values));
        }
        (None, Some(b)) => {
            let mut values = document
                .get_entity(b)
                .and_then(values_of)
                .map(<[XDataValue]>::to_vec)
                .unwrap_or_else(|| vec![XDataValue::String(GROUP_BASE.into())]);
            values.push(XDataValue::Handle(group));
            crate::entities::dispatch::set_entity_xdata(document, b, GRADING_APP, Some(values));
        }
        (None, None) => {}
    }
    rebuild(document, group).map(|_| ())
}

/// Takes the group's surface away, keeping its volume base surface `base`,
/// and returns the surface: for the caller to erase (`delete`), or kept as
/// a surface of its own built from the gradings' lines (a surface the
/// group's record keeps as made from the group gets the group's
/// definitions in place of its grading group one).
pub fn clear_group_surface(document: &mut Document, group: Handle, base: Option<Handle>, delete: bool) -> Result<Option<Handle>, String> {
    let (surface, _) = group_surfaces(document, group);
    if let Some(s) = surface.filter(|s| !delete && record_surface(document, group) == Some(*s)) {
        // Measured: the detached surface is still rebuilt automatically.
        let (definitions, auto) = match detached_definitions(document, group) {
            Some(d) => (d, true),
            None => (group_definitions(document, group), false),
        };
        // Measured: the triangles stay as they are (1907 before and after);
        // the definitions build them again only on a rebuild.
        let kept = document.get_entity(s).and_then(tie::arch).and_then(|a| a.tin_surface());
        c3d::set_tin_surface_definitions(document, s, &definitions, auto).map_err(tie::refused)?;
        if let Some(tin) = kept.filter(|t| !t.triangles.is_empty()) {
            c3d::create::set_tin_surface_stored_triangles(document, s, &tin).map_err(tie::refused)?;
        }
        ocs_model::entities::civil::refresh_elevation_ranges(document, s);
    }
    set_group_surfaces(document, group, None, base, TESSELLATION)?;
    Ok(surface)
}

/// The definitions of the group's surface: the surface tie's for the
/// gradings (footprints, target lines and projections as breaklines, each
/// graded area shown), then each infill's boundary as a breakline and an
/// area shown.
fn group_definitions(document: &Document, group: Handle) -> Vec<c3d::TinDefinition> {
    definitions_with(document, group, &[], Vec::new(), &[], None)
}

/// [`group_definitions`] with the gradings `records` describe (the
/// group's gradings the drawing keeps as its own records); with the
/// records' `projections`, in the form of a detached surface (see
/// [`tie::detached_definitions`]).
fn definitions_with(document: &Document, group: Handle, records: &[Link], faces: Vec<Vec<Vec<Vector3>>>, taken: &[Handle], projections: Option<Vec<(Vec<[Vector3; 2]>, Vec<[Vector3; 2]>)>>) -> Vec<c3d::TinDefinition> {
    let mut graded = tie::Tie::default();
    let mut infills = Vec::new();
    for link in records {
        if let Ok(g) = work_out(document, link) {
            graded.strings.extend(g.strings().strings);
        }
    }
    // A record already brought in (by its faces or worked out) is not a
    // second time as a member.
    for member in members_of(document, group).into_iter().filter(|m| !taken.contains(m)) {
        let Some(entity) = document.get_entity(member) else { continue };
        if let Some(link) = link_of(entity) {
            if let Ok(g) = work_out(document, &link) {
                graded.strings.extend(g.strings().strings);
            }
        } else if let Some(infill) = infill_of(entity) {
            let mut ring = infill.boundary;
            ring.push(ring[0]);
            infills.push(ring);
        }
    }
    // The faces the records keep go in with the tie's areas: the first
    // bounds the surface, the rest show in one boundary (a surface holds
    // 31 definitions at most).
    let detached = projections.is_some();
    let mut out = match projections {
        Some(p) => tie::detached_definitions(&graded, faces, p),
        None => tie::surface_definitions_with(&graded, faces),
    };
    let lines = |polylines: Vec<Vec<Vector3>>| c3d::TinLines {
        objects: 0,
        polylines,
        mid_ordinate: 1.0,
        maximum_distance: 0.0,
        weeding_distance: 0.0,
        weeding_angle: 0.0,
    };
    let definition = |operation, name: &str| c3d::TinDefinition {
        operation,
        id: [0; 16],
        texts: vec![name.into()],
        sources: Vec::new(),
    };
    // Looked for only when an infill takes them: every site is searched.
    let site = if infills.is_empty() { Vec::new() } else { site_lines(document, group) };
    for ring in infills {
        // The site's lines inside the area go in with its outline (measured:
        // a feature line lying inside a pad's top is a breakline of the
        // infill there and its inner end a point of it, i1).
        let mut breaklines = vec![ring.clone()];
        breaklines.extend(site.iter().filter(|s| tie::inside_ring(&ring, (s[0] + s[1]) * 0.5)).cloned());
        out.push(definition(c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, lines(breaklines)), if detached { "Boundary" } else { "Infill" }));
        let shown = out.iter().filter(|d| matches!(d.operation, c3d::TinOperation::Boundary { boundary_type: c3d::TinBoundaryType::Outer | c3d::TinBoundaryType::Show, .. })).count();
        let boundary_type = if shown > 0 { c3d::TinBoundaryType::Show } else { c3d::TinBoundaryType::Outer };
        // Measured, a detached surface: an infill's area is one more
        // secondary boundary.
        let name = match (detached, shown) {
            (false, _) => "Infill area".to_string(),
            (true, 0) => "Outer Boundary".into(),
            (true, k) => format!("Secondary Boundary: {}", k + 1),
        };
        out.push(definition(c3d::TinOperation::Boundary { boundary_type, non_destructive: detached, lines: lines(vec![ring]) }, &name));
    }
    if detached {
        out.iter_mut().for_each(tie::as_detached);
    }
    // Lines first: a line brought in after a boundary swaps edges of the
    // triangles it has hidden and shows them again.
    out.sort_by_key(|d| matches!(d.operation, c3d::TinOperation::Boundary { .. }));
    out
}

/// Builds the group's surface again from its members, when it has one.
pub fn rebuild_group_surface(document: &mut Document, group: Handle) -> Result<(), String> {
    rebuild(document, group).map(|_| ())
}

/// Builds the group's surface again from its members, when it has one.
/// Returns the surface.
fn rebuild(document: &mut Document, group: Handle) -> Result<Option<Handle>, String> {
    if record_surface(document, group).is_some() {
        return rebuild_record_surface(document, group);
    }
    let (Some(surface), _) = group_surfaces(document, group) else { return Ok(None) };
    let definitions = group_definitions(document, group);
    c3d::set_tin_surface_definitions(document, surface, &definitions, false).map_err(tie::refused)?;
    ocs_model::entities::civil::refresh_elevation_ranges(document, surface);
    Ok(Some(surface))
}

thread_local! {
    /// Why the last change left a group's surface as it was.
    static NOTICE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Why the last change left a grading group's surface as it was, once.
pub fn take_notice() -> Option<String> {
    NOTICE.with(|n| n.borrow_mut().take())
}

/// The surface the group's own record keeps as made from its gradings
/// (its one definition is the grading group, with the group as source).
fn record_surface(document: &Document, group: Handle) -> Option<Handle> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let c3d::GradingGroupRecord::Group(g) = a.grading_group()? else { return None };
    g.references.iter().map(|h| Handle::new(*h)).find(|h| {
        document.get_entity(*h).and_then(tie::arch).and_then(|a| a.tin_definitions()).is_some_and(|(d, _)| {
            matches!(d.as_slice(), [c3d::TinDefinition { operation: c3d::TinOperation::GradingGroup, sources, .. }] if *sources == [group.value()])
        })
    })
}

/// [`ring_points_by`] at the default angle.
fn ring_points(ring: &[([f64; 3], f64)], spacing: f64, frame: Option<&Frame>) -> Vec<Vector3> {
    ring_points_by(ring, &[ring], spacing, TESSELLATION.1, frame)
}

/// A face's ring as a grading's record keeps it (each point with the bulge
/// of the segment that leaves it) as the points the group's surface takes:
/// each straight side in even pieces, as many as `spacing` goes into it
/// whole (measured: 25 in two, 20 in two, 50 in five), each arc by rays
/// at even angles from the corner it goes round (the point of the
/// grading's `rings` nearest its center, within half its radius), as
/// many pieces as the group's `angle` goes into the corner's turn, rounded
/// up, less one (measured with the
/// angle at 3 and 6 degrees on turns of 30, 45, 60, 90, 100 and 125: 10,
/// 14, 20, 29, 33, 41 and 5, 7, 10, 14, 16, 20; the spacing changes none),
/// the elevation running evenly along both; with its grading's `frame`, a
/// daylight side takes the points across from the footprint's instead (see
/// [`Frame::daylight_points`]).
// ponytail: a side of 1.5 spacings gives one piece; the application's
// rounding past halves is not measured, nor is why a turn the angle goes
// into whole gives a piece more at 30 and 60 degrees and not at 90.
fn ring_points_by(ring: &[([f64; 3], f64)], rings: &[&[([f64; 3], f64)]], spacing: f64, angle: f64, frame: Option<&Frame>) -> Vec<Vector3> {
    let projected = frame.map(|f| f.daylight_points(ring, spacing)).unwrap_or_default();
    let mut points = Vec::with_capacity(ring.len());
    for (i, &(a, bulge)) in ring.iter().enumerate() {
        points.push(Vector3::new(a[0], a[1], a[2]));
        let Some(&(b, _)) = ring.get(i + 1) else { break };
        if let Some(Some(inside)) = projected.get(i) {
            points.extend(inside.iter().map(|&t| Vector3::new(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t)));
            continue;
        }
        let arc = ocs_geom::geom2d::BulgeArc::from_bulge([a[0], a[1]], [b[0], b[1]], bulge);
        // A node of the footprint (any point of the rings without a frame):
        // the frame keeps its arcs as chords, so a point on one is no node.
        let node = |p: [f64; 3]| frame.map_or(true, |f| f.footprint.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= 1e-6 * (1.0 + p[0].abs().max(p[1].abs()))));
        let own = frame.is_some() && node(a) && node(b);
        // The corner an arc goes round and its turn there, signed as the arc.
        // Not its center: where the slope changes round the corner the
        // daylight's circle is off the node (measured: 0.21 off at radius
        // 2.02, the 95.74 degree arc), so the nearest node within half the
        // radius; another node is nearer only past an edge shorter than
        // twice that offset.
        let corner = arc.as_ref().map(|arc| {
            // A footprint's own arc goes round none.
            let (c, near) = (arc.center, |p: &[f64; 2]| (p[0] - arc.center[0]).hypot(p[1] - arc.center[1]));
            let v = rings
                .iter()
                .flat_map(|r| r.iter())
                .filter(|(p, _)| !own && node(*p))
                .map(|(p, _)| [p[0], p[1]])
                .filter(|p| *p != [a[0], a[1]] && *p != [b[0], b[1]] && near(p) < arc.radius / 2.0)
                .min_by(|p, q| near(p).total_cmp(&near(q)));
            let o = v.unwrap_or(c);
            let start = (a[1] - o[1]).atan2(a[0] - o[0]);
            let turn = ((b[1] - o[1]).atan2(b[0] - o[0]) - start).rem_euclid(std::f64::consts::TAU);
            (o, start, if arc.sweep < 0.0 { turn - std::f64::consts::TAU } else { turn }, v.is_some())
        });
        let step = if angle > 0.0 { angle } else { TESSELLATION.1 };
        let steps = match (&arc, corner) {
            // An arc no corner holds: a footprint's own arc in as many
            // pieces as the spacing goes into it, rounded up; the daylight
            // across from one in its pieces, each cut again the same way
            // (measured on a half circle of radius 15 at a spacing of 10
            // and 4: itself 5 and 12, its daylight at radius 25 10 and 24,
            // at radius 5 5 and 12, whatever the angle).
            (Some(arc), Some((.., false))) if spacing > 0.0 => {
                let pieces = |length: f64| (length / spacing).ceil().clamp(1.0, MAX_PIECES);
                let across = (frame.is_some() && !own)
                    .then(|| rings.iter().flat_map(|r| r.windows(2)).filter(|w| w[0].1 != 0.0 && node(w[0].0) && node(w[1].0)))
                    .into_iter()
                    .flatten()
                    .filter_map(|w| ocs_geom::geom2d::BulgeArc::from_bulge([w[0].0[0], w[0].0[1]], [w[1].0[0], w[1].0[1]], w[0].1))
                    .find(|o| (o.center[0] - arc.center[0]).hypot(o.center[1] - arc.center[1]) <= 1e-6 * (1.0 + arc.radius));
                let length = arc.radius * arc.sweep.abs();
                match across {
                    Some(o) => {
                        let n = pieces(o.radius * o.sweep.abs());
                        (n * pieces(length / n)).min(MAX_PIECES)
                    }
                    None => pieces(length),
                }
            }
            (_, Some((.., turn, _))) => ((turn.abs() / step).ceil() - 1.0).clamp(1.0, MAX_PIECES),
            // An end projection stays whole (measured: of 907 end
            // projections 20 or longer in 453 drawings none holds a point
            // of the surface; a face 150 long between its grading's ends,
            // k13, its footprint and far side cut at the spacing).
            (_, None) if spacing > 0.0 && !frame.is_some_and(|f| f.is_end(a, b)) => ((b[0] - a[0]).hypot(b[1] - a[1]) / spacing).floor().min(MAX_PIECES).ceil(),
            _ => 1.0,
        } as usize;
        points.extend((1..steps).map(|k| {
            let t = k as f64 / steps as f64;
            let z = a[2] + (b[2] - a[2]) * t;
            match (&arc, corner) {
                (Some(arc), Some((v, start, turn, _))) => {
                    // The ray from the corner meets the arc's circle.
                    let (sin, cos) = (start + turn * t).sin_cos();
                    let f = [v[0] - arc.center[0], v[1] - arc.center[1]];
                    let along = f[0] * cos + f[1] * sin;
                    let r = -along + (along * along - (f[0] * f[0] + f[1] * f[1] - arc.radius * arc.radius)).max(0.0).sqrt();
                    Vector3::new(v[0] + r * cos, v[1] + r * sin, z)
                }
                _ => Vector3::new(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z),
            }
        }));
    }
    points
}

/// The most pieces a straight side of a face is cut in, whatever spacing
/// the drawing's record gives.
const MAX_PIECES: f64 = 10_000.0;

/// What a face's ring needs from its grading's site to place its daylight
/// points: the footprint line, the other gradings' projection segments
/// lying on it and its own end projections' segments.
struct Frame {
    footprint: Vec<[f64; 2]>,
    doubled: Vec<([f64; 2], [f64; 2])>,
    ends: Vec<([f64; 2], [f64; 2])>,
}

impl Frame {
    /// The frame of `grading` as its site's container keeps it.
    fn of(document: &Document, grading: Handle) -> Option<Frame> {
        let (container, gradings) = document.objects.iter().filter(|(_, o)| matches!(o, document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURE_STYLE")).find_map(|(h, _)| {
            let gradings = c3d::site_gradings(document, *h);
            gradings.iter().any(|g| g.grading == grading).then_some((*h, gradings))
        })?;
        let Some(document::objects::ObjectType::Civil(o)) = document.objects.get(&container) else { return None };
        let topology = o.topology()?;
        let points = |id: i32| -> Vec<[f64; 2]> {
            topology.edge_ids.iter().position(|e| *e == id && id != 0).map(|i| topology.edges[i].iter().map(|v| [v.point.x, v.point.y]).collect()).unwrap_or_default()
        };
        let own = gradings.iter().find(|g| g.grading == grading)?;
        let doubled = gradings
            .iter()
            .filter(|g| g.grading != grading)
            .flat_map(|g| [points(g.start_edge), points(g.end_edge)])
            .flat_map(|line| line.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>())
            .collect();
        let ends = [points(own.start_edge), points(own.end_edge)].iter().flat_map(|line| line.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()).collect();
        Some(Frame { footprint: points(own.footprint_edge), doubled, ends })
    }

    /// Whether `a`..`b` is a segment of the grading's own end projections.
    fn is_end(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let same = |p: [f64; 2], q: [f64; 3]| (p[0] - q[0]).hypot(p[1] - q[1]) <= 1e-9 * (1.0 + q[0].abs().max(q[1].abs()));
        self.ends.iter().any(|(p, q)| (same(*p, a) && same(*q, b)) || (same(*q, a) && same(*p, b)))
    }

    fn on_footprint(&self, p: [f64; 2]) -> bool {
        let f = self.foot(p);
        (f[0] - p[0]).hypot(f[1] - p[1]) <= 1e-6 * (1.0 + p[0].abs().max(p[1].abs()))
    }

    /// The footprint's point nearest `p` (`p` itself without a footprint).
    fn foot(&self, p: [f64; 2]) -> [f64; 2] {
        self.footprint
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let length = dx * dx + dy * dy;
                let t = if length > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
                [a[0] + dx * t, a[1] + dy * t]
            })
            .min_by(|f, g| (f[0] - p[0]).hypot(f[1] - p[1]).total_cmp(&(g[0] - p[0]).hypot(g[1] - p[1])))
            .unwrap_or(p)
    }

    /// For each straight daylight side of `ring` (neither end on the
    /// footprint), the parameters along it of the points the surface puts
    /// there: where the lines square to the footprint from the footprint's
    /// points meet it (measured: a pad's daylight side takes a point across
    /// from every point its footprint side keeps, the side's own pieces and
    /// its straight-through nodes, t1; of another grading's projection lying
    /// on the footprint only its later node in the ring, s1 and u1). `None`
    /// for every other side.
    fn daylight_points(&self, ring: &[([f64; 3], f64)], spacing: f64) -> Vec<Option<Vec<f64>>> {
        let xy = |i: usize| [ring[i].0[0], ring[i].0[1]];
        let on: Vec<bool> = (0..ring.len()).map(|i| self.on_footprint(xy(i))).collect();
        let sides = ring.len().saturating_sub(1);
        let footprint_side = |i: usize| on[i] && on[i + 1] && ring[i].1 == 0.0 && self.on_footprint([(xy(i)[0] + xy(i + 1)[0]) / 2.0, (xy(i)[1] + xy(i + 1)[1]) / 2.0]);
        let same = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) <= 1e-9 * (1.0 + p[0].abs().max(p[1].abs()));
        let doubled = |i: usize| self.doubled.iter().any(|(p, q)| (same(*p, xy(i)) && same(*q, xy(i + 1))) || (same(*q, xy(i)) && same(*p, xy(i + 1))));
        let unit = |i: usize| {
            let (a, b) = (xy(i), xy(i + 1));
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        // The footprint's points, each with its side's direction.
        let mut stations: Vec<([f64; 2], [f64; 2])> = Vec::new();
        for i in (0..sides).filter(|i| footprint_side(*i)) {
            let (a, b, d) = (xy(i), xy(i + 1), unit(i));
            let pieces = if spacing > 0.0 { ((b[0] - a[0]).hypot(b[1] - a[1]) / spacing).floor().min(MAX_PIECES) as usize } else { 1 };
            stations.extend((1..pieces).map(|k| {
                let t = k as f64 / pieces as f64;
                ([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], d)
            }));
            // The node it runs on to, when the footprint goes straight
            // through it.
            let next = if i + 1 == sides { 0 } else { i + 1 };
            if footprint_side(next) && (d[0] * unit(next)[1] - d[1] * unit(next)[0]).abs() < 1e-9 && !doubled(next) {
                stations.push((b, d));
            }
        }
        // A ring the footprint does not bound (a closed grading's daylight
        // ring, its footprint ring apart) keeps its sides cut evenly
        // (measured: the same points, s1).
        // ponytail: the points across from the other ring's footprint are
        // not measured apart from the even cut.
        if !(0..sides).any(footprint_side) {
            return Vec::new();
        }
        let daylight: Vec<usize> = (0..sides).filter(|i| !on[*i] && !on[i + 1] && ring[*i].1 == 0.0).collect();
        let mut out: Vec<Option<Vec<f64>>> = (0..sides).map(|i| daylight.contains(&i).then(Vec::new)).collect();
        for (p, d) in stations {
            let n = [-d[1], d[0]];
            // The nearest daylight side the square line meets.
            let hit = daylight
                .iter()
                .filter_map(|&i| {
                    let (a, b) = (xy(i), xy(i + 1));
                    let e = [b[0] - a[0], b[1] - a[1]];
                    let det = e[0] * n[1] - e[1] * n[0];
                    if det.abs() < 1e-12 {
                        return None;
                    }
                    let w = [p[0] - a[0], p[1] - a[1]];
                    let t = (w[0] * n[1] - w[1] * n[0]) / det;
                    let u = (w[0] * e[1] - w[1] * e[0]) / det;
                    (t > 1e-9 && t < 1.0 - 1e-9).then_some((i, t, u.abs()))
                })
                .min_by(|x, y| x.2.total_cmp(&y.2));
            if let Some((i, t, _)) = hit {
                if let Some(Some(list)) = out.get_mut(i) {
                    list.push(t);
                }
            }
        }
        for list in out.iter_mut().flatten() {
            list.sort_by(f64::total_cmp);
            list.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
        }
        out
    }
}


/// Builds the surface the group's record keeps (see [`record_surface`])
/// again from all its gradings: each record by the faces it keeps, these
/// tools' own gradings worked out.
/// Left as it is, with a notice (see [`take_notice`]), when a record's
/// faces cannot be read either.
fn rebuild_record_surface(document: &mut Document, group: Handle) -> Result<Option<Handle>, String> {
    let Some(surface) = record_surface(document, group) else { return Ok(None) };
    // Read from the drawing as a save writes it: these tools' gradings as
    // records, so the faces of the records they meet are the ones they
    // leave (measured: a grading graded inside a closed footprint puts its
    // start on the footprint's face, s1, and the face's sides are cut from
    // there).
    let mut written = document.clone();
    // The infills stay references: the surface takes their areas from them.
    write_grading_records(&mut written);
    let definitions = match record_definitions(&written, group) {
        Some(d) => d,
        None => return Ok(None),
    };
    // A surface the record cannot hold leaves the grading made and the
    // surface as it was, with the reason.
    if c3d::create::set_tin_surface_triangles(document, surface, &definitions).is_err() {
        NOTICE.with(|n| *n.borrow_mut() = Some("The grading group's surface is not built again: its surface cannot hold all its faces.".into()));
        return Ok(None);
    }
    ocs_model::entities::civil::refresh_elevation_ranges(document, surface);
    Ok(Some(surface))
}

/// The definitions [`rebuild_record_surface`] builds the group's surface
/// from; `None` (with a notice) when a record's faces cannot be read and
/// it cannot be worked out either.
fn record_definitions(document: &Document, group: Handle) -> Option<Vec<c3d::TinDefinition>> {
    let RecordParts { records, faces, taken, mut order, .. } = record_parts(document, group)?;
    let mut definitions = definitions_with(document, group, &records, faces, &taken, None);
    // The faces' points go in first, in the order the application adds
    // them, so a tie between two diagonals falls as there: of four points
    // on one circle, the last one in keeps the triangle it lies on.
    let mut seen = std::collections::HashSet::new();
    order.retain(|p: &Vector3| seen.insert((p.x.to_bits(), p.y.to_bits())));
    if !order.is_empty() && !definitions.is_empty() {
        // Each added in turn (a first definition of points is triangulated
        // in one pass, which settles such ties otherwise): after a line
        // definition with no lines.
        let none = c3d::TinLines { objects: 0, polylines: Vec::new(), mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
        definitions.splice(
            0..0,
            [
                c3d::TinDefinition { operation: c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, none), id: [0; 16], texts: vec!["Face points".into()], sources: Vec::new() },
                c3d::TinDefinition { operation: c3d::TinOperation::AddPoints(order), id: [0; 16], texts: Vec::new(), sources: Vec::new() },
            ],
        );
    }
    Some(definitions)
}

/// The definitions the group's surface keeps once it is detached from the
/// group (see [`tie::detached_definitions`]): the faces [`rebuild_record_surface`]
/// builds it from, as lines and boundaries alone. `None` as there.
fn detached_definitions(document: &Document, group: Handle) -> Option<Vec<c3d::TinDefinition>> {
    let mut written = document.clone();
    write_grading_records(&mut written);
    let RecordParts { records, faces, taken, projections, .. } = record_parts(&written, group)?;
    Some(definitions_with(&written, group, &records, faces, &taken, Some(projections)))
}

/// What a group's surface is built from: the gradings worked out
/// (`records`), each record's face rings (`faces`) and projections, the
/// gradings brought in either way (`taken`) and the faces' points in the
/// order the application adds them.
struct RecordParts {
    records: Vec<Link>,
    faces: Vec<Vec<Vec<Vector3>>>,
    taken: Vec<Handle>,
    order: Vec<Vector3>,
    projections: Vec<(Vec<[Vector3; 2]>, Vec<[Vector3; 2]>)>,
}

fn record_parts(document: &Document, group: Handle) -> Option<RecordParts> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let Some(c3d::GradingGroupRecord::Group(g)) = a.grading_group() else { return None };
    let (mut records, mut faces, mut taken) = (Vec::new(), Vec::new(), Vec::new());
    let (mut order, mut split, mut projections) = (Vec::new(), Vec::new(), Vec::new());
    let (spacing, angle) = tessellation_of(document, group);
    for h in g.references.iter().map(|h| Handle::new(*h)).filter(|h| document.get_entity(*h).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_GRADING")) {
        // The faces the record keeps (measured: the application builds the
        // surface from those, each side cut in even pieces near the group's
        // spacing, its arcs in short chords; a record's own daylight
        // stands, also one older than its footprint); worked out only
        // where the record gives none.
        taken.push(h);
        let rings = c3d::create::grading_face_rings(document, h);
        if let Some(rings) = rings.as_ref().filter(|r| !r.is_empty()) {
            // Two nodes and the first again bound a face only by an arc.
            let bounds = |r: &&Vec<([f64; 3], f64)>| r.len() > 3 || r.iter().any(|(_, bulge)| *bulge != 0.0);
            let frame = Frame::of(document, h);
            let kept: Vec<&Vec<([f64; 3], f64)>> = rings.iter().filter(bounds).collect();
            let all: Vec<&[([f64; 3], f64)]> = kept.iter().map(|r| r.as_slice()).collect();
            let points: Vec<Vec<Vector3>> = kept.iter().map(|r| ring_points_by(r, &all, spacing, angle, frame.as_ref())).collect();
            put_in_order(&kept, &points, frame.as_ref(), &mut order, &mut split);
            projections.push(projections_of(&points, frame.as_ref()));
            faces.push(points);
            continue;
        }
        match made_link(document, h).map(|r| r.1).filter(|l| work_out(document, l).is_ok()) {
            Some(link) => records.push(link),
            // Read, without a face of its own.
            None if rings.is_some() => {}
            None => {
                NOTICE.with(|n| *n.borrow_mut() = Some("The grading group's surface is not built again: it holds gradings these tools cannot work out.".into()));
                return None;
            }
        }
    }
    order.extend(split);
    Some(RecordParts { records, faces, taken, order, projections })
}

/// A record's projections, read from its face rings (`points`): the ones
/// its rings run along from the footprint out (its end and corner
/// projections, measured: "Legs"), and from every other point of its rings
/// off the footprint, the line square back to the footprint point there.
fn projections_of(points: &[Vec<Vector3>], frame: Option<&Frame>) -> (Vec<[Vector3; 2]>, Vec<[Vector3; 2]>) {
    let Some(frame) = frame else { return (Vec::new(), Vec::new()) };
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 * (1.0 + a[0].abs().max(a[1].abs()));
    let on = |p: &Vector3| near(frame.foot([p.x, p.y]), [p.x, p.y]);
    let same = |l: &[Vector3; 2], m: &[Vector3; 2]| near([l[0].x, l[0].y], [m[0].x, m[0].y]) && near([l[1].x, l[1].y], [m[1].x, m[1].y]);
    let mut legs: Vec<[Vector3; 2]> = Vec::new();
    for w in points.iter().flat_map(|r| r.windows(2)) {
        let leg = match (on(&w[0]), on(&w[1])) {
            (true, false) => [w[0], w[1]],
            (false, true) => [w[1], w[0]],
            _ => continue,
        };
        if !legs.iter().any(|l| same(l, &leg)) {
            legs.push(leg);
        }
    }
    let footprint: Vec<Vector3> = points.iter().flatten().copied().filter(|p| on(p)).collect();
    let mut others: Vec<[Vector3; 2]> = Vec::new();
    for d in points.iter().flatten().filter(|p| !on(p)) {
        let foot = frame.foot([d.x, d.y]);
        let Some(f) = footprint.iter().find(|f| near([f.x, f.y], foot)) else { continue };
        let line = [*f, *d];
        if !legs.iter().chain(&others).any(|l| same(l, &line)) {
            others.push(line);
        }
    }
    (legs, others)
}

/// Puts a grading's face points (`points`, of its `rings`) in the order the
/// application adds them to the group's surface (measured, i1 and s1): the
/// footprint's nodes along it, each with the daylight nodes square to it
/// (the incoming side's first); then ring by ring its other nodes and its
/// pieces along the footprint, each footprint piece before the daylight
/// piece across from it; one grading after another. A node two of its
/// rings share comes in after every grading (`split`).
// ponytail: the application adds some gradings' pieces in a later pass
// (s1: past the first 430 points), and the shared nodes' order among
// themselves is not known (v3, v4); neither is matched.
fn put_in_order(rings: &[&Vec<([f64; 3], f64)>], points: &[Vec<Vector3>], frame: Option<&Frame>, order: &mut Vec<Vector3>, split: &mut Vec<Vector3>) {
    let node = |r: &Vec<([f64; 3], f64)>, x: f64, y: f64| r.iter().any(|(q, _)| q[0] == x && q[1] == y);
    let shared = |x: f64, y: f64| rings.iter().filter(|o| node(o, x, y)).count() > 1;
    let at = |p: &[f64; 3]| Vector3::new(p[0], p[1], p[2]);
    let footprint: &[[f64; 2]] = frame.map_or(&[], |f| &f.footprint);
    // Station along the footprint and the side end a point lies square to
    // (0 none, 1 a side's end, 2 a side's start); the nearest point when
    // none is square to it.
    let lengths: Vec<f64> = footprint.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
    let total: f64 = lengths.iter().sum();
    let station = |x: f64, y: f64| -> (f64, u8, f64) {
        let (mut best, mut start) = (None::<(bool, f64, f64, u8)>, 0.0);
        for (k, w) in footprint.windows(2).enumerate() {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let l = lengths[k];
            if l > 0.0 {
                let t = ((x - w[0][0]) * dx + (y - w[0][1]) * dy) / (l * l);
                let square = (-1e-9..=1.0 + 1e-9).contains(&t);
                let tc = t.clamp(0.0, 1.0);
                let d = (w[0][0] + dx * tc - x).hypot(w[0][1] + dy * tc - y);
                let end = if !square { 0 } else if tc >= 1.0 - 1e-9 { 1 } else if tc <= 1e-9 { 2 } else { 0 };
                let better = match best {
                    None => true,
                    Some((sq, bd, _, _)) => (square && !sq) || (square == sq && d < bd - 1e-9),
                };
                if better {
                    best = Some((square, d, start + l * tc, end));
                }
            }
            start += l;
        }
        best.map_or((0.0, 0, f64::INFINITY), |(_, d, s, e)| (s, e, d))
    };
    let vertex = |x: f64, y: f64| footprint.iter().any(|v| (v[0] - x).hypot(v[1] - y) < 1e-9);
    let closed = footprint.len() > 2 && footprint.first() == footprint.last();
    // The footprint's nodes with their daylight nodes.
    let mut first: Vec<(f64, u8, usize, Vector3)> = Vec::new();
    let mut taken: Vec<(f64, f64)> = Vec::new();
    for r in rings {
        for (p, _) in r.iter() {
            if taken.contains(&(p[0], p[1])) {
                continue;
            }
            if shared(p[0], p[1]) {
                taken.push((p[0], p[1]));
                split.push(at(p));
                continue;
            }
            let (s, end, d) = station(p[0], p[1]);
            let kind = if vertex(p[0], p[1]) && d < 1e-9 {
                0
            } else if end != 0 {
                end
            } else {
                continue;
            };
            // The footprint's start is its first node, not its last.
            let s = if closed && kind == 0 && (s - total).abs() < 1e-9 { 0.0 } else { s };
            taken.push((p[0], p[1]));
            first.push((s, kind, first.len(), at(p)));
        }
    }
    first.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    order.extend(first.into_iter().map(|f| f.3));
    for (r, ps) in rings.iter().zip(points) {
        for (p, _) in r.iter() {
            if !taken.contains(&(p[0], p[1])) {
                taken.push((p[0], p[1]));
                order.push(at(p));
            }
        }
        let pieces: Vec<&Vector3> = ps.iter().filter(|q| !node(r, q.x, q.y)).collect();
        if footprint.len() < 2 {
            order.extend(pieces.into_iter().copied());
            continue;
        }
        // Along the footprint from where the ring's run on it starts.
        let on = |q: &Vector3| station(q.x, q.y).2 < 1e-9;
        let mut runs: Vec<f64> = ps.iter().filter(|q| on(q)).map(|q| station(q.x, q.y).0).collect();
        runs.sort_by(f64::total_cmp);
        let begin = match (closed, runs.first(), runs.last()) {
            (true, Some(&low), Some(&high)) => {
                let mut gap = (total - high + low, low);
                for w in runs.windows(2) {
                    if w[1] - w[0] > gap.0 {
                        gap = (w[1] - w[0], w[1]);
                    }
                }
                gap.1
            }
            _ => 0.0,
        };
        let mut keyed: Vec<(f64, u8, usize, Vector3)> = pieces
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let (s, _, d) = station(q.x, q.y);
                let s = if closed { (s - begin).rem_euclid(total) } else { s };
                (s, u8::from(d >= 1e-9), i, **q)
            })
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        order.extend(keyed.into_iter().map(|k| k.3));
    }
}

/// Cut and fill (positive volumes, drawing units cubed) of the group's
/// surface against `base`: the exact overlay of its drawn triangles on the
/// base's; cut where the base is above them.
pub fn volumes(document: &Document, group: Handle, base: Handle) -> Result<(f64, f64), String> {
    // The group's surface: its triangulation of the graded faces, as the
    // volumes are measured.
    let surface = group_surfaces(document, group).0.and_then(|s| engine_tin(document, s)).ok_or("the grading group has no surface")?;
    let faces = surface.drawn_triangles();
    if faces.is_empty() {
        return Err("the grading group has no graded faces".into());
    }
    let ground = engine_tin(document, base).ok_or("the base is not a surface")?.drawn_triangles();
    let (vertices, triangles, hidden) =
        ocs_tin::overlay::volume_overlay(&ground, &faces, metres_per_unit(document), &[]).map_err(|e| e.0)?;
    let r = ocs_tin::volume::volume_report(
        triangles.iter().zip(&hidden).filter(|(_, h)| !**h).map(|(t, _)| t.map(|i| vertices[i])),
    );
    Ok((r.cut, r.fill))
}

/// Raises (negative: lowers) the footprints of the group's gradings by
/// `dz`, lifts its infills with them and works the gradings out again.
/// Returns how many footprints moved.
pub fn raise(document: &mut Document, group: Handle, dz: f64) -> Result<usize, String> {
    if !dz.is_finite() {
        return Err("the height is not a number".into());
    }
    let (mut gradings, mut footprints, mut infills) = (Vec::new(), Vec::new(), Vec::new());
    for member in members_of(document, group) {
        let Some(entity) = document.get_entity(member) else { continue };
        if let Some(link) = link_of(entity) {
            gradings.push(member);
            if !footprints.contains(&link.footprint) {
                footprints.push(link.footprint);
            }
        } else if infill_of(entity).is_some() {
            infills.push(member);
        }
    }
    // Every footprint is read first: refused, nothing moved, when one cannot be.
    let mut moved = Vec::new();
    for &f in &footprints {
        let lot_line = document.get_entity(f).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_PARCEL_SEGMENT");
        let vertices = match lot_line {
            true => None,
            false => Some(c3d::feature_line_vertices(document, f).ok_or("a footprint is not a feature line whose elevations can be changed")?),
        };
        moved.push((f, vertices));
    }
    for (f, vertices) in moved {
        match vertices {
            // A lot line's points are its run in the site's container
            // (measured: the parcel's line raised with the group).
            None => c3d::create::raise_lot_line(document, f, dz).map_err(tie::refused)?,
            Some(mut vertices) => {
                for v in &mut vertices {
                    v.point.z += dz;
                }
                c3d::set_feature_line_vertices(document, f, &vertices).map_err(tie::refused)?;
            }
        }
    }
    // An infill lies on the footprints round it, so it rises with them
    // (measured: pad and infill raised 1.000m adds the infill's 1600 m³).
    for infill in infills {
        lift_infill(document, infill, dz);
    }
    let mut failed = None;
    for grading in gradings {
        if let Err(e) = update(document, grading) {
            failed.get_or_insert(e);
        }
    }
    rebuild(document, group)?;
    failed.map_or(Ok(footprints.len()), Err)
}

/// Writes a feature line's new points and works out again the gradings it
/// is the footprint of. The line is written with the gradings as the
/// drawing's records, those it grades from (and the ones written after
/// them) taken back alone, so a site's container keeps the others as they
/// were (a grading taken back holds the container as it stood then); all
/// are taken back again after. A change the records refuse is made as
/// before, on the gradings of these tools. One refused there too leaves the
/// drawing as it was.
pub fn set_line_vertices(document: &mut Document, feature: Handle, vertices: &[c3d::FeatureLineVertex]) -> Result<(), String> {
    let mut real = document.clone();
    write_real_gradings(&mut real);
    let graded_from = |document: &Document| -> Vec<u64> {
        document
            .entities()
            .filter(|e| tie::arch(e).is_some_and(|a| a.dxf_name == "AECC_GRADING"))
            .map(|e| e.common().handle)
            .filter(|h| c3d::create::grade_to_distance_of(document, *h).is_some_and(|g| g.feature_line == feature))
            .map(|h| h.value())
            .collect()
    };
    if let Some(from) = graded_from(&real).into_iter().min() {
        adopt_gradings_from(&mut real, from);
    }
    if graded_from(&real).is_empty() && c3d::set_feature_line_vertices(&mut real, feature, vertices).is_ok() && footprint_changed(&mut real, feature).is_ok() {
        write_real_gradings(&mut real);
        adopt_real_gradings(&mut real);
        put_in_place(document, real);
        return Ok(());
    }
    let mut next = document.clone();
    c3d::set_feature_line_vertices(&mut next, feature, vertices).map_err(|e| e.to_string())?;
    footprint_changed(&mut next, feature)?;
    put_in_place(document, next);
    Ok(())
}

/// Puts `next`, a changed copy of `document`, in its place. The open undo
/// step sees only edits of the drawing itself, not of a copy: every entity
/// that changed, went or came is told to it first.
fn put_in_place(document: &mut Document, next: Document) {
    let was: Vec<Handle> = document.entities().map(|e| e.common().handle).collect();
    for h in was {
        let Some(before) = document.get_entity_arc(h) else { continue };
        if !next.get_entity_arc(h).is_some_and(|after| std::sync::Arc::ptr_eq(&before, &after)) {
            document.replace_entity_arc(h, before);
        }
    }
    for h in next.entities().map(|e| e.common().handle) {
        if document.get_entity(h).is_none() {
            if let Some(made) = next.get_entity_arc(h) {
                document.restore_entity_arc(made);
            }
        }
    }
    *document = next;
}

/// Works out again the gradings of `footprint` (its elevations changed)
/// and rebuilds their groups.
pub fn footprint_changed(document: &mut Document, footprint: Handle) -> Result<(), String> {
    let gradings: Vec<(Handle, Handle)> =
        document.entities().filter_map(|e| link_of(e).filter(|l| l.footprint == footprint).map(|l| (e.common().handle, l.group))).collect();
    let mut failed = None;
    let mut groups = Vec::new();
    for (grading, group) in gradings {
        if let Err(e) = update(document, grading) {
            failed.get_or_insert(e);
        }
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    for group in groups {
        rebuild(document, group)?;
    }
    failed.map_or(Ok(()), Err)
}

/// Moves the boundary an infill keeps, and the line in its block, by `dz`.
fn lift_infill(document: &mut Document, infill: Handle, dz: f64) {
    let Some(i) = document.get_entity(infill).and_then(infill_of) else { return };
    let mut values = vec![XDataValue::String(INFILL.into()), XDataValue::Handle(i.group)];
    values.extend(i.boundary.iter().map(|p| XDataValue::Point3D(Vector3::new(p.x, p.y, p.z + dz))));
    crate::entities::dispatch::set_entity_xdata(document, infill, GRADING_APP, Some(values));
    let lines: Vec<Handle> = tie::record_of(document, infill)
        .and_then(|record| document.block_records.iter().find(|r| r.handle == record))
        .map(|r| r.entity_handles.clone())
        .unwrap_or_default();
    for h in lines {
        if let Some(EntityType::Polyline3D(polyline)) = document.get_entity_mut(h) {
            for v in &mut polyline.vertices {
                v.position.z += dz;
            }
        }
    }
}

/// The faces of `group`'s gradings and infills these tools keep.
fn member_faces(document: &Document, group: Handle) -> Vec<[Vector3; 3]> {
    let mut out = Vec::new();
    for member in members_of(document, group) {
        let Some(entity) = document.get_entity(member) else { continue };
        if let Some(link) = link_of(entity) {
            if let Ok(graded) = work_out(document, &link) {
                out.extend(graded.faces());
            }
        } else if let Some(infill) = infill_of(entity) {
            out.extend(triangulate(&infill.boundary));
        }
    }
    out
}

impl crate::scene::Scene {
    /// Work out again every grading whose footprint or target surface is
    /// among `changes`, so it follows them, and rebuild the surfaces of
    /// their groups. Returns the references it updated, and the surfaces.
    pub fn refresh_gradings(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        if changes.is_empty() || !self.session.document.app_ids.contains(GRADING_APP) {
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
        let linked: Vec<(Handle, Handle)> = self
            .session
            .document
            .entities()
            .filter_map(|entity| {
                let link = link_of(entity)?;
                let handle = entity.common().handle;
                let target = match link.spec.target {
                    Target::Surface(s) => Some(s),
                    _ => None,
                };
                let moved = changed.contains(&link.footprint) || target.is_some_and(|t| changed.contains(&t));
                (!changed.contains(&handle) && moved).then_some((handle, link.group))
            })
            .collect();
        if linked.is_empty() {
            return Vec::new();
        }
        // The lines are rebuilt outside the entity delta.
        self.session.poison_undo_recording();
        let mut updated = Vec::new();
        let mut groups: Vec<Handle> = Vec::new();
        for (insert, group) in linked {
            if update(&mut self.session.document, insert).is_ok() {
                updated.push((insert, crate::scene::ChangeKind::Modified));
                if !groups.contains(&group) {
                    groups.push(group);
                }
            }
        }
        for group in groups {
            if let Ok(Some(surface)) = rebuild(&mut self.session.document, group) {
                updated.push((surface, crate::scene::ChangeKind::Modified));
            }
        }
        if !updated.is_empty() {
            self.bump_geometry();
        }
        updated
    }
}

#[cfg(test)]
mod ring_tests {
    use super::*;

    /// An infill keeps its group, outline and style. One kept before it had a
    /// style reads with none, and a record's layer after the style is not one.
    #[test]
    fn an_infill_keeps_its_style_with_its_outline() {
        let at = |x: f64, y: f64| Vector3::new(x, y, 3.0);
        let infill = Infill { group: Handle::new(0x2A), boundary: vec![at(0.0, 0.0), at(5.0, 0.0), at(5.0, 5.0)], style: "Pad".into() };
        let read = |values: Vec<XDataValue>| {
            let mut entity = EntityType::Insert(Box::new(document::entities::Insert::new("A", Vector3::ZERO)));
            let mut data = document::xdata::ExtendedDataRecord::new(GRADING_APP);
            values.into_iter().for_each(|v| data.add_value(v));
            entity.common_mut().extended_data.add_record(data);
            infill_of(&entity).unwrap()
        };
        let mut values = infill_values(&infill);
        assert_eq!(read(values.clone()), infill);
        values.push(XDataValue::String("C-GRAD".into()));
        assert_eq!(read(values.clone()), infill);
        values.truncate(5);
        assert_eq!(read(values), Infill { style: String::new(), ..infill });
    }

    /// A group made in its site keeps its surfaces in its own record: turned
    /// off, the automatic surface leaves it and the base stays.
    #[test]
    fn a_groups_record_takes_and_gives_back_its_surface() {
        ocs_model::entities::civil::use_surface_engine();
        let mut document = Document::new();
        let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
        let group = c3d::create::add_grading_group_in_site(&mut document, "Pad", site).unwrap();
        let corners = [Vector3::new(0.0, 0.0, 1.0), Vector3::new(10.0, 0.0, 2.0), Vector3::new(0.0, 10.0, 3.0)];
        let [own, base] = ["Pad (1)", "Ground"].map(|n| c3d::create::add_tin_surface(&mut document, n, &corners, None).unwrap());
        assert_eq!(group_surfaces(&document, group), (None, None));
        set_group_surfaces(&mut document, group, Some(own), Some(base), TESSELLATION).unwrap();
        assert_eq!(group_surfaces(&document, group), (Some(own), Some(base)));
        assert!(document.entities().all(|e| values_of(e).is_none()), "no link beside the record");
        // The caller erases the surface through the drawing on screen.
        assert_eq!(clear_group_surface(&mut document, group, Some(base), true), Ok(Some(own)));
        assert_eq!(group_surfaces(&document, group), (None, Some(base)));
        assert!(document.get_entity(own).is_some());
        // On again: another surface, before the base.
        let next = c3d::create::add_tin_surface(&mut document, "Pad (2)", &corners, None).unwrap();
        set_group_surfaces(&mut document, group, Some(next), Some(base), TESSELLATION).unwrap();
        assert_eq!(group_surfaces(&document, group), (Some(next), Some(base)));
    }

    /// Detached from its group (#6259), the surface keeps its faces, and it
    /// is built from its own definitions from then on: of an open footprint
    /// alone, with a closed one, and with more definitions than 31.
    #[test]
    fn a_detached_surface_keeps_its_faces() {
        ocs_model::entities::civil::use_surface_engine();
        for pads in [0, 1, 6] {
            let mut document = Document::new();
            let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
            let group = c3d::create::add_grading_group_in_site(&mut document, "Pad", site).unwrap();
            let corners = [Vector3::new(0.0, 0.0, 1.0), Vector3::new(10.0, 0.0, 2.0), Vector3::new(0.0, 10.0, 3.0)];
            let surface = c3d::create::add_tin_surface(&mut document, "Pad (1)", &corners, None).unwrap();
            let mut footprints = vec![vec![Vector3::new(0.0, -50.0, 5.0), Vector3::new(30.0, -50.0, 6.0), Vector3::new(45.0, -40.0, 6.0)]];
            for k in 0..pads {
                let x = 60.0 * f64::from(k);
                let ring = [(0.0, 0.0), (20.0, 0.0), (20.0, 15.0), (0.0, 15.0), (0.0, 0.0)];
                footprints.push(ring.map(|(dx, dy)| Vector3::new(x + dx, dy, 10.0)).to_vec());
            }
            for (k, points) in footprints.iter().enumerate() {
                let footprint = c3d::add_feature_line(&mut document, site, &format!("F{k}"), points, None).unwrap();
                let spec = Spec { target: Target::Distance(8.0), cut_grade: 0.5, fill_grade: 0.5, grade: -0.5, side: Side::Right, range: None };
                let link = Link { footprint, group, criteria: "Grade to Distance".into(), spec, grades: [false; 3], styles: Default::default(), anchor: None, kept: None };
                create(&mut document, link, "0").unwrap();
            }
            set_group_surfaces(&mut document, group, Some(surface), None, TESSELLATION).unwrap();
            let faces = |document: &Document| {
                let tin = document.get_entity(surface).and_then(tie::arch).and_then(|a| a.tin_surface()).unwrap();
                let shown = tin.triangles.iter().filter(|t| t.is_visible());
                shown.map(|t| t.vertices.map(|v| tin.vertices[v as usize].position)).collect::<Vec<_>>()
            };
            let area = |faces: &[[Vector3; 3]]| {
                let twice = |[a, b, c]: &[Vector3; 3]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs();
                faces.iter().map(twice).sum::<f64>() / 2.0
            };
            let before = faces(&document);
            assert!(before.len() > 3, "{pads}: {}", before.len());
            // Three points well inside each face.
            let inside: Vec<Vector3> = before.iter().flat_map(|&[a, b, c]| [a, b, c].map(|p| (a + b + c) * 0.2 + p * 0.4)).collect();
            assert_eq!(clear_group_surface(&mut document, group, None, false), Ok(Some(surface)));
            assert_eq!(faces(&document), before, "{pads} pads");
            let (definitions, auto) = document.get_entity(surface).and_then(tie::arch).and_then(|a| a.tin_definitions()).unwrap();
            // Built again from its definitions, a face of four points on one
            // circle may be cut along either diagonal: the ground is the same.
            c3d::set_tin_surface_definitions(&mut document, surface, &definitions, auto).unwrap();
            let after = faces(&document);
            assert!((area(&after) - area(&before)).abs() < 1e-6, "{pads} pads: {} {}", area(&after), area(&before));
            let plan: Vec<[f64; 2]> = inside.iter().map(|p| [p.x, p.y]).collect();
            for (p, z) in inside.iter().zip(surface_elevations(&document, surface, &plan)) {
                assert!(z.is_some_and(|z| (z - p.z).abs() < 1e-6), "{pads} pads: {p:?} {z:?}");
            }
            assert!(auto);
            assert_eq!(group_surfaces(&document, group).0, None);
            assert!(pads < 6 || definitions.len() > 31, "{}", definitions.len());
        }
    }

    /// A save gives a group without a site the drawing's one site, and
    /// leaves it alone when there are two and nothing tells which.
    #[test]
    fn a_save_gives_a_group_the_drawings_only_site() {
        let site_of = |document: &Document, group: Handle| match document.objects.get(&group) {
            Some(document::objects::ObjectType::Civil(a)) => match a.grading_group() {
                Some(c3d::GradingGroupRecord::Group(g)) => g.parcel,
                _ => panic!("not a group"),
            },
            _ => panic!("not a civil record"),
        };
        for two in [false, true] {
            let mut document = Document::new();
            let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
            if two {
                c3d::add_site(&mut document, "Site 2", "").unwrap();
            }
            let group = c3d::create::add_grading_group_named(&mut document, "Old").unwrap();
            write_real_gradings(&mut document);
            assert_eq!(site_of(&document, group), (!two).then_some(site.value()));
        }
    }

    /// A drawing without the infill's grading style keeps the infill as it is.
    #[test]
    fn an_infill_without_its_style_in_the_drawing_stays_a_block() {
        let mut document = Document::new();
        let group = c3d::create::add_grading_group_named(&mut document, "Group").unwrap();
        let at = |x: f64, y: f64| Vector3::new(x, y, 3.0);
        let infill = Infill { group, boundary: vec![at(0.0, 0.0), at(5.0, 0.0), at(5.0, 5.0)], style: "Pad".into() };
        let handle = place_infill(&mut document, &infill, "0").unwrap();
        assert_eq!(count_left_as_blocks(|| write_real_gradings(&mut document)).1, 1);
        assert_eq!(document.get_entity(handle).and_then(infill_of), Some(infill));
        // A write nobody counted, as an autosave's, adds nothing to the next.
        write_real_gradings(&mut document);
        assert_eq!(count_left_as_blocks(|| ()).1, 0);
        adopt_real_gradings(&mut document);
        assert!(document.get_entity(handle).is_some());
    }

    /// A quarter turn to the left round the origin and one back to the
    /// right: on the circle, rising evenly, both ends kept once.
    #[test]
    fn the_arcs_of_a_face_ring_are_points_along_them() {
        let quarter = (std::f64::consts::FRAC_PI_2 / 4.0).tan();
        for (from, to, bulge) in [([2.0, 0.0, 1.0], [0.0, 2.0, 3.0], quarter), ([0.0, 2.0, 1.0], [2.0, 0.0, 3.0], -quarter)] {
            let points = ring_points(&[(from, bulge), (to, 0.0), ([0.0, 0.0, 0.0], 0.0), (from, 0.0)], 0.0, None);
            assert_eq!(points.len(), 29 + 3);
            assert!(points[..=29].iter().all(|p| (p.x.hypot(p.y) - 2.0).abs() < 1e-9 && p.x > -1e-9 && p.y > -1e-9));
            assert!(points[..=29].windows(2).all(|w| (w[1].z - w[0].z - 2.0 / 29.0).abs() < 1e-9));
            assert_eq!([points[29].x, points[29].y, points[29].z], to);
        }
    }

    /// A group's angle comes from the file: one next to nothing stays within
    /// bounds.
    #[test]
    fn an_angle_next_to_nothing_cuts_no_endless_arc() {
        let ring = [([2.0, 0.0, 0.0], 1.0), ([-2.0, 0.0, 0.0], 0.0), ([0.0, 0.0, 0.0], 0.0)];
        assert!(ring_points_by(&ring, &[&ring], 0.0, 1e-300, None).len() <= MAX_PIECES as usize + 3);
    }

    /// Straight sides in even pieces, as many whole spacings as they hold;
    /// the elevation runs evenly.
    #[test]
    fn the_straight_sides_of_a_face_ring_are_cut_by_the_spacing() {
        for (length, pieces) in [(25.0, 2), (20.0, 2), (50.0, 5), (9.0, 1)] {
            let points = ring_points(&[([0.0, 0.0, 0.0], 0.0), ([length, 0.0, 10.0], 0.0)], 10.0, None);
            assert_eq!(points.len(), pieces + 1);
            assert!(points.iter().all(|p| (p.z - p.x * 10.0 / length).abs() < 1e-9));
        }
    }

    /// A footprint through a roof (its ridge at x 10, 5 high): crossed on a
    /// slope, right at the ridge's edge, and not where it only touches or
    /// where the surface has a hole.
    #[test]
    fn a_footprint_crosses_its_surface_where_it_passes_through() {
        let v = |x: f64, y: f64, z: f64| ocs_tin::Vector3::new(x, y, z);
        let vertices = vec![v(0.0, -5.0, 0.0), v(10.0, -5.0, 5.0), v(20.0, -5.0, 0.0), v(0.0, 5.0, 0.0), v(10.0, 5.0, 5.0), v(20.0, 5.0, 0.0)];
        let triangles = vec![[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]];
        let found = |points: &[[f64; 2]], drawn: &[bool], range| {
            let line: Vec<Vector3> = points.iter().map(|p| Vector3::new(p[0], 0.0, p[1])).collect();
            let cut = ocs_tin::TriangleCut::new(vertices.clone(), triangles.clone(), drawn).unwrap();
            crossings(&cut, &tie::segments(&line).0, range).into_iter().map(|(c, z)| ((c * 1e6).round() / 1e6, (z * 1e6).round() / 1e6)).collect::<Vec<_>>()
        };
        let whole = [true; 4];
        // Level at 2: through both slopes, x 4 and x 16.
        assert_eq!(found(&[[1.0, 2.0], [19.0, 2.0]], &whole, None), [(3.0, 2.0), (15.0, 2.0)]);
        assert_eq!(found(&[[1.0, 2.0], [19.0, 2.0]], &whole, Some((0.0, 10.0))), [(3.0, 2.0)]);
        // Through the ridge itself, and through a slope at a vertex of its own.
        assert_eq!(found(&[[0.0, 12.0], [20.0, -2.0]], &whole, None), [(10.0, 5.0)]);
        assert_eq!(found(&[[5.0, 0.0], [10.0, 5.0], [15.0, 10.0]], &whole, None), [(5.0, 5.0)]);
        // Only touching the ridge, or on the other side beyond a hole.
        assert!(found(&[[0.0, 5.0], [20.0, 5.0]], &whole, None).is_empty());
        assert!(found(&[[1.0, 2.0], [10.0, 2.0]], &[false, false, true, true], None).is_empty());
    }
}
