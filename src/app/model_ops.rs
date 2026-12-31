// Solid modelling on Solidcore and exact ACIS persistence.

use document::{
    entities::{AcisData, EntityCommon, Region, Solid3D, Surface, SurfaceData, SurfaceKind, Wire},
    objects::{SolidHistoryBoolean, SolidHistoryOperation},
    EntityType, Handle,
};
use iced::Task;
use ocs_solid::model::{self, Brep, Error as ModelError};
use std::collections::{HashMap, HashSet};

use super::Message;
use crate::modules::model::boolean_cmd::BoolOp;
use crate::scene::model::solid_history;
use crate::scene::model::solid_model::{self, Bool};

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnionEntityKind {
    Solid,
    Region,
    Surface,
}

impl UnionEntityKind {
    fn from_entity(entity: &EntityType) -> Option<Self> {
        Some(match entity {
            EntityType::Solid3D(_) => Self::Solid,
            EntityType::Region(_) => Self::Region,
            EntityType::Surface(_) => Self::Surface,
            _ => return None,
        })
    }
}

fn subtract_entity_kind(entity: &EntityType, convert_meshes: bool) -> Option<UnionEntityKind> {
    UnionEntityKind::from_entity(entity).or_else(|| {
        (convert_meshes
            && matches!(
                entity,
                EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_)
            ))
        .then_some(UnionEntityKind::Solid)
    })
}

struct UnionGroup {
    kind: UnionEntityKind,
    handles: Vec<Handle>,
}

struct PreparedUnion {
    kind: UnionEntityKind,
    handles: Vec<Handle>,
    body: Brep,
    common: EntityCommon,
}

struct SubtractGroup {
    kind: UnionEntityKind,
    plane: Option<ocs_geom::space::Plane>,
    bases: Vec<Handle>,
    cutters: Vec<Handle>,
}

type PreparedSolidDisplay = (
    crate::scene::model::mesh_model::MeshLodSet,
    Vec<Wire>,
    [f64; 3],
);

struct PreparedSubtract {
    bases: Vec<Handle>,
    cutters: Vec<Handle>,
    result: Option<(Handle, EntityType, Brep, PreparedSolidDisplay)>,
}

struct PreparedSlice {
    retained: Handle,
    entity: EntityType,
    body: Brep,
    display: PreparedSolidDisplay,
    extra: Option<(EntityType, Brep)>,
}

enum ModelSliceTool {
    Plane(ocs_geom::space::Plane),
    Surface(Brep),
}

/// A body cut in two: the part on the tool's positive side (in front of it) and the part
/// behind.
struct Slice {
    positive: Brep,
    negative: Brep,
}

impl ModelSliceTool {
    fn side(&self, point: [f64; 3]) -> Option<f64> {
        match self {
            Self::Plane(plane) => plane.distance_to(point),
            Self::Surface(surface) => model::sheet_side(surface, point),
        }
    }

    fn split(&self, body: &Brep) -> Result<Option<Slice>, ModelError> {
        let parts = match self {
            Self::Plane(plane) => {
                let normal = plane.normal().ok_or(ModelError::Argument)?;
                model::slice(body, plane.origin, normal)?
            }
            Self::Surface(surface) => model::split_by_sheet(body, surface, 0)?,
        };
        Ok(parts.map(|(negative, positive)| Slice { positive, negative }))
    }

    /// Whether `body`, which a cutting plane misses, lies on its positive side. `None` for a
    /// surface, which has no side for what stands beyond its edges, and for a body that lies in
    /// the plane.
    fn side_of_missed(&self, body: &Brep) -> Option<bool> {
        let Self::Plane(plane) = self else {
            return None;
        };
        // All of the body is on one side, so any point of it clear of the plane tells which.
        // The middle of its box can be on the other side of a slanting plane.
        let tolerance = coplanar_tolerance(body);
        let clear = |point: [f64; 3]| plane.distance_to(point).filter(|d| d.abs() > tolerance);
        body.vertices
            .iter()
            .find_map(|vertex| clear(vertex.point))
            // No vertex off the plane: a ball, or a dome that stands on it.
            .or_else(|| clear(model::mass_properties(body).ok()?.centroid))
            .map(|distance| distance > 0.0)
    }
}

/// The objects SLICE cuts.
struct SliceOperands {
    handles: Vec<Handle>,
    bodies: rustc_hash::FxHashMap<Handle, Brep>,
    /// The meshes that do not close a volume.
    open_meshes: Vec<Handle>,
}

/// What SLICE makes of the selected bodies.
struct SolidSlices {
    prepared: Vec<PreparedSlice>,
    /// Missed bodies on the side that is kept, and on the one that is not.
    kept: Vec<Handle>,
    erased: Vec<Handle>,
}

/// What SLICE leaves of the selected open meshes.
#[derive(Default)]
struct OpenMeshSlices {
    /// The meshes the plane crosses: the piece that takes the mesh's place, and the other one
    /// when both sides are kept.
    cut: Vec<(Handle, document::entities::Mesh, Option<document::entities::Mesh>)>,
    /// Missed meshes on the side that is kept.
    kept: Vec<Handle>,
    /// Missed meshes on the side that is not.
    erased: Vec<Handle>,
}

struct IntersectGroup {
    kind: UnionEntityKind,
    plane: Option<ocs_geom::space::Plane>,
    handles: Vec<Handle>,
}

/// The object an INTERSECT group is kept in, with the common part.
struct IntersectReplacement {
    retained: Handle,
    entity: EntityType,
    body: Brep,
    display: PreparedSolidDisplay,
}

struct PreparedIntersect {
    handles: Vec<Handle>,
    /// `None` where the group has nothing in common: all of it goes.
    replacement: Option<IntersectReplacement>,
}

fn inherited_common(source: &EntityCommon) -> EntityCommon {
    let mut result = EntityCommon::new();
    result.layer = source.layer.clone();
    result.color = source.color;
    result.line_weight = source.line_weight;
    result.linetype = source.linetype.clone();
    result.linetype_handle = source.linetype_handle;
    result.linetype_scale = source.linetype_scale;
    result.transparency = source.transparency;
    result.color_name = source.color_name.clone();
    result.invisible = source.invisible;
    result.color_book_handle = source.color_book_handle;
    result.full_visual_style_handle = source.full_visual_style_handle;
    result.face_visual_style_handle = source.face_visual_style_handle;
    result.edge_visual_style_handle = source.edge_visual_style_handle;
    result.material_flags = source.material_flags;
    result.material_handle = source.material_handle;
    result.shadow_flags = source.shadow_flags;
    result.plotstyle_flags = source.plotstyle_flags;
    result.plotstyle_handle = source.plotstyle_handle;
    result
}

fn union_bodies(kind: UnionEntityKind, bodies: Vec<Brep>) -> Result<Brep, ModelError> {
    if kind == UnionEntityKind::Solid {
        return model::union_all(&bodies);
    }
    model::union_regions(&bodies)
}

/// How far apart two planes may lie and still be one, for a body of `size`.
fn coplanar_tolerance(body: &Brep) -> f64 {
    (model::size(body) * 1e-9).max(1e-9)
}

fn planar_body_plane(body: &Brep) -> Option<ocs_geom::space::Plane> {
    let mut faces = 0..body.faces.len() as u32;
    let first = model::planar_face_profile(body, faces.next()?)?.plane;
    let first_normal = glam::DVec3::from_array(first.normal()?);
    let tolerance = coplanar_tolerance(body);
    faces
        .all(|face| {
            let Some(profile) = model::planar_face_profile(body, face) else {
                return false;
            };
            let Some(normal) = profile.plane.normal() else {
                return false;
            };
            first_normal.dot(glam::DVec3::from_array(normal)).abs() >= 1.0 - 1e-9
                && first
                    .distance_to(profile.plane.origin)
                    .is_some_and(|distance| distance.abs() <= tolerance * 4.0)
        })
        .then_some(first)
}

fn coplanar_bodies(plane: ocs_geom::space::Plane, body: &Brep) -> bool {
    let Some(other) = planar_body_plane(body) else {
        return false;
    };
    let Some(one_normal) = plane.normal().map(glam::DVec3::from_array) else {
        return false;
    };
    let Some(other_normal) = other.normal().map(glam::DVec3::from_array) else {
        return false;
    };
    let tolerance = coplanar_tolerance(body);
    one_normal.dot(other_normal).abs() >= 1.0 - 1e-9
        && plane
            .distance_to(other.origin)
            .is_some_and(|distance| distance.abs() <= tolerance * 4.0)
}

fn subtract_bodies(
    kind: UnionEntityKind,
    plane: Option<ocs_geom::space::Plane>,
    bases: Vec<Brep>,
    cutters: Vec<Brep>,
) -> Result<Brep, ModelError> {
    if kind != UnionEntityKind::Solid && plane.is_none() {
        return Err(ModelError::Unsupported("regions or surfaces that do not lie in one plane"));
    }
    if kind != UnionEntityKind::Solid {
        return model::subtract_regions(&bases, &cutters);
    }
    // Cutters are united and taken away in one pass: a plate drilled with a hundred holes is
    // cut once, not a hundred times.
    let united = model::union_all(&bases)?;
    model::subtract_all(&united, &cutters)?.ok_or(ModelError::Empty)
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["SECTIONCULL"]
});

/// Why Solidcore refused a modelling step, for the command line.
pub(super) fn modelling_error(error: &ModelError) -> String {
    match error {
        ModelError::Empty => crate::t!("Nothing is left of the solid.").into_owned(),
        ModelError::NotSolid => crate::t!("The result is not a valid solid.").into_owned(),
        ModelError::NoRoom => crate::t!("There is no room for the result: use a smaller value.").into_owned(),
        ModelError::WallsTouch => crate::t!("The walls of the result would touch: use a smaller value.").into_owned(),
        ModelError::Unsupported(what) => crate::tf!("Not supported: {}", what).into_owned(),
        ModelError::EdgeNotBlendable { reason: model::Unblendable::Smooth, .. } => {
            crate::t!("The faces beside this edge already meet smoothly: there is nothing to round or bevel.").into_owned()
        }
        other => other.to_string(),
    }
}

pub(super) fn entity_with_boolean_body(mut source: EntityType, body: &Brep) -> Option<EntityType> {
    let document = crate::scene::convert::acis_export::solid_to_sat(body)?;
    let wires = solid_model::edge_wires(body);
    if matches!(
        &source,
        EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_)
    ) {
        let mut solid = Solid3D::new();
        solid.common = source.common().clone();
        source = EntityType::Solid3D(Box::new(solid));
    }
    match &mut source {
        EntityType::Solid3D(entity) => {
            entity.wires = wires;
            entity.silhouettes.clear();
            entity.history_handle = None;
            entity.set_sat_document(&document);
        }
        EntityType::Region(entity) => {
            entity.wires = wires;
            entity.silhouettes.clear();
            entity.history_handle = None;
            entity.set_sat_document(&document);
        }
        EntityType::Surface(entity) => {
            entity.wires = wires;
            entity.silhouettes.clear();
            entity.history_handle = None;
            if entity.kind != SurfaceKind::Plane {
                entity.kind = SurfaceKind::Generic;
                entity.surface_data = SurfaceData::Generic;
            }
            entity.acis_data = AcisData::from_sat(&document.to_sat_string());
        }
        _ => return None,
    }
    Some(source)
}

fn entity_with_history_body(mut source: EntityType, body: &Brep) -> Option<EntityType> {
    let document = crate::scene::convert::acis_export::solid_to_sat(body)?;
    let wires = solid_model::edge_wires(body);
    match &mut source {
        EntityType::Solid3D(entity) => {
            entity.wires = wires;
            entity.silhouettes.clear();
            entity.set_sat_document(&document);
        }
        EntityType::Surface(entity) => {
            entity.wires = wires;
            entity.silhouettes.clear();
            if entity.kind != SurfaceKind::Plane {
                entity.kind = SurfaceKind::Generic;
                entity.surface_data = SurfaceData::Generic;
            }
            entity.acis_data = AcisData::from_sat(&document.to_sat_string());
        }
        _ => return None,
    }
    Some(source)
}

enum IntersectBodyOutcome {
    Area(Brep),
    Touching,
    Disjoint,
}

fn intersect_bodies(kind: UnionEntityKind, bodies: Vec<Brep>) -> Result<IntersectBodyOutcome, ModelError> {
    if kind == UnionEntityKind::Solid {
        let mut operands = bodies.into_iter();
        let mut result = operands.next().ok_or(ModelError::Empty)?;
        for operand in operands {
            match solid_model::boolean_result(Bool::Intersect, &result, &operand)? {
                Some(shared) if !shared.faces.is_empty() => result = shared,
                _ => return Ok(IntersectBodyOutcome::Disjoint),
            }
        }
        return Ok(IntersectBodyOutcome::Area(result));
    }
    Ok(match model::intersect_regions(&bodies)? {
        model::PlanarIntersection::Area(body) => IntersectBodyOutcome::Area(body),
        model::PlanarIntersection::Touching => IntersectBodyOutcome::Touching,
        model::PlanarIntersection::Disjoint => IntersectBodyOutcome::Disjoint,
    })
}

impl super::OpenCADStudio {
    /// Add a solid and register its persistent B-rep.
    pub(super) fn add_solid_model(
        &mut self,
        entity: EntityType,
        solid: Brep,
        history: SolidHistoryOperation,
    ) -> Handle {
        self.add_solid_model_inner(entity, solid, history, true)
    }

    pub(super) fn add_solid_model_preserving_style(
        &mut self,
        entity: EntityType,
        solid: Brep,
        history: SolidHistoryOperation,
    ) -> Handle {
        self.add_solid_model_inner(entity, solid, history, false)
    }

    fn add_solid_model_inner(
        &mut self,
        mut entity: EntityType,
        solid: Brep,
        history: SolidHistoryOperation,
        apply_creation_style: bool,
    ) -> Handle {
        let i = self.active_tab;
        let EntityType::Solid3D(inner) = &mut entity else {
            return Handle::NULL;
        };
        if apply_creation_style {
            inner.common.plotstyle_flags = 2;
        }
        inner.wires = solid_model::edge_wires(&solid);
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&solid) else {
            self.command_line
                .push_error(crate::t!("The solid could not be encoded as ACIS.").as_ref());
            return Handle::NULL;
        };
        inner.set_sat_document(&document);
        let handle = if apply_creation_style {
            self.commit_entity_handle(entity)
        } else {
            self.commit_entity_handle_preserve_style(entity)
        };
        let Some(handle) = handle else {
            return Handle::NULL;
        };
        let require_complete = matches!(history, SolidHistoryOperation::Loft(_));
        self.tabs[i].scene.create_solid_history(handle, history);
        if !self.tabs[i].scene.register_solid_model(handle, solid)
            || (require_complete
                && self.tabs[i]
                    .scene
                    .models.meshes
                    .get(&handle)
                    .is_none_or(|mesh| !mesh.complete))
        {
            // A command result is not successful until it has renderable
            // geometry. Roll the new entity back so DELOBJ cannot consume a
            // visible source in exchange for an invisible result.
            self.tabs[i].scene.rollback_new_entities(&[handle]);
            return Handle::NULL;
        }
        handle
    }

    /// Add an open sheet body as a persistent Surface entity and register its
    /// exact B-rep for shaded and wireframe display.
    pub(super) fn add_surface_model(&mut self, entity: EntityType, surface: Brep) -> Handle {
        self.add_surface_model_inner(entity, surface, true)
    }

    pub(super) fn add_surface_model_with_history(
        &mut self,
        entity: EntityType,
        surface: Brep,
        history: SolidHistoryOperation,
    ) -> Handle {
        let i = self.active_tab;
        let handle = self.add_surface_model_inner(entity, surface, true);
        if handle.is_null() {
            return handle;
        }
        if !self.tabs[i].scene.create_solid_history(handle, history) {
            self.tabs[i].scene.rollback_new_entities(&[handle]);
            return Handle::NULL;
        }
        handle
    }

    pub(super) fn add_surface_model_preserving_style(&mut self, entity: EntityType, surface: Brep) -> Handle {
        self.add_surface_model_inner(entity, surface, false)
    }

    pub(super) fn add_surface_model_inner(
        &mut self,
        mut entity: EntityType,
        surface: Brep,
        apply_creation_style: bool,
    ) -> Handle {
        let i = self.active_tab;
        let EntityType::Surface(inner) = &mut entity else {
            return Handle::NULL;
        };
        if apply_creation_style {
            inner.common.plotstyle_flags = 2;
        }
        inner.wires = solid_model::edge_wires(&surface);
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&surface) else {
            self.command_line
                .push_error(crate::t!("The surface could not be encoded as ACIS.").as_ref());
            return Handle::NULL;
        };
        inner.acis_data = document::entities::AcisData::from_sat(&document.to_sat_string());
        let handle = if apply_creation_style {
            self.commit_entity_handle(entity)
        } else {
            self.commit_entity_handle_preserve_style(entity)
        };
        let Some(handle) = handle else {
            return Handle::NULL;
        };
        let require_complete = self.tabs[i].scene.session.document.get_entity(handle).is_some_and(|entity|
            matches!(entity, EntityType::Surface(value) if value.kind == document::entities::SurfaceKind::Lofted));
        if !self.tabs[i].scene.register_solid_model(handle, surface)
            || (require_complete
                && self.tabs[i]
                    .scene
                    .models.meshes
                    .get(&handle)
                    .is_none_or(|mesh| !mesh.complete))
        {
            self.tabs[i].scene.rollback_new_entities(&[handle]);
            return Handle::NULL;
        }
        handle
    }

    pub(super) fn add_region_model(&mut self, region: Region, body: Brep) -> Handle {
        self.add_region_model_inner(region, body, false)
    }

    pub(super) fn add_region_model_preserving_style(&mut self, region: Region, body: Brep) -> Handle {
        self.add_region_model_inner(region, body, true)
    }

    fn add_region_model_inner(
        &mut self,
        mut region: Region,
        body: Brep,
        preserve_style: bool,
    ) -> Handle {
        let i = self.active_tab;
        region.wires = solid_model::edge_wires(&body);
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
            self.command_line
                .push_error(crate::t!("The region could not be encoded as ACIS.").as_ref());
            return Handle::NULL;
        };
        region.set_sat_document(&document);
        let entity = EntityType::Region(Box::new(region));
        let handle = if preserve_style {
            self.commit_entity_handle_preserve_style(entity)
        } else {
            self.commit_entity_handle(entity)
        };
        let Some(handle) = handle else {
            return Handle::NULL;
        };
        if !self.tabs[i].scene.register_solid_model(handle, body) {
            self.tabs[i].scene.rollback_new_entities(&[handle]);
            return Handle::NULL;
        }
        handle
    }

    fn selected_solid_handles(&mut self) -> Vec<Handle> {
        let i = self.active_tab;
        let mut handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .filter(|handle| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(*handle),
                    Some(EntityType::Solid3D(_))
                )
            })
            .collect();
        self.tabs[i].scene.restore_solid_models(&handles);
        handles.retain(|handle| self.tabs[i].scene.models.solid_models.contains_key(handle));
        handles
    }

    fn selected_union_groups(&self) -> Vec<UnionGroup> {
        let scene = &self.tabs[self.active_tab].scene;
        let mut groups: Vec<UnionGroup> = Vec::new();
        for handle in scene.selected_handles_in_order() {
            if scene.is_layer_locked(handle) {
                continue;
            }
            let Some(kind) = scene
                .session.document
                .get_entity(handle)
                .and_then(UnionEntityKind::from_entity)
            else {
                continue;
            };
            if let Some(group) = groups.iter_mut().find(|group| group.kind == kind) {
                group.handles.push(handle);
            } else {
                groups.push(UnionGroup {
                    kind,
                    handles: vec![handle],
                });
            }
        }
        groups
    }

    pub(super) fn union_ready(&self) -> bool {
        self.selected_union_groups()
            .iter()
            .any(|group| group.handles.len() >= 2)
    }

    pub(super) fn intersect_ready(&self) -> bool {
        self.union_ready()
    }

    fn selected_intersect_handles(&self) -> Vec<Handle> {
        let scene = &self.tabs[self.active_tab].scene;
        scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !scene.is_layer_locked(*handle))
            .filter(|handle| {
                scene
                    .session.document
                    .get_entity(*handle)
                    .and_then(UnionEntityKind::from_entity)
                    .is_some()
            })
            .collect()
    }

    fn intersect_groups(
        &self,
        handles: &[Handle],
        bodies: &HashMap<Handle, Brep>,
    ) -> Vec<IntersectGroup> {
        let scene = &self.tabs[self.active_tab].scene;
        let mut groups = Vec::<IntersectGroup>::new();
        for handle in handles {
            let Some(kind) = scene
                .session.document
                .get_entity(*handle)
                .and_then(UnionEntityKind::from_entity)
            else {
                continue;
            };
            let plane = (kind != UnionEntityKind::Solid)
                .then(|| planar_body_plane(&bodies[handle]))
                .flatten();
            if let Some(group) = groups.iter_mut().find(|group| {
                group.kind == kind
                    && if kind == UnionEntityKind::Solid {
                        true
                    } else {
                        match (group.plane, plane) {
                            (Some(group_plane), Some(_)) => {
                                coplanar_bodies(group_plane, &bodies[handle])
                            }
                            (None, None) => true,
                            _ => false,
                        }
                    }
            }) {
                group.handles.push(*handle);
            } else {
                groups.push(IntersectGroup {
                    kind,
                    plane,
                    handles: vec![*handle],
                });
            }
        }
        groups.retain(|group| group.handles.len() >= 2);
        groups
    }

    fn replace_solid_body_with_fillet(
        &mut self,
        handle: Handle,
        source: &Brep,
        result: Brep,
        edges: &[u32],
        radius: f64,
    ) -> bool {
        let i = self.active_tab;
        let Some(display) = self.tabs[i]
            .scene
            .prepare_solid_model_display(handle, &result)
            .filter(|display| display.0.complete)
        else {
            self.command_line.push_error(crate::t!("The result could not be displayed completely. The original edge body was retained.").as_ref());
            return false;
        };
        let ordered = (0..source.edges.len() as u32).collect::<Vec<_>>();
        let Some(history_edges) = edges
            .iter()
            .map(|edge| {
                ordered
                    .iter()
                    .position(|candidate| candidate == edge)
                    .and_then(|ordinal| i32::try_from(ordinal).ok())
            })
            .collect::<Option<Vec<_>>>()
        else {
            self.command_line
                .push_error(crate::t!("A selected edge no longer belongs to the body.").as_ref());
            return false;
        };

        self.push_undo_snapshot(i, "FILLETEDGE");
        // A solid without history stays without one, as in the reference.
        let has_history = self.tabs[i]
            .scene
            .session.document
            .solid_history_graph(handle)
            .is_some();
        if has_history
            && !self.tabs[i]
                .scene
                .append_solid_history(handle, solid_history::fillet_op(history_edges, radius))
        {
            self.command_line
                .push_error(crate::t!("The fillet history could not be recorded.").as_ref());
            return false;
        }
        if has_history {
            let _ = self.tabs[i].scene.apply_solid_history_choice(
                handle,
                solid_history::PROP_HISTORY,
                "Record",
            );
        }
        let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle).cloned() else {
            return false;
        };
        let Some(entity) = entity_with_history_body(entity, &result) else {
            return false;
        };
        if !self.tabs[i].scene.update_entity(entity) {
            self.command_line
                .push_error(crate::t!("The edge body could not be updated.").as_ref());
            return false;
        }
        self.tabs[i]
            .scene
            .register_prepared_solid_model(handle, result, display);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(handle, false);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        true
    }

    fn replace_edge_body_with_chamfer(
        &mut self,
        handle: Handle,
        source: &Brep,
        result: Brep,
        edges: &[u32],
        base_face: u32,
        [base_distance, other_distance]: [f64; 2],
    ) -> bool {
        let i = self.active_tab;
        let Some(display) = self.tabs[i]
            .scene
            .prepare_solid_model_display(handle, &result)
            .filter(|display| display.0.complete)
        else {
            self.command_line.push_error(crate::t!("The result could not be displayed completely. The original edge body was retained.").as_ref());
            return false;
        };
        let ordered_edges = (0..source.edges.len() as u32).collect::<Vec<_>>();
        let Some(history_edges) = edges
            .iter()
            .map(|edge| {
                ordered_edges
                    .iter()
                    .position(|candidate| candidate == edge)
                    .and_then(|ordinal| i32::try_from(ordinal).ok())
            })
            .collect::<Option<Vec<_>>>()
        else {
            self.command_line
                .push_error(crate::t!("A selected edge no longer belongs to the body.").as_ref());
            return false;
        };
        let Some(history_face) = (0..source.faces.len() as u32)
            .position(|candidate| candidate == base_face)
            .and_then(|ordinal| i32::try_from(ordinal).ok())
        else {
            self.command_line.push_error(
                crate::t!("The selected base face no longer belongs to the body.").as_ref(),
            );
            return false;
        };

        self.push_undo_snapshot(i, "CHAMFEREDGE");
        let has_history = self.tabs[i]
            .scene
            .session.document
            .solid_history_graph(handle)
            .is_some();
        if has_history
            && !self.tabs[i].scene.append_solid_history(
                handle,
                solid_history::chamfer_op(
                    history_edges,
                    history_face,
                    base_distance,
                    other_distance,
                ),
            )
        {
            self.command_line
                .push_error(crate::t!("The chamfer history could not be recorded.").as_ref());
            return false;
        }
        if has_history {
            let _ = self.tabs[i].scene.apply_solid_history_choice(
                handle,
                solid_history::PROP_HISTORY,
                "Record",
            );
        }
        let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle).cloned() else {
            return false;
        };
        let Some(entity) = entity_with_history_body(entity, &result) else {
            return false;
        };
        if !self.tabs[i].scene.update_entity(entity) {
            self.command_line
                .push_error(crate::t!("The edge body could not be updated.").as_ref());
            return false;
        }
        self.tabs[i]
            .scene
            .register_prepared_solid_model(handle, result, display);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(handle, false);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        true
    }

    pub(super) fn solid_edge_blend(
        &mut self,
        handle: Handle,
        edges: &[u32],
        base_face: Option<u32>,
        value: f64,
        other_value: f64,
        fillet: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, handle) {
            return Task::none();
        }
        if !matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(EntityType::Solid3D(_) | EntityType::Surface(_))
        ) {
            self.command_line
                .push_error(crate::t!("Select a 3D solid or surface edge.").as_ref());
            return Task::none();
        }
        self.tabs[i].scene.restore_solid_models(&[handle]);
        let Some(body) = self.tabs[i].scene.models.solid_models.get(&handle).cloned() else {
            self.command_line
                .push_error(crate::t!("The solid geometry could not be restored.").as_ref());
            return Task::none();
        };
        let label = if fillet { "FILLETEDGE" } else { "CHAMFEREDGE" };
        let updated = if fillet {
            let result = match model::fillet(&body, edges, value) {
                Ok(result) => result,
                Err(error) => {
                    self.command_line.push_error(&format!("{label}: {}", modelling_error(&error)));
                    return Task::none();
                }
            };
            self.replace_solid_body_with_fillet(handle, &body, result, edges, value)
        } else {
            let Some(base_face) = base_face else {
                self.command_line
                    .push_error(crate::t!("CHAMFEREDGE: select a base face edge.").as_ref());
                return Task::none();
            };
            let result = match model::chamfer(&body, edges, base_face, value, other_value) {
                Ok(result) => result,
                Err(error) => {
                    self.command_line.push_error(&format!("{label}: {}", modelling_error(&error)));
                    return Task::none();
                }
            };
            self.replace_edge_body_with_chamfer(
                handle,
                &body,
                result,
                edges,
                base_face,
                [value, other_value],
            )
        };
        if updated {
            if !fillet {
                self.tabs[i].scene.session.document.header.chamfer_distance_a = value;
                self.tabs[i].scene.session.document.header.chamfer_distance_b = other_value;
            }
            self.command_line
                .push_output(crate::tf!("{label}: solid updated.").as_ref());
        }
        Task::none()
    }

    pub(super) fn solid_shell(
        &mut self,
        handle: Handle,
        actions: &[crate::command::ShellFaceAction],
        distance: f64,
    ) -> Task<Message> {
        use crate::command::ShellFaceAction;

        let i = self.active_tab;
        if self.reject_locked_edit(i, handle) {
            return Task::none();
        }
        if !matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(EntityType::Solid3D(_))
        ) {
            self.command_line
                .push_error(crate::t!("Select a 3D solid.").as_ref());
            return Task::none();
        }
        if !distance.is_finite() || distance.abs() <= f64::EPSILON {
            self.command_line
                .push_error(crate::t!("The shell offset distance must be nonzero.").as_ref());
            return Task::none();
        }

        self.tabs[i].scene.restore_solid_models(&[handle]);
        let Some(body) = self.tabs[i].scene.models.solid_models.get(&handle).cloned() else {
            self.command_line
                .push_error(crate::t!("The solid geometry could not be restored.").as_ref());
            return Task::none();
        };

        let all_faces = (0..body.faces.len() as u32).collect::<Vec<_>>();
        let mut removed = HashSet::new();
        for action in actions {
            match *action {
                ShellFaceAction::Remove(point) => {
                    let Some(face) = model::face_at_point(&body, point.to_array(), model::size(&body) * 1e-6 + 1e-9)
                    else {
                        self.command_line.push_error(
                            crate::t!("A selected face could not be resolved.").as_ref(),
                        );
                        return Task::none();
                    };
                    removed.insert(face);
                }
                ShellFaceAction::Add(point) => {
                    let Some(face) = model::face_at_point(&body, point.to_array(), model::size(&body) * 1e-6 + 1e-9)
                    else {
                        self.command_line.push_error(
                            crate::t!("A selected face could not be resolved.").as_ref(),
                        );
                        return Task::none();
                    };
                    removed.remove(&face);
                }
                ShellFaceAction::RemoveAll => removed.extend(all_faces.iter().copied()),
                ShellFaceAction::AddAll => removed.clear(),
            }
        }
        let removed = removed.into_iter().collect::<Vec<_>>();

        // SHELL's distance is positive inward; Solidcore's thickness negative inward.
        let result = match model::shell(&body, &removed, -distance) {
            Ok(result) => result,
            Err(ModelError::NoRoom) => {
                self.command_line.push_error(
                    crate::t!("The offset removes all material. Use a smaller distance or add a face back.").as_ref(),
                );
                return Task::none();
            }
            Err(error) => {
                self.command_line.push_error(&format!(
                    "{} {}",
                    crate::t!("The shell could not be constructed from the selected solid and distance."),
                    modelling_error(&error)
                ));
                return Task::none();
            }
        };

        let Some(source) = self.tabs[i].scene.session.document.get_entity(handle).cloned() else {
            return Task::none();
        };
        let Some(entity) = entity_with_boolean_body(source, &result) else {
            self.command_line
                .push_error(crate::t!("The result could not be encoded as ACIS.").as_ref());
            return Task::none();
        };
        let Some(display) = self.tabs[i]
            .scene
            .prepare_solid_model_display(handle, &result)
            .filter(|display| display.0.complete)
        else {
            self.command_line.push_error(crate::t!("The result could not be displayed completely. The original solid was retained.").as_ref());
            return Task::none();
        };

        self.push_undo_snapshot(i, "SHELL");
        self.tabs[i].scene.delete_solid_history(handle);
        if !self.tabs[i].scene.update_entity(entity) {
            self.command_line
                .push_error(crate::t!("The solid could not be updated.").as_ref());
            return Task::none();
        }
        self.tabs[i]
            .scene
            .create_solid_history(handle, solid_history::brep_op(&result));
        self.tabs[i]
            .scene
            .register_prepared_solid_model(handle, result, display);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(handle, false);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line
            .push_output(crate::t!("SHELL: solid updated.").as_ref());
        Task::none()
    }

    /// Intersect compatible selected solids, Regions, and coplanar Surfaces.
    /// Before a boolean replaces `retained` with `entity`: with SOLIDHIST on,
    /// join the histories of the solids it combined (`steps`, in the order
    /// the result applied them) into `retained`'s and hand that history to
    /// `entity`; otherwise drop it. True when the history was kept.
    fn join_boolean_history(
        &mut self,
        retained: Handle,
        entity: &mut EntityType,
        steps: &[(Handle, u8)],
        bodies: &HashMap<Handle, Brep>,
    ) -> bool {
        let scene = &mut self.tabs[self.active_tab].scene;
        let joined = scene.session.document.header.record_solid_history
            && scene.join_boolean_histories(retained, retained, steps, bodies);
        if !joined {
            scene.delete_solid_history(retained);
            return false;
        }
        if let (EntityType::Solid3D(entity), Some(EntityType::Solid3D(current))) =
            (entity, scene.session.document.get_entity(retained))
        {
            entity.history_handle = current.history_handle;
        }
        true
    }

    /// `retained` with the common part `body`, ready to go into the drawing.
    fn prepare_intersection(
        &mut self,
        i: usize,
        retained: Handle,
        body: Brep,
    ) -> Option<IntersectReplacement> {
        let source = self.tabs[i].scene.session.document.get_entity(retained).cloned()?;
        let Some(entity) = entity_with_boolean_body(source, &body) else {
            self.command_line.push_error(
                crate::t!("The INTERSECT result could not be encoded as ACIS.")
                    .as_ref(),
            );
            return None;
        };
        let Some(display) = self.tabs[i]
            .scene
            .prepare_solid_model_display(retained, &body)
            .filter(|display| display.0.complete)
        else {
            self.command_line.push_error(
                crate::t!("The INTERSECT result could not be displayed completely. The original objects were retained.")
                    .as_ref(),
            );
            return None;
        };
        Some(IntersectReplacement {
            retained,
            entity,
            body,
            display,
        })
    }

    /// Erase the operands a boolean operation used up and select its results.
    fn finish_boolean(&mut self, i: usize, consumed: &[Handle], results: &[Handle]) {
        self.tabs[i].scene.erase_entities(consumed);
        self.tabs[i].scene.session.deselect_all();
        for handle in results {
            self.tabs[i].scene.select_entity(*handle, false);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// Put the result of a boolean operation in the drawing, in the place of
    /// its first operand. False when the drawing refuses it.
    fn keep_boolean_result(
        &mut self,
        i: usize,
        retained: Handle,
        (mut entity, body, display): (EntityType, Brep, PreparedSolidDisplay),
        steps: &[(Handle, u8)],
        bodies: &HashMap<Handle, Brep>,
    ) -> bool {
        let record_history = self.tabs[i].scene.session.document.header.record_solid_history;
        let joined = self.join_boolean_history(retained, &mut entity, steps, bodies);
        if !self.tabs[i].scene.update_entity(entity) {
            return false;
        }
        if record_history
            && !joined
            && matches!(
                self.tabs[i].scene.session.document.get_entity(retained),
                Some(EntityType::Solid3D(_))
            )
        {
            let history = solid_history::brep_op(&body);
            self.tabs[i].scene.create_solid_history(retained, history);
        }
        self.tabs[i]
            .scene
            .register_prepared_solid_model(retained, body, display);
        true
    }

    pub(super) fn solid_intersect(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let mut handles = self.selected_intersect_handles();
        self.tabs[i].scene.restore_solid_models(&handles);
        handles.retain(|handle| self.tabs[i].scene.models.solid_models.contains_key(handle));
        let bodies = handles
            .iter()
            .filter_map(|handle| {
                self.tabs[i]
                    .scene
                    .models.solid_models
                    .get(handle)
                    .cloned()
                    .map(|body| (*handle, body))
            })
            .collect::<HashMap<_, _>>();
        let groups = self.intersect_groups(&handles, &bodies);
        if groups.is_empty() {
            self.command_line.push_error(
                crate::t!("INTERSECT: select at least two solids, Regions, or coplanar Surfaces of a compatible type.")
                    .as_ref(),
            );
            return Task::none();
        }

        let mut prepared = Vec::new();
        let mut retained_without_change = 0usize;
        for group in groups {
            let operands = group
                .handles
                .iter()
                .map(|handle| bodies[handle].clone())
                .collect::<Vec<_>>();
            let outcome = match intersect_bodies(group.kind, operands) {
                Ok(outcome) => outcome,
                Err(error) => {
                    self.command_line.push_error(&format!("INTERSECT: {}", modelling_error(&error)));
                    return Task::none();
                }
            };

            match outcome {
                IntersectBodyOutcome::Area(body) => {
                    let retained = group.handles[0];
                    let Some(replacement) = self.prepare_intersection(i, retained, body) else {
                        return Task::none();
                    };
                    prepared.push(PreparedIntersect { handles: group.handles, replacement: Some(replacement) });
                }
                IntersectBodyOutcome::Touching
                    if group.kind == UnionEntityKind::Region
                        || group.kind == UnionEntityKind::Surface =>
                {
                    prepared.push(PreparedIntersect {
                        handles: group.handles,
                        replacement: None,
                    });
                }
                IntersectBodyOutcome::Disjoint if group.kind == UnionEntityKind::Region => {
                    prepared.push(PreparedIntersect {
                        handles: group.handles,
                        replacement: None,
                    });
                }
                IntersectBodyOutcome::Touching | IntersectBodyOutcome::Disjoint => {
                    retained_without_change += group.handles.len();
                }
            }
        }

        if prepared.is_empty() {
            self.command_line.push_output(
                crate::t!(
                    "INTERSECT: no positive-area common result; %{count} original object(s) retained.",
                    count = retained_without_change
                )
                .as_ref(),
            );
            return Task::none();
        }

        self.push_undo_snapshot(i, "INTERSECT");
        let mut results = Vec::new();
        let mut consumed = Vec::new();
        for group in prepared {
            match group.replacement {
                Some(IntersectReplacement {
                    retained,
                    entity,
                    body,
                    display,
                }) => {
                    let steps = group
                        .handles
                        .iter()
                        .filter(|handle| **handle != retained)
                        .map(|handle| (*handle, SolidHistoryBoolean::INTERSECT))
                        .collect::<Vec<_>>();
                    let result = (entity, body, display);
                    if !self.keep_boolean_result(i, retained, result, &steps, &bodies) {
                        self.command_line.push_error(
                            crate::t!("INTERSECT: the retained object could not be updated.")
                                .as_ref(),
                        );
                        return Task::none();
                    }
                    results.push(retained);
                    consumed.extend(
                        group
                            .handles
                            .into_iter()
                            .filter(|handle| *handle != retained),
                    );
                }
                None => consumed.extend(group.handles),
            }
        }
        self.finish_boolean(i, &consumed, &results);
        self.command_line.push_output(
            crate::t!(
                "INTERSECT: created %{count} result object(s).",
                count = results.len()
            )
            .as_ref(),
        );
        Task::none()
    }

    /// Run a boolean over the selected solids in selection order.
    pub(super) fn solid_boolean(&mut self, op: BoolOp) -> Task<Message> {
        match op {
            BoolOp::Union => return self.union_selected_entities(),
            BoolOp::Intersect => return self.solid_intersect(),
            BoolOp::Subtract => {}
        }
        let i = self.active_tab;
        let handles = self.selected_solid_handles();
        if handles.len() < 2 {
            self.command_line
                .push_error(crate::t!("Boolean: select at least two solids.").as_ref());
            return Task::none();
        }
        let kind = match op {
            BoolOp::Union => Bool::Union,
            BoolOp::Subtract => Bool::Subtract,
            BoolOp::Intersect => Bool::Intersect,
        };
        let mut operands = handles
            .iter()
            .filter_map(|handle| self.tabs[i].scene.models.solid_models.get(handle).cloned());
        let Some(mut result) = operands.next() else {
            return Task::none();
        };
        for operand in operands {
            let Some(combined) = solid_model::boolean(kind, &result, &operand) else {
                self.command_line.push_error(
                    crate::t!("Boolean failed while combining the selected solids.").as_ref(),
                );
                return Task::none();
            };
            result = combined;
        }
        if crate::scene::convert::acis_export::solid_to_sat(&result).is_none() {
            self.command_line
                .push_error(crate::t!("The boolean result could not be encoded as ACIS.").as_ref());
            return Task::none();
        }

        self.push_undo_snapshot(i, "BOOLEAN");
        self.tabs[i].scene.erase_entities(&handles);
        let mut s3d = Solid3D::new();
        s3d.wires = solid_model::edge_wires(&result);
        let history = solid_history::brep_op(&result);
        let handle = self.add_solid_model(EntityType::Solid3D(Box::new(s3d)), result, history);
        self.tabs[i].scene.session.deselect_all();
        if !handle.is_null() {
            self.tabs[i].scene.select_entity(handle, false);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        Task::none()
    }

    fn union_selected_entities(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let mut groups = self.selected_union_groups();
        let handles = groups
            .iter()
            .flat_map(|group| group.handles.iter().copied())
            .collect::<Vec<_>>();
        self.tabs[i].scene.restore_solid_models(&handles);
        for group in &mut groups {
            group
                .handles
                .retain(|handle| self.tabs[i].scene.models.solid_models.contains_key(handle));
        }
        groups.retain(|group| group.handles.len() >= 2);
        if groups.is_empty() {
            self.command_line.push_error(
                crate::t!("UNION: select at least two solids, Regions, or planar Surfaces of the same type.")
                    .as_ref(),
            );
            return Task::none();
        }

        let mut prepared = Vec::with_capacity(groups.len());
        for group in groups {
            let bodies = group
                .handles
                .iter()
                .filter_map(|handle| self.tabs[i].scene.models.solid_models.get(handle).cloned())
                .collect::<Vec<_>>();
            let result = match union_bodies(group.kind, bodies) {
                Ok(result) => result,
                Err(error) => {
                    self.command_line.push_error(&format!("UNION: {}", modelling_error(&error)));
                    return Task::none();
                }
            };
            if crate::scene::convert::acis_export::solid_to_sat(&result).is_none() {
                self.command_line.push_error(
                    crate::t!("The UNION result could not be encoded as ACIS.").as_ref(),
                );
                return Task::none();
            }
            let Some(source) = group
                .handles
                .first()
                .and_then(|handle| self.tabs[i].scene.session.document.get_entity(*handle))
            else {
                return Task::none();
            };
            prepared.push(PreparedUnion {
                kind: group.kind,
                handles: group.handles,
                body: result,
                common: inherited_common(source.common()),
            });
        }

        let consumed = prepared
            .iter()
            .flat_map(|group| group.handles.iter().copied())
            .collect::<Vec<_>>();
        self.push_undo_snapshot(i, "UNION");
        let mut created = Vec::with_capacity(prepared.len());
        for group in prepared {
            let handle = match group.kind {
                UnionEntityKind::Solid => {
                    let history = solid_history::brep_op(&group.body);
                    let mut entity = Solid3D::new();
                    entity.common = group.common;
                    let handle = self.add_solid_model_preserving_style(
                        EntityType::Solid3D(Box::new(entity)),
                        group.body,
                        history,
                    );
                    // The new solid's history becomes the joined histories
                    // of the solids it unites.
                    let record = self.tabs[i].scene.session.document.header.record_solid_history;
                    if !handle.is_null() && record {
                        let bodies = group
                            .handles
                            .iter()
                            .filter_map(|operand| {
                                let body = self.tabs[i].scene.models.solid_models.get(operand)?;
                                Some((*operand, body.clone()))
                            })
                            .collect::<HashMap<_, _>>();
                        let steps = group
                            .handles
                            .iter()
                            .skip(1)
                            .map(|operand| (*operand, SolidHistoryBoolean::UNION))
                            .collect::<Vec<_>>();
                        let scene = &mut self.tabs[i].scene;
                        if !scene.join_boolean_histories(handle, group.handles[0], &steps, &bodies)
                        {
                            if let Some(body) = scene.models.solid_models.get(&handle).cloned() {
                                scene.create_solid_history(handle, solid_history::brep_op(&body));
                            }
                        }
                    }
                    handle
                }
                UnionEntityKind::Region => {
                    let mut entity = Region::new();
                    entity.common = group.common;
                    self.add_region_model_preserving_style(entity, group.body)
                }
                UnionEntityKind::Surface => {
                    let mut entity = Surface::new(SurfaceKind::Generic);
                    entity.common = group.common;
                    self.add_surface_model_preserving_style(
                        EntityType::Surface(Box::new(entity)),
                        group.body,
                    )
                }
            };
            if handle.is_null() {
                self.tabs[i].scene.rollback_new_entities(&created);
                self.discard_last_undo_entry(i);
                return Task::none();
            }
            created.push(handle);
        }

        self.finish_boolean(i, &consumed, &created);
        self.command_line.push_output(
            crate::t!(
                "UNION: created %{count} result object(s).",
                count = created.len()
            )
            .as_ref(),
        );
        Task::none()
    }

    /// The bodies of `operands`; with `convert_meshes` those of closed meshes
    /// too. `None` when a mesh does not close, once the user is told.
    fn subtract_bodies_of(
        &mut self,
        i: usize,
        operands: &[Handle],
        convert_meshes: bool,
    ) -> Option<HashMap<Handle, Brep>> {
        let mut operand_bodies = std::collections::HashMap::<Handle, Brep>::new();
        for handle in operands {
            if let Some(body) = self.tabs[i].scene.models.solid_models.get(handle).cloned() {
                operand_bodies.insert(*handle, body);
                continue;
            }
            let Some(entity) = self.tabs[i].scene.session.document.get_entity(*handle) else {
                continue;
            };
            if convert_meshes
                && matches!(
                    entity,
                    EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_)
                )
            {
                let Some(body) = crate::entities::mesh::closed_mesh_body(entity) else {
                    self.command_line.push_error(
                        crate::t!("SUBTRACT: a selected Mesh is not a supported closed single-shell mesh; no object was changed.")
                            .as_ref(),
                    );
                    return None;
                };
                operand_bodies.insert(*handle, body);
            }
        }
        Some(operand_bodies)
    }

    /// The operands that go together: all solids, and the regions and surfaces
    /// of one plane, each with something to take away.
    fn subtract_groups(
        &self,
        i: usize,
        base_handles: &[Handle],
        cutter_handles: &[Handle],
        operand_bodies: &HashMap<Handle, Brep>,
        convert_meshes: bool,
    ) -> Vec<SubtractGroup> {
        let kind_for = |handle: Handle| {
            self.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(|entity| subtract_entity_kind(entity, convert_meshes))
        };
        let mut groups = Vec::<SubtractGroup>::new();
        for kind in [
            UnionEntityKind::Solid,
            UnionEntityKind::Region,
            UnionEntityKind::Surface,
        ] {
            let kind_bases = base_handles
                .iter()
                .copied()
                .filter(|handle| kind_for(*handle) == Some(kind))
                .collect::<Vec<_>>();
            if kind_bases.is_empty() {
                continue;
            }
            if kind == UnionEntityKind::Solid {
                let kind_cutters = cutter_handles
                    .iter()
                    .copied()
                    .filter(|handle| kind_for(*handle) == Some(kind))
                    .collect::<Vec<_>>();
                if !kind_cutters.is_empty() {
                    groups.push(SubtractGroup {
                        kind,
                        plane: None,
                        bases: kind_bases,
                        cutters: kind_cutters,
                    });
                }
                continue;
            }

            for handle in kind_bases {
                let body = &operand_bodies[&handle];
                let plane = planar_body_plane(body);
                if let Some(group) = groups.iter_mut().find(|group| {
                    group.kind == kind
                        && match (group.plane, plane) {
                            (Some(group_plane), Some(_)) => coplanar_bodies(group_plane, body),
                            (None, None) => true,
                            _ => false,
                        }
                }) {
                    group.bases.push(handle);
                } else {
                    groups.push(SubtractGroup {
                        kind,
                        plane,
                        bases: vec![handle],
                        cutters: Vec::new(),
                    });
                }
            }
            for handle in cutter_handles
                .iter()
                .copied()
                .filter(|handle| kind_for(*handle) == Some(kind))
            {
                let body = &operand_bodies[&handle];
                let plane = planar_body_plane(body);
                if let Some(group) = groups.iter_mut().find(|group| {
                    group.kind == kind
                        && match (group.plane, plane) {
                            (Some(group_plane), Some(_)) => coplanar_bodies(group_plane, body),
                            (None, None) => true,
                            _ => false,
                        }
                }) {
                    group.cutters.push(handle);
                }
            }
        }
        groups.retain(|group| !group.bases.is_empty() && !group.cutters.is_empty());
        groups
    }

    pub(super) fn solid_subtract(
        &mut self,
        bases: &[Handle],
        cutters: &[Handle],
        convert_meshes: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        let valid_operand = |handle: &Handle| {
            !self.tabs[i].scene.is_layer_locked(*handle)
                && self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(*handle)
                    .and_then(|entity| subtract_entity_kind(entity, convert_meshes))
                    .is_some()
        };
        let mut base_handles: Vec<_> = bases.iter().copied().filter(valid_operand).collect();
        let mut cutter_handles: Vec<_> = cutters.iter().copied().filter(valid_operand).collect();
        cutter_handles.retain(|handle| !base_handles.contains(handle));

        let mut operands = base_handles.clone();
        operands.extend(cutter_handles.iter().copied());
        self.tabs[i].scene.restore_solid_models(&operands);
        let Some(operand_bodies) = self.subtract_bodies_of(i, &operands, convert_meshes) else {
            return Task::none();
        };
        base_handles.retain(|handle| operand_bodies.contains_key(handle));
        cutter_handles.retain(|handle| operand_bodies.contains_key(handle));
        if base_handles.is_empty() || cutter_handles.is_empty() {
            self.command_line.push_error(
                crate::t!(
                    "SUBTRACT: select at least one base and one cutter Solid, Region, or Surface."
                )
                .as_ref(),
            );
            return Task::none();
        }

        let groups =
            self.subtract_groups(i, &base_handles, &cutter_handles, &operand_bodies, convert_meshes);
        if groups.is_empty() {
            self.command_line.push_error(
                crate::t!("SUBTRACT: no compatible base and cutter types or planes were selected.")
                    .as_ref(),
            );
            return Task::none();
        }

        let mut prepared = Vec::with_capacity(groups.len());
        for group in groups {
            let base_bodies = group
                .bases
                .iter()
                .map(|handle| operand_bodies[handle].clone())
                .collect::<Vec<_>>();
            let cutter_bodies = group
                .cutters
                .iter()
                .map(|handle| operand_bodies[handle].clone())
                .collect::<Vec<_>>();
            let result = match subtract_bodies(group.kind, group.plane, base_bodies, cutter_bodies)
            {
                Ok(result) => result,
                Err(error) => {
                    self.command_line.push_error(&format!("SUBTRACT: {}", modelling_error(&error)));
                    return Task::none();
                }
            };
            let staged_result = if result.faces.is_empty() {
                None
            } else {
                let retained = group.bases[0];
                let Some(source) = self.tabs[i].scene.session.document.get_entity(retained).cloned() else {
                    return Task::none();
                };
                let Some(entity) = entity_with_boolean_body(source, &result) else {
                    self.command_line.push_error(
                        crate::t!("The SUBTRACT result could not be encoded as ACIS.").as_ref(),
                    );
                    return Task::none();
                };
                let Some(display) = self.tabs[i]
                    .scene
                    .prepare_solid_model_display(retained, &result)
                    .filter(|display| display.0.complete)
                else {
                    self.command_line.push_error(
                        crate::t!("The SUBTRACT result could not be displayed completely. The original objects were retained.")
                            .as_ref(),
                    );
                    return Task::none();
                };
                Some((retained, entity, result, display))
            };
            prepared.push(PreparedSubtract {
                bases: group.bases,
                cutters: group.cutters,
                result: staged_result,
            });
        }

        self.push_undo_snapshot(i, "SUBTRACT");
        let mut retained = Vec::new();
        let mut consumed = Vec::new();
        for group in prepared {
            if let Some((handle, entity, body, display)) = group.result {
                let steps = group
                    .bases
                    .iter()
                    .skip(1)
                    .map(|base| (*base, SolidHistoryBoolean::UNION))
                    .chain(
                        group
                            .cutters
                            .iter()
                            .map(|cutter| (*cutter, SolidHistoryBoolean::SUBTRACT)),
                    )
                    .collect::<Vec<_>>();
                if !self.keep_boolean_result(
                    i,
                    handle,
                    (entity, body, display),
                    &steps,
                    &operand_bodies,
                ) {
                    self.command_line.push_error(
                        crate::t!("SUBTRACT: the retained base object could not be updated.")
                            .as_ref(),
                    );
                    return Task::none();
                }
                retained.push(handle);
                consumed.extend(group.bases.into_iter().skip(1));
            } else {
                consumed.extend(group.bases);
            }
            consumed.extend(group.cutters);
        }
        self.finish_boolean(i, &consumed, &retained);
        self.command_line.push_output(
            crate::t!(
                "SUBTRACT: created %{count} result object(s).",
                count = retained.len()
            )
            .as_ref(),
        );
        Task::none()
    }

    /// Split every selected solid or surface by an arbitrary plane.  All
    /// geometry, persistence records, and displays are prepared before the
    /// first source entity is changed.
    pub(super) fn solid_slice(
        &mut self,
        requested: &[Handle],
        plane: ocs_geom::space::Plane,
        keep_point: Option<glam::DVec3>,
    ) -> Task<Message> {
        self.solid_slice_with_tool(requested, ModelSliceTool::Plane(plane), keep_point)
    }

    pub(super) fn solid_slice_surface(
        &mut self,
        requested: &[Handle],
        cutter: Brep,
        keep_point: Option<glam::DVec3>,
    ) -> Task<Message> {
        self.solid_slice_with_tool(requested, ModelSliceTool::Surface(cutter), keep_point)
    }

    /// SLICE on meshes that do not close a volume: the kept side of each face
    /// stays (or, with no side chosen, both sides become separate meshes),
    /// open along the cut. Nothing is changed here; `None` when a mesh cannot
    /// be sliced, once the reason is on the command line.
    fn prepare_open_mesh_slices(
        &mut self,
        handles: &[Handle],
        tool: &ModelSliceTool,
        keep_positive: Option<bool>,
    ) -> Option<OpenMeshSlices> {
        let i = self.active_tab;
        let side = |point: [f64; 3]| tool.side(point).unwrap_or(0.0);
        let mut slices = OpenMeshSlices::default();
        for handle in handles {
            let Some(entity) = self.tabs[i].scene.session.document.get_entity(*handle) else {
                continue;
            };
            let Some((vertices, faces)) = crate::entities::mesh::mesh_polygons(entity) else {
                continue;
            };
            let in_front = vertices.iter().any(|&point| side(point) > 0.0);
            let behind = vertices.iter().any(|&point| side(point) < 0.0);
            if matches!(tool, ModelSliceTool::Plane(_)) && in_front != behind {
                if keep_positive.is_none_or(|positive| positive == in_front) {
                    slices.kept.push(*handle);
                } else {
                    slices.erased.push(*handle);
                }
                continue;
            }
            let common = entity.common();
            let clip = |positive| {
                crate::entities::mesh::clipped_mesh(&vertices, &faces, side, positive, common)
            };
            let (kept, other) = match keep_positive {
                Some(positive) => (clip(positive), None),
                None => (clip(false), Some(clip(true))),
            };
            // Both sides must have faces, or the plane missed this mesh.
            let (Some(kept), true) = (kept, in_front && behind) else {
                self.command_line.push_error(
                    crate::t!("SLICE: the cutting plane does not cross every selected object; no object was changed.")
                        .as_ref(),
                );
                return None;
            };
            slices.cut.push((*handle, kept, other.flatten()));
        }
        Some(slices)
    }

    /// What SLICE cuts of `requested`, or a message when there is nothing.
    fn slice_operands(&mut self, i: usize, requested: &[Handle]) -> Option<SliceOperands> {
        let mut handles = requested
            .iter()
            .copied()
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .filter(|handle| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(*handle),
                    Some(
                        EntityType::Solid3D(_)
                            | EntityType::Surface(_)
                            | EntityType::Mesh(_)
                            | EntityType::PolygonMesh(_)
                            | EntityType::PolyfaceMesh(_)
                    )
                )
            })
            .collect::<Vec<_>>();
        handles.sort_unstable_by_key(|handle| handle.value());
        handles.dedup();
        // A mesh that closes a volume is sliced as a solid and capped; an open
        // one is clipped face by face and stays a mesh.
        let mut bodies = rustc_hash::FxHashMap::default();
        let mut open_meshes = Vec::new();
        for handle in &handles {
            let Some(entity) = self.tabs[i].scene.session.document.get_entity(*handle) else {
                continue;
            };
            if crate::entities::mesh::mesh_polygons(entity).is_none() {
                continue;
            }
            match crate::entities::mesh::closed_mesh_body(entity) {
                Some(body) => {
                    bodies.insert(*handle, body);
                }
                None => open_meshes.push(*handle),
            }
        }
        handles.retain(|handle| !open_meshes.contains(handle));
        self.tabs[i].scene.restore_solid_models(&handles);
        for handle in &handles {
            if let Some(body) = self.tabs[i].scene.models.solid_models.get(handle) {
                bodies.entry(*handle).or_insert_with(|| body.clone());
            }
        }
        handles.retain(|handle| bodies.contains_key(handle));
        if handles.is_empty() && open_meshes.is_empty() {
            self.command_line
                .push_error(crate::t!("SLICE: select at least one solid or surface.").as_ref());
            return None;
        }
        Some(SliceOperands { handles, bodies, open_meshes })
    }

    /// Cut the bodies of `operands`. Nothing is changed here; `None` when one
    /// cannot be sliced, once the reason is on the command line.
    fn prepare_solid_slices(
        &mut self,
        i: usize,
        operands: &mut SliceOperands,
        tool: &ModelSliceTool,
        keep_positive: Option<bool>,
    ) -> Option<SolidSlices> {
        let SliceOperands { handles, bodies, open_meshes } = operands;
        // A closed mesh whose volume the kernel cannot cut is clipped face by
        // face instead, as an open one is, and stays a mesh.
        let is_mesh = |entity: Option<&EntityType>| {
            matches!(
                entity,
                Some(EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_))
            )
        };
        let mut prepared = Vec::with_capacity(handles.len());
        // Objects the plane misses: those on the side that is kept stay as they are, the others
        // go with the side that is cut away.
        let mut kept = Vec::new();
        let mut erased = Vec::new();
        for handle in handles.iter() {
            let mesh_source = is_mesh(self.tabs[i].scene.session.document.get_entity(*handle));
            let result = match tool.split(&bodies[handle]) {
                Ok(Some(result)) => result,
                Ok(None) => {
                    let missed_side = tool.side_of_missed(&bodies[handle]);
                    if let Some(positive) = missed_side {
                        if keep_positive.is_none_or(|keep| keep == positive) {
                            kept.push(*handle);
                        } else {
                            erased.push(*handle);
                        }
                        continue;
                    }
                    self.command_line.push_error(
                        crate::t!("SLICE: the cutting plane does not cross every selected object; no object was changed.")
                            .as_ref(),
                    );
                    return None;
                }
                Err(_) if mesh_source => {
                    open_meshes.push(*handle);
                    continue;
                }
                Err(error) => {
                    self.command_line.push_error(&format!("SLICE: {}", modelling_error(&error)));
                    return None;
                }
            };
            let (body, extra_body) = match keep_positive {
                Some(true) => (result.positive, None),
                Some(false) => (result.negative, None),
                None => (result.negative, Some(result.positive)),
            };
            let source = self.tabs[i].scene.session.document.get_entity(*handle).cloned()?;
            let entity = entity_with_boolean_body(source.clone(), &body);
            let display = self.tabs[i]
                .scene
                .prepare_solid_model_display(*handle, &body)
                .filter(|display| display.0.complete);
            if (entity.is_none() || display.is_none()) && mesh_source {
                open_meshes.push(*handle);
                continue;
            }
            let Some(entity) = entity else {
                self.command_line.push_error(
                    crate::t!("SLICE: a result could not be encoded; no object was changed.")
                        .as_ref(),
                );
                return None;
            };
            let Some(display) = display else {
                self.command_line.push_error(
                    crate::t!(
                        "SLICE: a result could not be displayed completely; no object was changed."
                    )
                    .as_ref(),
                );
                return None;
            };
            let extra = match extra_body {
                Some(extra_body) => {
                    let mut extra_entity = match entity_with_boolean_body(source, &extra_body) {
                        Some(entity) => entity,
                        None => {
                            self.command_line.push_error(
                                crate::t!(
                                    "SLICE: a result could not be encoded; no object was changed."
                                )
                                .as_ref(),
                            );
                            return None;
                        }
                    };
                    extra_entity.common_mut().handle = Handle::NULL;
                    Some((extra_entity, extra_body))
                }
                None => None,
            };
            prepared.push(PreparedSlice {
                retained: *handle,
                entity,
                body,
                display,
                extra,
            });
        }
        Some(SolidSlices { prepared, kept, erased })
    }

    /// Add the second halves of a slice that keeps both sides. `None` when one
    /// is refused: then none is left in the drawing.
    fn add_slice_halves(&mut self, i: usize, prepared: &[PreparedSlice]) -> Option<Vec<Handle>> {
        let mut created = Vec::new();
        for item in prepared {
            let Some((entity, body)) = &item.extra else {
                continue;
            };
            let handle = match entity {
                EntityType::Solid3D(_) => self.add_solid_model_preserving_style(
                    entity.clone(),
                    body.clone(),
                    solid_history::brep_op(body),
                ),
                EntityType::Surface(_) => {
                    self.add_surface_model_preserving_style(entity.clone(), body.clone())
                }
                _ => Handle::NULL,
            };
            if handle.is_null() {
                self.tabs[i].scene.rollback_new_entities(&created);
                self.discard_last_undo_entry(i);
                self.command_line.push_error(
                    crate::t!(
                        "SLICE: a result could not be committed; all source objects were retained."
                    )
                    .as_ref(),
                );
                return None;
            }
            created.push(handle);
        }
        Some(created)
    }

    fn solid_slice_with_tool(
        &mut self,
        requested: &[Handle],
        tool: ModelSliceTool,
        keep_point: Option<glam::DVec3>,
    ) -> Task<Message> {
        let i = self.active_tab;
        let Some(mut operands) = self.slice_operands(i, requested) else {
            return Task::none();
        };

        let keep_positive = if let Some(point) = keep_point {
            let tolerance = operands
                .handles
                .iter()
                .map(|handle| coplanar_tolerance(&operands.bodies[handle]))
                .fold(1e-9, f64::max);
            let Some(distance) = tool.side(point.to_array()) else {
                self.command_line
                    .push_error(crate::t!("SLICE: the cutting plane is invalid.").as_ref());
                return Task::none();
            };
            if distance.abs() <= tolerance {
                self.command_line.push_error(
                    crate::t!("SLICE: choose a point away from the cutting plane.").as_ref(),
                );
                return Task::none();
            }
            Some(distance > 0.0)
        } else {
            None
        };

        let Some(SolidSlices { prepared, mut kept, mut erased }) =
            self.prepare_solid_slices(i, &mut operands, &tool, keep_positive)
        else {
            return Task::none();
        };
        let Some(meshes) = self.prepare_open_mesh_slices(&operands.open_meshes, &tool, keep_positive)
        else {
            return Task::none();
        };
        kept.extend(meshes.kept);
        erased.extend(meshes.erased);
        let cut = prepared.len() + meshes.cut.len();
        // A plane that crosses nothing is a mistake, not a wish to erase everything beyond it.
        if cut == 0 {
            self.command_line.push_error(
                crate::t!("SLICE: the cutting plane does not cross any selected object; no object was changed.")
                    .as_ref(),
            );
            return Task::none();
        }

        self.push_undo_snapshot(i, "SLICE");
        let Some(created) = self.add_slice_halves(i, &prepared) else {
            return Task::none();
        };

        let record_history = self.tabs[i].scene.session.document.header.record_solid_history;
        let mut retained = Vec::with_capacity(prepared.len());
        for item in prepared {
            self.tabs[i].scene.delete_solid_history(item.retained);
            if !self.tabs[i].scene.update_entity(item.entity) {
                self.command_line.push_error(
                    crate::t!("SLICE: a retained result could not be updated.").as_ref(),
                );
                return Task::none();
            }
            if record_history
                && matches!(
                    self.tabs[i].scene.session.document.get_entity(item.retained),
                    Some(EntityType::Solid3D(_))
                )
            {
                self.tabs[i]
                    .scene
                    .create_solid_history(item.retained, solid_history::brep_op(&item.body));
            }
            self.tabs[i].scene.register_prepared_solid_model(
                item.retained,
                item.body,
                item.display,
            );
            retained.push(item.retained);
        }

        retained.extend(created);
        for (handle, mut piece, other) in meshes.cut {
            piece.common.handle = handle;
            self.tabs[i].scene.update_entity(EntityType::Mesh(Box::new(piece)));
            retained.push(handle);
            if let Some(mut other) = other {
                other.common.handle = Handle::NULL;
                retained.push(self.tabs[i].scene.add_entity(EntityType::Mesh(Box::new(other))));
            }
        }
        self.tabs[i].scene.erase_entities(&erased);
        self.tabs[i].scene.session.deselect_all();
        for handle in retained.iter().chain(&kept) {
            self.tabs[i].scene.select_entity(*handle, false);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::t!(
                "SLICE: created %{count} result object(s).",
                count = retained.len()
            )
            .as_ref(),
        );
        if !kept.is_empty() || !erased.is_empty() {
            self.command_line.push_output(
                crate::t!(
                    "SLICE: the cutting plane missed %{missed} object(s): kept %{kept}, erased %{erased}.",
                    missed = kept.len() + erased.len(),
                    kept = kept.len(),
                    erased = erased.len()
                )
                .as_ref(),
            );
        }
        Task::none()
    }

    pub(super) fn slice_selected(
        &mut self,
        plane: ocs_geom::space::Plane,
        keep_point: Option<glam::DVec3>,
    ) -> Task<Message> {
        let handles = self.tabs[self.active_tab].scene.selected_handles_in_order();
        self.solid_slice(&handles, plane, keep_point)
    }

    /// SECTIONCULL — keep only what lies inside the selected section object
    /// (or the live section): bodies are cut to it, open meshes clipped, and
    /// everything wholly outside it erased. One undo step.
    pub(super) fn section_cull(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(section) = self.tabs[i].scene.cull_section() else {
            self.command_line.push_error(
                crate::t!("SECTIONCULL: select a section object or turn on a live section.")
                    .as_ref(),
            );
            return Task::none();
        };
        let Some(cull) = self.tabs[i].scene.section_cull(section) else {
            return Task::none();
        };
        let mut cut = Vec::with_capacity(cull.cut.len());
        for (handle, body) in cull.cut {
            let scene = &self.tabs[i].scene;
            let entity = scene
                .session.document
                .get_entity(handle)
                .cloned()
                .and_then(|source| entity_with_boolean_body(source, &body));
            let display = scene
                .prepare_solid_model_display(handle, &body)
                .filter(|display| display.0.complete);
            let (Some(entity), Some(display)) = (entity, display) else {
                self.command_line.push_error(
                    crate::t!(
                        "SECTIONCULL: a cut object could not be prepared; nothing was changed."
                    )
                    .as_ref(),
                );
                return Task::none();
            };
            cut.push((handle, entity, body, display));
        }
        let changed = cut.len() + cull.clipped.len() + cull.outside.len();
        if changed == 0 {
            self.command_line
                .push_output(crate::t!("SECTIONCULL: nothing lies outside the section.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "SECTIONCULL");
        let scene = &mut self.tabs[i].scene;
        for (handle, entity, body, display) in cut {
            scene.delete_solid_history(handle);
            scene.update_entity(entity);
            scene.register_prepared_solid_model(handle, body, display);
        }
        for mesh in cull.clipped {
            scene.update_entity(mesh);
        }
        scene.erase_entities(&cull.outside);
        scene.session.deselect_all();
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::t!(
                "SECTIONCULL: erased %{erased} object(s) and cut %{cut} across the section.",
                erased = cull.outside.len(),
                cut = changed - cull.outside.len()
            )
            .as_ref(),
        );
        Task::none()
    }

    /// INTERFERE — a solid from the overlap of each pair of the selected solids that overlap,
    /// leaving the originals in place (a non-destructive boolean intersect).
    pub(super) fn solid_interfere(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.selected_solid_handles();
        if handles.len() < 2 {
            self.command_line.push_error(
                crate::t!("INTERFERE: select at least two solids created this session.").as_ref(),
            );
            return Task::none();
        }
        let bodies: Vec<_> = handles.iter().map(|h| self.tabs[i].scene.models.solid_models[h].clone()).collect();
        let mut made = Vec::new();
        for (index, a) in bodies.iter().enumerate() {
            for b in &bodies[index + 1..] {
                // Pairs that are apart are passed over without a boolean.
                if ocs_solid::model::meets(a, b, 1e-9) == Some(false) {
                    continue;
                }
                if let Some(result) = solid_model::boolean(Bool::Intersect, a, b) {
                    made.push(result);
                }
            }
        }
        if made.is_empty() {
            self.command_line
                .push_output(crate::t!("INTERFERE: the selected solids do not overlap.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "INTERFERE");
        let n = made.len();
        for result in made {
            let mut s3d = Solid3D::new();
            s3d.wires = solid_model::edge_wires(&result);
            let history = solid_history::brep_op(&result);
            self.add_solid_model(EntityType::Solid3D(Box::new(s3d)), result, history);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line
            .push_output(crate::tf!("INTERFERE: created {n} interference solid(s).").as_ref());
        Task::none()
    }

    /// 3DROTATE — rotate the one selected solid about the X/Y/Z axis (0/1/2)
    /// through its centre by `angle_deg` degrees. Rotation preserves the solid's
    /// orientation, so it reuses the cached B-rep directly.
    pub(super) fn solid_rotate3d(&mut self, axis: usize, angle_deg: f64) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.selected_solid_handles();
        if handles.len() != 1 {
            self.command_line.push_error(
                crate::t!("3DROTATE: select exactly one solid created this session.").as_ref(),
            );
            return Task::none();
        }
        let solid = self.tabs[i].scene.models.solid_models[&handles[0]].clone();
        let Some(middle) = solid_model::centre(&solid) else {
            self.command_line.push_error(
                crate::t!("3DROTATE: could not determine the solid's extent.").as_ref(),
            );
            return Task::none();
        };
        let Some(rotated) = solid_model::turned(&solid, axis, angle_deg.to_radians(), middle)
        else {
            self.command_line
                .push_error(crate::t!("3DROTATE: could not turn the solid.").as_ref());
            return Task::none();
        };
        // Check the moved body encodes before the source goes: a body far
        // from the origin can fail to encode, and the source must survive.
        if crate::scene::convert::acis_export::solid_to_sat(&rotated).is_none() {
            self.command_line
                .push_error(crate::t!("The solid could not be encoded as ACIS.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "3DROTATE");
        // Turned in place: the solid stays the same object, on its layer and
        // with its colour.
        self.tabs[i].scene.transform_entities(
            &handles,
            &crate::command::EntityTransform::Rotate {
                center: glam::DVec3::from_array(middle),
                axis: glam::DVec3::AXES[axis],
                angle_rad: angle_deg.to_radians(),
            },
        );
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::tf!(
                "3DROTATE: rotated {angle_deg}° about the {} axis.",
                ["X", "Y", "Z"][axis]
            )
            .as_ref(),
        );
        Task::none()
    }

    /// 3DMIRROR — add a mirrored copy of the one selected solid across the plane
    /// perpendicular to the X/Y/Z axis (0/1/2) through its centre, keeping the
    /// original. A reflection loses handedness, so the kernel reverses every
    /// loop on the way through; without that the copy lights black.
    pub(super) fn solid_mirror3d(&mut self, axis: usize) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.selected_solid_handles();
        if handles.len() != 1 {
            self.command_line.push_error(
                crate::t!("3DMIRROR: select exactly one solid created this session.").as_ref(),
            );
            return Task::none();
        }
        let solid = self.tabs[i].scene.models.solid_models[&handles[0]].clone();
        let Some(middle) = solid_model::centre(&solid) else {
            self.command_line.push_error(
                crate::t!("3DMIRROR: could not determine the solid's extent.").as_ref(),
            );
            return Task::none();
        };
        if solid_model::mirrored(&solid, axis, middle).is_none() {
            self.command_line
                .push_error(crate::t!("3DMIRROR: could not mirror the solid.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "3DMIRROR");
        // A copy of the object itself, so it keeps the source's layer and
        // colour, like MIRROR.
        let middle = glam::DVec3::from_array(middle);
        let copies = self.tabs[i].scene.copy_entities(
            &handles,
            &crate::command::EntityTransform::Mirror {
                p1: middle,
                p2: middle + glam::DVec3::AXES[(axis + 1) % 3],
                working_normal: glam::DVec3::AXES[(axis + 2) % 3],
            },
        );
        self.tabs[i].scene.session.deselect_all();
        for copy in copies {
            self.tabs[i].scene.select_entity(copy, false);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::tf!(
                "3DMIRROR: added a mirror across the {} plane.",
                ["X", "Y", "Z"][axis]
            )
            .as_ref(),
        );
        Task::none()
    }

    /// 3DALIGN — move/rotate the one selected solid so its three source points
    /// land on the three destination points. The frame-to-frame transform is
    /// computed in glam (`M = D · S⁻¹`); both frames are right-handed, so the
    /// result is a pure rotation and translation and the kernel accepts it.
    pub(super) fn solid_align3d(
        &mut self,
        src: [[f64; 3]; 3],
        dst: [[f64; 3]; 3],
    ) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.selected_solid_handles();
        if handles.len() != 1 {
            self.command_line.push_error(
                crate::t!("3DALIGN: select exactly one solid created this session.").as_ref(),
            );
            return Task::none();
        }
        // Build a right-handed frame (origin + orthonormal axes) from 3 points.
        let frame = |p: [[f64; 3]; 3]| -> Option<glam::DMat4> {
            let p1 = glam::DVec3::from_array(p[0]);
            let p2 = glam::DVec3::from_array(p[1]);
            let p3 = glam::DVec3::from_array(p[2]);
            let x = (p2 - p1).normalize_or_zero();
            let z = (p2 - p1).cross(p3 - p1).normalize_or_zero();
            if x.length_squared() < 1e-12 || z.length_squared() < 1e-12 {
                return None; // coincident or collinear points
            }
            let y = z.cross(x);
            Some(glam::DMat4::from_cols(
                x.extend(0.0),
                y.extend(0.0),
                z.extend(0.0),
                p1.extend(1.0),
            ))
        };
        let (Some(s), Some(d)) = (frame(src), frame(dst)) else {
            self.command_line.push_error(
                crate::t!("3DALIGN: each point triple must be non-coincident and non-collinear.")
                    .as_ref(),
            );
            return Task::none();
        };
        let solid = self.tabs[i].scene.models.solid_models[&handles[0]].clone();
        let matrix = d * s.inverse();
        let Some(aligned) = solid_model::by_matrix(&solid, matrix.to_cols_array())
        else {
            self.command_line
                .push_error(crate::t!("3DALIGN: could not align the solid.").as_ref());
            return Task::none();
        };
        // Check the moved body encodes before the source goes: a body far
        // from the origin can fail to encode, and the source must survive.
        if crate::scene::convert::acis_export::solid_to_sat(&aligned).is_none() {
            self.command_line
                .push_error(crate::t!("The solid could not be encoded as ACIS.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "3DALIGN");
        // Moved in place, as 3DROTATE does.
        self.tabs[i].scene.transform_entities(
            &handles,
            &crate::command::EntityTransform::Affine(document::types::Transform::from_matrix(
                document::types::Matrix4 { m: matrix.transpose().to_cols_array_2d() },
            )),
        );
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::t!("3DALIGN: aligned the solid to the destination points.").as_ref(),
        );
        Task::none()
    }

    /// SECTION — draw the cross-section outline where an axis-aligned plane
    /// (X/Y/Z = `axis` at `value`) cuts the one selected solid, as Line
    /// entities.
    pub(super) fn solid_section(&mut self, axis: usize, value: f64) -> Task<Message> {
        use document::types::Vector3;
        use document::Line;

        let i = self.active_tab;
        let handles = self.selected_solid_handles();
        if handles.len() != 1 {
            self.command_line.push_error(
                crate::t!("SECTION: select exactly one solid created this session.").as_ref(),
            );
            return Task::none();
        }
        let solid = self.tabs[i].scene.models.solid_models[&handles[0]].clone();
        let Some((min, max)) = solid_model::extent(&solid) else {
            self.command_line
                .push_error(crate::t!("SECTION: could not determine the solid's extent.").as_ref());
            return Task::none();
        };
        // The plane has to actually reach the solid to cut it.
        if value < min[axis] || value > max[axis] {
            self.command_line
                .push_output(crate::t!("SECTION: the plane does not cross the solid.").as_ref());
            return Task::none();
        }
        // The exact curves where the plane cuts each face; the mesh's chords where Solidcore
        // does not cut one.
        let mut point = [0.0; 3];
        point[axis] = value;
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        let entities: Vec<EntityType> = match ocs_solid::model::plane_section(&solid, point, normal) {
            Ok(curves) => curves
                .iter()
                .filter_map(|(curve, span)| super::solid_edit_ops::curve_entity(curve, *span, glam::DVec3::ZERO))
                .collect(),
            Err(_) => solid_model::section(&solid, axis, value)
                .iter()
                .map(|(p1, p2)| {
                    EntityType::Line(Line::from_points(
                        Vector3::new(p1[0], p1[1], p1[2]),
                        Vector3::new(p2[0], p2[1], p2[2]),
                    ))
                })
                .collect(),
        };
        let segs = entities.len();
        if segs == 0 {
            self.command_line
                .push_output(crate::t!("SECTION: the plane does not cross the solid.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "SECTION");
        for entity in entities {
            self.tabs[i].scene.add_entity(entity);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::tf!(
                "SECTION: created {} section line(s) at {}={value}.",
                segs,
                ["X", "Y", "Z"][axis]
            )
            .as_ref(),
        );
        Task::none()
    }

    /// PYRAMID — create an `n`-sided pyramid: a regular polygon base of the
    /// given circumradius with its apex at `height`.
    ///
    /// A real B-rep rather than a bag of faces, so it joins the boolean tools
    /// and the exact-geometry save path like every other primitive.
    pub(super) fn solid_pyramid(
        &mut self,
        radius: f64,
        height: f64,
        sides: usize,
    ) -> Task<Message> {
        use crate::modules::insert::solid3d_cmds::empty_solid3d;

        let i = self.active_tab;
        let n = sides.max(3);
        let Some(solid) = solid_model::pyramid_solid([0.0; 3], radius, height, n) else {
            self.command_line
                .push_error(crate::t!("PYRAMID: radius and height must be positive.").as_ref());
            return Task::none();
        };
        self.push_undo_snapshot(i, "PYRAMID");
        let mut entity = empty_solid3d();
        if let EntityType::Solid3D(inner) = &mut entity {
            inner.wires = solid_model::edge_wires(&solid);
        }
        let history = solid_history::pyramid_op(
            glam::DMat4::IDENTITY.to_cols_array(),
            radius,
            0.0,
            height,
            n,
            true,
        );
        let handle = self.add_solid_model(entity, solid, history);
        self.tabs[i].scene.session.deselect_all();
        if !handle.is_null() {
            self.tabs[i].scene.select_entity(handle, false);
            self.tabs[i].dirty = true;
            self.refresh_properties();
            self.command_line.push_output(
                crate::tf!(
                    "PYRAMID: created a {n}-sided pyramid (radius {radius}, height {height})."
                )
                .as_ref(),
            );
        }
        Task::none()
    }

    /// SPLINEFIT — replace the selected polyline with a cubic spline that passes
    /// through its vertices: the kernel's C² interpolation, so the control
    /// curve is the one its stored fit points describe.
    pub(super) fn fit_spline(&mut self) -> Task<Message> {
        use document::entities::Spline;
        use document::types::Vector3;

        let i = self.active_tab;
        let found: Option<(Handle, Vec<[f64; 3]>)> = self.tabs[i]
            .scene
            .selected_entities()
            .iter()
            .filter(|(h, _)| !self.tabs[i].scene.is_layer_locked(*h))
            .find_map(|(h, e)| {
                let EntityType::LwPolyline(_) = e else {
                    return None;
                };
                let curve = crate::entities::curve::entity_curve(e)?;
                let ocs_geom::geom2d::Curve::Polyline(polyline) = &curve.curve else {
                    return None;
                };
                Some((
                    *h,
                    polyline
                        .vertices
                        .iter()
                        .map(|vertex| curve.plane.point_at(vertex.position))
                        .collect(),
                ))
            });
        let Some((handle, fit)) = found else {
            self.command_line.push_error(
                crate::t!("SPLINEFIT: select a polyline to fit a spline through.").as_ref(),
            );
            return Task::none();
        };
        if fit.len() < 3 {
            self.command_line
                .push_error(crate::t!("SPLINEFIT: need at least 3 points.").as_ref());
            return Task::none();
        }
        let n = fit.len();
        // The C² cubic through every vertex, chord-length parameterised: the
        // same interpolation the stored fit points describe.
        let Some(curve) = ocs_geom::space::NurbsCurve3::interpolate_fit(
            &fit,
            None,
            None,
            ocs_geom::space::Parameterization::Chord,
        ) else {
            self.command_line
                .push_error(crate::t!("SPLINEFIT: need at least 3 points.").as_ref());
            return Task::none();
        };
        let mut spl = Spline::new();
        if let Some(polyline) = self.tabs[i].scene.session.document.get_entity(handle) {
            // Layer, color, linetype and the rest stay the polyline's.
            spl.common = polyline.common().clone();
        }
        spl.degree = 3;
        spl.control_points = curve
            .control_points()
            .iter()
            .map(|q| Vector3::new(q[0], q[1], q[2]))
            .collect();
        spl.knots = curve.knots().to_vec();
        spl.fit_points = fit.iter().map(|q| Vector3::new(q[0], q[1], q[2])).collect();
        // flags.rational defaults to false (non-rational) — exactly what we want.
        self.push_undo_snapshot(i, "SPLINEFIT");
        self.replace_command_entity(i, handle, vec![EntityType::Spline(Box::new(spl))]);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line
            .push_output(crate::tf!("SPLINEFIT: fit a spline through {n} points.").as_ref());
        Task::none()
    }

    /// FLATSHOT — project the selected solids', surfaces' and regions' edges onto the XY plane (Z=0) as
    /// Line entities, giving a flattened 2D shot of the model. Reuses the cached
    /// solid's edge wires (the same source SECTION uses).
    pub(super) fn solid_flatshot(&mut self) -> Task<Message> {
        let i = self.active_tab;
        // Solids, surfaces and regions are projected alike; with none of them
        // selected, every one drawn in the current space is.
        let projectable =
            |e: &EntityType| matches!(e, EntityType::Solid3D(_) | EntityType::Surface(_) | EntityType::Region(_));
        let scene = &self.tabs[i].scene;
        let mut handles: Vec<Handle> = scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|h| scene.session.document.get_entity(*h).is_some_and(projectable))
            .collect();
        if handles.is_empty() {
            handles = scene.visible_entities_for_edit(projectable).into_iter().map(|(h, _)| h).collect();
        }
        self.tabs[i].scene.restore_solid_models(&handles);
        handles.retain(|h| self.tabs[i].scene.models.solid_models.contains_key(h));
        if handles.is_empty() {
            self.command_line
                .push_error(crate::t!("FLATSHOT: no solid, surface or region to project.").as_ref());
            return Task::none();
        }
        // The current view: screen x and y, and the way it looks.
        let turn = self.tabs[i].scene.active_camera_rotation().as_dquat();
        let (x, y, sight) = (turn * glam::DVec3::X, turn * glam::DVec3::Y, -(turn * glam::DVec3::Z));
        let bodies: Vec<_> = handles
            .iter()
            .filter_map(|h| self.tabs[i].scene.models.solid_models.get(h).cloned())
            .collect();
        let curves = match ocs_solid::model::flat_view(&bodies, x.to_array(), y.to_array(), sight.to_array()) {
            Ok(curves) => curves,
            Err(error) => {
                self.command_line.push_error(&format!("FLATSHOT: {error}"));
                return Task::none();
            }
        };
        self.push_undo_snapshot(i, "FLATSHOT");
        // The hidden-line pass cuts the outline of a curved face into many short
        // chords: joined end to end they make one polyline per run instead of
        // thousands of LINE entities.
        let (runs, others) = flatshot_chains(curves);
        let mut n = 0usize;
        for run in runs {
            let mut polyline = document::entities::LwPolyline::new();
            polyline.is_closed = run.len() > 3 && run.first() == run.last();
            let open = if polyline.is_closed { &run[..run.len() - 1] } else { &run[..] };
            polyline.vertices = open
                .iter()
                .map(|p| document::entities::LwVertex::new(document::types::Vector2::new(p[0], p[1])))
                .collect();
            self.tabs[i].scene.add_entity(EntityType::LwPolyline(polyline));
            n += 1;
        }
        for (curve, span) in &others {
            if let Some(entity) = super::solid_edit_ops::curve_entity(curve, *span, glam::DVec3::ZERO) {
                self.tabs[i].scene.add_entity(entity);
                n += 1;
            }
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line
            .push_output(crate::tf!("FLATSHOT: created {n} projected edge(s) at Z=0.").as_ref());
        Task::none()
    }
}


/// A curve and the part of it that is drawn, as its first and last parameter.
type PlacedCurve = (ocs_solid::model::r::Curve, [f64; 2]);

/// The straight pieces of a flat view joined end to end where exactly two meet,
/// with the points a run passes straight through dropped; everything else (arcs,
/// splines) is returned as it came. A run that comes back to its start repeats
/// its first point last.
pub(super) fn flatshot_chains(
    curves: Vec<PlacedCurve>,
) -> (Vec<Vec<[f64; 2]>>, Vec<PlacedCurve>) {
    use ocs_solid::model::r::Curve;
    let mut segments: Vec<[[f64; 2]; 2]> = Vec::new();
    let mut others = Vec::new();
    for (curve, span) in curves {
        match curve {
            Curve::Line { start, end } if span == [0.0, 1.0] => {
                segments.push([[start[0], start[1]], [end[0], end[1]]]);
            }
            _ => others.push((curve, span)),
        }
    }
    if segments.is_empty() {
        return (Vec::new(), others);
    }
    // Ends meet when they agree to a millionth of the drawing's size.
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in segments.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let step = size * 1e-6;
    let key = |p: [f64; 2]| ((p[0] / step).round() as i64, (p[1] / step).round() as i64);
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (index, segment) in segments.iter().enumerate() {
        at.entry(key(segment[0])).or_default().push(index);
        at.entry(key(segment[1])).or_default().push(index);
    }
    let mut used = vec![false; segments.len()];
    // Walk on from `point` while it joins exactly one other unused piece.
    let extend = |run: &mut Vec<[f64; 2]>, used: &mut Vec<bool>| loop {
        let Some(&last) = run.last() else { return };
        let Some(next) = at.get(&key(last)).filter(|ids| ids.len() == 2).and_then(|ids| ids.iter().copied().find(|&id| !used[id])) else {
            return;
        };
        used[next] = true;
        let [a, b] = segments[next];
        run.push(if key(a) == key(last) { b } else { a });
    };
    let mut runs = Vec::new();
    // Runs start at a free end or a branch first, then what is left is loops.
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by_key(|&index| {
        let ends = segments[index].map(|p| at.get(&key(p)).map_or(0, Vec::len));
        u8::from(ends[0] == 2 && ends[1] == 2)
    });
    for start in order {
        if used[start] {
            continue;
        }
        used[start] = true;
        let [a, b] = segments[start];
        let starts_free = at.get(&key(a)).map_or(0, Vec::len) != 2;
        let (first, second) = if starts_free { (a, b) } else { (b, a) };
        let mut run = vec![first, second];
        extend(&mut run, &mut used);
        // A run that began inside a chain grows backwards too.
        if !starts_free || at.get(&key(first)).map_or(0, Vec::len) == 2 {
            run.reverse();
            extend(&mut run, &mut used);
        }
        let closed = run.len() > 2 && key(run[0]) == key(run[run.len() - 1]);
        // `q` lies on the way from `p` to `r`, going straight on.
        let straight = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
            let (u, v) = ([q[0] - p[0], q[1] - p[1]], [r[0] - q[0], r[1] - q[1]]);
            let cross = u[0] * v[1] - u[1] * v[0];
            let dot = u[0] * v[0] + u[1] * v[1];
            dot > 0.0 && cross.abs() <= 1e-12 * (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(f64::MIN_POSITIVE)
        };
        let mut kept: Vec<[f64; 2]> = Vec::with_capacity(run.len());
        for point in run {
            if kept.last().is_some_and(|q: &[f64; 2]| key(*q) == key(point)) {
                continue;
            }
            if kept.len() >= 2 && straight(kept[kept.len() - 2], kept[kept.len() - 1], point) {
                kept.pop();
            }
            kept.push(point);
        }
        if closed && kept.len() > 3 {
            // A loop that began in the middle of a side starts again at a corner.
            let n = kept.len();
            if straight(kept[n - 2], kept[0], kept[1]) {
                kept.remove(0);
                kept.pop();
                let first = kept[0];
                kept.push(first);
            } else {
                kept[n - 1] = kept[0];
            }
        }
        if kept.len() >= 2 {
            runs.push(kept);
        }
    }
    (runs, others)
}

#[cfg(test)]
mod flatshot_tests {
    use super::flatshot_chains;
    use ocs_solid::model::r::Curve;

    #[test]
    fn flatshot_projects_an_open_arc_revolved_about_its_diameter() {
        use crate::scene::model::sweep_model::{empty_revolved_surface, revolved_surface};
        use document::{entities::Arc, types::Vector3, EntityType};
        use glam::DVec3;

        let mut app = crate::app::OpenCADStudio::new_for_test();
        let i = app.active_tab;
        app.tabs[i].is_start = false;
        let profile = EntityType::Arc(Arc::from_center_radius_angles(
            Vector3::new(0.0, 0.0, 0.0), 10.0, 0.0, std::f64::consts::PI,
        ));
        let a = DVec3::NEG_X * 10.0;
        let b = DVec3::X * 10.0;
        let angle = 120_f64.to_radians();
        let body = revolved_surface(&profile, a.to_array(), b.to_array(), angle, 0.0).unwrap();
        let surface = empty_revolved_surface(&profile, a, b, angle, 0.0);
        let handle = app.add_surface_model(surface, body);
        assert!(!handle.is_null());
        app.tabs[i].scene.view_state.camera.borrow_mut().rotation =
            glam::Quat::from_rotation_z(0.6) * glam::Quat::from_rotation_x(0.7);
        let mut previous = None;
        for selected in [true, false] {
            app.tabs[i].scene.session.deselect_all();
            if selected {
                app.tabs[i].scene.select_entity(handle, true);
            }
            let before: std::collections::HashSet<_> = app.tabs[i]
                .scene.session.document.entities().map(|e| e.common().handle).collect();
            let _ = app.solid_flatshot();
            let doc = &app.tabs[i].scene.session.document;
            assert!(matches!(doc.get_entity(handle), Some(EntityType::Surface(_))));
            let curves: Vec<_> = doc.entities().filter(|e| !before.contains(&e.common().handle)).collect();
            assert!(!curves.is_empty(), "expected a projected outline, selected={selected}");
            for entity in &curves {
                let wires = crate::scene::tessellate_entity(
                    doc, &Default::default(), None, [0.0, 0.0, 0.0, 1.0], 1.0, None,
                    entity, None, None, None, None, &Default::default(), Default::default(),
                );
                let mut points = wires.iter().flat_map(|w| w.points.iter()).filter(|p| p[0].is_finite());
                assert!(points.clone().count() >= 2);
                assert!(points.all(|p| p[2].abs() < 1e-6));
            }
            if let Some(count) = previous {
                assert_eq!(curves.len(), count);
            }
            previous = Some(curves.len());
        }
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> (Curve, [f64; 2]) {
        (Curve::Line { start: [a[0], a[1], 0.0], end: [b[0], b[1], 0.0] }, [0.0, 1.0])
    }

    /// Chords of a curved outline, given in any order and direction, make one
    /// polyline; a square of eight half sides closes with its four corners.
    #[test]
    fn chords_join_into_polylines() {
        let chords = vec![
            line([2.0, 1.0], [1.0, 0.0]),
            line([0.0, 0.0], [1.0, 0.0]),
            line([2.0, 1.0], [3.0, 3.0]),
        ];
        let (runs, others) = flatshot_chains(chords);
        assert!(others.is_empty());
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        assert_eq!(run.len(), 4);
        let ends = [run[0], run[3]];
        assert!(ends.contains(&[0.0, 0.0]) && ends.contains(&[3.0, 3.0]), "{run:?}");

        let square = vec![
            line([0.0, 0.0], [1.0, 0.0]),
            line([1.0, 0.0], [2.0, 0.0]),
            line([2.0, 0.0], [2.0, 1.0]),
            line([2.0, 1.0], [2.0, 2.0]),
            line([2.0, 2.0], [1.0, 2.0]),
            line([1.0, 2.0], [0.0, 2.0]),
            line([0.0, 2.0], [0.0, 1.0]),
            line([0.0, 1.0], [0.0, 0.0]),
        ];
        let (runs, _) = flatshot_chains(square);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].len(), 5, "{:?}", runs[0]);
        assert_eq!(runs[0].first(), runs[0].last());
    }

    /// Where three pieces meet, none is joined across the branch.
    #[test]
    fn branches_stay_apart() {
        let (runs, _) = flatshot_chains(vec![
            line([0.0, 0.0], [1.0, 0.0]),
            line([1.0, 0.0], [2.0, 0.0]),
            line([1.0, 0.0], [1.0, 1.0]),
        ]);
        assert_eq!(runs.len(), 3);
    }
}
