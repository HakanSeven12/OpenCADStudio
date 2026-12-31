//! Picking part of an object: Ctrl+click on a polyline selects the segment or
//! vertex under the cursor, on a solid or a mesh the face, edge or vertex
//! (SELECTIONMODES says which of them). The object joins the selection, only
//! its picked parts are highlighted, and MOVE / ROTATE / SCALE / MIRROR then
//! change just those, stretching the neighbours.

use std::collections::BTreeSet;

use document::entities::Mesh;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{Curve, Polyline};
use ocs_geom::space::PlanarCurve;
use ocs_session::{SubModes, SUB_PART_EDGE, SUB_PART_VERTEX};

use super::Scene;
use crate::entities::transform::EntityTransform;

const VERTEX: usize = SUB_PART_VERTEX as usize;

/// Whether `entity` is a polyline sub-object picks take segments and vertices
/// of.
pub fn is_path_entity(entity: &EntityType) -> bool {
    matches!(entity, EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline3D(_))
}

/// The curve of a plane polyline whose segments a pick indexes, with the
/// entity vertex each of its vertices is: an LWPOLYLINE, or a heavy 2D
/// POLYLINE along the curve it draws (a fit polyline's generated vertices,
/// never its frame).
fn plain_polyline(entity: &EntityType) -> Option<(PlanarCurve, Vec<usize>)> {
    match entity {
        EntityType::LwPolyline(polyline) => crate::entities::curve::lwpolyline_curve(polyline)
            .map(|curve| (curve, (0..polyline.vertices.len()).collect())),
        EntityType::Polyline2D(polyline) => {
            let drawn = (0..polyline.vertices.len())
                .filter(|&i| polyline.vertices[i].flags.bits() & 16 == 0)
                .collect();
            crate::entities::curve::polyline2d_curve(polyline).map(|curve| (curve, drawn))
        }
        _ => None,
    }
}

fn vertex_count(curve: &PlanarCurve) -> usize {
    match &curve.curve {
        Curve::Polyline(polyline) => polyline.vertices.len(),
        _ => 0,
    }
}

/// Points of segment `index` of `curve` on its own: its two vertices, with
/// the bulge of the first.
fn segment_points(curve: &PlanarCurve, index: usize) -> Vec<[f64; 3]> {
    let Curve::Polyline(polyline) = &curve.curve else {
        return Vec::new();
    };
    let count = polyline.vertices.len();
    let next = if index + 1 < count {
        index + 1
    } else if polyline.closed && count > 2 && index < count {
        0
    } else {
        return Vec::new();
    };
    let mut second = polyline.vertices[next];
    second.bulge = 0.0;
    let part = PlanarCurve::new(
        curve.plane,
        Curve::Polyline(Polyline {
            vertices: vec![polyline.vertices[index], second],
            closed: false,
        }),
    );
    crate::entities::curve::curve_points(&part)
}

/// The segments and vertices of a polyline that sub-object picks index, in a
/// plane or (a 3D polyline) in space, with the entity vertex each vertex is.
enum Path {
    Planar(PlanarCurve, Vec<usize>),
    Spatial { points: Vec<DVec3>, closed: bool, drawn: Vec<usize> },
}

impl Path {
    fn of(entity: &EntityType) -> Option<Self> {
        if let EntityType::Polyline3D(polyline) = entity {
            let drawn: Vec<usize> =
                (0..polyline.vertices.len()).filter(|&i| polyline.vertices[i].flags & 16 == 0).collect();
            let points = drawn
                .iter()
                .map(|&i| &polyline.vertices[i].position)
                .map(|p| DVec3::new(p.x, p.y, p.z))
                .collect();
            return Some(Self::Spatial { points, closed: polyline.is_closed(), drawn });
        }
        plain_polyline(entity).map(|(curve, drawn)| Self::Planar(curve, drawn))
    }

    fn count(&self) -> usize {
        match self {
            Self::Planar(curve, _) => vertex_count(curve),
            Self::Spatial { points, .. } => points.len(),
        }
    }

    /// The entity's own index of vertex `index`.
    fn entity_vertex(&self, index: usize) -> Option<usize> {
        match self {
            Self::Planar(_, drawn) | Self::Spatial { drawn, .. } => drawn.get(index).copied(),
        }
    }

    fn vertex(&self, index: usize) -> Option<DVec3> {
        match self {
            Self::Planar(curve, _) => {
                let Curve::Polyline(polyline) = &curve.curve else {
                    return None;
                };
                Some(DVec3::from_array(curve.plane.point_at(polyline.vertices.get(index)?.position)))
            }
            Self::Spatial { points, .. } => points.get(index).copied(),
        }
    }

    /// Points along segment `index`; none past the last one.
    fn segment(&self, index: usize) -> Vec<[f64; 3]> {
        match self {
            Self::Planar(curve, _) => segment_points(curve, index),
            Self::Spatial { points, closed, .. } => {
                let next = if index + 1 == points.len() && *closed && points.len() > 2 { 0 } else { index + 1 };
                match (points.get(index), points.get(next)) {
                    (Some(a), Some(b)) => vec![a.to_array(), b.to_array()],
                    _ => Vec::new(),
                }
            }
        }
    }

    fn segment_length(&self, index: usize) -> f64 {
        let points = self.segment(index);
        let chord = match (points.first(), points.last()) {
            (Some(a), Some(b)) => DVec3::from_array(*a).distance(DVec3::from_array(*b)),
            _ => return 0.0,
        };
        let bulge = match self {
            Self::Planar(PlanarCurve { curve: Curve::Polyline(polyline), .. }, _) => {
                polyline.vertices.get(index).map_or(0.0, |vertex| vertex.bulge.abs())
            }
            _ => 0.0,
        };
        // An arc of 4·atan(bulge) over the chord.
        if bulge < 1e-9 {
            chord
        } else {
            chord * bulge.atan() * (1.0 + bulge * bulge) / bulge
        }
    }

    /// The vertices (indices of this path) that picked part `key` moves.
    fn vertices_of(&self, key: usize) -> Vec<usize> {
        if key & VERTEX != 0 {
            vec![key & !VERTEX]
        } else {
            vec![key, (key + 1) % self.count().max(1)]
        }
    }

    /// The segment or vertex a pick names: a vertex in its reach, else the
    /// nearest segment.
    fn part_at(&self, pick: &SubPick) -> Option<usize> {
        let at = glam::DVec2::from_array(pick.at);
        let screen = |p: [f64; 3]| glam::DVec2::from_array((pick.to_screen)(DVec3::from_array(p)));
        let mut nearest_segment: Option<(f64, usize)> = None;
        let mut nearest_vertex: Option<(f64, usize)> = None;
        for index in 0..self.count() {
            let points: Vec<glam::DVec2> = self.segment(index).into_iter().map(screen).collect();
            let distance = points
                .windows(2)
                .map(|pair| {
                    let (a, b) = (pair[0], pair[1]);
                    let t = ((at - a).dot(b - a) / (b - a).length_squared().max(1e-300)).clamp(0.0, 1.0);
                    at.distance(a + (b - a) * t)
                })
                .fold(f64::INFINITY, f64::min);
            if distance.is_finite() && nearest_segment.is_none_or(|(best, _)| distance < best) {
                nearest_segment = Some((distance, index));
            }
            if let Some(vertex) = self.vertex(index) {
                let distance = at.distance(screen(vertex.to_array()));
                if distance <= pick.reach && nearest_vertex.is_none_or(|(best, _)| distance < best) {
                    nearest_vertex = Some((distance, index));
                }
            }
        }
        let segment = nearest_segment.filter(|_| pick.modes.has(SubModes::EDGES));
        let vertex = nearest_vertex.filter(|(distance, _)| {
            // The middle of a segment drawn short stays the segment's.
            pick.modes.has(SubModes::VERTICES)
                && segment.is_none_or(|(_, index)| {
                    let ends: Vec<glam::DVec2> = self.segment(index).into_iter().map(screen).collect();
                    let long = ends.first().zip(ends.last()).map_or(0.0, |(a, b)| a.distance(*b));
                    long == 0.0 || *distance <= 0.3 * long
                })
        });
        vertex.map(|(_, index)| index | VERTEX).or(segment.map(|(_, index)| index))
    }
}

/// The parts picked on the selected objects, counted by kind, and what they
/// measure ([`Scene::sub_measure`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubMeasure {
    pub vertices: usize,
    /// Segments of polylines.
    pub segments: usize,
    /// Edges of solids and meshes.
    pub edges: usize,
    pub faces: usize,
    /// Of the segments and edges together.
    pub length: f64,
    /// Of the faces together.
    pub area: f64,
    /// Where the one vertex is, when it is the only part.
    pub vertex: Option<DVec3>,
    /// The ends of the one segment or edge, when it is the only part.
    pub ends: Option<(DVec3, DVec3)>,
}

/// Where a sub-object pick is and what it takes. `to_screen` maps the drawing
/// to the plane `at` and `reach`, how near a vertex or an edge counts, are in:
/// the screen for a click, the drawing's plan for a typed point.
pub struct SubPick<'a> {
    pub to_screen: &'a dyn Fn(DVec3) -> [f64; 2],
    pub at: [f64; 2],
    pub reach: f64,
    pub modes: SubModes,
}

/// The polyline segment of `entity` nearest `point`, or the whole curve of
/// an object without segments (a line, an arc, a circle): the part a pick at
/// `point` names.
pub fn picked_segment_points(entity: &EntityType, point: DVec3) -> Option<Vec<[f64; 3]>> {
    let points = match plain_polyline(entity) {
        Some((curve, _)) => segment_points(&curve, nearest_segment(&curve, point)?),
        None => crate::entities::curve::entity_curve(entity)?.tessellate(8.0),
    };
    (points.len() >= 2).then_some(points)
}

/// The polyline segment `index` of `entity`, or `None` for another object.
pub fn segment_index_points(entity: &EntityType, index: usize) -> Option<Vec<[f64; 3]>> {
    let points = Path::of(entity)?.segment(index);
    (points.len() >= 2).then_some(points)
}

/// The number of segments of a polyline; 0 for an object without segments.
pub fn part_count(entity: &EntityType) -> usize {
    Path::of(entity).map_or(0, |path| (0..path.count()).filter(|&index| path.segment(index).len() >= 2).count())
}

/// The length along segment `index` of a polyline.
pub fn part_length(entity: &EntityType, index: usize) -> Option<f64> {
    let path = Path::of(entity)?;
    (path.segment(index).len() >= 2).then(|| path.segment_length(index))
}

pub fn part_is_arc(entity: &EntityType, index: usize) -> bool {
    match Path::of(entity) {
        Some(Path::Planar(PlanarCurve { curve: Curve::Polyline(polyline), .. }, _)) => {
            polyline.vertices.get(index).is_some_and(|vertex| vertex.bulge != 0.0)
        }
        _ => false,
    }
}

/// The segment of a polyline nearest `point`, seen in plan.
pub fn nearest_part(entity: &EntityType, point: DVec3) -> Option<usize> {
    Path::of(entity)?.part_at(&SubPick { to_screen: &|p| [p.x, p.y], at: [point.x, point.y], reach: 0.0, modes: SubModes(SubModes::EDGES) })
}

/// The segment of `curve` nearest `point`, seen in plan.
fn nearest_segment(curve: &PlanarCurve, point: DVec3) -> Option<usize> {
    Path::Planar(curve.clone(), Vec::new()).part_at(&SubPick {
        to_screen: &|p| [p.x, p.y],
        at: [point.x, point.y],
        reach: 0.0,
        modes: SubModes(SubModes::EDGES),
    })
}

/// What part of an object a command picks; its hover rings that part alone
/// ([`Scene::part_hover_halo`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartPick {
    /// A face of a solid, surface or mesh.
    Face,
    /// An edge of a solid, surface or mesh.
    Edge,
    /// The edge under the cursor when it is close to one, else the face.
    EdgeOrFace,
    /// A segment of a polyline.
    Segment,
}

/// Within this share of its face's size from an edge, an edge-or-face pick
/// takes the edge when the view's scale is unknown.
const EDGE_SHARE: f64 = 0.1;

/// Within this many pixels of an edge an edge-or-face pick takes the edge.
const EDGE_PIXELS: f64 = 6.0;

fn point_segment_distance(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-300)).clamp(0.0, 1.0);
    p.distance(a + (b - a) * t)
}

fn polyline_distance(p: DVec3, points: &[[f64; 3]]) -> f64 {
    points
        .windows(2)
        .map(|pair| point_segment_distance(p, DVec3::from_array(pair[0]), DVec3::from_array(pair[1])))
        .fold(f64::INFINITY, f64::min)
}

/// The size of an outline: its box diagonal.
fn outline_size(points: &[[f64; 3]]) -> f64 {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for p in points {
        lo = lo.min(DVec3::from_array(*p));
        hi = hi.max(DVec3::from_array(*p));
    }
    (hi - lo).length()
}

/// The vertices of `body` where edges meet: not the point a circle's edge is
/// closed at.
fn corners(body: &ocs_solid::model::Brep) -> BTreeSet<u32> {
    (body.edges.iter().zip(0u32..))
        .filter(|(edge, index)| edge.vertices[0] != edge.vertices[1] && !ocs_solid::model::is_seam(body, *index))
        .flat_map(|(edge, _)| edge.vertices)
        .collect()
}

/// The vertex, edge or face of `body` a pick at `point` names, of the kinds
/// `modes` lets through: a vertex or an edge when it is within `reach`, else
/// the face. By index, with its kind's bit set.
fn brep_sub_part_at(
    body: &ocs_solid::model::Brep,
    point: DVec3,
    modes: SubModes,
    reach: Option<f64>,
) -> Option<u32> {
    let p = point.to_array();
    let face = ocs_solid::model::face_at_point(body, p, f64::INFINITY);
    let size = face
        .map(|face| crate::scene::model::solid_model::face_outline(body, face))
        .unwrap_or_default()
        .iter()
        .map(|outline| outline_size(outline))
        .fold(0.0, f64::max);
    let reach = reach.unwrap_or(EDGE_SHARE * size).min(EDGE_SHARE * size * 3.0);
    let vertex = || {
        corners(body)
            .into_iter()
            .map(|index| (point.distance(DVec3::from_array(body.vertices[index as usize].point)), index))
            .filter(|(distance, _)| *distance <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, index)| index | SUB_PART_VERTEX)
    };
    let edge = || {
        ocs_solid::model::nearest_edge(body, p)
            .filter(|&edge| {
                ocs_solid::model::edge_points(body, edge, 48)
                    .is_some_and(|points| polyline_distance(point, &points) <= reach)
            })
            .map(|edge| edge | SUB_PART_EDGE)
    };
    (modes.has(SubModes::VERTICES).then(vertex).flatten())
        .or_else(|| modes.has(SubModes::EDGES).then(edge).flatten())
        .or(face.filter(|_| modes.has(SubModes::FACES)))
}

/// The face or edge of `body` a pick at `point` names, by index (an edge's
/// with [`SUB_PART_EDGE`] set).
fn brep_part_at(body: &ocs_solid::model::Brep, point: DVec3, part: PartPick, reach: Option<f64>) -> Option<u32> {
    match part {
        PartPick::Edge => {
            ocs_solid::model::nearest_edge(body, point.to_array()).map(|edge| edge | SUB_PART_EDGE)
        }
        PartPick::EdgeOrFace => {
            brep_sub_part_at(body, point, SubModes(SubModes::EDGES | SubModes::FACES), reach)
        }
        _ => ocs_solid::model::face_at_point(body, point.to_array(), f64::INFINITY),
    }
}

/// The outline of part `part` of `body` ([`brep_sub_part_at`]); a vertex has
/// none.
fn brep_part_points(body: &ocs_solid::model::Brep, part: u32) -> Vec<Vec<[f64; 3]>> {
    if part & SUB_PART_VERTEX != 0 {
        Vec::new()
    } else if part & SUB_PART_EDGE != 0 {
        ocs_solid::model::edge_points(body, part & !SUB_PART_EDGE, 48).into_iter().collect()
    } else {
        crate::scene::model::solid_model::face_outline(body, part)
    }
}

/// [`brep_sub_part_at`] for a subdivision mesh, whose parts are those of its
/// base cage; an edge's index is its place in [`mesh_edit::face_edges`].
///
/// [`mesh_edit::face_edges`]: crate::entities::mesh_edit::face_edges
fn mesh_sub_part_at(mesh: &Mesh, point: DVec3, modes: SubModes, reach: Option<f64>) -> Option<u32> {
    use crate::entities::mesh_edit;
    let face = mesh_edit::pick_face(mesh, point)?;
    let corners = &mesh.faces[face].vertices;
    let at = |index: usize| mesh_vertex(mesh, index).unwrap_or(point);
    let count = corners.len();
    let mean = (0..count).map(|k| at(corners[k]).distance(at(corners[(k + 1) % count]))).sum::<f64>() / count as f64;
    // The cage of a smoothed mesh lies off the drawn surface.
    let reach = match reach.filter(|_| mesh.subdivision_level == 0) {
        Some(reach) => reach.min(0.25 * mean),
        None => 0.25 * mean,
    };
    let vertex = || {
        corners
            .iter()
            .map(|&index| (at(index).distance(point), index))
            .filter(|(distance, _)| *distance <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, index)| index as u32 | SUB_PART_VERTEX)
    };
    let edge = || {
        let (distance, k) = (0..count)
            .map(|k| (point_segment_distance(point, at(corners[k]), at(corners[(k + 1) % count])), k))
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let (a, b) = (corners[k], corners[(k + 1) % count]);
        let index = mesh_edit::face_edges(mesh).iter().position(|&edge| edge == (a.min(b), a.max(b)))?;
        (distance <= reach).then_some(index as u32 | SUB_PART_EDGE)
    };
    (modes.has(SubModes::VERTICES).then(vertex).flatten())
        .or_else(|| modes.has(SubModes::EDGES).then(edge).flatten())
        .or(modes.has(SubModes::FACES).then_some(face as u32))
}

fn mesh_vertex(mesh: &Mesh, index: usize) -> Option<DVec3> {
    mesh.vertices.get(index).map(|v| DVec3::new(v.x, v.y, v.z))
}

/// An object as its parts, made once for however many of them are asked for.
enum Parts<'a> {
    Path(Path),
    /// A mesh and its edges.
    Mesh(&'a Mesh, Vec<(usize, usize)>),
    Body(&'a ocs_solid::model::Brep),
}

impl Parts<'_> {
    fn index(key: u32) -> usize {
        (key & !(SUB_PART_EDGE | SUB_PART_VERTEX)) as usize
    }

    /// Where vertex `key` is; `None` for another part.
    fn vertex(&self, key: u32) -> Option<DVec3> {
        if key & SUB_PART_VERTEX == 0 {
            return None;
        }
        let index = Self::index(key);
        match self {
            Self::Path(path) => path.vertex(index),
            Self::Mesh(mesh, _) => mesh_vertex(mesh, index),
            Self::Body(body) => Some(DVec3::from_array(body.vertices.get(index)?.point)),
        }
    }

    /// The outline of part `key` as the object is drawn; none for a vertex.
    fn outline(&self, key: u32) -> Vec<Vec<[f64; 3]>> {
        use crate::entities::mesh_edit::Part;
        if key & SUB_PART_VERTEX != 0 {
            return Vec::new();
        }
        match self {
            Self::Path(path) => Some(path.segment(key as usize)).filter(|points| points.len() >= 2).into_iter().collect(),
            Self::Body(body) => brep_part_points(body, key),
            Self::Mesh(mesh, _) if mesh.subdivision_level == 0 => {
                let mut points: Vec<[f64; 3]> = self
                    .mesh_vertices(key)
                    .into_iter()
                    .filter_map(|index| mesh_vertex(mesh, index).map(|p| p.to_array()))
                    .collect();
                if points.len() > 2 {
                    points.push(points[0]);
                }
                vec![points]
            }
            Self::Mesh(mesh, edges) => {
                let named = match key & SUB_PART_EDGE {
                    0 => Some(Part::Face(Self::index(key))),
                    _ => edges.get(Self::index(key)).map(|edge| Part::Edge(*edge)),
                };
                named.map(|part| crate::entities::mesh::display_part_outline(mesh, part)).into_iter().collect()
            }
        }
    }

    /// The cage vertices part `key` of a mesh is made of.
    fn mesh_vertices(&self, key: u32) -> Vec<usize> {
        let Self::Mesh(mesh, edges) = self else {
            return Vec::new();
        };
        let index = Self::index(key);
        if key & SUB_PART_VERTEX != 0 {
            vec![index]
        } else if key & SUB_PART_EDGE != 0 {
            edges.get(index).map_or(Vec::new(), |&(a, b)| vec![a, b])
        } else {
            mesh.faces.get(index).map_or(Vec::new(), |face| face.vertices.clone())
        }
    }
}

/// The face or edge of subdivision mesh `mesh` a pick at `point` names, as
/// the mesh commands resolve it, outlined as the mesh is drawn.
fn mesh_part_points(mesh: &Mesh, point: DVec3, part: PartPick) -> Option<Vec<[f64; 3]>> {
    use crate::entities::mesh_edit::{self, Part};
    let picked = match part {
        PartPick::Edge => mesh_edit::pick_edge(mesh, point).map(Part::Edge),
        PartPick::EdgeOrFace => mesh_edit::pick_part(mesh, point),
        _ => mesh_edit::pick_face(mesh, point).map(Part::Face),
    }?;
    let points = crate::entities::mesh::display_part_outline(mesh, picked);
    (points.iter().filter(|p| p[0].is_finite()).count() >= 2).then_some(points)
}

/// A 3D solid, body, region or surface: an object whose parts are B-rep
/// edges and faces.
pub fn is_brep_entity(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Solid3D(_) | EntityType::Body(_) | EntityType::Region(_) | EntityType::Surface(_)
    )
}

/// Whether segments `a`-`b` and `c`-`d` cross or touch.
fn segments_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    d1 * d2 <= 0.0 && d3 * d4 <= 0.0
}

impl Scene {
    /// The `part` of `handle` nearest `point` (a surface point for a solid),
    /// as a hover halo: what a part-picking command is about to take.
    pub fn part_hover_halo(&mut self, handle: Handle, point: DVec3, part: PartPick) -> Vec<crate::scene::WireModel> {
        self.part_halo(handle, point, part, crate::scene::WireModel::hover())
    }

    /// How near an edge, in world units, a pick takes the edge.
    fn edge_reach(&self) -> Option<f64> {
        self.world_per_pixel().map(|w| EDGE_PIXELS * f64::from(w))
    }

    /// The halo, in `color`, of the part of `handle` a pick at `point` names.
    pub fn part_halo(
        &mut self,
        handle: Handle,
        point: DVec3,
        part: PartPick,
        color: [f32; 4],
    ) -> Vec<crate::scene::WireModel> {
        use crate::scene::WireModel;
        let name = handle.value().to_string();
        let entity = self.session.document.get_entity(handle);
        let points = match (part, entity) {
            (PartPick::Segment, Some(entity)) => picked_segment_points(entity, point),
            (_, Some(EntityType::Mesh(mesh))) => mesh_part_points(mesh, point, part),
            _ => None,
        };
        if let Some(points) = points {
            return vec![WireModel::halo(&name, points, color)];
        }
        // A segment pick on a solid, body or surface takes its edge (#4929).
        let part = match (part, entity) {
            (PartPick::Segment, Some(entity)) if is_brep_entity(entity) => PartPick::Edge,
            (PartPick::Segment, _) => return Vec::new(),
            _ => part,
        };
        let reach = self.edge_reach();
        self.restore_solid_models(&[handle]);
        let Some(body) = self.models.solid_models.get(&handle) else {
            return Vec::new();
        };
        brep_part_at(body, point, part, reach)
            .map(|part| brep_part_points(body, part))
            .unwrap_or_default()
            .into_iter()
            .filter(|points| points.len() >= 2)
            .map(|points| WireModel::halo(&name, points, color))
            .collect()
    }

    /// The edge of solid, body or surface `handle` nearest `point` (a point
    /// on its surface), as a line a dimension measures: the edge's ends, or
    /// for a closed edge (a circle) its two points farthest apart (#4929).
    pub fn picked_edge_line(&mut self, handle: Handle, point: DVec3) -> Option<EntityType> {
        if !self.session.document.get_entity(handle).is_some_and(is_brep_entity) {
            return None;
        }
        self.restore_solid_models(&[handle]);
        let body = self.models.solid_models.get(&handle)?;
        let edge = ocs_solid::model::nearest_edge(body, point.to_array())?;
        let points = ocs_solid::model::edge_points(body, edge, 96)?;
        let first = DVec3::from_array(*points.first()?);
        let mut last = DVec3::from_array(*points.last()?);
        if first.distance(last) <= 1e-9 * first.length().max(1.0) {
            last = points
                .iter()
                .map(|p| DVec3::from_array(*p))
                .max_by(|a, b| a.distance_squared(first).total_cmp(&b.distance_squared(first)))?;
        }
        let v = |p: DVec3| document::types::Vector3::new(p.x, p.y, p.z);
        let mut line = document::entities::Line::from_points(v(first), v(last));
        line.common = self.session.document.get_entity(handle)?.common().clone();
        Some(EntityType::Line(line))
    }

    /// The part of `handle` a sub-object pick takes: a segment or vertex of a
    /// polyline under `pick`, or the face, edge or vertex of a solid, surface,
    /// region or mesh at `surface`, the point of it under the cursor.
    pub fn sub_part_at(&mut self, handle: Handle, pick: &SubPick, surface: Option<DVec3>) -> Option<u32> {
        let entity = self.session.document.get_entity(handle)?;
        if let Some(path) = Path::of(entity) {
            return path.part_at(pick).map(|key| key as u32);
        }
        let point = surface?;
        let reach = self.edge_reach();
        if let EntityType::Mesh(mesh) = entity {
            return mesh_sub_part_at(mesh, point, pick.modes, reach);
        }
        if !is_brep_entity(entity) {
            return None;
        }
        self.restore_solid_models(&[handle]);
        brep_sub_part_at(self.models.solid_models.get(&handle)?, point, pick.modes, reach)
    }

    /// Every part of `handle` under `pick`, hidden ones too, each with a
    /// point of it: vertices and edges in reach, then the faces from the
    /// nearest (`depth`) back. `near`: the point a polyline part is picked at.
    pub fn sub_parts_under(
        &mut self,
        handle: Handle,
        pick: &SubPick,
        depth: &dyn Fn(DVec3) -> f64,
        near: DVec3,
    ) -> Vec<(u32, DVec3)> {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return Vec::new();
        };
        if let Some(path) = Path::of(entity) {
            let segments = SubPick { modes: SubModes(pick.modes.0 & SubModes::EDGES), ..*pick };
            return [path.part_at(pick), path.part_at(&segments)]
                .into_iter()
                .flatten()
                .map(|key| (key as u32, near))
                .collect();
        }
        let at = glam::DVec2::from_array(pick.at);
        let screen = |p: DVec3| glam::DVec2::from_array((pick.to_screen)(p));
        let lines = SubModes(pick.modes.0 & (SubModes::EDGES | SubModes::VERTICES));
        let mut found: Vec<(f64, u32, DVec3)> = Vec::new();
        let all = self.sub_parts_of(handle, lines);
        let Some(object) = self.parts(handle) else {
            return Vec::new();
        };
        for (key, point) in all {
            if key & SUB_PART_VERTEX != 0 {
                let distance = at.distance(screen(point));
                if distance <= pick.reach {
                    found.push((distance - 2.0 * pick.reach, key, point));
                }
                continue;
            }
            let outline = object.outline(key);
            let closest = outline
                .iter()
                .flat_map(|line| line.windows(2))
                .filter(|pair| pair[0][0].is_finite() && pair[1][0].is_finite())
                .map(|pair| {
                    let (a, b) = (DVec3::from_array(pair[0]), DVec3::from_array(pair[1]));
                    let (sa, sb) = (screen(a), screen(b));
                    let t = ((at - sa).dot(sb - sa) / (sb - sa).length_squared().max(1e-300)).clamp(0.0, 1.0);
                    (at.distance(sa + (sb - sa) * t), a + (b - a) * t)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((distance, point)) = closest.filter(|(distance, _)| *distance <= pick.reach) {
                found.push((distance - pick.reach, key, point));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(u32, DVec3)> = found.into_iter().map(|(_, key, point)| (key, point)).collect();
        if !pick.modes.has(SubModes::FACES) {
            return out;
        }
        let facets: Vec<(u32, [DVec3; 3])> = match &object {
            Parts::Mesh(mesh, _) => (mesh.faces.iter().zip(0u32..))
                .flat_map(|(face, index)| {
                    let corners: Vec<DVec3> = face.vertices.iter().filter_map(|&v| mesh_vertex(mesh, v)).collect();
                    (2..corners.len()).map(|k| (index, [corners[0], corners[k - 1], corners[k]])).collect::<Vec<_>>()
                })
                .collect(),
            Parts::Body(body) => crate::scene::model::solid_model::facets(body),
            Parts::Path(_) => Vec::new(),
        };
        let mut faces: Vec<(f64, u32, DVec3)> = Vec::new();
        for (face, corners) in facets {
            let [a, b, c] = corners.map(screen);
            let area = (b - a).perp_dot(c - a);
            let (u, v) = ((at - a).perp_dot(c - a) / area, (b - a).perp_dot(at - a) / area);
            if !(u >= 0.0 && v >= 0.0 && u + v <= 1.0) {
                continue;
            }
            let point = corners[0] + (corners[1] - corners[0]) * u + (corners[2] - corners[0]) * v;
            let far = depth(point);
            match faces.iter_mut().find(|(_, other, _)| *other == face) {
                Some(best) if best.0 <= far => {}
                Some(best) => *best = (far, face, point),
                None => faces.push((far, face, point)),
            }
        }
        faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(faces.into_iter().map(|(_, key, point)| (key, point)));
        out
    }

    /// Ctrl+click: toggle part `key` of `handle` ([`Self::sub_part_at`]),
    /// picked at `point`, and keep the object selected while any part of it
    /// is.
    pub fn toggle_sub(&mut self, handle: Handle, key: u32, point: DVec3) {
        let set = &mut self.session.selection_set;
        let path = self.session.document.get_entity(handle).is_some_and(is_path_entity);
        if !set.selected.contains(&handle) {
            set.sub_segments.remove(&handle);
            set.sub_parts.remove(&handle);
        }
        let empty = if path {
            let segments = set.sub_segments.entry(handle).or_default();
            if !segments.remove(&(key as usize)) {
                segments.insert(key as usize);
            }
            segments.is_empty()
        } else {
            let parts = set.sub_parts.entry(handle).or_default();
            if parts.remove(&key).is_none() {
                parts.insert(key, point.to_array());
            }
            parts.is_empty()
        };
        if empty {
            set.sub_segments.remove(&handle);
            set.sub_parts.remove(&handle);
            self.deselect_entity(handle);
        } else {
            self.select_entity(handle, false);
        }
        self.session.bump_selection_set();
    }

    /// `handle` as its parts. A solid's body must have been restored.
    fn parts(&self, handle: Handle) -> Option<Parts<'_>> {
        match self.session.document.get_entity(handle)? {
            EntityType::Mesh(mesh) => Some(Parts::Mesh(mesh, crate::entities::mesh_edit::face_edges(mesh))),
            entity if is_path_entity(entity) => Path::of(entity).map(Parts::Path),
            _ => self.models.solid_models.get(&handle).map(Parts::Body),
        }
    }

    /// The picked vertices of the selected objects, and the one under a held
    /// Ctrl (`true`), which show as marks; no more than the grips shown.
    pub fn sub_vertex_marks(&self) -> Vec<(DVec3, bool)> {
        /// As many as grips are shown at most.
        const MOST: usize = 4096;
        let set = &self.session.selection_set;
        let is_vertex = |key: &u32| key & SUB_PART_VERTEX != 0;
        let mut marks: Vec<(DVec3, bool)> = Vec::new();
        for handle in set.sub_segments.keys().chain(set.sub_parts.keys()) {
            let segments = set.sub_segments.get(handle).into_iter().flatten().map(|key| *key as u32);
            let parts = set.sub_parts.get(handle).into_iter().flat_map(|parts| parts.keys().copied());
            let mut keys = segments.chain(parts).filter(is_vertex).take(MOST).peekable();
            if keys.peek().is_none() || marks.len() >= MOST {
                continue;
            }
            if let Some(object) = self.parts(*handle) {
                marks.extend(keys.filter_map(|key| Some((object.vertex(key)?, false))));
            }
        }
        marks.extend(self.part_hover().filter(|(_, key)| is_vertex(key)).and_then(|(handle, key)| {
            Some((self.parts(handle)?.vertex(key)?, true))
        }));
        marks
    }

    /// World points of the picked faces and edges of `handle`,
    /// NaN-separated, for the selection highlight.
    pub fn picked_part_points(&self, handle: Handle) -> Option<Vec<[f64; 3]>> {
        let parts = self.session.picked_parts(handle)?;
        let object = self.parts(handle)?;
        let mut points = Vec::new();
        for &part in parts.keys() {
            for outline in object.outline(part) {
                points.extend(outline);
                points.push([f64::NAN; 3]);
            }
        }
        Some(points)
    }

    /// Halo of part `key` of `handle` for the hover.
    pub fn sub_halo(&mut self, handle: Handle, key: u32) -> Vec<crate::scene::WireModel> {
        use crate::scene::WireModel;
        let name = handle.value().to_string();
        if !self.session.document.get_entity(handle).is_some_and(|e| is_path_entity(e) || matches!(e, EntityType::Mesh(_))) {
            self.restore_solid_models(&[handle]);
        }
        self.parts(handle)
            .map_or(Vec::new(), |object| object.outline(key))
            .into_iter()
            .filter(|points| points.len() >= 2)
            .map(|points| WireModel::halo(&name, points, WireModel::hover()))
            .collect()
    }

    /// What part `key` of `handle` is and measures.
    pub fn measure_part(&self, handle: Handle, key: u32) -> SubMeasure {
        let mut out = SubMeasure::default();
        let entity = self.session.document.get_entity(handle);
        if let (Some(entity), Some(object)) = (entity, self.parts(handle)) {
            self.measure_key(handle, entity, &object, key, &mut out);
        }
        out
    }

    /// Add part `key` of `object` to `out`.
    fn measure_key(
        &self,
        handle: Handle,
        entity: &EntityType,
        object: &Parts,
        key: u32,
        out: &mut SubMeasure,
    ) {
        if key & SUB_PART_VERTEX != 0 {
            out.vertices += 1;
            out.vertex = object.vertex(key);
            return;
        }
        if let Parts::Path(path) = object {
            out.segments += 1;
            out.length += path.segment_length(key as usize);
            let points = path.segment(key as usize);
            out.ends = points.first().zip(points.last()).map(|(a, b)| (DVec3::from_array(*a), DVec3::from_array(*b)));
            return;
        }
        let index = key & !SUB_PART_EDGE;
        let body = self.models.solid_models.get(&handle);
        if key & SUB_PART_EDGE != 0 {
            out.edges += 1;
            let chords = |count| {
                let points = match (entity, body) {
                    (EntityType::Mesh(mesh), _) => object.mesh_vertices(key)
                        .into_iter()
                        .filter_map(|v| mesh_vertex(mesh, v).map(|p| p.to_array()))
                        .collect(),
                    (_, Some(body)) => ocs_solid::model::edge_points(body, index, count).unwrap_or_default(),
                    _ => Vec::new(),
                };
                (ocs_geom::space::polygon::chain_length(&points), points)
            };
            let (coarse, points) = chords(256);
            // The error of a chain of chords falls with the square of
            // their number: twice as many tell what is left of it.
            out.length += (4.0 * chords(512).0 - coarse) / 3.0;
            out.ends = points.first().zip(points.last()).map(|(a, b)| (DVec3::from_array(*a), DVec3::from_array(*b)));
        } else {
            out.faces += 1;
            out.area += match (entity, body) {
                (EntityType::Mesh(mesh), _) => {
                    let corners: Vec<DVec3> =
                        object.mesh_vertices(key).into_iter().filter_map(|v| mesh_vertex(mesh, v)).collect();
                    (2..corners.len())
                        .map(|k| (corners[k - 1] - corners[0]).cross(corners[k] - corners[0]))
                        .sum::<DVec3>()
                        .length()
                        * 0.5
                }
                (_, Some(body)) => ocs_solid::model::face_sheet(body, &[index])
                    .and_then(|sheet| ocs_solid::model::mass_properties(&sheet).ok())
                    .map_or(0.0, |found| found.area),
                _ => 0.0,
            };
        }
    }

    /// What the picked parts of `handles` are and measure.
    pub fn sub_measure(&self, handles: &[Handle]) -> SubMeasure {
        let set = &self.session.selection_set;
        let mut out = SubMeasure::default();
        for &handle in handles {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            let segments = set.sub_segments.get(&handle).into_iter().flatten().map(|key| *key as u32);
            let parts = set.sub_parts.get(&handle).into_iter().flat_map(|parts| parts.keys().copied());
            let mut keys = segments.chain(parts).peekable();
            if keys.peek().is_none() {
                continue;
            }
            let Some(object) = self.parts(handle) else {
                continue;
            };
            for key in keys {
                self.measure_key(handle, entity, &object, key, &mut out);
            }
        }
        if out.vertices != 1 || out.segments + out.edges + out.faces > 0 {
            out.vertex = None;
        }
        if out.segments + out.edges != 1 || out.vertices + out.faces > 0 {
            out.ends = None;
        }
        out
    }

    /// Every part of `handle` of the kinds `modes` names, each with a point
    /// of it: what [`Self::toggle_sub`] takes.
    pub fn sub_parts_of(&mut self, handle: Handle, modes: SubModes) -> Vec<(u32, DVec3)> {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return Vec::new();
        };
        let (vertices, edges, faces) =
            (modes.has(SubModes::VERTICES), modes.has(SubModes::EDGES), modes.has(SubModes::FACES));
        let mut keys: Vec<u32> = Vec::new();
        if let Some(path) = Path::of(entity) {
            let count = path.count();
            keys.extend((0..count).filter(|&k| edges && !path.segment(k).is_empty()).map(|k| k as u32));
            keys.extend((0..count).filter(|_| vertices).map(|k| (k | VERTEX) as u32));
        } else if let EntityType::Mesh(mesh) = entity {
            let of = |on: bool, count: usize, bit: u32| (0..count as u32).filter(move |_| on).map(move |k| k | bit);
            keys.extend(of(faces, mesh.faces.len(), 0));
            keys.extend(of(edges, crate::entities::mesh_edit::face_edges(mesh).len(), SUB_PART_EDGE));
            keys.extend(of(vertices, mesh.vertices.len(), SUB_PART_VERTEX));
        } else if is_brep_entity(entity) {
            self.restore_solid_models(&[handle]);
            if let Some(body) = self.models.solid_models.get(&handle) {
                keys.extend((0..body.faces.len() as u32).filter(|_| faces));
                keys.extend(
                    (0..body.edges.len() as u32)
                        .filter(|&k| edges && !ocs_solid::model::is_seam(body, k))
                        .map(|k| k | SUB_PART_EDGE),
                );
                keys.extend(corners(body).into_iter().filter(|_| vertices).map(|k| k | SUB_PART_VERTEX));
            }
        }
        // A point that names the part again: a corner is on several faces, and
        // on several edges.
        let Some(object) = self.parts(handle) else {
            return Vec::new();
        };
        let on_faces = match &object {
            Parts::Body(body) if faces => crate::scene::model::solid_model::face_points(body),
            _ => Default::default(),
        };
        keys.into_iter()
            .filter_map(|key| {
                let middle = || {
                    let outline = object.outline(key).into_iter().next()?;
                    let points: Vec<DVec3> =
                        outline.iter().filter(|p| p[0].is_finite()).map(|p| DVec3::from_array(*p)).collect();
                    let half = points.len() / 2;
                    Some(if points.len() == 2 { (points[0] + points[1]) * 0.5 } else { *points.get(half)? })
                };
                let on_face = on_faces.get(&key).map(|p| DVec3::from_array(*p));
                Some((key, object.vertex(key).or(on_face).or_else(middle)?))
            })
            .collect()
    }

    /// Make exactly `keys` ([`Self::sub_parts_of`]) of `handle` picked, or,
    /// with `add`, pick them beside what is.
    pub fn pick_subs(&mut self, handle: Handle, keys: &[(u32, DVec3)], add: bool) {
        if keys.is_empty() {
            return;
        }
        let path = self.session.document.get_entity(handle).is_some_and(is_path_entity);
        let set = &mut self.session.selection_set;
        let whole = set.selected.contains(&handle)
            && !set.sub_segments.contains_key(&handle)
            && !set.sub_parts.contains_key(&handle);
        if !add || whole || !set.selected.contains(&handle) {
            set.sub_segments.remove(&handle);
            set.sub_parts.remove(&handle);
        }
        if path {
            set.sub_segments.entry(handle).or_default().extend(keys.iter().map(|(key, _)| *key as usize));
        } else {
            set.sub_parts.entry(handle).or_default().extend(keys.iter().map(|(key, at)| (*key, at.to_array())));
        }
        self.select_entity(handle, false);
        self.session.bump_selection_set();
    }

    /// Take `keys` out of the picked parts of `handle`, and it out of the
    /// selection when none is left. An object selected whole stays.
    pub fn drop_subs(&mut self, handle: Handle, keys: &[(u32, DVec3)]) {
        let set = &mut self.session.selection_set;
        let mut left = None;
        if let Some(segments) = set.sub_segments.get_mut(&handle) {
            keys.iter().for_each(|(key, _)| {
                segments.remove(&(*key as usize));
            });
            left = Some(segments.len());
        } else if let Some(parts) = set.sub_parts.get_mut(&handle) {
            keys.iter().for_each(|(key, _)| {
                parts.remove(key);
            });
            left = Some(parts.len());
        }
        if left == Some(0) {
            set.sub_segments.remove(&handle);
            set.sub_parts.remove(&handle);
            self.deselect_entity(handle);
        }
        self.session.bump_selection_set();
    }

    /// Ctrl+window: the parts of `handle` a selection box catches join its
    /// picked parts, as a Ctrl+click picks one. A part is caught when it lies
    /// wholly inside the box (`min`..`max`, in the space `to_screen` maps to)
    /// or, for a crossing box, when it also just touches it. The edges of a
    /// caught face and the vertices of a caught edge are not taken beside it.
    /// `false` when none was caught.
    pub fn add_box_subs(
        &mut self,
        handle: Handle,
        to_screen: impl Fn(DVec3) -> [f64; 2],
        min: [f64; 2],
        max: [f64; 2],
        crossing: bool,
        modes: SubModes,
    ) -> bool {
        let inside =
            |p: [f64; 2]| p[0] >= min[0] && p[0] <= max[0] && p[1] >= min[1] && p[1] <= max[1];
        let corners = [min, [max[0], min[1]], max, [min[0], max[1]]];
        let crosses_box = |a: [f64; 2], b: [f64; 2]| {
            (0..4).any(|k| segments_cross(a, b, corners[k], corners[(k + 1) % 4]))
        };
        let mut caught: Vec<(u32, DVec3)> = Vec::new();
        // The sides of the faces caught, and the corners of every part caught.
        let mut sides: std::collections::HashSet<[[u64; 3]; 2]> = std::collections::HashSet::new();
        let mut covered: std::collections::HashSet<[u64; 3]> = std::collections::HashSet::new();
        let bits = |p: &[f64; 3]| p.map(f64::to_bits);
        let side = |pair: &[[f64; 3]]| {
            let ends = [bits(&pair[0]), bits(&pair[1])];
            [ends.iter().min().copied().unwrap_or_default(), ends.iter().max().copied().unwrap_or_default()]
        };
        let all = self.sub_parts_of(handle, modes);
        let Some(object) = self.parts(handle) else {
            return false;
        };
        for (key, at) in all {
            if let Some(vertex) = object.vertex(key) {
                if inside(to_screen(vertex)) && !covered.contains(&bits(&vertex.to_array())) {
                    caught.push((key, at));
                }
                continue;
            }
            let outline = object.outline(key);
            let points: Vec<&[f64; 3]> = outline.iter().flatten().filter(|p| p[0].is_finite()).collect();
            if points.is_empty() {
                continue;
            }
            let whole = points.iter().all(|p| inside(to_screen(DVec3::from_array(**p))));
            let touched = || {
                outline.iter().any(|line| {
                    let line: Vec<[f64; 2]> = line.iter().map(|p| to_screen(DVec3::from_array(*p))).collect();
                    line.iter().any(|p| inside(*p)) || line.windows(2).any(|pair| crosses_box(pair[0], pair[1]))
                })
            };
            if !(whole || crossing && touched()) {
                continue;
            }
            let pairs = || outline.iter().flat_map(|line| line.windows(2)).map(side);
            if key & SUB_PART_EDGE == 0 {
                sides.extend(pairs());
                caught.push((key, at));
            } else if !pairs().all(|pair| sides.contains(&pair)) {
                caught.push((key, at));
            }
            covered.extend(points.into_iter().map(bits));
        }
        self.pick_subs(handle, &caught, true);
        !caught.is_empty()
    }

    /// What is left of polyline `handle` once its picked segments (#3552) and
    /// vertices are erased: one open polyline per run of unpicked segments,
    /// or the polyline without the vertices, its neighbours joined; none when
    /// nothing is left. `None` when `handle` is not a polyline with picked
    /// parts, so it erases whole.
    // ponytail: a fit polyline still erases whole; its drawn vertices are not
    // the ones it is made from.
    pub fn polyline_without_picked_segments(
        &self,
        handle: Handle,
    ) -> Option<Vec<EntityType>> {
        let picked = self.session.picked_segments(handle)?;
        let entity = self.session.document.get_entity(handle)?;
        let path = Path::of(entity)?;
        let n = path.count();
        let entity_vertices = match entity {
            EntityType::LwPolyline(polyline) => polyline.vertices.len(),
            EntityType::Polyline2D(polyline) if polyline.flags.bits() & (2 | 4) == 0 => polyline.vertices.len(),
            EntityType::Polyline3D(polyline) => polyline.vertices.len(),
            _ => return None,
        };
        if n != entity_vertices {
            return None;
        }
        let segments = (0..n).take_while(|&k| !path.segment(k).is_empty()).count();
        let closed = segments == n && n > 0;
        let kept = |vertices: &mut Vec<usize>| vertices.retain(|k| !picked.contains(&(k % n | VERTEX)));
        if !picked.iter().any(|key| key & VERTEX == 0) {
            let mut vertices: Vec<usize> = (0..n).collect();
            kept(&mut vertices);
            return Some(polyline_of(entity, &vertices, closed && vertices.len() > 2).into_iter().collect());
        }
        // A closed polyline is walked from just after a picked segment, so
        // no run wraps past the start.
        let start = if closed {
            picked.iter().find(|&&key| key & VERTEX == 0).map_or(0, |&first| first + 1)
        } else {
            0
        };
        let mut pieces = Vec::new();
        let mut run: Vec<usize> = Vec::new();
        let mut flush = |run: &mut Vec<usize>| {
            let Some(&last) = run.last() else {
                return;
            };
            run.push(last + 1);
            kept(run);
            pieces.extend(polyline_of(entity, run, false));
            run.clear();
        };
        for step in 0..segments {
            // Counted on past the last vertex, so that a run across the start
            // stays one of neighbours.
            let k = start + step;
            if picked.contains(&(k % segments.max(1))) {
                flush(&mut run);
            } else {
                run.push(k);
            }
        }
        flush(&mut run);
        Some(pieces)
    }

    /// What is left of mesh `handle` once its picked faces, and the faces at
    /// its picked edges and vertices, are erased; empty when nothing is.
    /// `None` when `handle` is not a mesh with picked parts.
    pub fn mesh_without_picked_parts(&self, handle: Handle) -> Option<Vec<EntityType>> {
        let parts = self.session.picked_parts(handle)?;
        let Some(EntityType::Mesh(mesh)) = self.session.document.get_entity(handle) else {
            return None;
        };
        let object = Parts::Mesh(mesh, crate::entities::mesh_edit::face_edges(mesh));
        let around: Vec<Vec<usize>> = parts
            .keys()
            .filter(|part| **part & (SUB_PART_EDGE | SUB_PART_VERTEX) != 0)
            .map(|part| object.mesh_vertices(*part))
            .collect();
        let left = crate::entities::mesh_edit::without_faces(mesh, |face, vertices| {
            parts.contains_key(&(face as u32))
                || around.iter().any(|part| part.iter().all(|vertex| vertices.contains(vertex)))
        });
        Some(left.map(|v| EntityType::Mesh(Box::new(v))).into_iter().collect())
    }

    /// World points of the picked segments of `handle`, NaN-separated, for
    /// the selection highlight.
    pub fn picked_segment_points(&self, handle: Handle) -> Option<Vec<[f64; 3]>> {
        let segments = self.session.picked_segments(handle)?;
        let path = self.session.document.get_entity(handle).and_then(Path::of)?;
        let mut points = Vec::new();
        for &index in segments.iter().filter(|key| **key & VERTEX == 0) {
            points.extend(path.segment(index));
            points.push([f64::NAN; 3]);
        }
        Some(points)
    }

    /// Apply `transform` to just the picked parts of each partly selected
    /// polyline and mesh in `handles`: the vertices they are made of. Returns
    /// the handles left to transform whole.
    pub fn transform_picked_segments(
        &mut self,
        handles: &[Handle],
        transform: &EntityTransform,
    ) -> Vec<Handle> {
        let mut whole = Vec::with_capacity(handles.len());
        for &handle in handles {
            let Some(entity) = self.session.document.get_entity(handle) else {
                whole.push(handle);
                continue;
            };
            if let (Some(parts), EntityType::Mesh(mesh)) = (self.session.picked_parts(handle), entity) {
                let object = Parts::Mesh(mesh, crate::entities::mesh_edit::face_edges(mesh));
                let vertices: BTreeSet<usize> =
                    parts.keys().flat_map(|part| object.mesh_vertices(*part)).collect();
                let mut moved = mesh.clone();
                for index in vertices {
                    if let Some(at) = mesh_vertex(mesh, index) {
                        moved.vertices[index] = vector(transformed_point(at, transform));
                    }
                }
                self.update_entity(EntityType::Mesh(moved));
                continue;
            }
            let (Some(segments), Some(path)) = (self.session.picked_segments(handle), Path::of(entity)) else {
                whole.push(handle);
                continue;
            };
            let vertices: BTreeSet<usize> = segments.iter().flat_map(|&key| path.vertices_of(key)).collect();
            let mut moved = entity.clone();
            for index in vertices {
                let (Some(world), Some(vertex)) = (path.vertex(index), path.entity_vertex(index)) else {
                    continue;
                };
                let to = transformed_point(world, transform);
                let in_plane = || match &path {
                    Path::Planar(curve, _) => curve.plane.project(to.to_array()),
                    Path::Spatial { .. } => None,
                };
                match &mut moved {
                    EntityType::LwPolyline(polyline) => {
                        if let Some([x, y]) = in_plane() {
                            let location = &mut polyline.vertices[vertex].location;
                            (location.x, location.y) = (x, y);
                        }
                    }
                    EntityType::Polyline2D(polyline) => {
                        if let Some([x, y]) = in_plane() {
                            let location = &mut polyline.vertices[vertex].location;
                            (location.x, location.y) = (x, y);
                        }
                    }
                    EntityType::Polyline3D(polyline) => polyline.vertices[vertex].position = vector(to),
                    _ => {}
                }
            }
            self.update_entity(moved);
        }
        whole
    }

    /// Where each end of the picked edges and each picked vertex of solid
    /// `handle` is, and where `transform` puts it.
    pub fn picked_vertex_moves(&self, handle: Handle, transform: &EntityTransform) -> Vec<(DVec3, DVec3)> {
        let (Some(parts), Some(body)) =
            (self.session.picked_parts(handle), self.models.solid_models.get(&handle))
        else {
            return Vec::new();
        };
        let vertices: BTreeSet<u32> = parts
            .keys()
            .flat_map(|&part| {
                if part & SUB_PART_VERTEX != 0 {
                    vec![part & !SUB_PART_VERTEX]
                } else if part & SUB_PART_EDGE != 0 {
                    body.edges.get((part & !SUB_PART_EDGE) as usize).map_or(Vec::new(), |edge| edge.vertices.to_vec())
                } else {
                    Vec::new()
                }
            })
            .collect();
        vertices
            .into_iter()
            .filter_map(|index| {
                let from = DVec3::from_array(body.vertices.get(index as usize)?.point);
                Some((from, transformed_point(from, transform)))
            })
            .collect()
    }
}

fn vector(p: DVec3) -> document::types::Vector3 {
    document::types::Vector3::new(p.x, p.y, p.z)
}

fn transformed_point(at: DVec3, transform: &EntityTransform) -> DVec3 {
    let mut marker = EntityType::Point(document::entities::Point::at(vector(at)));
    crate::entities::dispatch::apply_transform(&mut marker, transform);
    match marker {
        EntityType::Point(marker) => DVec3::new(marker.location.x, marker.location.y, marker.location.z),
        _ => at,
    }
}

/// `entity` (a polyline) through its vertices `picked` only, which count on
/// past the last one of a closed polyline; `None` with fewer than two.
fn polyline_of(entity: &EntityType, picked: &[usize], closed: bool) -> Option<EntityType> {
    if picked.len() < 2 {
        return None;
    }
    let mut piece = entity.clone();
    let last = picked.len() - 1;
    // An arc goes with the next vertex it ran to.
    let straight = |k: usize| match k == last {
        true => !closed || picked[k] + 1 != picked[0] + total(entity),
        false => picked[k + 1] != picked[k] + 1,
    };
    match (&mut piece, entity) {
        (EntityType::LwPolyline(out), EntityType::LwPolyline(from)) => {
            out.is_closed = closed;
            out.vertices = picked.iter().map(|k| from.vertices[k % from.vertices.len()].clone()).collect();
            (0..=last).filter(|&k| straight(k)).for_each(|k| out.vertices[k].bulge = 0.0);
        }
        (EntityType::Polyline2D(out), EntityType::Polyline2D(from)) => {
            out.flags.set_closed(closed);
            out.vertices = picked.iter().map(|k| from.vertices[k % from.vertices.len()].clone()).collect();
            (0..=last).filter(|&k| straight(k)).for_each(|k| out.vertices[k].bulge = 0.0);
        }
        (EntityType::Polyline3D(out), EntityType::Polyline3D(from)) => {
            out.flags.closed = closed;
            out.vertices = picked.iter().map(|k| from.vertices[k % from.vertices.len()].clone()).collect();
        }
        _ => return None,
    }
    Some(piece)
}

fn total(entity: &EntityType) -> usize {
    Path::of(entity).map_or(0, |path| path.count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{LwPolyline, LwVertex};

    const EDGES: SubModes = SubModes(SubModes::EDGES);

    /// A closed square with an arc from its last vertex to its first loses its
    /// second side: the arc across the start stays, and a vertex erased
    /// beside it takes its arc along.
    #[test]
    fn an_arc_across_the_start_stays_when_a_side_is_erased() {
        let mut p = LwPolyline::new();
        p.vertices = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].map(|[x, y]| LwVertex::from_coords(x, y)).to_vec();
        p.vertices[3].bulge = 0.5;
        p.is_closed = true;
        let mut scene = Scene::new();
        let handle = scene.add_entity(EntityType::LwPolyline(p));
        let left = |scene: &Scene| -> Vec<(f64, f64, f64)> {
            match &scene.polyline_without_picked_segments(handle).unwrap()[..] {
                [EntityType::LwPolyline(p)] => {
                    p.vertices.iter().map(|v| (v.location.x, v.location.y, v.bulge)).collect()
                }
                other => panic!("one polyline, not {other:?}"),
            }
        };
        scene.toggle_sub(handle, 1, DVec3::ZERO);
        assert_eq!(left(&scene), [(10.0, 10.0, 0.0), (0.0, 10.0, 0.5), (0.0, 0.0, 0.0), (10.0, 0.0, 0.0)]);
        scene.toggle_sub(handle, 1, DVec3::ZERO);
        scene.toggle_sub(handle, SUB_PART_VERTEX, DVec3::ZERO);
        assert_eq!(left(&scene), [(10.0, 0.0, 0.0), (10.0, 10.0, 0.0), (0.0, 10.0, 0.0)]);
    }

    /// Ctrl+window (#748): a window takes the segments wholly inside it, a
    /// crossing box also those it touches; the polyline is selected with
    /// only them picked.
    #[test]
    fn a_box_picks_the_segments_it_catches() {
        let polyline = || {
            let mut p = LwPolyline::new();
            p.vertices = vec![
                LwVertex::from_coords(0.0, 0.0),
                LwVertex::from_coords(10.0, 0.0),
                LwVertex::from_coords(20.0, 0.0),
                LwVertex::from_coords(30.0, 0.0),
            ];
            EntityType::LwPolyline(p)
        };
        let to_screen = |p: DVec3| [p.x, p.y];

        let mut scene = Scene::new();
        let handle = scene.add_entity(polyline());
        assert!(scene.add_box_subs(handle, to_screen, [-1.0, -1.0], [21.0, 1.0], false, EDGES));
        let picked: Vec<usize> = scene.session.picked_segments(handle).unwrap().iter().copied().collect();
        assert_eq!(picked, [0, 1], "a window takes the segments wholly inside");

        let mut scene = Scene::new();
        let handle = scene.add_entity(polyline());
        assert!(scene.add_box_subs(handle, to_screen, [15.0, -1.0], [25.0, 1.0], true, EDGES));
        let picked: Vec<usize> = scene.session.picked_segments(handle).unwrap().iter().copied().collect();
        assert_eq!(picked, [1, 2], "a crossing box also takes the segments it touches");

        let mut scene = Scene::new();
        let handle = scene.add_entity(polyline());
        assert!(!scene.add_box_subs(handle, to_screen, [15.0, -1.0], [25.0, 1.0], false, EDGES));
        assert!(!scene.session.selection_set.selected.contains(&handle));
    }
}

#[cfg(test)]
mod mesh_part_tests {
    use super::*;
    use document::entities::MeshFace;
    use document::types::Vector3;

    /// Two unit squares side by side on the XY plane.
    fn two_squares() -> Mesh {
        let mut mesh = Mesh::new();
        mesh.vertices = [[0., 0.], [1., 0.], [2., 0.], [0., 1.], [1., 1.], [2., 1.]]
            .iter()
            .map(|p| Vector3::new(p[0], p[1], 0.0))
            .collect();
        mesh.faces = vec![MeshFace::new(vec![0, 1, 4, 3]), MeshFace::new(vec![1, 2, 5, 4])];
        mesh
    }

    #[test]
    fn a_mesh_pick_names_the_face_or_edge_under_it() {
        let mesh = two_squares();
        let finite = |points: &[[f64; 3]]| points.iter().filter(|p| p[0].is_finite()).count();
        let face = mesh_part_points(&mesh, DVec3::new(1.5, 0.5, 0.0), PartPick::Face).unwrap();
        assert_eq!(finite(&face), 8, "the second square's four sides");
        assert!(face.iter().filter(|p| p[0].is_finite()).all(|p| p[0] >= 1.0));
        let edge = mesh_part_points(&mesh, DVec3::new(1.5, 0.95, 0.0), PartPick::Edge).unwrap();
        assert_eq!(finite(&edge), 2);
        assert!(edge.iter().filter(|p| p[0].is_finite()).all(|p| p[1] == 1.0));
        // Edge-or-face takes the edge only close to it.
        let near = mesh_part_points(&mesh, DVec3::new(1.5, 0.98, 0.0), PartPick::EdgeOrFace).unwrap();
        assert_eq!(finite(&near), 2);
        let middle = mesh_part_points(&mesh, DVec3::new(1.5, 0.5, 0.0), PartPick::EdgeOrFace).unwrap();
        assert_eq!(finite(&middle), 8);

        // Smoothed, the face's outline follows the drawn surface: the edges
        // around the faces it became, all inside the cage face's span.
        let mut smooth = two_squares();
        smooth.subdivision_level = 2;
        let face = mesh_part_points(&smooth, DVec3::new(1.5, 0.5, 0.0), PartPick::Face).unwrap();
        assert_eq!(finite(&face), 2 * 16, "four sides of four edges each");
        assert!(face.iter().filter(|p| p[0].is_finite()).all(|p| p[0] >= 1.0 - 1e-9));
    }
}
