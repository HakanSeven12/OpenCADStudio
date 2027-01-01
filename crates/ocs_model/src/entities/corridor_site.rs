//! The lines and surfaces a corridor's targets name, cut by its sections.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use document::classes::aec::civil::{AlignmentPiece, CivilKind, CorridorRegion, TargetKind};
use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};
use ocs_corridor::{Path, PathPiece, PieceKind, Placed, Site};
use ocs_geom::geom2d::polyline::BulgeArc;
use ocs_tin::cut::TriangleCut;
use ocs_tin::Vector2;

/// The objects read so far: `None` for one that is no line or no surface.
pub(super) struct Ground<'a> {
    document: &'a Document,
    lines: HashMap<u64, Option<Line>>,
    surfaces: HashMap<u64, Option<Arc<TriangleCut>>>,
}

enum Piece {
    Line([f64; 2], [f64; 2]),
    Arc(BulgeArc),
}

/// A line target in plan.
struct Line {
    pieces: Vec<Piece>,
    /// The elevations each piece starts and ends at, for a line that has
    /// elevations of its own.
    levels: Option<Vec<[f64; 2]>>,
    /// Its corners and the middles of its arcs. A spiral is many pieces and
    /// has a corner at each end alone.
    corners: Vec<[f64; 2]>,
}

/// A vertex in plan and the bulge of the piece it starts.
type Vertex = ([f64; 2], f64);

/// The vertices of a line target.
struct Vertices {
    plan: Vec<Vertex>,
    closed: bool,
    /// Each vertex's elevation. `None` for a line in plan alone: a polyline
    /// or a line has one elevation or two, but no target takes them.
    levels: Option<Vec<f64>>,
}

/// `None` for an object whose plan is not told here.
fn vertices(document: &Document, entity: &EntityType) -> Option<Vertices> {
    match entity {
        EntityType::LwPolyline(p) if p.normal.z > 0.999_999 => {
            let plan = p.vertices.iter().map(|v| ([v.location.x, v.location.y], v.bulge)).collect();
            Some(Vertices { plan, closed: p.is_closed, levels: None })
        }
        EntityType::Line(l) => {
            let plan = vec![([l.start.x, l.start.y], 0.0), ([l.end.x, l.end.y], 0.0)];
            Some(Vertices { plan, closed: false, levels: None })
        }
        // The vertices of a smoothed one are not on it.
        EntityType::Polyline3D(p) if !p.flags.spline_fit => {
            let plan = p.vertices.iter().map(|v| ([v.position.x, v.position.y], 0.0)).collect();
            let levels = p.vertices.iter().map(|v| v.position.z).collect();
            Some(Vertices { plan, closed: p.is_closed(), levels: Some(levels) })
        }
        EntityType::Extended(x) => {
            let ExtendedEntityData::Civil(data) = &x.data else { return None };
            // One that closes repeats its first point.
            let points = super::civil::feature_line_points(data, x.common.handle.value(), document)?;
            let plan = points.iter().map(|(p, bulge)| ([p[0], p[1]], *bulge)).collect();
            Some(Vertices { plan, closed: false, levels: Some(points.iter().map(|(p, _)| p[2]).collect()) })
        }
        _ => None,
    }
}

/// Whether `entity` is a line with elevations of its own.
pub(super) fn has_levels(document: &Document, entity: &EntityType) -> bool {
    vertices(document, entity).is_some_and(|v| v.levels.is_some())
}

/// Whether `entity` is a line a target can follow.
pub(super) fn is_line(document: &Document, entity: &EntityType) -> bool {
    line(document, entity).is_some()
}

/// A fingerprint of the line target `entity`, wherever the drawing keeps
/// its vertices. An alignment is told by its own record.
pub(super) fn print(document: &Document, entity: &EntityType) -> Option<u64> {
    let mut hasher = rustc_hash::FxHasher::default();
    hash_line(vertices(document, entity)?, &mut hasher);
    Some(hasher.finish())
}

fn hash_line(line: Vertices, hasher: &mut impl Hasher) {
    line.closed.hash(hasher);
    for ([x, y], bulge) in line.plan {
        [x, y, bulge].map(f64::to_bits).hash(hasher);
    }
    for z in line.levels.into_iter().flatten() {
        z.to_bits().hash(hasher);
    }
}

fn ends(piece: &Piece) -> [[f64; 2]; 2] {
    match piece {
        Piece::Line(a, b) => [*a, *b],
        Piece::Arc(arc) => [arc.sample(0.0), arc.sample(1.0)],
    }
}

/// An arc that stands off its chord by less than this is the chord: the
/// center of a flatter one is too far away to be exact.
const FLAT: f64 = 1e-7;

/// The plan of the alignment `entity`, without the parts it does not draw.
fn alignment(entity: &EntityType) -> Option<Line> {
    let EntityType::Extended(x) = entity else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    if data.civil_kind() != Some(CivilKind::Alignment) {
        return None;
    }
    let (mut pieces, mut corners) = (Vec::new(), Vec::new());
    for (kind, curvature, points) in data.alignment_pieces_with_curvature() {
        let kind = match kind {
            AlignmentPiece::Line => PieceKind::Line,
            AlignmentPiece::Curve => PieceKind::Curve,
            AlignmentPiece::Spiral => PieceKind::Spiral,
        };
        let points = points.iter().map(|p| [p.x, p.y]).collect();
        // By its own length: from 0 to 1.
        let Ok(path) = Path::new(0.0, vec![PathPiece { kind, curvature, points, length: 1.0 }]) else {
            continue;
        };
        pieces.extend(path.arcs().map(|(a, b, turn)| {
            let flat = (b[0] - a[0]).hypot(b[1] - a[1]) * turn.abs() / 8.0 < FLAT;
            let arc = BulgeArc::from_bulge(a, b, if flat { 0.0 } else { (turn / 4.0).tan() });
            arc.map_or(Piece::Line(a, b), Piece::Arc)
        }));
        let marks: &[f64] = if kind == PieceKind::Curve { &[0.0, 0.5, 1.0] } else { &[0.0, 1.0] };
        corners.extend(marks.iter().filter_map(|s| path.at(*s)).map(|at| at.point));
    }
    (!pieces.is_empty()).then_some(Line { pieces, levels: None, corners })
}

fn line(document: &Document, entity: &EntityType) -> Option<Line> {
    if let Some(found) = alignment(entity) {
        return Some(found);
    }
    let Vertices { plan, closed, levels } = vertices(document, entity)?;
    let count = plan.len();
    let last = if closed { count } else { count.saturating_sub(1) };
    let piece = |i: usize| {
        let ((a, bulge), (b, _)) = (plan[i], plan[(i + 1) % count]);
        BulgeArc::from_bulge(a, b, bulge).map_or(Piece::Line(a, b), Piece::Arc)
    };
    let pieces: Vec<Piece> = (0..last).map(piece).collect();
    let mut corners = Vec::new();
    for p in &pieces {
        corners.extend(ends(p));
        if let Piece::Arc(arc) = p {
            corners.push(arc.sample(0.5));
        }
    }
    let levels = levels.map(|z| (0..last).map(|i| [z[i], z[(i + 1) % count]]).collect());
    Some(Line { pieces, levels, corners })
}

/// A line a target could follow, as told to someone choosing it.
pub(super) struct Seen {
    /// Places along it in plan: its ends and corners and between them, no
    /// more than a few metres apart.
    pub samples: Vec<[f64; 2]>,
    /// Its length in plan.
    pub length: f64,
    /// Its first point, at its own level where it has one.
    pub start: [f64; 3],
    /// Whether it has elevations of its own.
    pub levels: bool,
}

/// `entity` as a line a target could follow; `None` when it is none.
pub(super) fn seen(document: &Document, entity: &EntityType) -> Option<Seen> {
    let found = line(document, entity)?;
    let (mut samples, mut length) = (Vec::new(), 0.0);
    for piece in &found.pieces {
        let [a, b] = ends(piece);
        let across = match piece {
            Piece::Line(..) => (b[0] - a[0]).hypot(b[1] - a[1]),
            Piece::Arc(arc) => (1..=32).map(|i| {
                let (p, q) = (arc.sample(f64::from(i - 1) / 32.0), arc.sample(f64::from(i) / 32.0));
                (q[0] - p[0]).hypot(q[1] - p[1])
            }).sum(),
        };
        length += across;
        // A few metres apart: a short region is not stepped over.
        let steps = ((across / 2.0).ceil() as usize).clamp(1, 2000);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            samples.push(match piece {
                Piece::Line(..) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                Piece::Arc(arc) => arc.sample(t),
            });
        }
    }
    let first = found.pieces.first().map(|p| ends(p)[0])?;
    let z = found.levels.as_ref().and_then(|l| l.first()).map_or(0.0, |l| l[0]);
    Some(Seen { samples, length, start: [first[0], first[1], z], levels: found.levels.is_some() })
}

impl<'a> Ground<'a> {
    pub fn new(document: &'a Document) -> Self {
        Self {
            document,
            lines: HashMap::new(),
            surfaces: HashMap::new(),
        }
    }

    /// Reads the line target `handle`; whether it is one.
    pub fn line(&mut self, handle: u64) -> bool {
        let read = || line(self.document, self.document.get_entity(Handle::new(handle))?);
        self.lines.entry(handle).or_insert_with(read).is_some()
    }

    /// Reads the line target `handle`; whether it is one with elevations.
    pub fn level_line(&mut self, handle: u64) -> bool {
        self.line(handle) && self.lines[&handle].as_ref().is_some_and(|l| l.levels.is_some())
    }

    /// Reads the surface `handle`; whether it is one.
    pub fn surface(&mut self, handle: u64) -> bool {
        let read = || super::civil::surface_cutter(self.document, Handle::new(handle));
        self.surfaces.entry(handle).or_insert_with(read).is_some()
    }
}

/// A corner this near a section lies on it: a line often starts or steps
/// aside just where a region does (measured: 0.09 mm off counts, 0.23 mm
/// does not).
const ON_SECTION: f64 = 1e-4;

/// Beside each end of an offset target the application adds a station this
/// far on either side (measured, in a drawing in metres).
const BESIDE: f64 = 0.003;

impl Ground<'_> {
    /// The stations the offset targets of `region` add: at their corners,
    /// the middles of their arcs and beside their ends, as its settings ask.
    /// The corners of the strings a strip takes its slope from, `strings`,
    /// are stations as the corners of offset targets are.
    pub fn stations(&self, path: &Path, region: &CorridorRegion, strings: &[u64]) -> Vec<f64> {
        let settings = &region.frequency;
        let mut out = Vec::new();
        if settings.at_offset_target_geometry_points {
            for line in strings.iter().filter_map(|h| self.lines.get(h)) {
                let corners = line.iter().flat_map(|l| &l.corners);
                out.extend(corners.filter_map(|q| path.station_of(*q)));
            }
        }
        for target in region.targets.iter().filter(|t| t.kind == TargetKind::Offset).flat_map(|t| &t.objects) {
            let Some(Some(Line { pieces, corners, .. })) = self.lines.get(target) else {
                continue;
            };
            if settings.at_offset_target_geometry_points {
                out.extend(corners.iter().filter_map(|q| path.station_of(*q)));
            }
            if settings.adjacent_to_offset_target_start_end {
                let (first, last) = (pieces.first().map(|p| ends(p)[0]), pieces.last().map(|p| ends(p)[1]));
                for s in [first, last].into_iter().flatten().filter_map(|q| path.station_of(q)) {
                    out.extend([s - BESIDE, s + BESIDE]);
                }
            }
        }
        out
    }
}

/// A place in the drawing as (along the baseline, to its right) from `at`.
fn local(at: &Placed, p: [f64; 2]) -> [f64; 2] {
    let (d, v) = (at.direction, [p[0] - at.point[0], p[1] - at.point[1]]);
    [v[0] * d[0] + v[1] * d[1], v[0] * d[1] - v[1] * d[0]]
}

/// Where `piece` crosses the section: the offset, and how far along the
/// piece that is, from 0 to 1.
fn crossings(piece: &Piece, at: &Placed) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    match piece {
        Piece::Line(a, b) => {
            let (a, b) = (local(at, *a), local(at, *b));
            let on = [(a, 0.0), (b, 1.0)].into_iter().filter(|(p, _)| p[0].abs() <= ON_SECTION);
            out.extend(on.map(|(p, t)| (p[1], t)));
            if out.is_empty() && a[0] * b[0] < 0.0 {
                let t = a[0] / (a[0] - b[0]);
                out.push((a[1] + (b[1] - a[1]) * t, t));
            }
        }
        Piece::Arc(arc) => {
            let ends = [0.0, 1.0].map(|t| (local(at, arc.sample(t)), t));
            out.extend(ends.iter().filter(|(p, _)| p[0].abs() <= ON_SECTION).map(|(p, t)| (p[1], *t)));
            let c = local(at, arc.center);
            let reach = arc.radius * arc.radius - c[0] * c[0];
            if reach < 0.0 {
                return out;
            }
            for o in [c[1] - reach.sqrt(), c[1] + reach.sqrt()] {
                let x = at.point[0] + at.direction[1] * o - arc.center[0];
                let y = at.point[1] - at.direction[0] * o - arc.center[1];
                let turn = ((y.atan2(x) - arc.start_angle) * arc.sweep.signum()).rem_euclid(std::f64::consts::TAU);
                if turn <= arc.sweep.abs() + 1e-9 {
                    out.push((o, (turn / arc.sweep.abs()).min(1.0)));
                }
            }
        }
    }
    out
}

impl Site for Ground<'_> {
    fn offsets(&self, target: u64, at: &Placed) -> Vec<f64> {
        let line = self.lines.get(&target).into_iter().flatten();
        line.flat_map(|l| &l.pieces).flat_map(|p| crossings(p, at)).map(|(o, _)| o).collect()
    }

    fn levels(&self, target: u64, at: &Placed) -> Vec<[f64; 2]> {
        let Some(Some(Line { pieces, levels: Some(levels), .. })) = self.lines.get(&target) else {
            return Vec::new();
        };
        let along = |(p, [a, b]): (&Piece, &[f64; 2])| {
            crossings(p, at).into_iter().map(|(o, t)| [o, a + (b - a) * t]).collect::<Vec<_>>()
        };
        pieces.iter().zip(levels).flat_map(along).collect()
    }

    fn ground(&self, surface: u64, at: &Placed, from: f64, to: f64) -> Vec<Vec<[f64; 2]>> {
        let Some(Some(cut)) = self.surfaces.get(&surface) else {
            return Vec::new();
        };
        let place = |o: f64| Vector2::new(at.point[0] + at.direction[1] * o, at.point[1] - at.direction[0] * o);
        let runs = cut.cut(&[place(from), place(to)]).unwrap_or_default();
        let side = (to - from).signum();
        runs.iter()
            .map(|r| r.iter().map(|p| [from + side * p.chainage, p.position.z]).collect())
            .collect()
    }
}
