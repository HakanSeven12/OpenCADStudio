use document::entities::{EmbeddedEntity, Solid3D};
use document::objects::{
    DynamicBlockData, ObjectType, SolidHistoryBox, SolidHistoryBrep, SolidHistoryChamfer,
    SolidHistoryCone, SolidHistoryCylinder, SolidHistoryFillet, SolidHistoryLoft,
    SolidHistoryLoftParameters, SolidHistoryNodeBase, SolidHistoryOperation, SolidHistoryPyramid,
    SolidHistoryRevolve, SolidHistorySphere, SolidHistorySweep, SolidHistoryTorus,
};
use document::EntityType;
use ocs_solid::model::Brep;

use crate::entities::traits::EntityTypeOps;
use crate::entities::transform::EntityTransform;
use crate::scene::model::object::{
    GripApply, GripDef, GripShape, PropSection, PropValue, Property,
};
use crate::t;

mod edits;
mod grips;
mod properties;

pub use edits::{
    apply_history_choice, apply_primitive_property, is_history_choice, is_loft_geometry_choice,
    is_primitive_property, is_specialized_property, is_surface_property_choice,
};
use edits::{canonicalize_cylinder_radii, set_pyramid_sides};
pub use grips::{apply_primitive_grip, chamfer_distance_grips, fillet_radius_grip, primitive_grips};
pub use properties::{
    extrusion_surface_data, has_compact_solid_properties, has_specialized_primitive_properties,
    loft_closed_editable, loft_section_count, primitive_properties, primitive_property_operation,
    reference_point,
};
use properties::{
    LOFT_NORMAL_CHOICES, displayed_history_state, history_flags, loft_parameters,
    pyramid_apothem_factor, pyramid_is_inscribed, revolve_direction_component_capacity,
    revolve_position_component_editable,
};

pub const GRIP_LENGTH: usize = 10_001;
pub const GRIP_WIDTH: usize = 10_002;
pub const GRIP_HEIGHT: usize = 10_003;
pub const GRIP_RADIUS: usize = 10_004;
pub const GRIP_OUTER_RADIUS: usize = 10_005;
pub const GRIP_INNER_RADIUS: usize = 10_006;
pub const GRIP_SIDES: usize = 10_007;
pub const GRIP_MAJOR_RADIUS: usize = 10_008;
pub const GRIP_MINOR_RADIUS: usize = 10_009;
pub const GRIP_TOP_RADIUS: usize = 10_010;
pub const GRIP_DRAFT: usize = 10_012;
pub const GRIP_PROFILE_FIRST: usize = 10_200;
pub const GRIP_SWEEP_PROFILE_FIRST: usize = 20_000;
pub const GRIP_SWEEP_PATH_FIRST: usize = 30_000;
pub const GRIP_LOFT_SECTION_FIRST: usize = 40_000;
pub const GRIP_REVOLVE_PROFILE_FIRST: usize = 50_000;
pub const GRIP_REVOLVE_AXIS: usize = 10_013;
pub const GRIP_FILLET_RADIUS: usize = 10_014;
pub const GRIP_CHAMFER_DISTANCE1: usize = 10_015;
pub const GRIP_CHAMFER_DISTANCE2: usize = 10_016;
pub const GRIP_BOX_CORNER_FIRST: usize = 10_100;
pub const GRIP_BOX_FACE_X_MIN: usize = 10_110;
pub const GRIP_BOX_FACE_X_MAX: usize = 10_111;
pub const GRIP_BOX_FACE_Y_MIN: usize = 10_112;
pub const GRIP_BOX_FACE_Y_MAX: usize = 10_113;
pub const GRIP_BOX_FACE_Z_MIN: usize = 10_114;
pub const GRIP_BOX_FACE_Z_MAX: usize = 10_115;

pub const PROP_LENGTH: &str = "solid_history_length";
pub const PROP_WIDTH: &str = "solid_history_width";
pub const PROP_HEIGHT: &str = "solid_history_height";
pub const PROP_RADIUS: &str = "solid_history_radius";
pub const PROP_DIAMETER: &str = "solid_history_diameter";
pub const PROP_BASE_RADIUS: &str = "solid_history_base_radius";
pub const PROP_TOP_RADIUS: &str = "solid_history_top_radius";
pub const PROP_BASE_MAJOR_RADIUS: &str = "solid_history_base_major_radius";
pub const PROP_BASE_MINOR_RADIUS: &str = "solid_history_base_minor_radius";
pub const PROP_TOP_MAJOR_RADIUS: &str = "solid_history_top_major_radius";
pub const PROP_TOP_MINOR_RADIUS: &str = "solid_history_top_minor_radius";
pub const PROP_MAJOR_RADIUS: &str = "solid_history_major_radius";
pub const PROP_MINOR_RADIUS: &str = "solid_history_minor_radius";
pub const PROP_ELLIPTICAL: &str = "solid_history_elliptical";
pub const PROP_OUTER_RADIUS: &str = "solid_history_outer_radius";
pub const PROP_INNER_RADIUS: &str = "solid_history_inner_radius";
pub const PROP_SIDES: &str = "solid_history_sides";
pub const PROP_POSITION_X: &str = "solid_history_position_x";
pub const PROP_POSITION_Y: &str = "solid_history_position_y";
pub const PROP_POSITION_Z: &str = "solid_history_position_z";
pub const PROP_ROTATION: &str = "solid_history_rotation";
pub const PROP_PROFILE_ROTATION: &str = "solid_history_profile_rotation";
pub const PROP_BANK: &str = "solid_history_bank";
pub const PROP_TWIST_ALONG_PATH: &str = "solid_history_twist_along_path";
pub const PROP_SCALE_ALONG_PATH: &str = "solid_history_scale_along_path";
pub const PROP_SWEEP_LENGTH: &str = "solid_history_sweep_length";
pub const PROP_EXTRUSION_HEIGHT: &str = "solid_history_extrusion_height";
pub const PROP_EXTRUSION_DIRECTION_X: &str = "solid_history_extrusion_direction_x";
pub const PROP_EXTRUSION_DIRECTION_Y: &str = "solid_history_extrusion_direction_y";
pub const PROP_EXTRUSION_DIRECTION_Z: &str = "solid_history_extrusion_direction_z";
pub const PROP_TAPER_ANGLE: &str = "solid_history_taper_angle";
pub const PROP_REVOLVE_ANGLE: &str = "solid_history_revolve_angle";
pub const PROP_AXIS_POSITION_X: &str = "solid_history_axis_position_x";
pub const PROP_AXIS_POSITION_Y: &str = "solid_history_axis_position_y";
pub const PROP_AXIS_POSITION_Z: &str = "solid_history_axis_position_z";
pub const PROP_AXIS_DIRECTION_X: &str = "solid_history_axis_direction_x";
pub const PROP_AXIS_DIRECTION_Y: &str = "solid_history_axis_direction_y";
pub const PROP_AXIS_DIRECTION_Z: &str = "solid_history_axis_direction_z";
pub const PROP_PYRAMID_TYPE: &str = "solid_history_pyramid_type";
pub const PROP_LOFT_TYPE: &str = "solid_history_loft_type";
pub const PROP_LOFT_SECTION_COUNT: &str = "solid_history_loft_section_count";
pub const PROP_LOFT_NORMALS: &str = "solid_history_loft_normals";
pub const PROP_LOFT_START_DRAFT_ANGLE: &str = "solid_history_loft_start_draft_angle";
pub const PROP_LOFT_END_DRAFT_ANGLE: &str = "solid_history_loft_end_draft_angle";
pub const PROP_LOFT_START_MAGNITUDE: &str = "solid_history_loft_start_magnitude";
pub const PROP_LOFT_END_MAGNITUDE: &str = "solid_history_loft_end_magnitude";
pub const PROP_LOFT_CLOSED: &str = "solid_history_loft_closed";
pub const PROP_LOFT_PERIODIC: &str = "solid_history_loft_periodic";
pub const PROP_HISTORY: &str = "solid_history_record";
pub const PROP_SHOW_HISTORY: &str = "solid_history_show";
/// Which of a composite's solids the palette and grips edit.
pub const PROP_OPERAND: &str = "solid_history_operand";

thread_local! {
    /// The operand edited inside each composite solid, by history node id.
    static EDIT_OPERANDS: std::cell::RefCell<rustc_hash::FxHashMap<document::Handle, i32>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
}

/// The solids a composite's booleans joined, as (node id, palette label) in
/// operand order. Empty for a solid with no boolean step.
pub fn composite_operands(
    document: &document::Document,
    handle: document::Handle,
) -> Vec<(i32, String)> {
    let Some(tree) = document
        .solid_history_tree(handle)
        .filter(|tree| tree.has_boolean())
    else {
        return Vec::new();
    };
    tree.leaves()
        .into_iter()
        .enumerate()
        .filter_map(|(index, operation)| {
            let name = crate::entities::object_data::history_operation_name(operation);
            Some((
                operation.base()?.node_id(),
                format!("{}: {}", index + 1, t!(name)),
            ))
        })
        .collect()
}

/// Edit the operand the palette lists as `label` from now on.
pub fn select_operand(document: &document::Document, handle: document::Handle, label: &str) {
    if let Some((id, _)) = composite_operands(document, handle)
        .into_iter()
        .find(|(_, candidate)| candidate == label)
    {
        EDIT_OPERANDS.with(|operands| operands.borrow_mut().insert(handle, id));
    }
}

/// Pick the operand of a composite whose own surface passes through
/// `point` — where a click landed on the composite — for editing. False when
/// the solid has no boolean step or no operand surface is there.
///
/// The point comes from the displayed mesh, so it sits off the true surface
/// by the tessellation's chord; the search widens until some operand's
/// surface is in reach, and the first in reach wins.
pub fn select_operand_at(
    document: &document::Document,
    handle: document::Handle,
    point: glam::DVec3,
) -> bool {
    let operands = placed_operands(document, handle);
    let size = operands
        .iter()
        .filter_map(|(_, body)| ocs_solid::model::aabb(body))
        .map(|bounds| {
            (0..3)
                .map(|axis| bounds.max[axis] - bounds.min[axis])
                .fold(0.0_f64, f64::max)
        })
        .fold(0.0_f64, f64::max);
    for reach in [1e-6, 1e-4, 1e-3, 1e-2] {
        let found = operands.iter().find(|(_, body)| {
            ocs_solid::model::face_at_point(body, point.to_array(), reach * size).is_some()
        });
        if let Some((id, _)) = found {
            EDIT_OPERANDS.with(|operands| operands.borrow_mut().insert(handle, *id));
            return true;
        }
    }
    false
}

/// The solids a composite's booleans joined, each rebuilt where it sits in
/// the composite, with its node id. Empty for a solid with no boolean step.
fn placed_operands(
    document: &document::Document,
    handle: document::Handle,
) -> Vec<(i32, ocs_solid::model::Brep)> {
    let Some(tree) = document
        .solid_history_tree(handle)
        .filter(|tree| tree.has_boolean())
    else {
        return Vec::new();
    };
    tree.leaves()
        .into_iter()
        .filter_map(|operation| {
            let id = operation.base()?.node_id();
            let frame = ancestors_frame(&tree, id)?;
            let mut placed = operation.clone();
            let base = placed.base_mut()?;
            base.transform = (frame * matrix(base.transform)?).to_cols_array();
            Some((id, ocs_solid::rebuild_body(&placed).ok()?))
        })
        .collect()
}

/// With its history shown, a composite draws the solids its booleans joined,
/// each where it sits: their edges, as world polylines.
pub fn composite_history_edges(
    document: &document::Document,
    handle: document::Handle,
) -> Vec<Vec<[f64; 3]>> {
    let Some((_, object_show_history, show_history_mode)) = history_flags(document, handle) else {
        return Vec::new();
    };
    if !displayed_history_state(object_show_history, show_history_mode).0 {
        return Vec::new();
    }
    placed_operands(document, handle)
        .iter()
        .flat_map(|(_, body)| super::solid_model::preview_curves(body, 0))
        .collect()
}

/// The composite's history and the node id of the operand being edited: the
/// one last chosen, or the first.
fn selected_operand(
    document: &document::Document,
    handle: document::Handle,
) -> Option<(document::objects::SolidHistoryTree, i32)> {
    let tree = document
        .solid_history_tree(handle)
        .filter(|tree| tree.has_boolean())?;
    let ids = tree
        .leaves()
        .into_iter()
        .filter_map(|operation| Some(operation.base()?.node_id()))
        .collect::<Vec<_>>();
    let chosen = EDIT_OPERANDS.with(|operands| operands.borrow().get(&handle).copied());
    let id = chosen
        .filter(|id| ids.contains(id))
        .or(ids.first().copied())?;
    Some((tree, id))
}

/// The placement the steps above node `id` add to it: the product of their
/// transforms, outermost first.
fn ancestors_frame(tree: &document::objects::SolidHistoryTree, id: i32) -> Option<glam::DMat4> {
    if tree
        .operation
        .base()
        .is_some_and(|base| base.node_id() == id)
    {
        return Some(glam::DMat4::IDENTITY);
    }
    let own = matrix(tree.operation.base()?.transform)?;
    tree.operands
        .iter()
        .find_map(|operand| ancestors_frame(operand, id))
        .map(|inner| own * inner)
}

/// The operand of a composite solid that the palette and grips edit, placed
/// where it sits in the composite. None for a solid with no boolean step.
pub fn edit_operand(
    document: &document::Document,
    handle: document::Handle,
) -> Option<SolidHistoryOperation> {
    let (tree, id) = selected_operand(document, handle)?;
    let frame = ancestors_frame(&tree, id)?;
    let mut operation = tree.find(id)?.operation.clone();
    let base = operation.base_mut()?;
    base.transform = (frame * matrix(base.transform)?).to_cols_array();
    Some(operation)
}

/// An operand from [`edit_operand`], edited where it sits, back in the frame
/// its composite stores it in. `operation` itself when the solid has no
/// boolean step.
pub fn operand_to_history(
    document: &document::Document,
    handle: document::Handle,
    mut operation: SolidHistoryOperation,
) -> Option<SolidHistoryOperation> {
    let Some(tree) = document
        .solid_history_tree(handle)
        .filter(|tree| tree.has_boolean())
    else {
        return Some(operation);
    };
    let frame = ancestors_frame(&tree, operation.base()?.node_id())?;
    let base = operation.base_mut()?;
    base.transform = (frame.inverse() * matrix(base.transform)?).to_cols_array();
    Some(operation)
}
pub const PROP_SURFACE_TYPE: &str = "surface_type";
pub const PROP_SURFACE_WIREFRAME_TYPE: &str = "srf_wireframe_type";
pub const PROP_SURFACE_U_ISOLINES: &str = "srf_u_isolines";
pub const PROP_SURFACE_V_ISOLINES: &str = "srf_v_isolines";
pub const PROP_SURFACE_MAINTAIN_ASSOCIATIVITY: &str = "srf_maintain_associativity";
pub const PROP_SURFACE_SHOW_ASSOCIATIVITY: &str = "srf_show_associativity";
pub const PROP_SURFACE_TRIMMED: &str = "srf_trimmed";
pub const PROP_SURFACE_TRIMMING_EDGES: &str = "srf_trimming_edges";

fn matrix(transform: [f64; 16]) -> Option<glam::DMat4> {
    let matrix = glam::DMat4::from_cols_array(&transform);
    (matrix.is_finite() && matrix.determinant().abs() > 1e-12).then_some(matrix)
}

pub(crate) fn codec_matrix(transform: &document::types::Transform) -> glam::DMat4 {
    let matrix = transform.matrix.m;
    glam::DMat4::from_cols_array(&[
        matrix[0][0],
        matrix[1][0],
        matrix[2][0],
        matrix[3][0],
        matrix[0][1],
        matrix[1][1],
        matrix[2][1],
        matrix[3][1],
        matrix[0][2],
        matrix[1][2],
        matrix[2][2],
        matrix[3][2],
        matrix[0][3],
        matrix[1][3],
        matrix[2][3],
        matrix[3][3],
    ])
}

fn transform_matrix(transform: &EntityTransform) -> Option<glam::DMat4> {
    Some(match transform {
        EntityTransform::Translate(delta) => glam::DMat4::from_translation(*delta),
        EntityTransform::Rotate {
            center,
            axis,
            angle_rad,
        } => {
            let axis = axis.normalize_or_zero();
            if axis.length_squared() <= 1e-12 {
                return None;
            }
            glam::DMat4::from_translation(*center)
                * glam::DMat4::from_axis_angle(axis, *angle_rad)
                * glam::DMat4::from_translation(-*center)
        }
        EntityTransform::Scale { center, factor } => {
            glam::DMat4::from_translation(*center)
                * glam::DMat4::from_scale(glam::DVec3::splat(*factor))
                * glam::DMat4::from_translation(-*center)
        }
        EntityTransform::Mirror {
            p1,
            p2,
            working_normal,
        } => codec_matrix(
            &crate::entities::transform::reflection_about_working_line(
                *p1,
                *p2,
                *working_normal,
            ),
        ),
        EntityTransform::Affine(value) => codec_matrix(value),
    })
}

pub fn transform_operation(
    operation: &mut SolidHistoryOperation,
    transform: &EntityTransform,
) -> bool {
    let Some(base) = operation.base_mut() else {
        return false;
    };
    let Some(current) = matrix(base.transform) else {
        return false;
    };
    let Some(by) = transform_matrix(transform) else {
        return false;
    };
    let transformed = by * current;
    if !transformed.is_finite() || transformed.determinant().abs() <= 1e-12 {
        return false;
    }
    base.transform = transformed.to_cols_array();
    true
}

fn world_point(transform: [f64; 16], point: [f64; 3]) -> Option<glam::DVec3> {
    Some(matrix(transform)?.transform_point3(glam::DVec3::from_array(point)))
}

fn world_vector(transform: [f64; 16], vector: [f64; 3]) -> Option<glam::DVec3> {
    let vector = matrix(transform)?.transform_vector3(glam::DVec3::from_array(vector));
    (vector.length_squared() > 1e-12).then(|| vector.normalize())
}

fn local_point(transform: [f64; 16], point: glam::DVec3) -> Option<glam::DVec3> {
    Some(matrix(transform)?.inverse().transform_point3(point))
}

fn embedded_entity(value: &EmbeddedEntity) -> Option<EntityType> {
    Some(match value {
        EmbeddedEntity::Point(value) => EntityType::Point(value.clone()),
        EmbeddedEntity::Line(value) => EntityType::Line(value.clone()),
        EmbeddedEntity::Arc(value) => EntityType::Arc(value.clone()),
        EmbeddedEntity::Circle(value) => EntityType::Circle(value.clone()),
        EmbeddedEntity::Ellipse(value) => EntityType::Ellipse(Box::new(value.clone())),
        EmbeddedEntity::Spline(value) => EntityType::Spline(Box::new(value.clone())),
        EmbeddedEntity::LwPolyline(value) => EntityType::LwPolyline(value.clone()),
        EmbeddedEntity::Region(value) => EntityType::Region(Box::new(value.clone())),
        EmbeddedEntity::Ray(value) => EntityType::Ray(value.clone()),
        EmbeddedEntity::XLine(value) => EntityType::XLine(value.clone()),
        EmbeddedEntity::Body { .. } | EmbeddedEntity::Unknown { .. } => return None,
    })
}

/// Visible LOFT construction curves, owned by the parent display entity.
/// Copies are transformed to WCS and never inserted into the document.
pub fn loft_visible_history_entities(
    document: &document::Document,
    handle: document::Handle,
) -> Vec<EntityType> {
    let Some((_, object_show_history, show_history_mode)) = history_flags(document, handle) else {
        return Vec::new();
    };
    if !displayed_history_state(object_show_history, show_history_mode).0 {
        return Vec::new();
    }
    let Some(SolidHistoryOperation::Loft(value)) = document.solid_history_operation(handle) else {
        return Vec::new();
    };
    let Some(parent) = document.get_entity(handle) else {
        return Vec::new();
    };
    let Some(transform) = matrix(value.base.transform) else {
        return Vec::new();
    };
    let columns = transform.to_cols_array_2d();
    let affine = document::types::Transform::from_matrix(document::types::Matrix4 {
        m: std::array::from_fn(|row| std::array::from_fn(|column| columns[column][row])),
    });
    value
        .cross_sections
        .iter()
        .chain(&value.guides)
        .chain(
            value
                .parameters
                .as_ref()
                .and_then(|parameters| parameters.path_entity.as_ref()),
        )
        .filter_map(|source| {
            let mut entity = embedded_entity(source)?;
            entity.apply_transform(&affine);
            // Construction sources belong to the visible parent's layer and
            // selection identity, not a deleted source or hidden source layer.
            let common = entity.common_mut();
            common.handle = handle;
            common.owner_handle = parent.common().owner_handle;
            common.layer = parent.common().layer.clone();
            common.invisible = parent.common().invisible;
            Some(entity)
        })
        .collect()
}

fn into_embedded_entity(value: EntityType) -> Option<EmbeddedEntity> {
    Some(match value {
        EntityType::Point(value) => EmbeddedEntity::Point(value),
        EntityType::Line(value) => EmbeddedEntity::Line(value),
        EntityType::Arc(value) => EmbeddedEntity::Arc(value),
        EntityType::Circle(value) => EmbeddedEntity::Circle(value),
        EntityType::Ellipse(value) => EmbeddedEntity::Ellipse(*value),
        EntityType::Spline(value) => EmbeddedEntity::Spline(*value),
        EntityType::LwPolyline(value) => EmbeddedEntity::LwPolyline(value),
        EntityType::Region(value) => EmbeddedEntity::Region(*value),
        EntityType::Ray(value) => EmbeddedEntity::Ray(value),
        EntityType::XLine(value) => EmbeddedEntity::XLine(value),
        _ => return None,
    })
}

fn base(transform: [f64; 16]) -> SolidHistoryNodeBase {
    let mut base = SolidHistoryNodeBase::new(1);
    base.transform = transform;
    base
}

pub fn box_op(transform: [f64; 16], length: f64, width: f64, height: f64) -> SolidHistoryOperation {
    SolidHistoryOperation::Box(Box::new(SolidHistoryBox {
        base: base(transform),
        operation_major: 1,
        length,
        width,
        height,
        ..SolidHistoryBox::default()
    }))
}

pub fn wedge_op(
    transform: [f64; 16],
    length: f64,
    width: f64,
    height: f64,
) -> SolidHistoryOperation {
    SolidHistoryOperation::Wedge(Box::new(SolidHistoryBox {
        base: base(transform),
        operation_major: 1,
        length,
        width,
        height,
        ..SolidHistoryBox::default()
    }))
}

pub fn cylinder_op(transform: [f64; 16], radius: f64, height: f64) -> SolidHistoryOperation {
    SolidHistoryOperation::Cylinder(Box::new(SolidHistoryCylinder {
        base: base(transform),
        operation_major: 1,
        height,
        major_radius: radius,
        minor_radius: radius,
        x_radius: radius,
        ..SolidHistoryCylinder::default()
    }))
}

pub fn elliptical_cylinder_op(
    transform: [f64; 16],
    major_radius: f64,
    minor_radius: f64,
    height: f64,
) -> SolidHistoryOperation {
    SolidHistoryOperation::Cylinder(Box::new(SolidHistoryCylinder {
        base: base(transform),
        operation_major: 1,
        height,
        major_radius,
        minor_radius,
        x_radius: major_radius,
        ..SolidHistoryCylinder::default()
    }))
}

pub fn cone_op(
    transform: [f64; 16],
    base_x_radius: f64,
    base_y_radius: f64,
    top_radius: f64,
    height: f64,
) -> SolidHistoryOperation {
    SolidHistoryOperation::Cone(Box::new(SolidHistoryCone {
        base: base(transform),
        operation_major: 1,
        height,
        base_x_radius,
        base_y_radius,
        top_radius,
        ..SolidHistoryCone::default()
    }))
}

pub fn sphere_op(transform: [f64; 16], radius: f64) -> SolidHistoryOperation {
    SolidHistoryOperation::Sphere(Box::new(SolidHistorySphere {
        base: base(transform),
        operation_major: 1,
        radius,
        ..SolidHistorySphere::default()
    }))
}

pub fn torus_op(
    transform: [f64; 16],
    major_radius: f64,
    minor_radius: f64,
) -> SolidHistoryOperation {
    SolidHistoryOperation::Torus(Box::new(SolidHistoryTorus {
        base: base(transform),
        operation_major: 1,
        major_radius,
        minor_radius,
        ..SolidHistoryTorus::default()
    }))
}

pub fn pyramid_op(
    transform: [f64; 16],
    radius: f64,
    top_radius: f64,
    height: f64,
    sides: usize,
    inscribed: bool,
) -> SolidHistoryOperation {
    SolidHistoryOperation::Pyramid(Box::new(SolidHistoryPyramid {
        base: base(transform),
        operation_major: 1,
        operation_minor: if inscribed { -1 } else { 0 },
        height,
        sides: sides as i32,
        radius,
        top_radius,
    }))
}

pub fn brep_op(body: &Brep) -> SolidHistoryOperation {
    let acis_data = crate::scene::convert::acis_export::solid_to_sat(body)
        .map(|document| {
            let mut solid = Solid3D::new();
            solid.set_sat_document(&document);
            solid.acis_data
        })
        .unwrap_or_default();
    SolidHistoryOperation::Brep(Box::new(SolidHistoryBrep {
        base: base(glam::DMat4::IDENTITY.to_cols_array()),
        operation_major: 1,
        acis_data,
        ..SolidHistoryBrep::default()
    }))
}

pub fn fillet_op(edges: Vec<i32>, radius: f64) -> SolidHistoryOperation {
    SolidHistoryOperation::Fillet(Box::new(SolidHistoryFillet {
        base: base(glam::DMat4::IDENTITY.to_cols_array()),
        operation_major: 1,
        method: 0,
        edges,
        radii: vec![radius],
        ..SolidHistoryFillet::default()
    }))
}

pub fn chamfer_op(
    edges: Vec<i32>,
    base_face: i32,
    base_distance: f64,
    other_distance: f64,
) -> SolidHistoryOperation {
    SolidHistoryOperation::Chamfer(Box::new(SolidHistoryChamfer {
        base: base(glam::DMat4::IDENTITY.to_cols_array()),
        operation_major: 1,
        method: 0,
        base_distance,
        other_distance,
        edges,
        base_face,
        ..SolidHistoryChamfer::default()
    }))
}

/// Box and wedge histories are framed at the centre of their bounding box,
/// as the reference stores them; the editing code here works in the frame at
/// the base corner. These move a box or wedge between the two frames.
fn corner_frame(operation: &mut SolidHistoryOperation) {
    shift_rectangular_frame(operation, -0.5);
}

fn centre_frame(operation: &mut SolidHistoryOperation) {
    shift_rectangular_frame(operation, 0.5);
}

fn shift_rectangular_frame(operation: &mut SolidHistoryOperation, factor: f64) {
    if let SolidHistoryOperation::Box(value) | SolidHistoryOperation::Wedge(value) = operation {
        if let Some(current) = matrix(value.base.transform) {
            let half = glam::DVec3::new(value.length, value.width, value.height) * factor;
            value.base.transform = (current * glam::DMat4::from_translation(half)).to_cols_array();
        }
    }
}
