//! The single "will this point move?" decision for STRETCH.
//!
//! Highlights, temporary grips, inferred-constraint references, undo capacity
//! and the geometry mutation all read the same [`StretchPlan`]. There is no
//! second screen-space or wire-key-vertex heuristic that can disagree with the
//! points the commit actually moves.

use std::collections::HashSet;

use document::Handle;
use glam::DVec3;

use super::stretch_area::CompiledStretchAreas;

/// Stable identifier of a stretchable point inside one entity.
///
/// Non-negative values are the entity's own vertex/grip index where one
/// exists; `-1` is a single anchor/center point and `-2` is a secondary point
/// (aligned text's second point, dimension text position).
pub type StretchPointId = i32;

/// A world-space point that a STRETCH operation would move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StretchPoint {
    pub id: StretchPointId,
    pub world: DVec3,
}

/// A point taken out of a STRETCH set with Shift, addressed by stable id
/// rather than by its world position. Storing an id means two coincident
/// vertices are distinct, and a later move cannot make the exclusion drift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StretchExclusion {
    pub handle: Handle,
    pub point: StretchPointId,
}

impl StretchExclusion {
    pub fn new(handle: Handle, point: StretchPointId) -> Self {
        Self { handle, point }
    }
}

/// What STRETCH will do to one entity. Computed once, before any visual or
/// geometry work, and reused for every downstream decision.
#[derive(Clone, Debug, PartialEq)]
pub enum StretchPlan {
    /// Nothing in this entity is inside the areas — skip it everywhere.
    Untouched,
    /// The whole entity translates (whole-selected, no per-point exclusions).
    Translate,
    /// Exactly these points move; every other point stays put.
    Vertices(Vec<StretchPoint>),
}

impl StretchPlan {
    pub fn moves_any(&self) -> bool {
        !matches!(self, Self::Untouched)
    }

    /// Whether a world point is one this plan moves. Used for highlights,
    /// grip filtering and the mutation predicate — the same answer in all
    /// three places.
    pub fn moves_point(&self, point: DVec3) -> bool {
        match self {
            Self::Untouched => false,
            Self::Translate => true,
            Self::Vertices(points) => points
                .iter()
                .any(|p| (p.world - point).length() <= point_epsilon(p.world)),
        }
    }

    /// Ids of the moving points, for inferred-constraint references.
    pub fn point_ids(&self) -> Vec<StretchPointId> {
        match self {
            Self::Untouched | Self::Translate => Vec::new(),
            Self::Vertices(points) => points.iter().map(|p| p.id).collect(),
        }
    }
}

/// Coordinate magnitude matters at UTM magnitudes: an absolute 1e-9 is below
/// round-off there, so scale the match radius with the point's magnitude.
#[inline]
fn point_epsilon(point: DVec3) -> f64 {
    let magnitude = point.x.abs().max(point.y.abs()).max(point.z.abs()).max(1.0);
    (magnitude * 1.0e-12).max(1.0e-9)
}

/// Resolve a world-space grip position back to the entity's stable point id.
/// Used at the UI boundary (Shift+click) so the command stores ids from then
/// on. Returns `None` when the position is not one of the entity's
/// stretchable points.
pub fn stretch_point_id_at(entity: &document::EntityType, world: DVec3) -> Option<StretchPointId> {
    stretchable_points(entity)
        .into_iter()
        .map(|point| (point, (point.world - world).length()))
        .filter(|(point, distance)| *distance <= point_epsilon(point.world))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(point, _)| point.id)
}

/// Every point an entity can stretch, with a stable id and its world position.
///
/// This is the point set the commit mutates. Keeping it here (rather than in a
/// highlight heuristic) is what makes a highlight mean "this will move".
pub fn stretchable_points(entity: &document::EntityType) -> Vec<StretchPoint> {
    let mut points = stored_points(entity);
    if let Some(normal) = stored_plane(entity) {
        for point in &mut points {
            let stored = (point.world.x, point.world.y, point.world.z);
            point.world = super::ocs_point_to_wcs(stored, normal).into();
        }
    }
    points
}

/// The grips STRETCH moves one by one, with their world positions, of an object
/// that keeps its own shape rules when a grip is dragged.
pub fn stretch_grips(entity: &document::EntityType) -> Vec<(usize, DVec3)> {
    use document::EntityType;

    match entity {
        // A triangle has three grips and still stores a fourth corner.
        EntityType::Solid(solid) => crate::entities::solid::wcs_corners(solid)
            .into_iter()
            .map(DVec3::from_array)
            .enumerate()
            .collect(),
        EntityType::Face3D(_) | EntityType::MLine(_) => crate::entities::dispatch::grips(entity)
            .into_iter()
            .map(|grip| (grip.id, grip.world))
            .collect(),
        EntityType::AttributeDefinition(definition) => {
            let mut grips: Vec<_> = crate::entities::dispatch::grips(entity)
                .into_iter()
                .map(|grip| (grip.id, grip.world))
                .collect();
            // Either point moves the whole text, unless it runs between them.
            if !crate::entities::attribute::is_two_point(definition) {
                grips.drain(..grips.len().saturating_sub(1));
            }
            grips
        }
        EntityType::MultiLeader(leader) => crate::entities::multileader::stretch_grips(leader),
        _ => Vec::new(),
    }
}

/// The world position of the one point that holds an object STRETCH moves as
/// a whole.
pub fn stretch_anchor(entity: &document::EntityType) -> Option<DVec3> {
    use document::EntityType;

    let at = |p: &document::types::Vector3| Some(DVec3::new(p.x, p.y, p.z));
    match entity {
        EntityType::Ray(ray) => at(&ray.base_point),
        EntityType::XLine(line) => at(&line.base_point),
        EntityType::Table(table) => at(&table.insertion_point),
        EntityType::Tolerance(tolerance) => at(&tolerance.insertion_point),
        EntityType::RasterImage(image) => at(&image.insertion_point),
        EntityType::Underlay(underlay) => at(&underlay.insertion_point),
        // Stored in its own plane; the grip is where it shows.
        EntityType::Shape(_) => {
            crate::entities::dispatch::grips(entity).first().map(|grip| grip.world)
        }
        _ => None,
    }
}

/// The normal of an object that keeps its points in the coordinates of its
/// own plane, when those are not world coordinates. An object facing down
/// has them mirrored.
pub fn stored_plane(entity: &document::EntityType) -> Option<(f64, f64, f64)> {
    use document::EntityType;

    let normal = match entity {
        EntityType::Circle(circle) => circle.normal,
        EntityType::Hatch(hatch) => hatch.normal,
        EntityType::Insert(insert) => insert.normal,
        EntityType::Polyline2D(polyline) => polyline.normal,
        EntityType::Text(text) => text.normal,
        // A level polyline is read in world coordinates, whichever way it
        // faces.
        EntityType::LwPolyline(polyline)
            if crate::entities::curve::lwpolyline_world_xy(polyline).is_none() =>
        {
            polyline.normal
        }
        _ => return None,
    };
    (normal != document::types::Vector3::UNIT_Z).then_some((normal.x, normal.y, normal.z))
}

/// The points of [`stretchable_points`] as the object stores them, see
/// [`stored_plane`].
fn stored_points(entity: &document::EntityType) -> Vec<StretchPoint> {
    use document::entities::Dimension;
    use document::EntityType;

    let v = |id, p: &document::types::Vector3| StretchPoint {
        id,
        world: DVec3::new(p.x, p.y, p.z),
    };
    match entity {
        EntityType::Line(line) => vec![v(0, &line.start), v(1, &line.end)],
        EntityType::LwPolyline(polyline) => {
            match crate::entities::curve::lwpolyline_world_xy(polyline) {
                Some(world) => world
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(k, vertex)| StretchPoint {
                        id: k as i32,
                        world: DVec3::new(vertex.location.x, vertex.location.y, world.elevation),
                    })
                    .collect(),
                // On a side plane the vertices stay in its coordinates.
                None => polyline
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(k, vertex)| StretchPoint {
                        id: k as i32,
                        world: DVec3::new(
                            vertex.location.x,
                            vertex.location.y,
                            polyline.elevation,
                        ),
                    })
                    .collect(),
            }
        }
        EntityType::Polyline2D(polyline) => polyline
            .vertices
            .iter()
            .enumerate()
            .map(|(k, vertex)| StretchPoint {
                id: k as i32,
                world: DVec3::new(vertex.location.x, vertex.location.y, polyline.elevation),
            })
            .collect(),
        EntityType::Polyline(polyline) => polyline
            .vertices
            .iter()
            .enumerate()
            .map(|(k, vertex)| v(k as i32, &vertex.location))
            .collect(),
        EntityType::Polyline3D(polyline) => polyline
            .vertices
            .iter()
            .enumerate()
            .map(|(k, vertex)| v(k as i32, &vertex.position))
            .collect(),
        EntityType::Arc(arc) => [arc.start_point_wcs(), arc.end_point_wcs()]
            .into_iter()
            .enumerate()
            .map(|(k, p)| StretchPoint {
                id: k as i32,
                world: DVec3::new(p.x, p.y, p.z),
            })
            .collect(),
        EntityType::Circle(circle) => vec![v(-1, &circle.center)],
        EntityType::Ellipse(ellipse) => vec![v(-1, &ellipse.center)],
        EntityType::Insert(insert) => vec![v(-1, &insert.insert_point)],
        EntityType::Point(point) => vec![v(0, &point.location)],
        EntityType::MText(text) => vec![v(0, &text.insertion_point)],
        EntityType::Text(text) => match &text.alignment_point {
            Some(alignment) => vec![v(0, &text.insertion_point), v(1, alignment)],
            None => vec![v(0, &text.insertion_point)],
        },
        EntityType::Viewport(viewport) => crate::entities::viewport::stretch_corners(viewport)
            .into_iter()
            .enumerate()
            .map(|(k, p)| StretchPoint {
                id: k as i32,
                world: p,
            })
            .collect(),
        EntityType::Spline(spline) => spline
            .control_points
            .iter()
            .chain(spline.fit_points.iter())
            .enumerate()
            .map(|(k, p)| v(k as i32, p))
            .collect(),
        EntityType::Wipeout(wipeout) => crate::entities::raster_image::wipeout_boundary(wipeout)
            .into_iter()
            .enumerate()
            .map(|(k, p)| StretchPoint {
                id: k as i32,
                world: DVec3::new(p[0], p[1], wipeout.insertion_point.z),
            })
            .collect(),
        EntityType::Hatch(hatch) => crate::entities::hatch::stretch_boundary_vertices(hatch)
            .into_iter()
            .map(|(id, world)| StretchPoint {
                id: id as i32,
                world,
            })
            .collect(),
        EntityType::Dimension(dimension) => {
            let mut points = Vec::new();
            let mut push = |id: i32, p: &document::types::Vector3| {
                points.push(v(id, p));
            };
            match &**dimension {
                Dimension::Linear(d) => {
                    push(0, &d.first_point);
                    push(1, &d.second_point);
                    push(2, &d.definition_point);
                }
                Dimension::Aligned(d) => {
                    push(0, &d.first_point);
                    push(1, &d.second_point);
                    push(2, &d.definition_point);
                }
                Dimension::Radius(d) => {
                    push(0, &d.angle_vertex);
                    push(2, &d.definition_point);
                }
                Dimension::Diameter(d) => {
                    push(0, &d.angle_vertex);
                    push(2, &d.definition_point);
                }
                Dimension::Angular2Ln(d) => {
                    push(0, &d.angle_vertex);
                    push(1, &d.first_point);
                    push(2, &d.second_point);
                    push(3, &d.definition_point);
                }
                Dimension::Angular3Pt(d) => {
                    push(0, &d.angle_vertex);
                    push(1, &d.first_point);
                    push(2, &d.second_point);
                    push(3, &d.definition_point);
                }
                Dimension::Ordinate(d) => {
                    push(0, &d.feature_location);
                    push(1, &d.leader_endpoint);
                }
                Dimension::Arc(d) => {
                    push(0, &d.definition_point);
                    push(1, &d.first_extension_point);
                    push(2, &d.second_extension_point);
                    push(3, &d.center_point);
                    if d.has_leader {
                        push(4, &d.first_leader_point);
                        push(5, &d.second_leader_point);
                    }
                }
                Dimension::LargeRadial(d) => {
                    push(0, &d.definition_point);
                    push(1, &d.chord_point);
                    push(2, &d.override_center);
                    push(3, &d.jog_point);
                }
            }
            let text = dimension.base().text_middle_point;
            if text.x * text.x + text.y * text.y + text.z * text.z > 1e-16 {
                push(-2, &text);
            }
            points
        }
        EntityType::Leader(leader) => leader
            .vertices
            .iter()
            .enumerate()
            .map(|(k, vertex)| v(k as i32, vertex))
            .collect(),
        _ => match stretch_anchor(entity) {
            Some(world) => vec![StretchPoint { id: -1, world }],
            None => stretch_grips(entity)
                .into_iter()
                .map(|(id, world)| StretchPoint {
                    id: id as i32,
                    world,
                })
                .collect(),
        },
    }
}

/// Whether stable point `id` of `handle` was taken out with Shift.
fn is_excluded(exclusions: &[StretchExclusion], handle: Handle, id: StretchPointId) -> bool {
    exclusions
        .iter()
        .any(|excluded| excluded.handle == handle && excluded.point == id)
}

/// Decide, once, what STRETCH will do to `entity`.
///
/// `whole` is a set of handles whose entire entity moves; `exclusions` are
/// Shift-removed points addressed by stable id.
pub fn plan_stretch(
    entity: &document::EntityType,
    handle: Handle,
    areas: &CompiledStretchAreas<'_>,
    whole: &HashSet<Handle>,
    exclusions: &[StretchExclusion],
) -> StretchPlan {
    let is_whole = whole.contains(&handle);
    let has_exclusions = exclusions.iter().any(|excluded| excluded.handle == handle);
    if is_whole && !has_exclusions {
        return StretchPlan::Translate;
    }
    let points: Vec<StretchPoint> = stretchable_points(entity)
        .into_iter()
        .filter(|point| {
            (is_whole || areas.contains(point.world)) && !is_excluded(exclusions, handle, point.id)
        })
        .collect();
    if points.is_empty() {
        StretchPlan::Untouched
    } else {
        StretchPlan::Vertices(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::transform::StretchArea;
    use document::entities::Line;
    use document::types::Vector3;

    fn area(min: [f64; 2], max: [f64; 2]) -> StretchArea {
        StretchArea::box_world(
            DVec3::new(min[0], min[1], 0.0),
            DVec3::new(max[0], max[1], 0.0),
        )
    }

    #[test]
    fn a_polyline_on_a_side_plane_offers_its_vertices_where_they_show() {
        use document::entities::{LwPolyline, LwVertex};
        use document::types::Vector2;

        let mut polyline = LwPolyline::new();
        // Its plane is the one at Y = -7, with X along X and Y along Z.
        polyline.normal = Vector3::new(0.0, -1.0, 0.0);
        polyline.elevation = 7.0;
        polyline.vertices = [(0.0, 0.0), (30.0, 0.0), (30.0, 20.0)]
            .iter()
            .map(|&(x, y)| LwVertex::new(Vector2::new(x, y)))
            .collect();
        let points = stretchable_points(&document::EntityType::LwPolyline(polyline));
        let expected = [[0.0, -7.0, 0.0], [30.0, -7.0, 0.0], [30.0, -7.0, 20.0]];
        assert_eq!(points.len(), 3);
        for (point, expected) in points.iter().zip(expected) {
            assert!(point.world.distance(DVec3::from_array(expected)) < 1e-9, "{point:?}");
        }
    }

    fn line() -> document::EntityType {
        document::EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ))
    }

    #[test]
    fn only_points_inside_an_area_are_planned() {
        let entity = line();
        let a = area([5.0, -1.0], [15.0, 1.0]);
        let compiled = CompiledStretchAreas::new(std::slice::from_ref(&a));
        let plan = plan_stretch(&entity, Handle::new(1), &compiled, &HashSet::new(), &[]);
        assert_eq!(plan.point_ids(), vec![1]);
        assert!(plan.moves_point(DVec3::new(10.0, 0.0, 0.0)));
        assert!(!plan.moves_point(DVec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn a_missed_area_leaves_the_entity_untouched() {
        let entity = line();
        let a = area([20.0, -1.0], [30.0, 1.0]);
        let compiled = CompiledStretchAreas::new(std::slice::from_ref(&a));
        let plan = plan_stretch(&entity, Handle::new(1), &compiled, &HashSet::new(), &[]);
        assert_eq!(plan, StretchPlan::Untouched);
        assert!(!plan.moves_any());
    }

    #[test]
    fn whole_selection_translates_unless_points_are_removed() {
        let entity = line();
        let handle = Handle::new(1);
        let compiled = CompiledStretchAreas::new(&[]);
        let whole: HashSet<Handle> = std::iter::once(handle).collect();
        assert_eq!(
            plan_stretch(&entity, handle, &compiled, &whole, &[]),
            StretchPlan::Translate
        );
        let excluded = [StretchExclusion::new(handle, 0)];
        let plan = plan_stretch(&entity, handle, &compiled, &whole, &excluded);
        assert_eq!(
            plan.point_ids(),
            vec![1],
            "the Shift-removed start stays put"
        );
    }

    #[test]
    fn coincident_points_are_excluded_one_at_a_time() {
        // A closed polyline's first and last vertex can sit at the same world
        // point. Keying by index keeps the Shift+click unambiguous.
        let entity = document::EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(0.0, 0.0, 0.0),
        ));
        let handle = Handle::new(2);
        let compiled = CompiledStretchAreas::new(&[]);
        let whole: HashSet<Handle> = std::iter::once(handle).collect();
        let excluded = [StretchExclusion::new(handle, 0)];
        let plan = plan_stretch(&entity, handle, &compiled, &whole, &excluded);
        assert_eq!(plan.point_ids(), vec![1]);
    }

    #[test]
    fn a_grip_position_resolves_to_its_point_id_at_utm_magnitudes() {
        let entity = document::EntityType::Line(Line::from_points(
            Vector3::new(5_000_000.0, 6_000_000.0, 0.0),
            Vector3::new(5_000_010.0, 6_000_000.0, 0.0),
        ));
        assert_eq!(
            stretch_point_id_at(&entity, DVec3::new(5_000_000.0, 6_000_000.0, 0.0)),
            Some(0)
        );
        assert_eq!(
            stretch_point_id_at(&entity, DVec3::new(5_000_010.0, 6_000_000.0, 0.0)),
            Some(1)
        );
        assert_eq!(
            stretch_point_id_at(&entity, DVec3::new(5_000_005.0, 0.0, 0.0)),
            None
        );
    }
}
