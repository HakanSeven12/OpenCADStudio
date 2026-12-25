//! The lines and surfaces a corridor's targets name, cut by its sections.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use document::classes::aec::civil::{CorridorRegion, TargetKind};
use document::{Document, EntityType, Handle};
use ocs_corridor::{Path, Placed, Site};
use ocs_geom::geom2d::polyline::BulgeArc;
use ocs_tin::cut::TriangleCut;
use ocs_tin::Vector2;

/// The objects read so far: `None` for one that is no line or no surface.
pub(super) struct Ground<'a> {
    document: &'a Document,
    lines: HashMap<u64, Option<Vec<Piece>>>,
    surfaces: HashMap<u64, Option<Arc<TriangleCut>>>,
}

enum Piece {
    Line([f64; 2], [f64; 2]),
    Arc(BulgeArc),
}

/// A vertex in plan and the bulge of the piece it starts.
type Vertex = ([f64; 2], f64);

/// The plan vertices of a line target with their bulges, and whether it
/// closes. `None` for an object whose plan is not told here.
fn vertices(entity: &EntityType) -> Option<(Vec<Vertex>, bool)> {
    match entity {
        EntityType::LwPolyline(p) if p.normal.z > 0.999_999 => {
            let points = p.vertices.iter().map(|v| ([v.location.x, v.location.y], v.bulge));
            Some((points.collect(), p.is_closed))
        }
        EntityType::Line(l) => Some((vec![([l.start.x, l.start.y], 0.0), ([l.end.x, l.end.y], 0.0)], false)),
        _ => None,
    }
}

/// Adds what [`vertices`] reads of a line to a fingerprint.
pub(super) fn hash_line(entity: &EntityType, hasher: &mut impl Hasher) -> Option<()> {
    let (points, closed) = vertices(entity)?;
    closed.hash(hasher);
    for ([x, y], bulge) in points {
        [x, y, bulge].map(f64::to_bits).hash(hasher);
    }
    Some(())
}

fn pieces(entity: &EntityType) -> Option<Vec<Piece>> {
    let (points, closed) = vertices(entity)?;
    let last = if closed { points.len() } else { points.len().saturating_sub(1) };
    let piece = |i: usize| {
        let ((a, bulge), (b, _)) = (points[i], points[(i + 1) % points.len()]);
        BulgeArc::from_bulge(a, b, bulge).map_or(Piece::Line(a, b), Piece::Arc)
    };
    Some((0..last).map(piece).collect())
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
        let read = || pieces(self.document.get_entity(Handle::new(handle))?);
        self.lines.entry(handle).or_insert_with(read).is_some()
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
    pub fn stations(&self, path: &Path, region: &CorridorRegion) -> Vec<f64> {
        let settings = &region.frequency;
        let mut out = Vec::new();
        for target in region.targets.iter().filter(|t| t.kind == TargetKind::Offset).flat_map(|t| &t.objects) {
            let Some(Some(pieces)) = self.lines.get(target) else {
                continue;
            };
            let ends = |p: &Piece| match p {
                Piece::Line(a, b) => [*a, *b],
                Piece::Arc(arc) => [arc.sample(0.0), arc.sample(1.0)],
            };
            if settings.at_offset_target_geometry_points {
                for p in pieces {
                    out.extend(ends(p).iter().filter_map(|q| path.station_of(*q)));
                    if let Piece::Arc(arc) = p {
                        out.extend(path.station_of(arc.sample(0.5)));
                    }
                }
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

impl Site for Ground<'_> {
    fn offsets(&self, target: u64, at: &Placed) -> Vec<f64> {
        let mut out = Vec::new();
        for piece in self.lines.get(&target).into_iter().flatten().flatten() {
            match piece {
                Piece::Line(a, b) => {
                    let (a, b) = (local(at, *a), local(at, *b));
                    let on = [a, b].into_iter().filter(|p| p[0].abs() <= ON_SECTION);
                    let ends = out.len();
                    out.extend(on.map(|p| p[1]));
                    if out.len() == ends && a[0] * b[0] < 0.0 {
                        out.push(a[1] + (b[1] - a[1]) * a[0] / (a[0] - b[0]));
                    }
                }
                Piece::Arc(arc) => {
                    let ends = [0.0, 1.0].map(|t| local(at, arc.sample(t)));
                    out.extend(ends.iter().filter(|p| p[0].abs() <= ON_SECTION).map(|p| p[1]));
                    let c = local(at, arc.center);
                    let reach = arc.radius * arc.radius - c[0] * c[0];
                    if reach < 0.0 {
                        continue;
                    }
                    for o in [c[1] - reach.sqrt(), c[1] + reach.sqrt()] {
                        let x = at.point[0] + at.direction[1] * o - arc.center[0];
                        let y = at.point[1] - at.direction[0] * o - arc.center[1];
                        let turn = (y.atan2(x) - arc.start_angle) * arc.sweep.signum();
                        if turn.rem_euclid(std::f64::consts::TAU) <= arc.sweep.abs() + 1e-9 {
                            out.push(o);
                        }
                    }
                }
            }
        }
        out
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
