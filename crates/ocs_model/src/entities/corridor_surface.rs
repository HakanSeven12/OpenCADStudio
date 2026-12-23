//! The surfaces a corridor builds from the codes of its links and feature
//! lines ("Top", "Datum").
//!
//! Measured on corridors built by the host application: a surface's points
//! are those of the links with its codes, every section's links are edges,
//! each link makes a strip from section to section split along its shorter
//! diagonal in plan, and nothing outside the strips is drawn.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use document::classes::arch::ArchEntityData;
use document::classes::civil::{self as c3d, CorridorBoundary, CorridorDefinition, CorridorSurfaceDefinition, TinSurface};
use ocs_corridor::{Baseline, Section};
use ocs_tin::definition::{TinBoundaryType, TinBreaklineType, TinCrossingElevation, TinDefinition, TinLines, TinOperation};
use ocs_tin::{Tin, Vector3};

/// How far the upper point of a vertical face stands from the lower one, so
/// that the face has a plan: what the application moves it by.
const FACE: f64 = 2e-4;
/// Offsets closer than this are one place in plan.
const SAME: f64 = 1e-6;

/// Boundary kinds of the record: a polygon, and what it does.
const POLYGON: u32 = 0x4000_0000;
const EXTENTS: u32 = 0x8000_0002;

/// Fills in the names of the corridor `data`'s surfaces, their codes and
/// their boundaries' surfaces: the codec leaves them out for a corridor that
/// holds built sections. Its texts give, after the feature line codes, each
/// surface's name, its link codes and its feature line codes, then per
/// surface with boundaries its name and each boundary's name and
/// description.
pub(super) fn name_surfaces(data: &ArchEntityData, found: &mut CorridorDefinition) {
    if found.surfaces.iter().all(|s| !s.name.is_empty()) {
        return;
    }
    let codes = data.corridor_point_codes();
    let texts = data.decode().strings;
    // Two texts, the name and the description come first, then a varying
    // number of others.
    let Some(at) = (4..texts.len()).find(|i| !codes.is_empty() && texts[*i..].starts_with(&codes)) else {
        return;
    };
    if let Some((surfaces, boundaries)) = named(&texts[at + codes.len()..], found) {
        (found.surfaces, found.boundaries) = (surfaces, boundaries);
    }
}

fn named(texts: &[String], found: &CorridorDefinition) -> Option<(Vec<CorridorSurfaceDefinition>, Vec<CorridorBoundary>)> {
    let mut texts = texts.iter().cloned().peekable();
    let mut surfaces = found.surfaces.clone();
    for s in &mut surfaces {
        s.name = texts.next()?;
        for code in s.link_codes.iter_mut().chain(&mut s.feature_line_codes) {
            code.0 = texts.next()?;
        }
    }
    let mut boundaries = found.boundaries.clone();
    // The surfaces come in their order: a boundary opens the list of a
    // later surface where that one's name stands.
    let mut of: Option<usize> = None;
    for b in &mut boundaries {
        let from = of.map_or(0, |i| i + 1);
        let next = texts.peek()?;
        if let Some(i) = (from..surfaces.len()).find(|i| surfaces[*i].name == *next) {
            of = Some(i);
            texts.next()?;
        }
        b.surface = surfaces[of?].name.clone();
        b.name = texts.next()?;
        b.description = texts.next()?;
    }
    Some((surfaces, boundaries))
}

/// Why a corridor's surface is not worked out here.
pub(super) fn unfollowed(surface: &CorridorSurfaceDefinition, boundaries: &[CorridorBoundary]) -> bool {
    surface.name.is_empty() || boundaries.iter().any(|b| b.surface == surface.name && b.kind & POLYGON == 0 && b.kind != EXTENTS)
}

/// One link's segment, or two neighbouring feature line points, across the
/// road: which points it joins and whether it is an edge of the surface.
#[derive(Clone, Copy)]
struct Span {
    ends: [Spot; 2],
    edge: bool,
}

/// A place in a section and the point of the assembly there: its
/// subassembly's place in the section and the point's number (`None` for a
/// place where links cross).
#[derive(Clone, Copy)]
struct Spot {
    offset: f64,
    elevation: f64,
    point: Option<(usize, usize)>,
}

/// The part of `section` that goes into `surface`.
fn spans(section: &Section, surface: &CorridorSurfaceDefinition) -> Vec<Span> {
    let flag = |codes: &[(String, bool)], held: &[String]| {
        let mut found = codes.iter().filter(|c| held.contains(&c.0)).peekable();
        found.peek().is_some().then(|| found.any(|c| c.1))
    };
    let mut out = Vec::new();
    let mut lines = Vec::new();
    for (n, part) in section.subassemblies.iter().enumerate() {
        let spot = |i: usize| {
            let p = part.shape.points.get(i)?;
            Some(Spot { offset: p.offset, elevation: p.elevation, point: Some((n, i)) })
        };
        for link in &part.shape.links {
            let Some(edge) = flag(&surface.link_codes, &link.codes) else { continue };
            for ends in link.members.windows(2) {
                if let (Some(a), Some(b)) = (spot(ends[0]), spot(ends[1])) {
                    out.push(Span { ends: [a, b], edge });
                }
            }
        }
        let coded = part.shape.points.iter().enumerate().filter(|(_, p)| flag(&surface.feature_line_codes, &p.codes).is_some());
        lines.extend(coded.filter_map(|(i, _)| spot(i)));
    }
    // Feature lines fill the road between them where no link does.
    if surface.link_codes.is_empty() {
        lines.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        out.extend(lines.windows(2).map(|w| Span { ends: [w[0], w[1]], edge: false }));
    } else {
        out.extend(lines.into_iter().map(|p| Span { ends: [p, p], edge: false }));
    }
    out
}

impl Span {
    fn low(&self) -> f64 {
        self.ends[0].offset.min(self.ends[1].offset)
    }

    fn high(&self) -> f64 {
        self.ends[0].offset.max(self.ends[1].offset)
    }

    fn at(&self, offset: f64) -> f64 {
        let [a, b] = self.ends;
        a.elevation + (b.elevation - a.elevation) * (offset - a.offset) / (b.offset - a.offset)
    }
}

/// Where links lie over one another, only the upper ones (`up`) or the
/// lower ones.
fn uncovered(spans: Vec<Span>, up: bool) -> Vec<Span> {
    let flat: Vec<Span> = spans.iter().copied().filter(|s| s.high() - s.low() > SAME).collect();
    let over = |a: &Span, b: &Span| a.low() + SAME < b.high() && b.low() + SAME < a.high();
    if !flat.iter().enumerate().any(|(i, a)| flat[i + 1..].iter().any(|b| over(a, b))) {
        return spans;
    }
    let mut breaks: Vec<f64> = flat.iter().flat_map(|s| [s.low(), s.high()]).collect();
    for (i, a) in flat.iter().enumerate() {
        for b in flat[i + 1..].iter().filter(|b| over(a, b)) {
            let (from, to) = (a.low().max(b.low()), a.high().min(b.high()));
            let (d, e) = (a.at(from) - b.at(from), a.at(to) - b.at(to));
            if d * e < 0.0 {
                breaks.push(from + (to - from) * d / (d - e));
            }
        }
    }
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() <= SAME);
    let mut out: Vec<Span> = Vec::new();
    for w in breaks.windows(2) {
        let mid = 0.5 * (w[0] + w[1]);
        let here = flat.iter().filter(|s| s.low() < mid && mid < s.high());
        let level = |s: &&Span| if up { s.at(mid) } else { -s.at(mid) };
        let Some(top) = here.max_by(|a, b| level(a).total_cmp(&level(b))) else { continue };
        let spot = |offset: f64| {
            let own = top.ends.iter().find(|p| (p.offset - offset).abs() <= SAME);
            own.copied().unwrap_or(Spot { offset, elevation: top.at(offset), point: None })
        };
        out.push(Span { ends: [spot(w[0]), spot(w[1])], edge: top.edge });
    }
    out
}

/// Stands every vertical face off: the upper of two points at one place
/// moves [`FACE`] towards the link it belongs to.
fn stand_faces_off(spans: &mut [Span]) {
    let spots: Vec<Spot> = spans.iter().flat_map(|s| s.ends).collect();
    let moved = |p: &Spot, other: f64| {
        let above = spots.iter().any(|q| (q.offset - p.offset).abs() <= SAME && p.elevation - q.elevation > SAME);
        (above && (other - p.offset).abs() > FACE).then(|| FACE.copysign(other - p.offset))
    };
    let mut by: Vec<(Spot, f64)> = Vec::new();
    for s in spans.iter() {
        for (p, other) in [(s.ends[0], s.ends[1]), (s.ends[1], s.ends[0])] {
            by.extend(moved(&p, other.offset).map(|d| (p, d)));
        }
    }
    for p in spans.iter_mut().flat_map(|s| &mut s.ends) {
        let same = |q: &Spot| (q.offset - p.offset).abs() <= SAME && (q.elevation - p.elevation).abs() <= SAME;
        if let Some((_, d)) = by.iter().find(|(q, _)| same(q)) {
            p.offset += d;
        }
    }
}

/// The stretches of the road the spans cover, in offset order, each its two
/// outer places.
fn stretches(spans: &[Span]) -> Vec<[Spot; 2]> {
    let mut wide: Vec<[Spot; 2]> = spans
        .iter()
        .map(|s| if s.ends[0].offset <= s.ends[1].offset { s.ends } else { [s.ends[1], s.ends[0]] })
        .filter(|[a, b]| b.offset - a.offset > SAME)
        .collect();
    wide.sort_by(|a, b| a[0].offset.total_cmp(&b[0].offset));
    let mut out: Vec<[Spot; 2]> = Vec::new();
    for s in wide {
        match out.last_mut() {
            Some(last) if s[0].offset <= last[1].offset + 2.0 * FACE + SAME => {
                if s[1].offset > last[1].offset {
                    last[1] = s[1];
                }
            }
            _ => out.push(s),
        }
    }
    out
}

/// What a corridor's surface is triangulated from.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Parts {
    points: Vec<Vector3>,
    /// Edges across the road, then along it.
    lines: Vec<Vec<Vector3>>,
    /// The road from section to section, in plan: what is drawn.
    cover: Vec<[Vector3; 4]>,
    /// The corridor's boundaries and what the user did to the surface.
    edits: Vec<TinDefinition>,
    longest: f64,
}

/// A section with its places along the road by assembly point and its
/// stretches.
type Before<'a> = (&'a Section, HashMap<(usize, usize), Vector3>, Vec<[Vector3; 2]>);

/// Collects `surface` of the corridor `definition` from its regions' sections.
pub(super) fn parts<'a>(regions: impl Iterator<Item = (&'a Baseline, &'a [Section])>, surface: &CorridorSurfaceDefinition, definition: &CorridorDefinition, edits: Vec<TinDefinition>) -> Parts {
    let mut out = Parts { longest: definition.maximum_triangle_side, ..Parts::default() };
    let mut along: Vec<Vec<Vector3>> = Vec::new();
    for (line, sections) in regions {
        let mut before: Option<Before> = None;
        for section in sections {
            let mut found = spans(section, surface);
            if matches!(surface.overhang_correction, 1 | 2) {
                found = uncovered(found, surface.overhang_correction == 1);
            }
            stand_faces_off(&mut found);
            let place = |p: &Spot| line.world(section.station, p.offset, p.elevation).map(|[x, y, z]| Vector3::new(x, y, z));
            let mut here = HashMap::new();
            for s in &found {
                let (Some(a), Some(b)) = (place(&s.ends[0]), place(&s.ends[1])) else { continue };
                if s.edge {
                    out.lines.push(vec![a, b]);
                } else {
                    out.points.extend([a, b]);
                }
                for (p, at) in s.ends.iter().zip([a, b]) {
                    here.extend(p.point.map(|k| (k, at)));
                }
            }
            let wide: Vec<[Vector3; 2]> = stretches(&found).iter().filter_map(|[a, b]| Some([place(a)?, place(b)?])).collect();
            if let Some((last, places, stretch)) = &before {
                // In the order of the points, so a rebuild gives the same.
                for (key, at) in here.iter().collect::<BTreeMap<_, _>>() {
                    let same = |s: &Section| s.subassemblies.get(key.0).map(|p| (p.key, p.shape.points.len()));
                    if let Some(from) = places.get(key).filter(|_| same(last) == same(section)) {
                        along.push(vec![*from, *at]);
                    }
                }
                let pairs: Vec<([Vector3; 2], [Vector3; 2])> = if stretch.len() == wide.len() {
                    stretch.iter().copied().zip(wide.iter().copied()).collect()
                } else {
                    // One side has a gap the other has not: the road runs
                    // from the outer edges to the outer edges.
                    let outer = |s: &[[Vector3; 2]]| Some([s.first()?[0], s.last()?[1]]);
                    outer(stretch).zip(outer(&wide)).into_iter().collect()
                };
                for ([a, b], [c, d]) in pairs {
                    along.extend([vec![a, c], vec![b, d]]);
                    out.cover.push([a, b, d, c]);
                }
            }
            before = Some((section, here, wide));
        }
    }
    out.lines.append(&mut along);
    for b in definition.boundaries.iter().filter(|b| b.surface == surface.name && b.kind != EXTENTS && b.corners.len() > 2) {
        let kind = match b.kind & 0xF {
            2 | 4 => TinBoundaryType::Outer,
            _ => TinBoundaryType::Hide,
        };
        let mut ring: Vec<Vector3> = b.corners.iter().copied().map(super::civil::engine_point).collect();
        ring.push(ring[0]);
        let lines = TinLines { polylines: vec![ring], ..TinLines::default() };
        out.edits.push(TinOperation::Boundary { boundary_type: kind, non_destructive: true, lines }.into());
    }
    out.edits.extend(edits);
    out
}

fn inside(ring: &[Vector3; 4], x: f64, y: f64) -> bool {
    let mut odd = false;
    for i in 0..4 {
        let (a, b) = (ring[i], ring[(i + 1) % 4]);
        if (a.y > y) != (b.y > y) && x < a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y) {
            odd = !odd;
        }
    }
    odd
}

impl Parts {
    pub fn is_empty(&self) -> bool {
        self.cover.is_empty()
    }

    /// Triangulates the surface.
    pub fn build(&self) -> Option<Tin> {
        let mut steps: Vec<TinDefinition> = Vec::new();
        if !self.points.is_empty() {
            steps.push(TinOperation::DrawingObjects { object_type: 0, maintain_edges: false, points: self.points.clone() }.into());
        }
        steps.push(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines { polylines: self.lines.clone(), ..TinLines::default() }).into());
        steps.extend(self.edits.iter().cloned());
        let (mesh, hidden) = ocs_tin::build::build_with(&steps, TinCrossingElevation::UseNone)?;
        // The cover's quads by their extent along x, so a triangle looks at
        // those near it only.
        let mut cover: Vec<(f64, f64, &[Vector3; 4])> = self
            .cover
            .iter()
            .map(|q| (q.iter().map(|p| p.x).fold(f64::MAX, f64::min), q.iter().map(|p| p.x).fold(f64::MIN, f64::max), q))
            .collect();
        cover.sort_by(|a, b| a.0.total_cmp(&b.0));
        let widest = cover.iter().map(|q| q.1 - q.0).fold(0.0, f64::max);
        let drawn = mesh
            .triangles
            .iter()
            .zip(&hidden)
            .map(|(t, hidden)| {
                let [a, b, c] = t.map(|i| mesh.vertices[i]);
                let (x, y) = ((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0);
                let long = |p: Vector3, q: Vector3| self.longest > 0.0 && (p.x - q.x).hypot(p.y - q.y) > self.longest;
                if *hidden || long(a, b) || long(b, c) || long(c, a) {
                    return false;
                }
                let from = cover.partition_point(|q| q.0 < x - widest);
                cover[from..].iter().take_while(|q| q.0 <= x).any(|q| q.1 >= x && inside(q.2, x, y))
            })
            .collect();
        Some(Tin { vertices: mesh.vertices, triangles: mesh.triangles, drawn })
    }
}

/// A step of the surface's own definition as the surface engine takes it;
/// `None` when the engine does not carry it out.
pub(super) fn edit(step: &c3d::TinDefinition) -> Option<TinDefinition> {
    let found = super::civil::engine_definition(step);
    (!matches!(found.operation, TinOperation::Other | TinOperation::PasteSurface)).then_some(found)
}

/// A surface a corridor's rebuild makes, triangulated when first asked for.
#[derive(Debug)]
pub(super) struct Built {
    /// The surface in the drawing, 0 while only the corridor defines it.
    pub handle: u64,
    pub name: String,
    parts: Parts,
    tin: OnceLock<Option<Arc<TinSurface>>>,
}

impl Built {
    pub fn new(handle: u64, name: String, parts: Parts) -> Self {
        Built { handle, name, parts, tin: OnceLock::new() }
    }

    pub fn tin(&self) -> Option<Arc<TinSurface>> {
        self.tin.get_or_init(|| (!self.parts.is_empty()).then(|| self.parts.build()).flatten().map(|t| Arc::new(as_stored(&t)))).clone()
    }
}

/// A triangulation as a surface record holds it.
fn as_stored(tin: &Tin) -> TinSurface {
    // The four bounding corners come first.
    const CORNERS: usize = 4;
    let mut one = vec![-1; tin.vertices.len()];
    let mut across: HashMap<(usize, usize), i32> = HashMap::new();
    for (n, t) in tin.triangles.iter().enumerate() {
        for i in 0..3 {
            one[t[i]] = n as i32;
            across.insert((t[i], t[(i + 1) % 3]), n as i32);
        }
    }
    let vertices = tin.vertices.iter().zip(one).enumerate();
    let vertices = vertices.map(|(i, (p, triangle))| c3d::TinVertex { position: super::civil::drawing_point(*p), flags: if i < CORNERS { 0x40 } else { 0x80 }, triangle });
    let triangles = tin.triangles.iter().zip(&tin.drawn).map(|(t, drawn)| c3d::TinTriangle {
        vertices: t.map(|v| v as u32),
        neighbors: [0, 1, 2].map(|i| across.get(&(t[(i + 1) % 3], t[i])).copied().unwrap_or(-1)),
        flags: i32::from(!drawn),
    });
    TinSurface { vertices: vertices.collect(), triangles: triangles.collect(), corners: [0, 1, 2, 3] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocs_corridor::{Link, Path, PathPiece, PieceKind, Point, Profile, Pvi, Shape, Subassembly};

    fn line() -> Baseline {
        let piece = PathPiece { kind: PieceKind::Line, curvature: 0.0, points: vec![[0.0, 0.0], [100.0, 0.0]], length: 100.0 };
        let pvi = |station| Pvi { station, elevation: 10.0, curve: 0.0 };
        Baseline { path: Path::new(0.0, vec![piece]).unwrap(), profile: Profile::new(vec![pvi(0.0), pvi(100.0)]).unwrap(), regions: vec![] }
    }

    /// Sections every 10 of one subassembly with these points and links.
    fn sections(points: &[(f64, f64)], links: &[(usize, usize, &str)]) -> Vec<Section> {
        let shape = Shape {
            points: points.iter().map(|p| Point { offset: p.0, elevation: p.1, codes: vec![] }).collect(),
            links: links.iter().map(|l| Link { members: vec![l.0, l.1], codes: vec![l.2.into()] }).collect(),
            areas: vec![],
        };
        (0..=10).map(|s| Section { station: f64::from(s) * 10.0, subassemblies: vec![Subassembly { key: 1, shape: shape.clone() }] }).collect()
    }

    fn definition(code: &str, correction: i32) -> CorridorDefinition {
        let surface = CorridorSurfaceDefinition { name: "S".into(), build: true, link_codes: vec![(code.into(), true)], feature_line_codes: vec![], overhang_correction: correction, surface: 0, style: 0, render_material: 0 };
        CorridorDefinition { surfaces: vec![surface], ..CorridorDefinition::default() }
    }

    fn made(sections: &[Section], d: &CorridorDefinition) -> Tin {
        let line = line();
        parts(std::iter::once((&line, sections)), &d.surfaces[0], d, vec![]).build().unwrap()
    }

    #[test]
    fn a_gap_in_the_road_is_not_filled() {
        let s = sections(&[(0.0, 0.0), (4.0, 0.0), (6.0, 1.0), (9.0, 1.0)], &[(0, 1, "Top"), (1, 2, "Other"), (2, 3, "Top")]);
        let at = made(&s, &definition("Top", 1)).elevations();
        assert_eq!(at.at(55.0, -2.0), Some(10.0));
        assert_eq!(at.at(55.0, -5.0), None);
        assert_eq!(at.at(55.0, -7.0), Some(11.0));
    }

    #[test]
    fn a_vertical_face_stands_off_on_its_own_side() {
        let s = sections(&[(0.0, 0.0), (4.0, 0.0), (4.0, -1.0), (8.0, -1.0)], &[(0, 1, "Top"), (1, 2, "Top"), (2, 3, "Top")]);
        let tin = made(&s, &definition("Top", 1));
        assert_eq!(tin.vertices.len(), 4 + 11 * 4, "both ends of the face");
        assert!(tin.vertices.iter().any(|v| (v.y + 4.0 - FACE).abs() < 1e-9 && v.z == 10.0));
        let at = tin.elevations();
        assert_eq!((at.at(55.0, -3.9), at.at(55.0, -4.1)), (Some(10.0), Some(9.0)));
    }

    #[test]
    fn links_over_one_another_keep_the_upper_or_the_lower() {
        // Two links that cross half way.
        let s = sections(&[(0.0, 0.0), (8.0, 2.0), (0.0, 2.0), (8.0, 0.0)], &[(0, 1, "Datum"), (2, 3, "Datum")]);
        let level = |correction, offset: f64| made(&s, &definition("Datum", correction)).elevations().at(55.0, -offset).unwrap();
        assert!((level(1, 2.0) - 11.5).abs() < 1e-9 && (level(1, 6.0) - 11.5).abs() < 1e-9);
        assert!((level(2, 2.0) - 10.5).abs() < 1e-9 && (level(2, 6.0) - 10.5).abs() < 1e-9);
    }

    #[test]
    fn a_polygon_limits_the_surface() {
        let s = sections(&[(0.0, 0.0), (8.0, 0.0)], &[(0, 1, "Top")]);
        let mut d = definition("Top", 0);
        let corner = |x, y| document::types::Vector3::new(x, y, 0.0);
        let ring = vec![corner(20.0, 5.0), corner(60.0, 5.0), corner(60.0, -20.0), corner(20.0, -20.0)];
        d.boundaries.push(CorridorBoundary { surface: "S".into(), name: String::new(), description: String::new(), kind: POLYGON | 2, corners: ring, components: 0 });
        assert!(!unfollowed(&d.surfaces[0], &d.boundaries));
        let at = made(&s, &d).elevations();
        assert_eq!((at.at(15.0, -4.0), at.at(40.0, -4.0)), (None, Some(10.0)));
        d.boundaries[0].kind = 2;
        assert!(unfollowed(&d.surfaces[0], &d.boundaries), "along feature lines");
    }

    #[test]
    fn names_are_read_in_the_order_of_the_texts() {
        let mut found = definition("", 1);
        found.surfaces[0].name.clear();
        found.surfaces.push(found.surfaces[0].clone());
        let extents = CorridorBoundary { surface: String::new(), name: String::new(), description: String::new(), kind: EXTENTS, corners: vec![], components: 0 };
        found.boundaries = vec![extents.clone(), extents];
        let texts = ["A", "Top", "B", "Datum", "A", "Extents", "", "B", "Extents", "all"].map(String::from);
        let (surfaces, boundaries) = named(&texts, &found).unwrap();
        assert_eq!(surfaces.iter().map(|s| (s.name.as_str(), s.link_codes[0].0.as_str())).collect::<Vec<_>>(), [("A", "Top"), ("B", "Datum")]);
        assert_eq!(boundaries.iter().map(|b| (b.surface.as_str(), b.description.as_str())).collect::<Vec<_>>(), [("A", ""), ("B", "all")]);
        assert!(named(&texts[..7], &found).is_none());
    }
}
