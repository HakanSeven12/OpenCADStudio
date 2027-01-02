//! The bodies of architectural objects: what they show in a view that does
//! not look straight down, where a plan has no height.

use super::kinds;
use super::look::{Look, Paint};
use super::openings::{parts, Opening};
use super::shape::area;
use super::stairs::Steps;
use super::walls::wall_solid;
use super::{arch_data, mep, object_record, plant, view_block, Frame};
use crate::entities::mesh::{display_mesh, polygon_mesh_display};
use document::entities::Insert;
use document::types::Transform;
use document::{Document, EntityType};
use glam::{DVec2, DVec3};

/// Flat faces and the edges between them.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub triangles: Vec<[DVec3; 3]>,
    pub edges: Vec<[DVec3; 2]>,
}

impl Body {
    /// A face with its corners in order; the edge after a corner is drawn
    /// where `shown` says so.
    pub(super) fn face(&mut self, corners: &[DVec3], shown: impl Fn(usize) -> bool) {
        for k in 2..corners.len() {
            self.triangles.push([corners[0], corners[k - 1], corners[k]]);
        }
        for (k, corner) in corners.iter().enumerate().filter(|(k, _)| shown(*k)) {
            self.edges.push([*corner, corners[(k + 1) % corners.len()]]);
        }
    }

    /// The space between two lines of as many points, `low` and `high`, over
    /// the heights `z`.
    pub(super) fn prism(&mut self, frame: &Frame, low: &[DVec2], high: &[DVec2], z: [f64; 2]) {
        let n = low.len();
        let ring: Vec<DVec2> = low.iter().chain(high.iter().rev()).copied().collect();
        let at = |i: usize, z: f64| DVec3::from(frame.at(ring[i % ring.len()])) + frame.z * z;
        let area: f64 = (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum();
        let outward = area * frame.x.cross(frame.y).dot(frame.z) > 0.0;
        let mut face = |mut corners: [DVec3; 4], edges: [bool; 4]| {
            if outward {
                self.face(&corners, |k| edges[k]);
            } else {
                corners.reverse();
                self.face(&corners, |k| edges[(6 - k) % 4]);
            }
        };
        for i in 0..n - 1 {
            // Along the two faces, and across at the two ends only.
            let cell = [i, i + 1, 2 * n - 2 - i, 2 * n - 1 - i];
            let ends = [true, i + 2 == n, true, i == 0];
            face(cell.map(|k| at(k, z[1])), ends);
            let [a, b, c, d] = cell.map(|k| at(k, z[0]));
            face([a, d, c, b], [ends[3], ends[2], ends[1], ends[0]]);
        }
        for i in 0..ring.len() {
            // The top and the bottom drew the level edges.
            let corner = |i: usize| [0, n - 1, n, 2 * n - 1].contains(&(i % ring.len()));
            face([at(i, z[0]), at(i + 1, z[0]), at(i + 1, z[1]), at(i, z[1])], [false, false, false, corner(i)]);
        }
    }

    /// The space `rings` sweep on their way along `by`: the first is the
    /// outline, the others are holes in it.
    pub(super) fn extrude(&mut self, rings: &[Vec<DVec3>], by: DVec3) {
        let far: Vec<Vec<DVec3>> = rings.iter().map(|ring| ring.iter().map(|p| *p + by).collect()).collect();
        self.loft(rings, &far);
    }

    /// The space between `near` and `far`, rings of as many points on two
    /// sides: the first of each is the outline, the others are holes in it.
    pub(in crate::entities) fn loft(&mut self, near: &[Vec<DVec3>], far: &[Vec<DVec3>]) {
        let Some(up) = near.first().zip(far.first()).and_then(|(a, b)| (*b.first()? - *a.first()?).try_normalize()) else {
            return;
        };
        for (rings, up) in [(near, -up), (far, up)] {
            let flat: Vec<Vec<[f64; 3]>> =
                rings.iter().map(|ring| ring.iter().map(|p| p.to_array()).collect()).collect();
            let cap = ocs_geom::space::polygon::triangulate_rings(&flat, ocs_geom::geom2d::Tolerance::default());
            for face in cap.as_chunks::<3>().0 {
                let [a, b, c] = [face[0], face[1], face[2]].map(DVec3::from);
                self.triangles.push(if (b - a).cross(c - a).dot(up) < 0.0 { [a, c, b] } else { [a, b, c] });
            }
        }
        for (k, (ring, far)) in near.iter().zip(far).enumerate() {
            let n = ring.len();
            let area: DVec3 = (0..n).map(|i| (ring[i] - ring[0]).cross(ring[(i + 1) % n] - ring[0])).sum();
            let turned = (area.dot(up) < 0.0) != (k > 0);
            for i in 0..n {
                let next = (i + 1) % n;
                self.edges.extend([[ring[i], ring[next]], [far[i], far[next]]]);
                // The sides of an arc run smoothly into each other.
                if (ring[i] - ring[(i + n - 1) % n]).angle_between(ring[next] - ring[i]) > 0.2 {
                    self.edges.push([ring[i], far[i]]);
                }
                let [i, next] = if turned { [next, i] } else { [i, next] };
                self.face(&[ring[i], ring[next], far[next], far[i]], |_| false);
            }
        }
    }

    /// The space a section sweeps through `rings`, which have as many points
    /// each, closed at both ends. A line runs along every `step`th point.
    pub(super) fn tube(&mut self, rings: &[Vec<DVec3>], step: usize) {
        let Some((first, last)) = rings.first().zip(rings.last()) else { return };
        let n = first.len();
        let mut ends = Self::default();
        ends.loft(std::slice::from_ref(first), std::slice::from_ref(last));
        // Of the straight way between the ends only the two caps are kept.
        ends.triangles.truncate(ends.triangles.len().saturating_sub(2 * n));
        self.triangles.append(&mut ends.triangles);
        let ring = |k: usize| (0..n).map(move |i| [rings[k][i], rings[k][(i + 1) % n]]);
        self.edges.extend(ring(0).chain(ring(rings.len() - 1)));
        for pair in rings.windows(2) {
            let (near, far) = (&pair[0], &pair[1]);
            self.edges.extend((0..n).step_by(step.max(1)).map(|i| [near[i], far[i]]));
            let area: DVec3 = (0..n).map(|i| (near[i] - near[0]).cross(near[(i + 1) % n] - near[0])).sum();
            let turned = area.dot(far[0] - near[0]) < 0.0;
            for i in 0..n {
                let next = (i + 1) % n;
                let [i, next] = if turned { [next, i] } else { [i, next] };
                self.face(&[near[i], near[next], far[next], far[i]], |_| false);
            }
        }
    }

    /// Takes the edges away that run along `seam`.
    fn erase(&mut self, seam: [DVec3; 2]) {
        let along = seam[1] - seam[0];
        let length = along.length();
        if length <= 0.0 {
            return;
        }
        let near = 1e-6 * length;
        let place = |p: DVec3| {
            let share = (p - seam[0]).dot(along) / (length * length);
            (p.distance(seam[0] + along * share) <= near).then_some(share)
        };
        let mut left = Vec::with_capacity(self.edges.len());
        for edge in self.edges.drain(..) {
            let (Some(from), Some(to)) = (place(edge[0]), place(edge[1])) else {
                left.push(edge);
                continue;
            };
            let edge = if from <= to { edge } else { [edge[1], edge[0]] };
            let (from, to) = (from.min(to), from.max(to));
            if from >= 1.0 - 1e-6 || to <= 1e-6 {
                left.push(edge);
                continue;
            }
            if from < -1e-6 {
                left.push([edge[0], seam[0]]);
            }
            if to > 1.0 + 1e-6 {
                left.push([seam[1], edge[1]]);
            }
        }
        self.edges = left;
    }

    pub(super) fn add(&mut self, other: Self) {
        self.triangles.extend(other.triangles);
        self.edges.extend(other.edges);
    }

    fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }
}

/// The body of a wall, door, window or stair, in the drawing's coordinates.
pub fn body(entity: &EntityType, document: &Document, look: &Look) -> Option<Body> {
    bodies(entity, document, look).into_iter().map(|(_, body)| body).reduce(|mut all, body| {
        all.add(body);
        all
    })
}

/// Whether `entity` may have a body: a wall, a door, a window, a stair, one of
/// the kinds built in `kinds`, or a multi-view block with a block for the model.
pub fn has_body(entity: &EntityType, document: &Document) -> bool {
    arch_data(entity).is_some_and(|data| {
        matches!(data.dxf_name.as_str(), "AEC_WALL" | "AEC_DOOR" | "AEC_WINDOW" | "AEC_STAIR")
            || kinds::is_solid(&data.dxf_name)
            || plant::is_solid(&data.dxf_name)
            || mep::is_solid(&data.dxf_name)
    })
        || model_block(entity, document).is_some()
}

/// The edges of the body of `entity`, `None` without one.
pub fn body_edges(entity: &EntityType, document: &Document) -> Option<Vec<[DVec3; 2]>> {
    if !has_body(entity, document) {
        return None;
    }
    if let Some(insert) = model_block(entity, document) {
        let transform = insert.get_transform();
        let place = |p: DVec3| {
            let p = transform.apply(document::types::Vector3::new(p.x, p.y, p.z));
            DVec3::new(p.x, p.y, p.z)
        };
        return Some(block_body(document, &insert.block_name)?.edges.into_iter().map(|edge| edge.map(place)).collect());
    }
    body(entity, document, &Look::default()).map(|body| body.edges)
}

/// The body of a wall, door, window or stair by the colours of its parts,
/// without those that `look` does not show.
pub fn bodies(entity: &EntityType, document: &Document, look: &Look) -> Vec<(Paint, Body)> {
    let mut all: Vec<(Paint, Body)> = Vec::new();
    let add = |paint: Paint, part: Body| match all.iter_mut().find(|(known, _)| *known == paint) {
        Some((_, body)) => body.add(part),
        None => all.push((paint, part)),
    };
    build(entity, document, look, add);
    all.retain(|(_, body)| !body.is_empty());
    all
}

fn build(entity: &EntityType, document: &Document, look: &Look, mut add: impl FnMut(Paint, Body)) -> Option<()> {
    let data = arch_data(entity)?;
    let class = data.dxf_name.as_str();
    if kinds::is_solid(class) {
        add(Paint::default(), kinds::body(class, data.native_record().ok()?.body()?, document)?);
        return Some(());
    }
    if mep::is_solid(class) {
        add(Paint::default(), mep::body(class, data.native_record().ok()?.body()?, document)?);
        return Some(());
    }
    if plant::is_solid(class) {
        add(Paint::default(), plant::body(class, &data.native_record().ok()?)?);
        return Some(());
    }
    if !matches!(class, "AEC_WALL" | "AEC_DOOR" | "AEC_WINDOW" | "AEC_STAIR") {
        return None;
    }
    let record = data.native_record().ok()?;
    let style = object_record(document, record.body()?.reference("style")?)?;
    let representation = format!("AEC_DISP_REP_{}_MODEL", &class["AEC_".len()..]);
    let paint = |index, material| look.part(document, &[&record, &style], &representation, index, material);
    match class {
        "AEC_WALL" => {
            let (wall, solid) = wall_solid(data, entity.common().handle, document)?;
            for (k, layer) in wall.layers.iter().enumerate() {
                let Some(paint) = paint(layer.index, layer.material) else { continue };
                let mut body = Body::default();
                for (piece, z) in solid.parts.iter().filter(|(piece, z)| piece.layer == k && z[1] > z[0]) {
                    body.prism(&wall.frame, &piece.low, &piece.high, *z);
                }
                for corner in solid.corners.iter().filter(|corner| corner.layer == k) {
                    let [near, far] = &corner.faces;
                    body.loft(std::slice::from_ref(near), std::slice::from_ref(far));
                }
                for (_, seam) in solid.seams.iter().filter(|(layer, _)| *layer == k) {
                    body.erase(*seam);
                }
                add(paint, body);
            }
        }
        "AEC_DOOR" | "AEC_WINDOW" => {
            let opening = Opening::read(data, document)?;
            let looks = parts(class == "AEC_DOOR")
                .map(|part| paint(part.index, style.body().and_then(|style| style.reference(part.material))));
            for block in opening.blocks()?.into_iter().filter(|block| block.z[1] > block.z[0]) {
                let Some(paint) = &looks[block.part] else { continue };
                let ([a, b, c, d], mut body) = (block.plan, Body::default());
                body.prism(&opening.frame, &[a, b], &[d, c], block.z);
                add(paint.clone(), body);
            }
            for plate in opening.plates() {
                let Some(paint) = &looks[plate.part] else { continue };
                let mut body = Body::default();
                body.extrude(&plate.rings, plate.by);
                add(paint.clone(), body);
            }
        }
        _ => {
            // Among the parts a stair shows.
            const STRINGER: usize = 0;
            const TREAD: usize = 1;
            const RISER: usize = 2;
            let stair = Steps::read(data)?;
            let style = style.body()?;
            let material = |name| style.reference(name);
            if let Some(paint) = paint(TREAD, material("tread_material")) {
                add(paint, stair_treads(&stair));
            }
            if let Some(paint) = paint(RISER, material("riser_material")) {
                add(paint, stair_risers(&stair));
            }
            // A slab as wide as the stair. The other kinds, beams along the
            // sides, are not drawn.
            const SLAB: i32 = 3;
            for slab in style.items("components").filter(|part| part.integer("stringer_type") == Some(SLAB)) {
                if let (Some(paint), Some(waist)) =
                    (paint(STRINGER, slab.reference("material")), slab.real("flight_waist").filter(|waist| *waist > 0.0))
                {
                    add(paint, stair_slab(&stair, waist));
                }
            }
        }
    }
    Some(())
}

/// The way from a riser into the step behind it.
fn into_step(riser: [DVec2; 2]) -> DVec2 {
    // From the left end of the riser to the right one, turned to the left.
    (riser[1] - riser[0]).normalize_or_zero().perp()
}

/// `step` with its front moved `by` into it.
fn front_moved(step: &[DVec2], by: f64) -> Vec<DVec2> {
    let mut step = step.to_vec();
    let n = step.len();
    let front = [step[0], step[n - 1]];
    let into = into_step(front);
    // Each end moves along its own side.
    let along = |from: DVec2, to: DVec2| {
        let way = to - from;
        let deep = way.dot(into);
        if deep > 1e-12 { from + way * (by / deep) } else { from + into * by }
    };
    (step[0], step[n - 1]) = (along(front[0], step[1]), along(front[1], step[n - 2]));
    uncrossed(step)
}

/// In a tight turn the front and the back of a step cross before they reach
/// the inner side: the step ends there.
fn uncrossed(mut step: Vec<DVec2>) -> Vec<DVec2> {
    let n = step.len();
    let (from, front) = (step[0], step[n - 1] - step[0]);
    let crossing = (1..n - 2).find_map(|i| {
        let (to, side) = (step[i] - from, step[i + 1] - step[i]);
        let cross = front.perp_dot(side);
        let (t, u) = (to.perp_dot(side) / cross, to.perp_dot(front) / cross);
        // Never so for sides that run beside each other.
        (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then(|| (i, from + front * t))
    });
    if let Some((i, at)) = crossing {
        let mut other = step.split_off(i + 1);
        step.push(at);
        other.push(at);
        if area(&other).abs() > area(&step).abs() {
            step = other;
        }
    }
    step
}

fn stair_treads(stair: &Steps) -> Body {
    let mut body = Body::default();
    let thickness = stair.thickness[0].min(stair.riser);
    if thickness > 0.0 {
        for (i, step) in stair.steps.iter().enumerate() {
            let foot = stair.riser * (i + 1) as f64 - thickness;
            let ring = front_moved(step, -stair.nosing);
            let ring = ring.iter().map(|p| DVec3::from(stair.frame.at(*p)) + stair.frame.z * foot).collect();
            body.extrude(&[ring], stair.frame.z * thickness);
        }
    }
    body
}

fn stair_risers(stair: &Steps) -> Body {
    let mut body = Body::default();
    if stair.thickness[1] <= 0.0 {
        return body;
    }
    for (i, riser) in stair.risers().enumerate() {
        // The last one has no tread on it.
        let tread = if i < stair.steps.len() { stair.thickness[0].min(stair.riser) } else { 0.0 };
        let back = into_step(riser) * stair.thickness[1];
        let at = |p: DVec2| DVec3::from(stair.frame.at(p)) + stair.frame.z * (stair.riser * i as f64);
        let ring = [riser[0], riser[1], riser[1] + back, riser[0] + back].map(at).to_vec();
        body.extrude(&[ring], stair.frame.z * (stair.riser - tread));
    }
    body
}

/// The slab under the steps, `waist` thick below the corners between them.
fn stair_slab(stair: &Steps, waist: f64) -> Body {
    let mut body = Body::default();
    let below = waist * (stair.riser / stair.tread).hypot(1.0);
    for (i, step) in stair.steps.iter().enumerate() {
        let moved = stair.thickness[1];
        let step = front_moved(step, moved);
        let (front, into) = (step[0], into_step([step[0], step[step.len() - 1]]));
        let deepest = step.iter().map(|p| (*p - front).dot(into)).fold(0.0, f64::max);
        let foot = |p: &DVec2| {
            let share = ((*p - front).dot(into) + moved) / (deepest + moved).max(f64::MIN_POSITIVE);
            (stair.riser * (i as f64 + share) - below).max(0.0)
        };
        let top = stair.riser * (i + 1) as f64 - stair.thickness[0].min(stair.riser);
        let at = |p: &DVec2, z: f64| DVec3::from(stair.frame.at(*p)) + stair.frame.z * z;
        let low = step.iter().map(|p| at(p, foot(p))).collect();
        let high = step.iter().map(|p| at(p, top)).collect();
        body.loft(&[low], &[high]);
    }
    body
}

/// The block a multi-view block reference shows as its model, as a reference
/// that places it.
pub fn model_block(entity: &EntityType, document: &Document) -> Option<Insert> {
    /// Seen from none of the six sides.
    const FROM_ELSEWHERE: i32 = 64;
    let data = arch_data(entity)?;
    if mep::has_blocks(&data.dxf_name) {
        return mep::model_block(entity, data.native_record().ok()?.body()?, document);
    }
    view_block(entity, document, "AEC_DISP_REP_MVBLOCK_REF_MODEL", !0)
        .or_else(|| view_block(entity, document, "AEC_DISP_REP_MVBLOCK_REF", FROM_ELSEWHERE))
}

/// The faces in the block `name`, in its own coordinates.
pub fn block_body(document: &Document, name: &str) -> Option<Body> {
    let mut body = Body::default();
    add_block(document, name, &Transform::identity(), &mut body, 0);
    (!body.is_empty()).then_some(body)
}

fn add_block(document: &Document, name: &str, place: &Transform, body: &mut Body, depth: u32) {
    let Some(block) = document.block_records.get(name).filter(|_| depth < 16) else {
        return;
    };
    let at = |p: [f64; 3]| super::vec3(place.apply(document::types::Vector3::new(p[0], p[1], p[2])));
    for entity in block.entity_handles.iter().filter_map(|handle| document.get_entity(*handle)) {
        match entity {
            EntityType::Insert(insert) => {
                let inner = Transform::from_matrix(place.matrix * insert.get_transform().matrix);
                add_block(document, &insert.block_name, &inner, body, depth + 1);
            }
            EntityType::Face3D(face) => {
                let corners = [face.first_corner, face.second_corner, face.third_corner, face.fourth_corner];
                let hidden = &face.invisible_edges;
                let shown = [
                    !hidden.is_first_invisible(),
                    !hidden.is_second_invisible(),
                    !hidden.is_third_invisible(),
                    !hidden.is_fourth_invisible(),
                ];
                let corners = corners.map(|p| at([p.x, p.y, p.z]));
                let count = if corners[3] == corners[2] { 3 } else { 4 };
                body.face(&corners[..count], |k| shown[if k + 1 == count { 3 } else { k }]);
            }
            EntityType::PolyfaceMesh(mesh) => {
                let corner = |index: i16| {
                    let p = mesh.vertices.get((index.unsigned_abs() as usize).checked_sub(1)?)?.location;
                    Some((at([p.x, p.y, p.z]), index > 0))
                };
                for face in &mesh.faces {
                    let corners: Vec<(DVec3, bool)> =
                        [face.index1, face.index2, face.index3, face.index4].into_iter().filter_map(corner).collect();
                    let points: Vec<DVec3> = corners.iter().map(|(p, _)| *p).collect();
                    body.face(&points, |k| corners[k].1);
                }
            }
            EntityType::PolygonMesh(mesh) => {
                let (vertices, m, n) = polygon_mesh_display(mesh);
                if vertices.len() < m * n {
                    continue;
                }
                let cells = |count: usize, closed: bool| if closed { count } else { count.saturating_sub(1) };
                for i in 0..cells(m, mesh.is_closed_m()) {
                    for j in 0..cells(n, mesh.is_closed_n()) {
                        let (down, right) = ((i + 1) % m, (j + 1) % n);
                        let corners = [i * n + j, down * n + j, down * n + right, i * n + right];
                        body.face(&corners.map(|k| at(vertices[k])), |_| true);
                    }
                }
            }
            EntityType::Mesh(mesh) => {
                let display = display_mesh(mesh);
                for face in &display.faces {
                    let corners: Vec<DVec3> = face.iter().map(|k| at(display.vertices[*k])).collect();
                    body.face(&corners, |_| true);
                }
            }
            _ => {}
        }
    }
}
