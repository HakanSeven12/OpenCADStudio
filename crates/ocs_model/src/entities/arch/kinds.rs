//! What slabs, roofs, railings, curtain walls, grids, spaces, members and
//! mass elements draw: a body built from the record, and in plan the same
//! edges seen from above.

use super::body::Body;
use super::stairs::Steps;
use super::{object_record, ring_points, sections, Frame, Line};
use crate::entities::proxy_graphics::{ProxyStyle, ProxyText};
use document::classes::aec::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use document::types::Handle;
use document::Document;
use glam::{DVec2, DVec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The kinds with a body, besides those that stand in `body`.
pub(super) fn is_solid(class: &str) -> bool {
    matches!(
        class,
        "AEC_WINDOW_ASSEMBLY"
            | "AEC_CURTAIN_WALL_LAYOUT"
            | "AEC_CURTAIN_WALL_UNIT"
            | "AEC_RAILING"
            | "AEC_SLAB"
            | "AEC_ROOFSLAB"
            | "AEC_ROOF"
            | "AEC_SPACE"
            | "AECS_MEMBER"
            | "AEC_MASS_ELEM"
    )
}

/// Every kind this module draws.
pub(super) fn is_known(class: &str) -> bool {
    is_solid(class)
        || matches!(
            class,
            "AEC_ZONE" | "AEC_COLUMN_GRID" | "AEC_CEILING_GRID" | "AEC_BDG_SECTIONLINE" | "AEC_BDG_ELEVLINE" | "AEC_2D_SECTION"
        )
}

/// What an object shows in plan.
pub(super) fn plan(data: &ToolsetEntity, document: &Document) -> Option<(Vec<Line>, Vec<ProxyText>)> {
    let class = data.dxf_name.as_str();
    if class == "AEC_STAIR" {
        return Some((stair_plan(&Steps::read(data)?), Vec::new()));
    }
    let record = data.native_record().ok()?;
    let record = record.body()?;
    let frame = Frame::read(record)?;
    let mut texts = Vec::new();
    let mut label = |at: [f64; 3], text: &str| {
        if !text.is_empty() {
            texts.push(ProxyText {
                position: at,
                height: 0.2 / crate::entities::civil::metres_per_unit(document),
                rotation: frame.x.y.atan2(frame.x.x),
                width_factor: 1.0,
                oblique: 0.0,
                text: text.to_string(),
                font: String::new(),
                typeface: None,
                style: ProxyStyle::default(),
                align: [0.5, 0.5],
            });
        }
    };
    let lines = match class {
        "AEC_COLUMN_GRID" | "AEC_CEILING_GRID" => grid_lines(&frame, record.object("grid")?)?,
        "AEC_BDG_SECTIONLINE" | "AEC_BDG_ELEVLINE" => sections::line_plan(&frame, record)?,
        "AEC_2D_SECTION" => sections::picture(&frame, record)?.into_iter().map(|(_, line)| line).collect(),
        "AEC_ZONE" => {
            label(frame.origin.to_array(), record.text("zone_name").unwrap_or_default());
            let middle = |zoned: &AecRecord| space_middle(document, zoned.reference("target")?);
            record.items("spaces").filter_map(middle).map(|at| vec![frame.origin.to_array(), at]).collect()
        }
        _ => {
            if class == "AEC_SPACE" {
                let ring = outline(record.object("profile")?)?;
                label(frame.at(middle(&ring)), record.text("space_name").unwrap_or_default());
            }
            from_above(body(class, record, document)?.edges, frame.origin.z)
        }
    };
    Some((lines, texts))
}

/// The edges of a body on the ground, each once.
fn from_above(edges: Vec<[DVec3; 2]>, ground: f64) -> Vec<Line> {
    let mut seen = rustc_hash::FxHashSet::default();
    let key = |p: DVec3| [p.x, p.y].map(|v| (v * 1e6).round() as i64);
    edges
        .into_iter()
        .filter(|[a, b]| {
            let (a, b) = (key(*a), key(*b));
            a != b && seen.insert((a.min(b), a.max(b)))
        })
        .map(|edge| edge.map(|p| [p.x, p.y, ground]).to_vec())
        .collect()
}

/// The body of an object of the kinds `is_solid` names.
pub(super) fn body(class: &str, record: &AecRecord, document: &Document) -> Option<Body> {
    let frame = Frame::read(record)?;
    let size = |name: &str| record.real(name);
    let mut body = Body::default();
    match class {
        "AEC_WINDOW_ASSEMBLY" | "AEC_CURTAIN_WALL_UNIT" => {
            glazing(&mut body, &frame, record, document, DVec2::new(size("width")?, size("height")?))?;
        }
        "AEC_CURTAIN_WALL_LAYOUT" => {
            let base = record.object("base_line")?;
            let (start, along) = (pair(base, "start")?, pair(base, "along")?);
            let way = (frame.x * along.x + frame.y * along.y).try_normalize()?;
            let frame = Frame { origin: DVec3::from(frame.at(start)), x: way, y: frame.z.cross(way), z: frame.z };
            glazing(&mut body, &frame, record, document, DVec2::new(along.length(), size("height")?))?;
        }
        "AEC_RAILING" => railing(&mut body, &frame, record, document)?,
        "AEC_SLAB" | "AEC_ROOFSLAB" => {
            let rings = rings(record.object("face")?.object("profile")?)?;
            let foot = frame.z * size("vertical_offset").unwrap_or(0.0);
            let rings: Vec<_> = rings.iter().map(|ring| lifted(&frame, ring, foot)).collect();
            body.extrude(&rings, -frame.z * size("thickness")?);
        }
        "AEC_ROOF" => roof(&mut body, &frame, record.object("solid")?)?,
        "AEC_SPACE" => {
            let rings = rings(record.object("profile")?)?;
            let rings: Vec<_> = rings.iter().map(|ring| lifted(&frame, ring, DVec3::ZERO)).collect();
            let height = size("height")?;
            body.extrude(&rings, frame.z * height);
            // A space is air: of its faces only the floor shows.
            body.triangles.retain(|face| face.iter().all(|p| frame.local(*p).z.abs() < 1e-6 * height));
        }
        "AECS_MEMBER" => {
            let (mut section, path) = (member_section(record, document)?, ring_points(record.object("path")?)?);
            justify(&mut section, record.integer("justification")?);
            for run in path.windows(2) {
                let along = run[1] - run[0];
                let (way, side) = (frame.x * along.x + frame.y * along.y, along.normalize_or_zero().perp());
                let side = frame.x * side.x + frame.y * side.y;
                let start = DVec3::from(frame.at(run[0]));
                let ring = section.iter().map(|p| start + side * p.x + frame.z * p.y).collect();
                body.extrude(&[ring], way);
            }
        }
        "AEC_MASS_ELEM" => mass(&mut body, &frame, record, document)?,
        _ => return None,
    }
    Some(body)
}

fn pair(record: &AecRecord, name: &str) -> Option<DVec2> {
    match record.get(name)? {
        AecValue::Pair(p) => Some(DVec2::new(p.x, p.y)),
        _ => None,
    }
}

/// The corners of a closed ring, the first not repeated.
fn corners(ring: &AecRecord) -> Option<Vec<DVec2>> {
    let mut points = ring_points(ring)?;
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    (points.len() > 2).then_some(points)
}

fn rings(profile: &AecRecord) -> Option<Vec<Vec<DVec2>>> {
    profile.items("rings").map(corners).collect::<Option<Vec<_>>>().filter(|rings| !rings.is_empty())
}

fn outline(profile: &AecRecord) -> Option<Vec<DVec2>> {
    rings(profile)?.into_iter().next()
}

fn lifted(frame: &Frame, ring: &[DVec2], by: DVec3) -> Vec<DVec3> {
    ring.iter().map(|p| DVec3::from(frame.at(*p)) + by).collect()
}

fn middle(ring: &[DVec2]) -> DVec2 {
    ring.iter().sum::<DVec2>() / ring.len().max(1) as f64
}

fn space_middle(document: &Document, space: Handle) -> Option<[f64; 3]> {
    let record = super::arch_entity(document, space).filter(|data| data.dxf_name == "AEC_SPACE")?.native_record().ok()?;
    let record = record.body()?;
    Some(Frame::read(record)?.at(middle(&outline(record.object("profile")?)?)))
}

/// An upright box: along X, along Y and up.
fn upright(body: &mut Body, frame: &Frame, x: [f64; 2], y: [f64; 2], z: [f64; 2]) {
    if x[1] > x[0] && y[1] > y[0] && z[1] > z[0] {
        let side = |y: f64| [DVec2::new(x[0], y), DVec2::new(x[1], y)];
        body.prism(frame, &side(y[0]), &side(y[1]), z);
    }
}

/// The steps from above, with the line people walk and an arrow at its end.
fn stair_plan(stair: &Steps) -> Vec<Line> {
    let ring = |step: &Vec<DVec2>| stair.frame.line(step.iter().chain(step.first()).copied());
    let mut lines: Vec<Line> = stair.steps.iter().map(ring).collect();
    let walk: Vec<DVec2> = stair.risers().map(|[a, b]| (a + b) / 2.0).collect();
    if let [.., before, end] = walk[..] {
        let back = (before - end).normalize_or_zero() * stair.tread;
        let wing = |angle: f64| end + DVec2::from_angle(angle).rotate(back);
        lines.push(stair.frame.line([wing(0.35), end, wing(-0.35)]));
        lines.push(stair.frame.line(walk));
    }
    lines
}

// ── Grids ───────────────────────────────────────────────────────────────────

fn grid_lines(frame: &Frame, grid: &AecRecord) -> Option<Vec<Line>> {
    if grid.class_name == "AecGeCustomGrid" {
        let mut segments = Vec::new();
        within(grid, "AecGeCustomGridSegment", &mut segments);
        // ponytail: an arc shows as its stored picture; draw it once a grid
        // with one is at hand.
        let line = |segment: &AecRecord| {
            let curve = segment.object("curve")?;
            let straight = !curve.fields.iter().any(|field| matches!(field.value, AecValue::Real(_)));
            let (start, along) = (pair(curve, "start")?, pair(curve, "along")?);
            straight.then(|| frame.line([start, start + along]))
        };
        return segments.into_iter().map(line).collect();
    }
    let nodes: Vec<&AecRecord> = grid
        .fields
        .iter()
        .filter_map(|field| held(&field.value))
        .flat_map(listed)
        .filter(|node| node.class_name == "AecLayoutGrid2dNode")
        .collect();
    let axis = |size: &str, bay: &str, name: &str| {
        let (size, bay) = (grid.real(size)?, grid.real(bay)?);
        let mut at: Vec<f64> = nodes.iter().filter_map(|node| node.real(name)).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() <= 1e-9 * size);
        if at.is_empty() {
            let count = if bay > 0.0 { (size / bay + 1e-6).floor().min(10_000.0) } else { 0.0 };
            at = (0..=count as usize).map(|k| k as f64 * bay).collect();
        }
        Some((size, at))
    };
    let (width, x) = axis("x_size", "x_bay", "at")?;
    let (depth, y) = axis("y_size", "y_bay", "at_y")?;
    let across = x.iter().map(|x| frame.line([DVec2::new(*x, 0.0), DVec2::new(*x, depth)]));
    let along = y.iter().map(|y| frame.line([DVec2::new(0.0, *y), DVec2::new(width, *y)]));
    Some(across.chain(along).collect())
}

fn listed(list: &AecRecord) -> impl Iterator<Item = &AecRecord> {
    list.all("item").filter_map(held)
}

fn held(value: &AecValue) -> Option<&AecRecord> {
    match value {
        AecValue::Object(inner) | AecValue::Optional(Some(inner)) => Some(inner),
        _ => None,
    }
}

/// Every record of the class `class` in `record`, at any depth.
fn within<'a>(record: &'a AecRecord, class: &str, found: &mut Vec<&'a AecRecord>) {
    for inner in record.fields.iter().filter_map(|field| held(&field.value)) {
        if inner.class_name.starts_with(class) {
            found.push(inner);
        }
        within(inner, class, found);
    }
}

/// A framed grid of glass, `size` long and high: the frame around it, a
/// mullion at every line its style divides it by, and the panes between.
// ponytail: a grid nested in the cells of another draws over all of them;
// give each cell its own once a style needs it.
fn glazing(body: &mut Body, frame: &Frame, record: &AecRecord, document: &Document, size: DVec2) -> Option<()> {
    let style = object_record(document, record.reference("style")?)?;
    let (mut bars, mut divisions) = (Vec::new(), Vec::new());
    within(&style, "AecGeNestedGridEdgeDef", &mut bars);
    within(&style, "AecGeNestedGridDivision", &mut divisions);
    let bar = |k: usize| {
        let bar = bars.get(k).or(bars.first())?;
        Some(DVec2::new(bar.real("width")?, bar.real("depth")?))
    };
    let (edge, mullion) = (bar(0)?, bar(1)?);
    let mut lines = [Vec::new(), Vec::new()];
    for division in divisions {
        // 0 divides the height, 1 the length.
        let (place, size) = if division.integer("orientation") == Some(0) { (1, size.y) } else { (0, size.x) };
        let Some(lines) = lines.get_mut(place) else { continue };
        let offset = |name| division.real(name).unwrap_or(0.0);
        let (from, to) = (offset("start_offset"), size - offset("end_offset"));
        if let Some(cell) = division.real("cell").filter(|cell| *cell > 0.0) {
            let count = ((to - from) / cell).ceil().min(10_000.0) as usize;
            lines.extend((1..count).map(|k| from + cell * k as f64));
        } else if let Some(cells) = division.integer("cells").filter(|cells| *cells > 1) {
            lines.extend((1..cells).map(|k| from + (to - from) * f64::from(k) / f64::from(cells)));
        } else {
            let mut edges = Vec::new();
            within(division, "AecGeNestedGridDivisionManualEdgeDef", &mut edges);
            const FROM_END: i32 = 2;
            lines.extend(edges.iter().filter_map(|edge| {
                let offset = edge.real("offset")?;
                Some(if edge.integer("from") == Some(FROM_END) { size - offset } else { offset })
            }));
        }
    }
    for (lines, size) in lines.iter_mut().zip([size.x, size.y]) {
        lines.retain(|at| *at > edge.x && *at < size - edge.x);
        lines.sort_by(f64::total_cmp);
        lines.dedup_by(|a, b| (*a - *b).abs() <= 1e-9 * size);
    }
    let deep = |depth: f64| [-depth / 2.0, depth / 2.0];
    let (x, z) = ([edge.x, size.x - edge.x], [edge.x, size.y - edge.x]);
    for side in [[0.0, edge.x], [x[1], size.x]] {
        upright(body, frame, side, deep(edge.y), [0.0, size.y]);
    }
    for side in [[0.0, edge.x], [z[1], size.y]] {
        upright(body, frame, x, deep(edge.y), side);
    }
    let bar = |at: f64| [at - mullion.x / 2.0, at + mullion.x / 2.0];
    for at in &lines[0] {
        upright(body, frame, bar(*at), deep(mullion.y), z);
    }
    for at in &lines[1] {
        upright(body, frame, x, deep(mullion.y), bar(*at));
    }
    // One pane behind all the mullions.
    upright(body, frame, x, deep(mullion.y / 5.0), z);
    Some(())
}

// ── Railings ────────────────────────────────────────────────────────────────

fn railing(body: &mut Body, frame: &Frame, record: &AecRecord, document: &Document) -> Option<()> {
    let metre = 1.0 / crate::entities::civil::metres_per_unit(document);
    let path = record.object("path")?;
    let base = path.real("base").unwrap_or(0.0);
    let path = ring_points(path.object("line")?)?;
    let height = |name: &str| record.real(name).filter(|height| *height > 0.0).map(|height| base + height);
    let top = height("guardrail_height").into_iter().chain(height("handrail_height")).fold(0.0, f64::max);
    let run = |body: &mut Body, width: f64, z: [f64; 2]| {
        for side in path.windows(2) {
            let Some(along) = (side[1] - side[0]).try_normalize() else { continue };
            let out = along.perp() * width / 2.0;
            body.prism(frame, &[side[0] - out, side[1] - out], &[side[0] + out, side[1] + out], z);
        }
    };
    for (name, size) in [("guardrail_height", 0.05), ("handrail_height", 0.035), ("bottom_rail_height", 0.025)] {
        if let Some(at) = height(name) {
            run(body, size * metre, [at - size * metre, at]);
        }
    }
    for (name, size) in [("post_spacing", 0.1), ("baluster_spacing", 0.02)] {
        let Some(spacing) = record.real(name).filter(|spacing| *spacing > 0.0) else { continue };
        let half = size * metre / 2.0;
        for side in path.windows(2) {
            let Some(along) = (side[1] - side[0]).try_normalize() else { continue };
            let (length, across) = (side[0].distance(side[1]), along.perp() * half);
            let count = (length / spacing).ceil().clamp(1.0, 10_000.0);
            for k in 0..=count as usize {
                let (from, to) = [-half, half].map(|by| side[0] + along * (length * k as f64 / count + by)).into();
                body.prism(frame, &[from - across, to - across], &[from + across, to + across], [base, top]);
            }
        }
    }
    Some(())
}

// ── Roofs ───────────────────────────────────────────────────────────────────

fn roof(body: &mut Body, frame: &Frame, solid: &AecRecord) -> Option<()> {
    let profile = solid.object("profile")?;
    let mut walls = outline(profile)?;
    let mut edges: Vec<&AecRecord> = profile.items("rings").next()?.all("segment").filter_map(held).collect();
    // ponytail: an edge with two slopes, one over the other, shows as its
    // stored picture.
    if edges.len() != walls.len() || edges.iter().any(|edge| edge.all("face_slope").count() != 1) {
        return None;
    }
    if super::shape::area(&walls) < 0.0 {
        walls.reverse();
        edges.reverse();
        edges.rotate_left(1);
    }
    let overhang = edges[0].real("overhang")?;
    if edges.iter().any(|edge| edge.real("overhang") != Some(overhang)) {
        return None;
    }
    let slopes: Vec<f64> = edges.iter().map(|edge| edge.real("face_slope")).collect::<Option<_>>()?;
    if slopes.iter().any(|slope| !(0.0..=FRAC_PI_2 + 1e-9).contains(slope)) {
        return None;
    }
    let eaves = widened(&walls, overhang)?;
    let heights = edges.iter().zip(&slopes).map(|(edge, slope)| {
        let plate = edge.real("face_height").unwrap_or(0.0) + edge.real("base_height").unwrap_or(0.0);
        (*slope < FRAC_PI_2 - 1e-6).then(|| (plate - overhang * slope.tan(), slope.tan()))
    });
    let sides = Sides::new(&eaves, heights)?;
    let thickness = match solid.object("solution") {
        Some(solution) => solution.all("depth").filter_map(|depth| match depth {
            AecValue::Real(depth) => Some(*depth),
            _ => None,
        }).fold(0.0, f64::max),
        None => solid.real("thickness")?,
    };
    let near = 1e-9 * eaves[0].distance(eaves[1]).max(1.0);
    for (side, slope) in slopes.iter().enumerate() {
        let Some(height) = sides.heights[side] else { continue };
        let down = frame.z * (thickness / slope.cos());
        let mut faces = Body::default();
        let pieces = sides.face(side, &eaves);
        for piece in &pieces {
            let top: Vec<DVec3> = piece.iter().map(|p| DVec3::from(frame.at(*p)) + frame.z * height.at(*p)).collect();
            let foot = top.iter().map(|p| *p - down).collect();
            faces.loft(&[foot], &[top]);
        }
        // Where two pieces of one face meet there is no edge.
        faces.edges.clear();
        for edge in outer_edges(&pieces) {
            let [a, b] = edge.map(|p| DVec3::from(frame.at(p)) + frame.z * height.at(p));
            faces.edges.push([a, b]);
            // The rim: along its own eaves and along the gables.
            let rim = |line: usize| edge.iter().all(|p| sides.distance(line, *p).abs() < near);
            if (0..eaves.len()).any(|line| (line == side || sides.heights[line].is_none()) && rim(line)) {
                faces.edges.extend([[a - down, b - down], [a, a - down]]);
            }
        }
        body.add(faces);
    }
    Some(())
}

/// `ring`, which runs anticlockwise, moved out by `by`.
fn widened(ring: &[DVec2], by: f64) -> Option<Vec<DVec2>> {
    let n = ring.len();
    let way = |i: usize| (ring[(i + 1) % n] - ring[i % n]).try_normalize();
    (0..n)
        .map(|i| {
            let (out, next) = (-way(i + n - 1)?.perp(), -way(i)?.perp());
            Some(ring[i] + (out + next) * (by / (1.0 + out.dot(next)).max(1e-3)))
        })
        .collect()
}

/// The sides of an outline that runs anticlockwise, each the foot of a face
/// that rises inwards.
struct Sides {
    /// A point of each side and the way in from it.
    lines: Vec<(DVec2, DVec2)>,
    /// Whether the outline turns left at the start of each side.
    convex: Vec<bool>,
    /// How high the face of each side is over the plan, `None` for a gable,
    /// which has none.
    heights: Vec<Option<Affine>>,
}

type Piece = Vec<DVec2>;

impl Sides {
    /// `heights` has the height of each face at its line and its rise, `None`
    /// for a gable. A gable next to a corner that turns in is not covered.
    fn new(ring: &[DVec2], heights: impl Iterator<Item = Option<(f64, f64)>>) -> Option<Self> {
        let n = ring.len();
        let lines: Vec<_> = (0..n)
            .map(|i| Some((ring[i], (ring[(i + 1) % n] - ring[i]).try_normalize()?.perp())))
            .collect::<Option<_>>()?;
        let convex: Vec<_> = (0..n).map(|i| lines[(i + n - 1) % n].1.perp_dot(lines[i].1) >= 0.0).collect();
        let heights: Vec<_> = heights
            .zip(&lines)
            .map(|(height, line)| {
                let (foot, rise) = height?;
                let Affine(way, at) = Affine::of(*line);
                Some(Affine(way * rise, at * rise + foot))
            })
            .collect();
        let covered = (0..n).all(|i| heights[i].is_some() || (convex[i] && convex[(i + 1) % n]));
        covered.then_some(Self { lines, convex, heights })
    }

    fn distance(&self, side: usize, p: DVec2) -> f64 {
        let (from, into) = self.lines[side];
        (p - from).dot(into)
    }

    /// What is not negative where the face of `side` may reach: inside its
    /// line, and on its own side of the hips and valleys at its two ends.
    fn reach(&self, side: usize) -> [Affine; 3] {
        let n = self.lines.len();
        let (before, after) = ((side + n - 1) % n, (side + 1) % n);
        let end = |other: usize, convex: bool| {
            let gap = match (self.heights[other], self.heights[side]) {
                (Some(other), Some(side)) => other.minus(side),
                // A face runs on to the line of a gable.
                _ => return Affine::of(self.lines[other]),
            };
            if convex { gap } else { gap.opposite() }
        };
        [Affine::of(self.lines[side]), end(before, self.convex[side]), end(after, self.convex[after])]
    }

    /// The part of the outline the face of `side` covers, in convex pieces:
    /// where it is the lowest of the faces that reach there.
    // ponytail: a hip or valley goes on past where it meets another, which
    // only outlines with narrow crooked arms can show; trace the events of a
    // straight skeleton if one turns up.
    fn face(&self, side: usize, ring: &[DVec2]) -> Vec<Piece> {
        let flat = [ring.iter().map(|p| [p.x, p.y, 0.0]).collect()];
        let corners = ocs_geom::space::polygon::triangulate_rings(&flat, ocs_geom::geom2d::Tolerance::default());
        let mut pieces: Vec<Piece> = corners
            .as_chunks::<3>()
            .0
            .iter()
            .map(|corners| corners.iter().map(|p| DVec2::new(p[0], p[1])).collect::<Piece>())
            .filter_map(|piece| self.reach(side).iter().try_fold(piece, |piece, keep| cut(&piece, keep)))
            .collect();
        let Some(own) = self.heights[side] else { return pieces };
        for other in (0..self.lines.len()).filter(|other| *other != side) {
            let Some(height) = self.heights[other] else { continue };
            let lower = own.minus(height);
            if lower.0.length() < 1e-9 {
                continue;
            }
            let [_, before, after] = self.reach(other);
            let within = [lower, before, after];
            pieces = pieces
                .into_iter()
                .flat_map(|piece| {
                    let (mut left, mut rest) = (Vec::new(), Some(piece));
                    for bound in &within {
                        let Some(piece) = rest else { break };
                        left.extend(cut(&piece, &bound.opposite()));
                        rest = cut(&piece, bound);
                    }
                    left
                })
                .collect();
        }
        pieces
    }
}

/// `way · p + 1`: a distance that changes evenly over the plan.
#[derive(Clone, Copy)]
struct Affine(DVec2, f64);

impl Affine {
    fn of((from, into): (DVec2, DVec2)) -> Self {
        Self(into, -from.dot(into))
    }

    fn minus(self, other: Self) -> Self {
        Self(self.0 - other.0, self.1 - other.1)
    }

    fn opposite(self) -> Self {
        Self(-self.0, -self.1)
    }

    fn at(self, p: DVec2) -> f64 {
        self.0.dot(p) + self.1
    }
}

/// The part of a convex piece where `keep` is not negative, `None` when
/// nothing but a sliver of it is left.
fn cut(piece: &[DVec2], keep: &Affine) -> Option<Piece> {
    let size = piece.iter().map(|p| p.distance(piece[0])).fold(0.0, f64::max);
    let near = 1e-9 * size.max(f64::MIN_POSITIVE) * keep.0.length().max(1.0);
    let mut out = Piece::new();
    for (i, p) in piece.iter().enumerate() {
        let next = piece[(i + 1) % piece.len()];
        let (here, there) = (keep.at(*p), keep.at(next));
        if here >= -near {
            out.push(*p);
        }
        if (here > near && there < -near) || (here < -near && there > near) {
            out.push(*p + (next - *p) * (here / (here - there)));
        }
    }
    (out.len() > 2 && super::shape::area(&out).abs() > 1e-9 * size * size).then_some(out)
}

/// The sides of `pieces` that no other of them runs along.
fn outer_edges(pieces: &[Piece]) -> Vec<[DVec2; 2]> {
    let sides = |piece: &Piece| (0..piece.len()).map(|i| [piece[i], piece[(i + 1) % piece.len()]]).collect::<Vec<_>>();
    let all: Vec<_> = pieces.iter().enumerate().flat_map(|(k, piece)| sides(piece).into_iter().map(move |side| (k, side))).collect();
    let mut outer = Vec::new();
    for (k, [a, b]) in &all {
        let (along, length) = (*b - *a, a.distance(*b));
        if length <= 1e-9 {
            continue;
        }
        let share = |p: DVec2| (p - *a).dot(along) / (length * length);
        let off = |p: DVec2| (p - *a).perp_dot(along).abs() / length;
        let mut left: Vec<[f64; 2]> = vec![[0.0, 1.0]];
        for (_, [c, d]) in all.iter().filter(|(other, _)| other != k) {
            if off(*c).max(off(*d)) > 1e-6 * length.max(1.0) {
                continue;
            }
            let (from, to) = (share(*c).min(share(*d)), share(*c).max(share(*d)));
            left = left.into_iter().flat_map(|[x, y]| [[x, y.min(from)], [x.max(to), y]]).filter(|[x, y]| y - x > 1e-6).collect();
        }
        outer.extend(left.into_iter().map(|[x, y]| [*a + along * x, *a + along * y]));
    }
    outer
}

// ── Members ─────────────────────────────────────────────────────────────────

/// Moves `section` so that its path runs through the point number
/// `justification` of its box: from 1 at the top left to 9 at the bottom
/// right. Any other number leaves it where it is drawn.
fn justify(section: &mut [DVec2], justification: i32) {
    if !(1..=9).contains(&justification) {
        return;
    }
    let low = section.iter().copied().fold(DVec2::INFINITY, DVec2::min);
    let high = section.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max);
    let (column, row) = ((justification - 1) % 3, (justification - 1) / 3);
    let share = DVec2::new(f64::from(column), f64::from(2 - row)) / 2.0;
    let on = low + (high - low) * share;
    section.iter_mut().for_each(|p| *p -= on);
}

/// The outline a member has all along, from the shape its style names.
fn member_section(record: &AecRecord, document: &Document) -> Option<Vec<DVec2>> {
    let style = object_record(document, record.reference("style")?)?;
    let mut nodes = Vec::new();
    within(&style, "AecsMemberNodeComponent", &mut nodes);
    let shape = object_record(document, nodes.iter().find_map(|node| node.reference("shape").filter(|shape| !shape.is_null()))?)?;
    let mut rings = Vec::new();
    within(&shape, "AecGeRing", &mut rings);
    rings.into_iter().find_map(corners)
}

// ── Mass elements ───────────────────────────────────────────────────────────

/// Each form stands on the middle of its foot.
fn mass(body: &mut Body, frame: &Frame, record: &AecRecord, document: &Document) -> Option<()> {
    let size = |name: &str| record.real(name).filter(|size| *size > 0.0);
    let (half_width, half_depth) = (size("width").unwrap_or(0.0) / 2.0, size("depth").unwrap_or(0.0) / 2.0);
    let at = |x: f64, y: f64, z: f64| DVec3::from(frame.at(DVec2::new(x, y))) + frame.z * z;
    let foot = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| [x * half_width, y * half_depth]);
    // A front seen along the depth, carried to the back.
    let mut carried = |front: &[[f64; 2]], deep: f64| {
        body.extrude(&[front.iter().map(|[x, z]| at(*x, -deep, *z)).collect()], frame.y * deep * 2.0);
    };
    let circle = |radius: f64, from: f64, to: f64| {
        const SIDES: usize = 24;
        (0..=SIDES).map(move |k| DVec2::from_angle(from + (to - from) * k as f64 / SIDES as f64) * radius)
    };
    match record.class_name.strip_prefix("AecImpMassElem")? {
        "Box" => body.extrude(&[foot.map(|[x, y]| at(x, y, 0.0)).to_vec()], frame.z * size("height")?),
        "Extrusion" => {
            let defined = || object_record(document, record.reference("profile")?);
            let own = record.object("outline");
            let stored = if own.is_some() { None } else { Some(defined()?) };
            let mut found = Vec::new();
            within(own.or(stored.as_ref())?, "AecGeRing", &mut found);
            let rings: Option<Vec<_>> = found.into_iter().chain(own.filter(|ring| ring.class_name == "AecGeRing")).map(corners).collect();
            let rings = rings.filter(|rings| !rings.is_empty())?;
            // The profile fills the width and the depth.
            let low = rings.iter().flatten().copied().fold(DVec2::INFINITY, DVec2::min);
            let high = rings.iter().flatten().copied().fold(DVec2::NEG_INFINITY, DVec2::max);
            let fit = DVec2::new(size("width")?, size("depth")?) / (high - low);
            let foot = |p: &DVec2| (*p - (low + high) / 2.0) * fit;
            let rings: Vec<_> = rings.iter().map(|ring| ring.iter().map(foot).map(|p| at(p.x, p.y, 0.0)).collect()).collect();
            body.extrude(&rings, frame.z * size("height")?);
        }
        "RightTriangle" => {
            carried(&[[-half_width, 0.0], [half_width, 0.0], [-half_width, size("height")?]], half_depth);
        }
        "Isoc" => carried(&[[-half_width, 0.0], [half_width, 0.0], [0.0, size("height")?]], half_depth),
        "Gable" => {
            let (top, rise) = (size("height")?, record.real("rise").unwrap_or(0.0));
            let eaves = top - rise;
            let front = [[-half_width, 0.0], [half_width, 0.0], [half_width, eaves], [0.0, top], [-half_width, eaves]];
            carried(&front, half_depth);
        }
        "Arch" => {
            let (radius, top) = (size("radius")?.min(half_width), size("height")?);
            let mut front = vec![[-half_width, top], [-half_width, 0.0]];
            front.extend(circle(radius, PI, 0.0).map(|p| [p.x, p.y]));
            front.extend([[half_width, 0.0], [half_width, top]]);
            front.dedup();
            carried(&front, half_depth);
        }
        "BarrelVault" => {
            let front: Vec<_> = circle(size("radius")?, 0.0, PI).map(|p| [p.x, p.y]).collect();
            carried(&front, half_width);
        }
        "Cylinder" | "Doric" => {
            let mut ring: Vec<_> = circle(size("radius")?, 0.0, TAU).map(|p| at(p.x, p.y, 0.0)).collect();
            ring.pop();
            body.extrude(&[ring], frame.z * size("height")?);
        }
        "Pyramid" => pointed(body, &foot.map(|[x, y]| at(x, y, 0.0)), at(0.0, 0.0, size("height")?), true),
        "Cone" => {
            let mut ring: Vec<_> = circle(size("radius")?, 0.0, TAU).map(|p| at(p.x, p.y, 0.0)).collect();
            ring.pop();
            pointed(body, &ring, at(0.0, 0.0, size("height")?), false);
        }
        "Dome" => ball(body, &at, size("radius")?, 0.0),
        "Sphere" => ball(body, &at, size("radius")?, -PI / 2.0),
        _ => return None,
    }
    Some(())
}

/// The space under `top` over the ring `foot`.
fn pointed(body: &mut Body, foot: &[DVec3], top: DVec3, ridges: bool) {
    let n = foot.len();
    for (i, corner) in foot.iter().enumerate() {
        body.face(&[*corner, foot[(i + 1) % n], top], |k| k == 0 || (ridges && k == 1));
    }
    if !ridges {
        body.edges.extend([0, n / 4, n / 2, 3 * n / 4].map(|k| [foot[k], top]));
    }
    let under: Vec<DVec3> = foot.iter().rev().copied().collect();
    body.face(&under, |_| false);
}

/// A ball from the latitude `from` up to its top.
fn ball(body: &mut Body, at: &impl Fn(f64, f64, f64) -> DVec3, radius: f64, from: f64) {
    const ROUND: usize = 24;
    const UP: usize = 8;
    let point = |i: usize, k: usize| {
        let (sin, cos) = (from + (PI / 2.0 - from) * k as f64 / UP as f64).sin_cos();
        let out = DVec2::from_angle(TAU * i as f64 / ROUND as f64) * cos * radius;
        at(out.x, out.y, sin * radius)
    };
    let widest = if from < 0.0 { UP / 2 } else { 0 };
    for i in 0..ROUND {
        for k in 0..UP {
            let corners = [point(i, k), point(i + 1, k), point(i + 1, k + 1), point(i, k + 1)];
            body.face(&corners, |side| (side == 0 && k == widest) || (side == 3 && i % (ROUND / 4) == 0));
        }
    }
    if from == 0.0 {
        let under: Vec<DVec3> = (0..ROUND).rev().map(|i| point(i, 0)).collect();
        body.face(&under, |_| false);
    }
}

// ── Drapes ──────────────────────────────────────────────────────────────────

/// The ground over `points` as a closed mesh, its foot `thickness` below the
/// lowest of them. `None` when they do not span an area.
pub fn draped(points: &[DVec3], thickness: f64) -> Option<document::entities::Mesh> {
    let mut seen = rustc_hash::FxHashSet::default();
    let points: Vec<_> = points
        .iter()
        .filter(|p| seen.insert([p.x, p.y].map(f64::to_bits)))
        .map(|p| ocs_tin::Vector3::new(p.x, p.y, p.z))
        .collect();
    let foot = points.iter().map(|p| p.z).fold(f64::INFINITY, f64::min) - thickness;
    if points.len() < 3 {
        return None;
    }
    let net = ocs_tin::triangulate::triangulate_in(&points, &points);
    // The first four points are the corners of a box around all others.
    const CORNERS: usize = 4;
    let inside = net.triangles.iter().filter(|face| face.iter().all(|k| *k >= CORNERS));
    let top: Vec<[usize; 3]> = inside.map(|face| face.map(|k| k - CORNERS)).collect();
    let ground = net.vertices.get(CORNERS..)?;
    let n = ground.len();
    let at = |p: &ocs_tin::Vector3, z: f64| document::types::Vector3::new(p.x, p.y, z);
    let vertices = ground.iter().map(|p| at(p, p.z)).chain(ground.iter().map(|p| at(p, foot))).collect();
    let sides = |face: &[usize; 3]| [[face[0], face[1]], [face[1], face[2]], [face[2], face[0]]];
    let shared: rustc_hash::FxHashSet<[usize; 2]> = top.iter().flat_map(sides).collect();
    let mut faces: Vec<(usize, usize, usize)> = Vec::new();
    for face in &top {
        let [a, b, c] = *face;
        faces.extend([(a, b, c), (c + n, b + n, a + n)]);
        for [a, b] in sides(face).into_iter().filter(|[a, b]| !shared.contains(&[*b, *a])) {
            faces.extend([(b, a, a + n), (b, a + n, b + n)]);
        }
    }
    (!faces.is_empty()).then(|| document::entities::Mesh::from_triangles(vertices, &faces))
}
