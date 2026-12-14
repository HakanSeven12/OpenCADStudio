//! Picking part of an object: Ctrl+click on a polyline selects the segment
//! under the cursor. The polyline joins the selection, only its picked
//! segments are highlighted, and MOVE / ROTATE / SCALE / MIRROR then change
//! just the vertices of those segments, stretching the neighbours.

use std::collections::BTreeSet;

use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{Curve, Polyline};
use ocs_geom::space::PlanarCurve;

use super::Scene;
use crate::entities::transform::EntityTransform;

/// The polyline whose segments a pick indexes, with the entity vertex each
/// of its vertices is: an LWPOLYLINE, or a heavy 2D POLYLINE along the curve
/// it draws (a fit polyline's generated vertices, never its frame).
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
    } else if polyline.closed && count > 2 {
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

/// The segment of `curve` nearest `point`.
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
    let (curve, _) = plain_polyline(entity)?;
    let points = segment_points(&curve, index);
    (points.len() >= 2).then_some(points)
}

fn nearest_segment(curve: &PlanarCurve, point: DVec3) -> Option<usize> {
    (0..vertex_count(curve))
        .filter_map(|index| {
            let distance = segment_points(curve, index)
                .windows(2)
                .map(|pair| {
                    let a = DVec3::from_array(pair[0]).truncate();
                    let b = DVec3::from_array(pair[1]).truncate();
                    let p = point.truncate();
                    let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-300))
                        .clamp(0.0, 1.0);
                    p.distance(a + (b - a) * t)
                })
                .fold(f64::INFINITY, f64::min);
            distance.is_finite().then_some((index, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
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

/// The face or edge of `body` a pick at `point` names, by index (an edge's
/// with [`ocs_session::SUB_PART_EDGE`] set).
fn brep_part_at(body: &ocs_solid::model::Brep, point: DVec3, part: PartPick, reach: Option<f64>) -> Option<u32> {
    let p = point.to_array();
    let edge = || ocs_solid::model::nearest_edge(body, p);
    let face = || ocs_solid::model::face_at_point(body, p, f64::INFINITY);
    match part {
        PartPick::Edge => edge().map(|edge| edge | ocs_session::SUB_PART_EDGE),
        PartPick::EdgeOrFace => {
            let face = face();
            let size = face
                .map(|face| crate::scene::model::solid_model::face_outline(body, face))
                .unwrap_or_default()
                .iter()
                .map(|outline| outline_size(outline))
                .fold(0.0, f64::max);
            let reach = reach.unwrap_or(EDGE_SHARE * size).min(EDGE_SHARE * size * 3.0);
            let close = edge().filter(|&edge| {
                ocs_solid::model::edge_points(body, edge, 48)
                    .is_some_and(|points| polyline_distance(point, &points) <= reach)
            });
            match close {
                Some(edge) => Some(edge | ocs_session::SUB_PART_EDGE),
                None => face,
            }
        }
        _ => face(),
    }
}

/// The outline of part `part` of `body` ([`brep_part_at`]).
fn brep_part_points(body: &ocs_solid::model::Brep, part: u32) -> Vec<Vec<[f64; 3]>> {
    if part & ocs_session::SUB_PART_EDGE != 0 {
        ocs_solid::model::edge_points(body, part & !ocs_session::SUB_PART_EDGE, 48).into_iter().collect()
    } else {
        crate::scene::model::solid_model::face_outline(body, part)
    }
}

/// The face or edge of subdivision mesh `mesh` a pick at `point` names, as
/// the mesh commands resolve it, outlined as the mesh is drawn.
fn mesh_part_points(mesh: &document::entities::Mesh, point: DVec3, part: PartPick) -> Option<Vec<[f64; 3]>> {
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

    /// Ctrl+click: toggle the segment of polyline `handle` nearest `point`
    /// and keep the polyline selected while any of its segments is. `false`
    /// when `handle` is not a polyline.
    pub fn toggle_sub_segment(&mut self, handle: Handle, point: DVec3) -> bool {
        let Some((curve, _)) = self.session.document.get_entity(handle).and_then(plain_polyline) else {
            return false;
        };
        let nearest = nearest_segment(&curve, point);
        let Some(index) = nearest else {
            return false;
        };
        if !self.session.selection_set.selected.contains(&handle) {
            self.session.selection_set.sub_segments.remove(&handle);
        }
        let segments = self.session.selection_set.sub_segments.entry(handle).or_default();
        if !segments.remove(&index) {
            segments.insert(index);
        }
        if segments.is_empty() {
            self.session.selection_set.sub_segments.remove(&handle);
            self.deselect_entity(handle);
        } else {
            self.select_entity(handle, false);
        }
        self.session.bump_selection_set();
        true
    }

    /// Ctrl+click on a solid: toggle the face or edge under `point` and keep
    /// the solid selected while any part of it is. `false` when `handle` is
    /// not a solid, surface or region, or nothing of it is there.
    pub fn toggle_sub_part(&mut self, handle: Handle, point: DVec3) -> bool {
        if !matches!(
            self.session.document.get_entity(handle),
            Some(EntityType::Solid3D(_) | EntityType::Region(_) | EntityType::Surface(_))
        ) {
            return false;
        }
        let reach = self.edge_reach();
        self.restore_solid_models(&[handle]);
        let Some(part) = self
            .models
            .solid_models
            .get(&handle)
            .and_then(|body| brep_part_at(body, point, PartPick::EdgeOrFace, reach))
        else {
            return false;
        };
        if !self.session.selection_set.selected.contains(&handle) {
            self.session.selection_set.sub_parts.remove(&handle);
        }
        let parts = self.session.selection_set.sub_parts.entry(handle).or_default();
        if parts.remove(&part).is_none() {
            parts.insert(part, point.to_array());
        }
        if parts.is_empty() {
            self.session.selection_set.sub_parts.remove(&handle);
            self.deselect_entity(handle);
        } else {
            self.select_entity(handle, false);
        }
        self.session.bump_selection_set();
        true
    }

    /// World points of the picked faces and edges of `handle`,
    /// NaN-separated, for the selection highlight.
    pub fn picked_part_points(&self, handle: Handle) -> Option<Vec<[f64; 3]>> {
        let parts = self.session.picked_parts(handle)?;
        let body = self.models.solid_models.get(&handle)?;
        let mut points = Vec::new();
        for &part in parts.keys() {
            for outline in brep_part_points(body, part) {
                points.extend(outline);
                points.push([f64::NAN; 3]);
            }
        }
        Some(points)
    }

    /// Ctrl+window: the segments of polyline `handle` a selection box
    /// catches join its picked segments, as a Ctrl+click picks one. A
    /// segment is caught when it lies wholly inside the box (`min`..`max`,
    /// in the space `to_screen` maps to) or, for a crossing box, when it
    /// also just touches it. `false` when none was caught.
    pub fn add_box_sub_segments(
        &mut self,
        handle: Handle,
        to_screen: impl Fn(DVec3) -> [f64; 2],
        min: [f64; 2],
        max: [f64; 2],
        crossing: bool,
    ) -> bool {
        let Some((curve, _)) = self.session.document.get_entity(handle).and_then(plain_polyline) else {
            return false;
        };
        let inside =
            |p: [f64; 2]| p[0] >= min[0] && p[0] <= max[0] && p[1] >= min[1] && p[1] <= max[1];
        let corners = [min, [max[0], min[1]], max, [min[0], max[1]]];
        let crosses_box = |a: [f64; 2], b: [f64; 2]| {
            (0..4).any(|k| segments_cross(a, b, corners[k], corners[(k + 1) % 4]))
        };
        let caught: Vec<usize> = (0..vertex_count(&curve))
            .filter(|&index| {
                let points: Vec<[f64; 2]> = segment_points(&curve, index)
                    .into_iter()
                    .map(|p| to_screen(DVec3::from_array(p)))
                    .collect();
                if points.is_empty() {
                    return false;
                }
                if points.iter().all(|p| inside(*p)) {
                    return true;
                }
                crossing
                    && (points.iter().any(|p| inside(*p))
                        || points.windows(2).any(|pair| crosses_box(pair[0], pair[1])))
            })
            .collect();
        if caught.is_empty() {
            return false;
        }
        if !self.session.selection_set.selected.contains(&handle) {
            self.session.selection_set.sub_segments.remove(&handle);
        }
        self.session.selection_set.sub_segments.entry(handle).or_default().extend(caught);
        self.select_entity(handle, false);
        self.session.bump_selection_set();
        true
    }

    /// What is left of LWPOLYLINE `handle` once its picked segments are
    /// erased (#3552): one open polyline per run of unpicked segments, none
    /// when every segment was picked. `None` when `handle` is not a
    /// lightweight polyline with picked segments, so it erases whole.
    // ponytail: heavy 2D polylines still erase whole; map `plain_polyline`'s
    // drawn vertices back to theirs if that is asked for.
    pub fn polyline_without_picked_segments(
        &self,
        handle: Handle,
    ) -> Option<Vec<EntityType>> {
        let picked = self.session.picked_segments(handle)?;
        let Some(EntityType::LwPolyline(polyline)) = self.session.document.get_entity(handle) else {
            return None;
        };
        let n = polyline.vertices.len();
        let segments = if polyline.is_closed { n } else { n.saturating_sub(1) };
        // A closed polyline is walked from just after a picked segment, so
        // no run wraps past the start.
        let start = if polyline.is_closed {
            picked.iter().next().map_or(0, |&first| first + 1)
        } else {
            0
        };
        let mut pieces = Vec::new();
        let mut run: Vec<usize> = Vec::new();
        let mut flush = |run: &mut Vec<usize>| {
            let Some(&last) = run.last() else {
                return;
            };
            let mut piece = polyline.clone();
            piece.is_closed = false;
            piece.vertices = run.iter().map(|&k| polyline.vertices[k % n].clone()).collect();
            let mut end = polyline.vertices[(last + 1) % n].clone();
            end.bulge = 0.0;
            piece.vertices.push(end);
            pieces.push(EntityType::LwPolyline(piece));
            run.clear();
        };
        for step in 0..segments {
            let k = (start + step) % segments.max(1);
            if picked.contains(&k) {
                flush(&mut run);
            } else {
                run.push(k);
            }
        }
        flush(&mut run);
        Some(pieces)
    }

    /// World points of the picked segments of `handle`, NaN-separated, for
    /// the selection highlight.
    pub fn picked_segment_points(&self, handle: Handle) -> Option<Vec<[f64; 3]>> {
        let segments = self.session.picked_segments(handle)?;
        let (curve, _) = self.session.document.get_entity(handle).and_then(plain_polyline)?;
        let mut points = Vec::new();
        for &index in segments {
            points.extend(segment_points(&curve, index));
            points.push([f64::NAN; 3]);
        }
        Some(points)
    }

    /// Apply `transform` to just the vertices of the picked segments of each
    /// partly selected polyline in `handles`. Returns the handles left to
    /// transform whole.
    pub fn transform_picked_segments(
        &mut self,
        handles: &[Handle],
        transform: &EntityTransform,
    ) -> Vec<Handle> {
        let mut whole = Vec::with_capacity(handles.len());
        for &handle in handles {
            let (Some(segments), Some((curve, entity_index))) = (
                self.session.picked_segments(handle),
                self.session.document.get_entity(handle).and_then(plain_polyline),
            ) else {
                whole.push(handle);
                continue;
            };
            let Curve::Polyline(polyline) = &curve.curve else {
                whole.push(handle);
                continue;
            };
            let count = polyline.vertices.len();
            let vertices: BTreeSet<usize> = segments
                .iter()
                .flat_map(|&index| [index, (index + 1) % count])
                .collect();
            let mut moved_to = Vec::with_capacity(vertices.len());
            for index in vertices {
                let world = curve.plane.point_at(polyline.vertices[index].position);
                let mut marker = EntityType::Point(document::entities::Point::at(
                    document::types::Vector3::new(world[0], world[1], world[2]),
                ));
                crate::entities::dispatch::apply_transform(&mut marker, transform);
                let EntityType::Point(marker) = marker else {
                    continue;
                };
                let location = marker.location;
                if let Some(at) = curve.plane.project([location.x, location.y, location.z]) {
                    moved_to.push((entity_index[index], at));
                }
            }
            let Some(mut moved) = self.session.document.get_entity(handle).cloned() else {
                continue;
            };
            for (index, [x, y]) in moved_to {
                match &mut moved {
                    EntityType::LwPolyline(polyline) => {
                        let location = &mut polyline.vertices[index].location;
                        (location.x, location.y) = (x, y);
                    }
                    EntityType::Polyline2D(polyline) => {
                        let location = &mut polyline.vertices[index].location;
                        (location.x, location.y) = (x, y);
                    }
                    _ => {}
                }
            }
            self.update_entity(moved);
        }
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{LwPolyline, LwVertex};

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
        assert!(scene.add_box_sub_segments(handle, to_screen, [-1.0, -1.0], [21.0, 1.0], false));
        let picked: Vec<usize> = scene.session.picked_segments(handle).unwrap().iter().copied().collect();
        assert_eq!(picked, [0, 1], "a window takes the segments wholly inside");

        let mut scene = Scene::new();
        let handle = scene.add_entity(polyline());
        assert!(scene.add_box_sub_segments(handle, to_screen, [15.0, -1.0], [25.0, 1.0], true));
        let picked: Vec<usize> = scene.session.picked_segments(handle).unwrap().iter().copied().collect();
        assert_eq!(picked, [1, 2], "a crossing box also takes the segments it touches");

        let mut scene = Scene::new();
        let handle = scene.add_entity(polyline());
        assert!(!scene.add_box_sub_segments(handle, to_screen, [15.0, -1.0], [25.0, 1.0], false));
        assert!(!scene.session.selection_set.selected.contains(&handle));
    }
}

#[cfg(test)]
mod mesh_part_tests {
    use super::*;
    use document::entities::{Mesh, MeshFace};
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
