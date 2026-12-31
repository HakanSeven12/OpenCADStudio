//! Edits of a solid with a history from the properties palette.

use super::*;

pub fn is_primitive_property(field: &str) -> bool {
    matches!(
        field,
        PROP_LENGTH
            | PROP_WIDTH
            | PROP_HEIGHT
            | PROP_RADIUS
            | PROP_DIAMETER
            | PROP_BASE_RADIUS
            | PROP_TOP_RADIUS
            | PROP_BASE_MAJOR_RADIUS
            | PROP_BASE_MINOR_RADIUS
            | PROP_TOP_MAJOR_RADIUS
            | PROP_TOP_MINOR_RADIUS
            | PROP_MAJOR_RADIUS
            | PROP_MINOR_RADIUS
            | PROP_OUTER_RADIUS
            | PROP_INNER_RADIUS
            | PROP_SIDES
            | PROP_POSITION_X
            | PROP_POSITION_Y
            | PROP_POSITION_Z
            | PROP_ROTATION
            | PROP_PROFILE_ROTATION
            | PROP_TWIST_ALONG_PATH
            | PROP_SCALE_ALONG_PATH
            | PROP_EXTRUSION_HEIGHT
            | PROP_TAPER_ANGLE
            | PROP_REVOLVE_ANGLE
            | PROP_AXIS_POSITION_X
            | PROP_AXIS_POSITION_Y
            | PROP_AXIS_POSITION_Z
            | PROP_AXIS_DIRECTION_X
            | PROP_AXIS_DIRECTION_Y
            | PROP_AXIS_DIRECTION_Z
            | PROP_PYRAMID_TYPE
            | PROP_LOFT_NORMALS
            | PROP_LOFT_START_DRAFT_ANGLE
            | PROP_LOFT_END_DRAFT_ANGLE
            | PROP_LOFT_START_MAGNITUDE
            | PROP_LOFT_END_MAGNITUDE
            | PROP_LOFT_CLOSED
            | PROP_LOFT_PERIODIC
    )
}

pub fn is_history_choice(field: &str) -> bool {
    matches!(field, PROP_HISTORY | PROP_SHOW_HISTORY)
}

pub fn is_surface_property_choice(field: &str) -> bool {
    matches!(
        field,
        PROP_SURFACE_WIREFRAME_TYPE
            | PROP_SURFACE_MAINTAIN_ASSOCIATIVITY
            | PROP_SURFACE_SHOW_ASSOCIATIVITY
    )
}

pub fn is_loft_geometry_choice(field: &str) -> bool {
    matches!(
        field,
        PROP_LOFT_NORMALS | PROP_LOFT_CLOSED | PROP_LOFT_PERIODIC
    )
}

pub fn is_specialized_property(field: &str) -> bool {
    matches!(
        field,
        "solid_history_type"
            | PROP_OPERAND
            | PROP_BANK
            | PROP_SWEEP_LENGTH
            | PROP_LOFT_TYPE
            | PROP_LOFT_SECTION_COUNT
            | PROP_EXTRUSION_DIRECTION_X
            | PROP_EXTRUSION_DIRECTION_Y
            | PROP_EXTRUSION_DIRECTION_Z
            | PROP_SURFACE_TYPE
            | PROP_SURFACE_WIREFRAME_TYPE
            | PROP_SURFACE_U_ISOLINES
            | PROP_SURFACE_V_ISOLINES
            | PROP_SURFACE_MAINTAIN_ASSOCIATIVITY
            | PROP_SURFACE_SHOW_ASSOCIATIVITY
            | PROP_SURFACE_TRIMMED
            | PROP_SURFACE_TRIMMING_EDGES
    ) || is_primitive_property(field)
        || is_history_choice(field)
}

fn apply_extrusion_geometry_property(
    value: &mut SolidHistorySweep,
    field: &str,
    text: &str,
) -> Option<bool> {
    if value.path_entity.is_some() && matches!(field, PROP_EXTRUSION_HEIGHT | PROP_TAPER_ANGLE) {
        return Some(false);
    }
    match field {
        PROP_POSITION_X | PROP_POSITION_Y | PROP_POSITION_Z => {
            let axis = match field {
                PROP_POSITION_X => 0,
                PROP_POSITION_Y => 1,
                _ => 2,
            };
            let target = crate::entities::common::parse_length(text)?;
            if !target.is_finite() {
                return Some(false);
            }
            let current = matrix(value.base.transform)?;
            let reference = current.transform_point3(glam::DVec3::new(
                value.reference_point.x,
                value.reference_point.y,
                value.reference_point.z,
            ));
            if !reference.is_finite() || (target - reference[axis]).abs() <= 1e-12 {
                return Some(false);
            }
            let mut delta = glam::DVec3::ZERO;
            delta[axis] = target - reference[axis];
            let updated = glam::DMat4::from_translation(delta) * current;
            if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
                return Some(false);
            }
            value.base.transform = updated.to_cols_array();
            Some(true)
        }
        PROP_EXTRUSION_HEIGHT => {
            let height = crate::entities::common::parse_length(text)?;
            if !height.is_finite() || height <= 1e-9 {
                return Some(false);
            }
            let direction =
                glam::DVec3::new(value.direction.x, value.direction.y, value.direction.z);
            let Some(unit) = direction.try_normalize() else {
                return Some(false);
            };
            let updated = unit * height;
            if (updated - direction).length_squared() <= 1e-24 {
                return Some(false);
            }
            value.direction = document::types::Vector3::new(updated.x, updated.y, updated.z);
            value.end_draft_distance = height;
            Some(true)
        }
        PROP_TAPER_ANGLE => {
            let angle = crate::entities::common::parse_angle(text)?;
            if !angle.is_finite()
                || angle.abs() >= std::f64::consts::FRAC_PI_2
                || (angle - value.draft_angle).abs() <= 1e-12
            {
                return Some(false);
            }
            value.draft_angle = angle;
            Some(true)
        }
        _ => None,
    }
}

/// A factor typed into a solid's property: arithmetic works (`=3/2`), a
/// unit name does not.
fn typed_factor(text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar).ok()
}

fn apply_revolve_geometry_property(
    value: &mut SolidHistoryRevolve,
    field: &str,
    text: &str,
) -> Option<bool> {
    if field == PROP_REVOLVE_ANGLE {
        let angle = crate::entities::common::parse_angle(text)?;
        if !angle.is_finite()
            || angle.abs() <= 1e-12
            || angle.abs() > std::f64::consts::TAU + 1e-12
            || (angle - value.revolve_angle).abs() <= 1e-12
        {
            return Some(false);
        }
        value.revolve_angle = angle;
        return Some(true);
    }

    if matches!(
        field,
        PROP_AXIS_POSITION_X | PROP_AXIS_POSITION_Y | PROP_AXIS_POSITION_Z
    ) {
        let axis = match field {
            PROP_AXIS_POSITION_X => 0,
            PROP_AXIS_POSITION_Y => 1,
            _ => 2,
        };
        if !revolve_position_component_editable(value, axis) {
            return Some(false);
        }
        let target = crate::entities::common::parse_length(text)?;
        if !target.is_finite() {
            return Some(false);
        }
        let mut world = world_point(
            value.base.transform,
            [value.axis_point.x, value.axis_point.y, value.axis_point.z],
        )?;
        if (world[axis] - target).abs() <= 1e-12 {
            return Some(false);
        }
        world[axis] = target;
        let local = local_point(value.base.transform, world)?;
        if !local.is_finite() {
            return Some(false);
        }
        value.axis_point = document::types::Vector3::new(local.x, local.y, local.z);
        return Some(true);
    }

    if matches!(
        field,
        PROP_AXIS_DIRECTION_X | PROP_AXIS_DIRECTION_Y | PROP_AXIS_DIRECTION_Z
    ) {
        let axis = match field {
            PROP_AXIS_DIRECTION_X => 0,
            PROP_AXIS_DIRECTION_Y => 1,
            _ => 2,
        };
        let target = typed_factor(text)?;
        let Some((normal, capacity)) = revolve_direction_component_capacity(value, axis) else {
            return Some(false);
        };
        if !target.is_finite() || capacity <= 1e-9 || target.abs() > capacity + 1e-12 {
            return Some(false);
        }
        let current_world = world_vector(
            value.base.transform,
            [value.direction.x, value.direction.y, value.direction.z],
        )?;
        let target = target.clamp(-capacity, capacity);
        if (current_world[axis] - target).abs() <= 1e-12 {
            return Some(false);
        }
        let component_axis = match axis {
            0 => glam::DVec3::X,
            1 => glam::DVec3::Y,
            _ => glam::DVec3::Z,
        };
        let Some(projected_axis) = (component_axis - normal * normal[axis]).try_normalize() else {
            return Some(false);
        };
        let other_axis = normal.cross(projected_axis);
        let along_projected = target / capacity;
        let remaining = (1.0 - along_projected * along_projected).max(0.0).sqrt();
        let other_sign = if current_world.dot(other_axis) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let world = projected_axis * along_projected + other_axis * (other_sign * remaining);
        let Some(local) = matrix(value.base.transform)?
            .inverse()
            .transform_vector3(world)
            .try_normalize()
        else {
            return Some(false);
        };
        let current = glam::DVec3::new(value.direction.x, value.direction.y, value.direction.z)
            .normalize_or_zero();
        if (local - current).length_squared() <= 1e-24 {
            return Some(false);
        }
        value.direction = document::types::Vector3::new(local.x, local.y, local.z);
        return Some(true);
    }

    None
}

pub fn apply_history_choice(
    document: &mut document::Document,
    handle: document::Handle,
    field: &str,
    value: &str,
) -> bool {
    let show_history_mode = document.header.show_solid_history.clamp(0, 2);
    let Some(graph) = document.solid_history_graph(handle) else {
        return false;
    };
    let Some(ObjectType::DynamicBlock(object)) = document.objects.get_mut(&graph.root) else {
        return false;
    };
    let DynamicBlockData::SolidHistory(history) = &mut object.data else {
        return false;
    };
    let before = (history.record_history, history.show_history);
    match field {
        PROP_HISTORY => {
            history.record_history = if value.eq_ignore_ascii_case("Record") {
                true
            } else if value.eq_ignore_ascii_case("None") {
                false
            } else {
                return false;
            };
        }
        PROP_SHOW_HISTORY if show_history_mode == 1 => {
            history.show_history = if value.eq_ignore_ascii_case("Yes") {
                true
            } else if value.eq_ignore_ascii_case("No") {
                false
            } else {
                return false;
            };
        }
        _ => return false,
    }
    before != (history.record_history, history.show_history)
}

fn apply_rectangular_geometry_property(
    value: &mut SolidHistoryBox,
    field: &str,
    text: &str,
) -> Option<bool> {
    if field == PROP_ROTATION {
        let target = crate::entities::common::parse_direction(text)?;
        if !target.is_finite() {
            return Some(false);
        }
        let current = matrix(value.base.transform)?;
        let center =
            current.transform_point3(glam::DVec3::new(value.length * 0.5, value.width * 0.5, 0.0));
        if !center.is_finite() {
            return Some(false);
        }
        let projected = current.x_axis.truncate();
        if projected.length_squared() <= 1e-12 {
            return Some(false);
        }
        let current_angle = projected.y.atan2(projected.x);
        let delta = (target - current_angle + std::f64::consts::PI)
            .rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        if delta.abs() <= 1e-12 {
            return Some(false);
        }
        let updated = glam::DMat4::from_translation(center)
            * glam::DMat4::from_rotation_z(delta)
            * glam::DMat4::from_translation(-center)
            * current;
        if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
            return Some(false);
        }
        value.base.transform = updated.to_cols_array();
        return Some(true);
    }
    let axis = match field {
        PROP_POSITION_X => 0,
        PROP_POSITION_Y => 1,
        PROP_POSITION_Z => 2,
        _ => return None,
    };
    let target = crate::entities::common::parse_length(text)?;
    if !target.is_finite() {
        return Some(false);
    }
    let current = matrix(value.base.transform)?;
    let center =
        current.transform_point3(glam::DVec3::new(value.length * 0.5, value.width * 0.5, 0.0));
    if !center.is_finite() {
        return Some(false);
    }
    if target == center[axis] {
        return Some(false);
    }
    let mut delta = glam::DVec3::ZERO;
    delta[axis] = target - center[axis];
    value.base.transform = (glam::DMat4::from_translation(delta) * current).to_cols_array();
    Some(true)
}

fn apply_sphere_geometry_property(
    value: &mut SolidHistorySphere,
    field: &str,
    text: &str,
) -> Option<bool> {
    let axis = match field {
        PROP_POSITION_X => 0,
        PROP_POSITION_Y => 1,
        PROP_POSITION_Z => 2,
        _ => return None,
    };
    let target = crate::entities::common::parse_length(text)?;
    if !target.is_finite() {
        return Some(false);
    }
    let current = matrix(value.base.transform)?;
    let center = current.transform_point3(glam::DVec3::ZERO);
    if !center.is_finite() || (target - center[axis]).abs() <= 1e-12 {
        return Some(false);
    }
    let mut delta = glam::DVec3::ZERO;
    delta[axis] = target - center[axis];
    let updated = glam::DMat4::from_translation(delta) * current;
    if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
        return Some(false);
    }
    value.base.transform = updated.to_cols_array();
    Some(true)
}

fn apply_position_property(
    transform: &mut [f64; 16],
    field: &str,
    text: &str,
) -> Option<bool> {
    let axis = match field {
        PROP_POSITION_X => 0,
        PROP_POSITION_Y => 1,
        PROP_POSITION_Z => 2,
        _ => return None,
    };
    let target = crate::entities::common::parse_length(text)?;
    if !target.is_finite() {
        return Some(false);
    }
    let current = matrix(*transform)?;
    let origin = current.transform_point3(glam::DVec3::ZERO);
    if !origin.is_finite() || (target - origin[axis]).abs() <= 1e-12 {
        return Some(false);
    }
    let mut delta = glam::DVec3::ZERO;
    delta[axis] = target - origin[axis];
    let updated = glam::DMat4::from_translation(delta) * current;
    if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
        return Some(false);
    }
    *transform = updated.to_cols_array();
    Some(true)
}

fn apply_sweep_geometry_property(
    value: &mut SolidHistorySweep,
    field: &str,
    text: &str,
) -> Option<bool> {
    match field {
        PROP_PROFILE_ROTATION => {
            let target = crate::entities::common::parse_angle(text)?;
            if !target.is_finite() || (target - value.align_angle).abs() <= 1e-12 {
                return Some(false);
            }
            value.align_angle = target;
            Some(true)
        }
        PROP_TWIST_ALONG_PATH => {
            let target = crate::entities::common::parse_angle(text)?;
            if !target.is_finite() || (target - value.twist_angle).abs() <= 1e-12 {
                return Some(false);
            }
            value.twist_angle = target;
            Some(true)
        }
        PROP_SCALE_ALONG_PATH => {
            let target = typed_factor(text)?;
            if !target.is_finite() || target <= 1e-9 || (target - value.scale_factor).abs() <= 1e-12
            {
                return Some(false);
            }
            value.scale_factor = target;
            Some(true)
        }
        _ => None,
    }
}

fn apply_loft_geometry_property(
    value: &mut SolidHistoryLoft,
    field: &str,
    text: &str,
) -> Option<bool> {
    let current = loft_parameters(value);
    let mut parameters = current.clone();
    match field {
        PROP_LOFT_NORMALS => {
            let Some(index) = LOFT_NORMAL_CHOICES
                .iter()
                .position(|name| name.eq_ignore_ascii_case(text.trim()))
            else {
                return Some(false);
            };
            parameters.normals = index as i32;
        }
        PROP_LOFT_START_DRAFT_ANGLE | PROP_LOFT_END_DRAFT_ANGLE => {
            if parameters.normals != 6 {
                return Some(false);
            }
            let Some(angle) = crate::entities::common::parse_angle(text)
                .filter(|angle| angle.is_finite() && (0.0..=std::f64::consts::PI).contains(angle))
            else {
                return Some(false);
            };
            if field == PROP_LOFT_START_DRAFT_ANGLE {
                parameters.start_draft_angle = angle;
            } else {
                parameters.end_draft_angle = angle;
            }
        }
        PROP_LOFT_START_MAGNITUDE | PROP_LOFT_END_MAGNITUDE => {
            if parameters.normals != 6 {
                return Some(false);
            }
            let Some(magnitude) =
                typed_factor(text).filter(|magnitude| magnitude.is_finite() && *magnitude >= 0.0)
            else {
                return Some(false);
            };
            if field == PROP_LOFT_START_MAGNITUDE {
                parameters.start_magnitude = magnitude;
            } else {
                parameters.end_magnitude = magnitude;
            }
        }
        PROP_LOFT_CLOSED => {
            if !loft_closed_editable(value) {
                return Some(false);
            }
            parameters.closed = if text.trim().eq_ignore_ascii_case("Yes") {
                true
            } else if text.trim().eq_ignore_ascii_case("No") {
                false
            } else {
                return Some(false);
            };
        }
        PROP_LOFT_PERIODIC => {
            if !parameters.closed {
                return Some(false);
            }
            parameters.periodic = if text.trim().eq_ignore_ascii_case("Yes") {
                true
            } else if text.trim().eq_ignore_ascii_case("No") {
                false
            } else {
                return Some(false);
            };
        }
        _ => return None,
    }
    if parameters == current {
        return Some(false);
    }
    value.parameters = Some(parameters);
    Some(true)
}

pub(super) fn canonicalize_cylinder_radii(value: &mut SolidHistoryCylinder) -> bool {
    if value.minor_radius <= value.major_radius {
        value.x_radius = value.major_radius;
        return true;
    }
    let Some(current) = matrix(value.base.transform) else {
        return false;
    };
    std::mem::swap(&mut value.major_radius, &mut value.minor_radius);
    value.x_radius = value.major_radius;
    value.base.transform =
        (current * glam::DMat4::from_rotation_z(std::f64::consts::FRAC_PI_2)).to_cols_array();
    true
}

fn apply_pyramid_geometry_property(
    value: &mut SolidHistoryPyramid,
    field: &str,
    text: &str,
) -> Option<bool> {
    if field == PROP_PYRAMID_TYPE {
        let next_inscribed = if text.eq_ignore_ascii_case("Inscribed") {
            true
        } else if text.eq_ignore_ascii_case("Circumscribed") {
            false
        } else {
            return Some(false);
        };
        let old_inscribed = pyramid_is_inscribed(value);
        if next_inscribed == old_inscribed {
            return Some(false);
        }
        let factor = pyramid_apothem_factor(value.sides);
        if factor <= 1e-9 {
            return Some(false);
        }
        let base_display = if old_inscribed {
            value.radius
        } else {
            value.radius * factor
        };
        let top_display = if old_inscribed {
            value.top_radius
        } else {
            value.top_radius * factor
        };
        let Some(current) = matrix(value.base.transform) else {
            return Some(false);
        };
        value.radius = if next_inscribed {
            base_display
        } else {
            base_display / factor
        };
        value.top_radius = if next_inscribed {
            top_display
        } else {
            top_display / factor
        };
        let half = std::f64::consts::PI / value.sides.clamp(3, 32) as f64;
        let delta = if next_inscribed { half } else { -half };
        value.base.transform = (current * glam::DMat4::from_rotation_z(delta)).to_cols_array();
        value.operation_minor = if next_inscribed { -1 } else { 0 };
        return Some(true);
    }
    if field == PROP_ROTATION {
        let target = crate::entities::common::parse_direction(text)?;
        if !target.is_finite() {
            return Some(false);
        }
        let current = matrix(value.base.transform)?;
        let projected = current.x_axis.truncate();
        if projected.length_squared() <= 1e-12 {
            return Some(false);
        }
        let current_angle = projected.y.atan2(projected.x);
        let target_vertex_angle = if pyramid_is_inscribed(value) {
            target
        } else {
            target - std::f64::consts::PI / value.sides.clamp(3, 32) as f64
        };
        let delta = (target_vertex_angle - current_angle + std::f64::consts::PI)
            .rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        if delta.abs() <= 1e-12 {
            return Some(false);
        }
        let updated = current * glam::DMat4::from_rotation_z(delta);
        if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
            return Some(false);
        }
        value.base.transform = updated.to_cols_array();
        return Some(true);
    }
    let axis = match field {
        PROP_POSITION_X => 0,
        PROP_POSITION_Y => 1,
        PROP_POSITION_Z => 2,
        _ => return None,
    };
    let target = crate::entities::common::parse_length(text)?;
    if !target.is_finite() {
        return Some(false);
    }
    let current = matrix(value.base.transform)?;
    let origin = current.transform_point3(glam::DVec3::ZERO);
    if !origin.is_finite() || (target - origin[axis]).abs() <= 1e-12 {
        return Some(false);
    }
    let mut delta = glam::DVec3::ZERO;
    delta[axis] = target - origin[axis];
    let updated = glam::DMat4::from_translation(delta) * current;
    if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
        return Some(false);
    }
    value.base.transform = updated.to_cols_array();
    Some(true)
}

pub(super) fn set_pyramid_sides(value: &mut SolidHistoryPyramid, sides: i32) -> bool {
    if !(3..=32).contains(&sides) || sides == value.sides {
        return false;
    }
    if !pyramid_is_inscribed(value) {
        let Some(current) = matrix(value.base.transform) else {
            return false;
        };
        let old_factor = pyramid_apothem_factor(value.sides);
        let new_factor = pyramid_apothem_factor(sides);
        value.radius = value.radius * old_factor / new_factor;
        value.top_radius = value.top_radius * old_factor / new_factor;
        let old_half = std::f64::consts::PI / value.sides.clamp(3, 32) as f64;
        let new_half = std::f64::consts::PI / sides as f64;
        value.base.transform =
            (current * glam::DMat4::from_rotation_z(old_half - new_half)).to_cols_array();
    }
    value.sides = sides;
    true
}

fn apply_brep_position_property(
    value: &mut SolidHistoryBrep,
    field: &str,
    text: &str,
) -> Option<bool> {
    let axis = match field {
        PROP_POSITION_X => 0,
        PROP_POSITION_Y => 1,
        PROP_POSITION_Z => 2,
        _ => return None,
    };
    let Some(target) = crate::entities::common::parse_length(text) else {
        return Some(false);
    };
    if !target.is_finite() {
        return Some(false);
    }
    let Some(current) = matrix(value.base.transform) else {
        return Some(false);
    };
    let position = current.transform_point3(glam::DVec3::ZERO);
    let mut next = position;
    next[axis] = target;
    if next == position {
        return Some(true);
    }
    let updated = glam::DMat4::from_translation(next - position) * current;
    if !updated.is_finite() || updated.determinant().abs() <= 1e-12 {
        return Some(false);
    }
    value.base.transform = updated.to_cols_array();
    Some(true)
}

pub fn apply_primitive_property(
    operation: &mut SolidHistoryOperation,
    field: &str,
    value: &str,
) -> bool {
    corner_frame(operation);
    let applied = apply_primitive_property_at_corner(operation, field, value);
    centre_frame(operation);
    applied
}

/// The edit of a field that only this kind of solid has or that also places it.
/// `None` when the field is one of its sizes.
fn apply_geometry_property(
    operation: &mut SolidHistoryOperation,
    field: &str,
    value: &str,
) -> Option<bool> {
    match operation {
        SolidHistoryOperation::Brep(brep) => apply_brep_position_property(brep, field, value),
        SolidHistoryOperation::Box(solid) | SolidHistoryOperation::Wedge(solid) => {
            apply_rectangular_geometry_property(solid, field, value)
        }
        SolidHistoryOperation::Sphere(sphere) => {
            apply_sphere_geometry_property(sphere, field, value)
        }
        SolidHistoryOperation::Cone(cone) => {
            apply_position_property(&mut cone.base.transform, field, value)
        }
        SolidHistoryOperation::Cylinder(cylinder) => {
            apply_position_property(&mut cylinder.base.transform, field, value)
        }
        SolidHistoryOperation::Sweep(sweep) => apply_sweep_geometry_property(sweep, field, value),
        SolidHistoryOperation::Loft(loft) => apply_loft_geometry_property(loft, field, value),
        SolidHistoryOperation::Extrusion(extrusion) => {
            apply_extrusion_geometry_property(extrusion, field, value)
        }
        SolidHistoryOperation::Revolve(revolve) => {
            apply_revolve_geometry_property(revolve, field, value)
        }
        SolidHistoryOperation::Torus(torus) => {
            apply_position_property(&mut torus.base.transform, field, value)
        }
        SolidHistoryOperation::Pyramid(pyramid) => {
            apply_pyramid_geometry_property(pyramid, field, value)
        }
        _ => None,
    }
}

/// Makes a box or a wedge `next` long, wide or high; its length and width grow
/// about its middle.
fn apply_rectangular_size(value: &mut SolidHistoryBox, field: &str, next: f64) -> bool {
    let (current_size, local_shift) = match field {
        PROP_LENGTH => (
            value.length,
            glam::DVec3::new((value.length - next) * 0.5, 0.0, 0.0),
        ),
        PROP_WIDTH => (
            value.width,
            glam::DVec3::new(0.0, (value.width - next) * 0.5, 0.0),
        ),
        PROP_HEIGHT => (value.height, glam::DVec3::ZERO),
        _ => return false,
    };
    if !current_size.is_finite() || current_size < 1e-6 || next == current_size {
        return false;
    }
    if local_shift != glam::DVec3::ZERO {
        let Some(current) = matrix(value.base.transform) else {
            return false;
        };
        value.base.transform =
            (current * glam::DMat4::from_translation(local_shift)).to_cols_array();
    }
    match field {
        PROP_LENGTH => value.length = next,
        PROP_WIDTH => value.width = next,
        _ => value.height = next,
    }
    true
}

/// Sets a height or radius of a cone; one that has to be positive keeps its
/// value for a `number` that is not. False for a field a cone has not or a
/// radius it cannot have.
fn apply_cone_size(value: &mut SolidHistoryCone, field: &str, number: f64) -> bool {
    let positive = || (number > 0.0).then_some(number);
    match field {
        PROP_BASE_RADIUS => {
            let Some(radius) = positive() else {
                return false;
            };
            let ratio = if value.base_x_radius > 1e-9 {
                value.base_y_radius / value.base_x_radius
            } else {
                1.0
            };
            value.base_x_radius = radius;
            value.base_y_radius = radius * ratio;
        }
        PROP_BASE_MAJOR_RADIUS => {
            value.base_x_radius = positive().unwrap_or(value.base_x_radius);
        }
        PROP_BASE_MINOR_RADIUS => {
            value.base_y_radius = positive().unwrap_or(value.base_y_radius);
        }
        PROP_TOP_RADIUS => {
            if number < 0.0 {
                return false;
            }
            value.top_radius = number;
        }
        PROP_TOP_MAJOR_RADIUS => {
            if number < 0.0 {
                return false;
            }
            value.top_radius = number;
        }
        PROP_TOP_MINOR_RADIUS => {
            if number < 0.0 || value.base_y_radius.abs() <= 1e-9 {
                return false;
            }
            value.top_radius = number * value.base_x_radius / value.base_y_radius;
        }
        PROP_HEIGHT => value.height = positive().unwrap_or(value.height),
        _ => return false,
    }
    true
}

fn apply_primitive_property_at_corner(
    operation: &mut SolidHistoryOperation,
    field: &str,
    value: &str,
) -> bool {
    if let Some(applied) = apply_geometry_property(operation, field, value) {
        return applied;
    }
    let Some(number) = (if field == PROP_SIDES {
        crate::entities::entry::parse_entry(value, crate::entities::entry::EntryKind::Count).ok()
    } else {
        crate::entities::common::parse_length(value)
    }) else {
        return false;
    };
    if !number.is_finite() {
        return false;
    }
    let positive = || (number > 0.0).then_some(number);
    if let SolidHistoryOperation::Box(value) | SolidHistoryOperation::Wedge(value) = operation {
        let Some(next) = positive() else {
            return false;
        };
        return apply_rectangular_size(value, field, next);
    }
    match operation {
        SolidHistoryOperation::Cylinder(value) => match field {
            PROP_RADIUS => {
                let Some(radius) = positive() else {
                    return false;
                };
                value.major_radius = radius;
                value.minor_radius = radius;
                value.x_radius = radius;
            }
            PROP_MAJOR_RADIUS => {
                value.major_radius = positive().unwrap_or(value.major_radius);
                if !canonicalize_cylinder_radii(value) {
                    return false;
                }
            }
            PROP_MINOR_RADIUS => {
                value.minor_radius = positive().unwrap_or(value.minor_radius);
                if !canonicalize_cylinder_radii(value) {
                    return false;
                }
            }
            PROP_HEIGHT => value.height = positive().unwrap_or(value.height),
            _ => return false,
        },
        SolidHistoryOperation::Cone(value) => {
            if !apply_cone_size(value, field, number) {
                return false;
            }
        }
        SolidHistoryOperation::Sphere(value) => {
            let Some(next) = positive() else {
                return false;
            };
            let radius = match field {
                PROP_RADIUS => next,
                PROP_DIAMETER => next * 0.5,
                _ => return false,
            };
            if (radius - value.radius).abs() <= 1e-12 {
                return false;
            }
            value.radius = radius;
        }
        SolidHistoryOperation::Torus(value) => match field {
            PROP_MAJOR_RADIUS => {
                let Some(radius) = positive() else {
                    return false;
                };
                if (radius - value.major_radius).abs() <= 1e-12 {
                    return false;
                }
                value.major_radius = radius;
            }
            PROP_MINOR_RADIUS => {
                let Some(radius) = positive() else {
                    return false;
                };
                if (radius - value.minor_radius).abs() <= 1e-12 {
                    return false;
                }
                value.minor_radius = radius;
            }
            _ => return false,
        },
        SolidHistoryOperation::Pyramid(value) => match field {
            PROP_BASE_RADIUS => {
                let Some(displayed) = positive() else {
                    return false;
                };
                value.radius = if pyramid_is_inscribed(value) {
                    displayed
                } else {
                    displayed / pyramid_apothem_factor(value.sides)
                };
            }
            PROP_TOP_RADIUS => {
                if number < 0.0 {
                    return false;
                }
                value.top_radius = if pyramid_is_inscribed(value) {
                    number
                } else {
                    number / pyramid_apothem_factor(value.sides)
                };
            }
            PROP_HEIGHT => value.height = positive().unwrap_or(value.height),
            PROP_SIDES => {
                let rounded = number.round();
                if (number - rounded).abs() > 1e-9 {
                    return false;
                }
                return set_pyramid_sides(value, rounded as i32);
            }
            _ => return false,
        },
        _ => return false,
    }
    positive().is_some()
        || field == PROP_SIDES
        || matches!(
            field,
            PROP_TOP_RADIUS | PROP_TOP_MAJOR_RADIUS | PROP_TOP_MINOR_RADIUS
        )
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// A sweep's scale along the path is a factor: arithmetic works, a length
    /// does not.
    #[test]
    fn the_sweep_scale_is_a_factor() {
        let mut sweep = SolidHistorySweep::default();
        assert_eq!(
            apply_sweep_geometry_property(&mut sweep, PROP_SCALE_ALONG_PATH, "=3/2"),
            Some(true)
        );
        assert_eq!(sweep.scale_factor, 1.5);
        assert_eq!(
            apply_sweep_geometry_property(&mut sweep, PROP_SCALE_ALONG_PATH, "2m"),
            None
        );
        assert_eq!(sweep.scale_factor, 1.5);
    }
}
