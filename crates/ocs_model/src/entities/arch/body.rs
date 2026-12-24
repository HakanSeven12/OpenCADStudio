//! The bodies of architectural objects: what they show in a view that does
//! not look straight down, where a plan has no height.

use super::openings::Opening;
use super::stairs::Steps;
use super::walls::wall_parts;
use super::{arch_data, view_block, Frame};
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
    fn face(&mut self, corners: &[DVec3], shown: impl Fn(usize) -> bool) {
        for k in 2..corners.len() {
            self.triangles.push([corners[0], corners[k - 1], corners[k]]);
        }
        for (k, corner) in corners.iter().enumerate().filter(|(k, _)| shown(*k)) {
            self.edges.push([*corner, corners[(k + 1) % corners.len()]]);
        }
    }

    /// The space between two lines of as many points, `low` and `high`, over
    /// the heights `z`.
    fn prism(&mut self, frame: &Frame, low: &[DVec2], high: &[DVec2], z: [f64; 2]) {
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
    fn extrude(&mut self, rings: &[Vec<DVec3>], by: DVec3) {
        let Some(up) = by.try_normalize() else { return };
        let flat: Vec<Vec<[f64; 3]>> = rings.iter().map(|ring| ring.iter().map(|p| p.to_array()).collect()).collect();
        let cap = ocs_geom::space::polygon::triangulate_rings(&flat, ocs_geom::geom2d::Tolerance::default());
        for face in cap.chunks_exact(3) {
            let [a, b, c] = [face[0], face[1], face[2]].map(DVec3::from);
            let [b, c] = if (b - a).cross(c - a).dot(up) < 0.0 { [c, b] } else { [b, c] };
            self.triangles.push([a + by, b + by, c + by]);
            self.triangles.push([a, c, b]);
        }
        for (k, ring) in rings.iter().enumerate() {
            let n = ring.len();
            let area: DVec3 = (0..n).map(|i| (ring[i] - ring[0]).cross(ring[(i + 1) % n] - ring[0])).sum();
            let turned = (area.dot(up) < 0.0) != (k > 0);
            for i in 0..n {
                let (before, at, next) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                self.edges.extend([[at, next], [at + by, next + by]]);
                // The sides of an arc run smoothly into each other.
                if (at - before).angle_between(next - at) > 0.2 {
                    self.edges.push([at, at + by]);
                }
                let [at, next] = if turned { [next, at] } else { [at, next] };
                self.face(&[at, next, next + by, at + by], |_| false);
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }
}

/// The body of a wall, door, window or stair, in the drawing's coordinates.
pub fn body(entity: &EntityType, document: &Document) -> Option<Body> {
    let data = arch_data(entity)?;
    let mut body = Body::default();
    match data.dxf_name.as_str() {
        "AEC_WALL" => {
            let (frame, parts) = wall_parts(data, entity.common().handle, document)?;
            for (piece, z) in parts.iter().filter(|(_, z)| z[1] > z[0]) {
                body.prism(&frame, &piece.low, &piece.high, *z);
            }
        }
        "AEC_DOOR" | "AEC_WINDOW" => {
            let opening = Opening::read(data, document)?;
            for ([a, b, c, d], z) in opening.boxes()?.into_iter().filter(|(_, z)| z[1] > z[0]) {
                body.prism(&opening.frame, &[a, b], &[d, c], z);
            }
            for plate in opening.plates() {
                body.extrude(&plate.rings, plate.by);
            }
        }
        "AEC_STAIR" => {
            let stair = Steps::read(data)?;
            let up = stair.frame.z * stair.riser;
            let at = |p: &DVec2, step: usize| DVec3::from(stair.frame.at(*p)) + up * step as f64;
            for (i, step) in stair.steps.iter().enumerate() {
                body.extrude(&[step.iter().map(|p| at(p, i)).collect()], up);
            }
            if let Some([a, b]) = stair.last {
                let step = stair.steps.len();
                body.face(&[at(&a, step), at(&b, step), at(&b, step + 1), at(&a, step + 1)], |_| true);
            }
        }
        _ => return None,
    }
    (!body.is_empty()).then_some(body)
}

/// The block a multi-view block reference shows as its model, as a reference
/// that places it.
pub fn model_block(entity: &EntityType, document: &Document) -> Option<Insert> {
    /// Seen from none of the six sides.
    const FROM_ELSEWHERE: i32 = 64;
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
