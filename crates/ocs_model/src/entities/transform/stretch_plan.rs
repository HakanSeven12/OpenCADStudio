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

    pub fn is_translate(&self) -> bool {
        matches!(self, Self::Translate)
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

/// Every point an entity can stretch, with a stable id and its world position.
///
/// This is the point set the commit mutates. Keeping it here (rather than in a
/// highlight heuristic) is what makes a highlight mean "this will move".
pub fn stretchable_points(entity: &document::EntityType) -> Vec<StretchPoint> {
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
                        world: DVec3::new(
                            vertex.location.x,
                            vertex.location.y,
                            world.elevation,
                        ),
                    })
                    .collect(),
                None => Vec::new(),
            }
        }
        EntityType::Polyline2D(polyline) => polyline
            .vertices
            .iter()
            .enumerate()
            .map(|(k, vertex)| v(k as i32, &vertex.location))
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
        EntityType::Insert(insert) => {
            // The commit moves `insert_point` (OCS), but highlight and grips
            // show its WCS position. Plan in WCS so those agree.
            let normal = insert.normal;
            let (x, y, z) = super::ocs_point_to_wcs(
                (insert.insert_point.x, insert.insert_point.y, insert.insert_point.z),
                (normal.x, normal.y, normal.z),
            );
            vec![StretchPoint {
                id: -1,
                world: DVec3::new(x, y, z),
            }]
        }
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
        EntityType::Wipeout(wipeout) => {
            crate::entities::raster_image::wipeout_boundary(wipeout)
                .into_iter()
                .enumerate()
                .map(|(k, p)| StretchPoint {
                    id: k as i32,
                    world: DVec3::new(p[0], p[1], wipeout.insertion_point.z),
                })
                .collect()
        }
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
        _ => Vec::new(),
    }
}

/// Whether `point` of `handle` was taken out with Shift.
fn is_excluded(exclusions: &[(Handle, DVec3)], handle: Handle, point: DVec3) -> bool {
    exclusions.iter().any(|(owner, removed)| {
        *owner == handle && (removed - point).length() <= point_epsilon(point)
    })
}

/// Decide, once, what STRETCH will do to `entity`.
///
/// `whole` is a set of handles whose entire entity moves; `exclusions` are
/// Shift-removed points (keyed by world position at the UI boundary but
/// resolved to stable point ids here).
pub fn plan_stretch(
    entity: &document::EntityType,
    handle: Handle,
    areas: &CompiledStretchAreas<'_>,
    whole: &HashSet<Handle>,
    exclusions: &[(Handle, DVec3)],
) -> StretchPlan {
    let is_whole = whole.contains(&handle);
    let has_exclusions = exclusions.iter().any(|(owner, _)| *owner == handle);
    if is_whole && !has_exclusions {
        return StretchPlan::Translate;
    }
    let points: Vec<StretchPoint> = stretchable_points(entity)
        .into_iter()
        .filter(|point| {
            (is_whole || areas.contains(point.world)) && !is_excluded(exclusions, handle, point.world)
        })
        .collect();
    if points.is_empty() {
        StretchPlan::Untouched
    } else {
        StretchPlan::Vertices(points)
    }
}

/// Plan against a plain "contains" predicate (used for whole-selection probes
/// and previews that do not have a compiled area list).
pub fn plan_stretch_with_predicate(
    entity: &document::EntityType,
    handle: Handle,
    contains: &dyn Fn(DVec3) -> bool,
    whole: &HashSet<Handle>,
    exclusions: &[(Handle, DVec3)],
) -> StretchPlan {
    let is_whole = whole.contains(&handle);
    let has_exclusions = exclusions.iter().any(|(owner, _)| *owner == handle);
    if is_whole && !has_exclusions {
        return StretchPlan::Translate;
    }
    let points: Vec<StretchPoint> = stretchable_points(entity)
        .into_iter()
        .filter(|point| {
            (is_whole || contains(point.world)) && !is_excluded(exclusions, handle, point.world)
        })
        .collect();
    if points.is_empty() {
        StretchPlan::Untouched
    } else {
        StretchPlan::Vertices(points)
    }
}
