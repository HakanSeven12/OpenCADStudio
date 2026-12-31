//! The grips of a solid with a history, and what dragging one does.

use super::*;

fn profile_matrix(value: &SolidHistorySweep) -> Option<glam::DMat4> {
    Some(matrix(value.base.transform)? * matrix(value.sweep_entity_transform)?)
}

fn extrusion_profile_grips(value: &SolidHistorySweep) -> (Vec<GripDef>, Option<glam::DVec3>) {
    let Some(profile) = value.sweep_entity.as_ref().and_then(embedded_entity) else {
        return (Vec::new(), None);
    };
    let Some(transform) = profile_matrix(value) else {
        return (Vec::new(), None);
    };
    let source = profile.grips();
    if source.is_empty() {
        return (Vec::new(), None);
    }

    let mut center = glam::DVec3::ZERO;
    let mut count = 0.0;
    let grips = source
        .into_iter()
        .enumerate()
        .filter_map(|(index, grip)| {
            let world = transform.transform_point3(grip.world);
            if !world.is_finite() {
                return None;
            }
            center += world;
            count += 1.0;
            let transform_vector = |vector: glam::DVec3| {
                let vector = transform.transform_vector3(vector);
                (vector.length_squared() > 1e-12).then(|| vector.normalize())
            };
            Some(GripDef {
                id: GRIP_PROFILE_FIRST + index,
                world,
                is_midpoint: grip.is_midpoint,
                shape: grip.shape,
                dir: grip.dir.and_then(transform_vector),
                axis: grip.axis.and_then(transform_vector),
            })
        })
        .collect::<Vec<_>>();
    let center = (count > 0.0).then_some(center / count);
    (grips, center)
}

fn apply_extrusion_profile_grip(
    value: &mut SolidHistorySweep,
    index: usize,
    apply: GripApply,
) -> bool {
    let Some(mut profile) = value.sweep_entity.as_ref().and_then(embedded_entity) else {
        return false;
    };
    let Some(source_grip) = profile.grips().get(index).cloned() else {
        return false;
    };
    let Some(transform) = profile_matrix(value) else {
        return false;
    };
    let inverse = transform.inverse();
    if !inverse.is_finite() {
        return false;
    }
    let local_apply = match apply {
        GripApply::Absolute(world) => {
            let local = inverse.transform_point3(world);
            if !local.is_finite() {
                return false;
            }
            GripApply::Absolute(local)
        }
        GripApply::Translate(world_delta) => {
            let local_delta = inverse.transform_vector3(world_delta);
            if !local_delta.is_finite() || local_delta.length_squared() <= 1e-24 {
                return false;
            }
            GripApply::Translate(local_delta)
        }
    };
    profile.apply_grip(source_grip.id, local_apply);
    let Some(profile) = into_embedded_entity(profile) else {
        return false;
    };
    value.sweep_entity = Some(profile);
    true
}

fn sweep_placement_matrices(value: &SolidHistorySweep) -> Option<(glam::DMat4, glam::DMat4)> {
    let (profile, path) = ocs_solid::sweep_history_placements(value).ok()?;
    let matrix = |place: ocs_solid::model::Placement| {
        glam::DMat4::from_cols(
            glam::DVec3::from_array(place.x_axis).extend(0.0),
            glam::DVec3::from_array(place.y_axis).extend(0.0),
            glam::DVec3::from_array(place.z_axis).extend(0.0),
            glam::DVec3::from_array(place.origin).extend(1.0),
        )
    };
    Some((matrix(profile), matrix(path)))
}

fn sweep_embedded_grips(
    value: Option<&EmbeddedEntity>,
    transform: glam::DMat4,
    first_id: usize,
) -> Vec<GripDef> {
    let Some(entity) = value.and_then(embedded_entity) else {
        return Vec::new();
    };
    entity
        .grips()
        .into_iter()
        .enumerate()
        .filter_map(|(index, grip)| {
            let world = transform.transform_point3(grip.world);
            if !world.is_finite() {
                return None;
            }
            let transform_vector = |vector: glam::DVec3| {
                let vector = transform.transform_vector3(vector);
                (vector.length_squared() > 1e-12).then(|| vector.normalize())
            };
            Some(GripDef {
                id: first_id + index,
                world,
                is_midpoint: grip.is_midpoint,
                shape: grip.shape,
                dir: grip.dir.and_then(transform_vector),
                axis: grip.axis.and_then(transform_vector),
            })
        })
        .collect()
}

fn apply_sweep_embedded_grip(
    value: &mut Option<EmbeddedEntity>,
    transform: glam::DMat4,
    index: usize,
    apply: GripApply,
) -> bool {
    let Some(mut entity) = value.as_ref().and_then(embedded_entity) else {
        return false;
    };
    let Some(source_grip) = entity.grips().get(index).cloned() else {
        return false;
    };
    let inverse = transform.inverse();
    if !inverse.is_finite() {
        return false;
    }
    let apply = match apply {
        GripApply::Absolute(world) => {
            let local = inverse.transform_point3(world);
            if !local.is_finite() {
                return false;
            }
            GripApply::Absolute(local)
        }
        GripApply::Translate(world_delta) => {
            let local_delta = inverse.transform_vector3(world_delta);
            if !local_delta.is_finite() || local_delta.length_squared() <= 1e-24 {
                return false;
            }
            GripApply::Translate(local_delta)
        }
    };
    entity.apply_grip(source_grip.id, apply);
    let Some(entity) = into_embedded_entity(entity) else {
        return false;
    };
    *value = Some(entity);
    true
}

fn loft_section_grips(value: &SolidHistoryLoft) -> Vec<GripDef> {
    if !value.guides.is_empty() {
        return Vec::new();
    }
    let Some(transform) = matrix(value.base.transform) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut index = 0;
    for section in &value.cross_sections {
        let Some(entity) = embedded_entity(section) else {
            continue;
        };
        for source in entity.grips() {
            let id = GRIP_LOFT_SECTION_FIRST + index;
            index += 1;
            let world = transform.transform_point3(source.world);
            if !world.is_finite() {
                continue;
            }
            let transform_vector = |vector: glam::DVec3| {
                let vector = transform.transform_vector3(vector);
                (vector.length_squared() > 1e-12).then(|| vector.normalize())
            };
            result.push(GripDef {
                id,
                world,
                is_midpoint: source.is_midpoint,
                shape: source.shape,
                dir: source.dir.and_then(transform_vector),
                axis: source.axis.and_then(transform_vector),
            });
        }
    }
    result
}

fn apply_loft_section_grip(
    value: &mut SolidHistoryLoft,
    mut index: usize,
    apply: GripApply,
) -> bool {
    if !value.guides.is_empty() {
        return false;
    }
    let Some(transform) = matrix(value.base.transform) else {
        return false;
    };
    let inverse = transform.inverse();
    if !inverse.is_finite() {
        return false;
    }
    let local_apply = match apply {
        GripApply::Absolute(world) => {
            let local = inverse.transform_point3(world);
            if !local.is_finite() {
                return false;
            }
            GripApply::Absolute(local)
        }
        GripApply::Translate(world_delta) => {
            let local_delta = inverse.transform_vector3(world_delta);
            if !local_delta.is_finite() || local_delta.length_squared() <= 1e-24 {
                return false;
            }
            GripApply::Translate(local_delta)
        }
    };
    for section in &mut value.cross_sections {
        let Some(mut entity) = embedded_entity(section) else {
            continue;
        };
        let grips = entity.grips();
        if index >= grips.len() {
            index -= grips.len();
            continue;
        }
        let grip_id = grips[index].id;
        entity.apply_grip(grip_id, local_apply);
        let Some(entity) = into_embedded_entity(entity) else {
            return false;
        };
        *section = entity;
        return true;
    }
    false
}

fn revolve_profile_matrix(value: &SolidHistoryRevolve) -> Option<glam::DMat4> {
    let base = matrix(value.base.transform)?;
    let axis_point = glam::DVec3::new(value.axis_point.x, value.axis_point.y, value.axis_point.z);
    let axis = glam::DVec3::new(value.direction.x, value.direction.y, value.direction.z)
        .try_normalize()?;
    if !axis_point.is_finite() || !value.start_angle.is_finite() {
        return None;
    }
    Some(
        base * glam::DMat4::from_translation(axis_point)
            * glam::DMat4::from_axis_angle(axis, value.start_angle)
            * glam::DMat4::from_translation(-axis_point),
    )
}

fn revolve_profile_grips(value: &SolidHistoryRevolve) -> Vec<GripDef> {
    let Some(profile) = value.sweep_entity.as_ref().and_then(embedded_entity) else {
        return Vec::new();
    };
    let Some(transform) = revolve_profile_matrix(value) else {
        return Vec::new();
    };
    profile
        .grips()
        .into_iter()
        .enumerate()
        .filter_map(|(index, source)| {
            let world = transform.transform_point3(source.world);
            if !world.is_finite() {
                return None;
            }
            let transform_vector = |vector: glam::DVec3| {
                let vector = transform.transform_vector3(vector);
                (vector.length_squared() > 1e-12).then(|| vector.normalize())
            };
            Some(GripDef {
                id: GRIP_REVOLVE_PROFILE_FIRST + index,
                world,
                is_midpoint: source.is_midpoint,
                shape: source.shape,
                dir: source.dir.and_then(transform_vector),
                axis: source.axis.and_then(transform_vector),
            })
        })
        .collect()
}

fn apply_revolve_profile_grip(
    value: &mut SolidHistoryRevolve,
    index: usize,
    apply: GripApply,
) -> bool {
    let Some(mut profile) = value.sweep_entity.as_ref().and_then(embedded_entity) else {
        return false;
    };
    let Some(source) = profile.grips().get(index).cloned() else {
        return false;
    };
    let Some(transform) = revolve_profile_matrix(value) else {
        return false;
    };
    let inverse = transform.inverse();
    if !inverse.is_finite() {
        return false;
    }
    let apply = match apply {
        GripApply::Absolute(world) => {
            let local = inverse.transform_point3(world);
            if !local.is_finite() {
                return false;
            }
            GripApply::Absolute(local)
        }
        GripApply::Translate(delta) => {
            let local = inverse.transform_vector3(delta);
            if !local.is_finite() || local.length_squared() <= 1e-24 {
                return false;
            }
            GripApply::Translate(local)
        }
    };
    profile.apply_grip(source.id, apply);
    let Some(profile) = into_embedded_entity(profile) else {
        return false;
    };
    value.sweep_entity = Some(profile);
    true
}

fn extrusion_draft_grip(
    value: &SolidHistorySweep,
) -> Option<(glam::DVec3, glam::DVec3, glam::DVec3, f64, f64)> {
    if value.path_entity.is_some() {
        return None;
    }
    let (profile_grips, center) = extrusion_profile_grips(value);
    let center = center?;
    let transform = profile_matrix(value)?;
    let inverse = transform.inverse();
    if !inverse.is_finite() {
        return None;
    }
    let center_local = inverse.transform_point3(center);
    let anchor = profile_grips
        .into_iter()
        .filter_map(|grip| {
            let local = inverse.transform_point3(grip.world);
            let radius = (grip.world - center).length_squared();
            (local.is_finite() && radius > 1e-12).then_some((grip.world, local))
        })
        .min_by(|(_, a), (_, b)| {
            a.x.total_cmp(&b.x)
                .then_with(|| {
                    (a.y - center_local.y)
                        .abs()
                        .total_cmp(&(b.y - center_local.y).abs())
                })
                .then_with(|| {
                    (a.z - center_local.z)
                        .abs()
                        .total_cmp(&(b.z - center_local.z).abs())
                })
        })?
        .0;
    let radial = anchor - center;
    let radial_length = radial.length();
    if !radial_length.is_finite() || radial_length <= 1e-6 {
        return None;
    }
    let radial = radial / radial_length;
    let base = matrix(value.base.transform)?;
    let direction = base.transform_vector3(glam::DVec3::new(
        value.direction.x,
        value.direction.y,
        value.direction.z,
    ));
    let height = direction.length();
    if !direction.is_finite() || !height.is_finite() || height <= 1e-6 {
        return None;
    }
    let draft_offset = -height * value.draft_angle.tan();
    if !draft_offset.is_finite() {
        return None;
    }
    let base_top = anchor + direction;
    let world = base_top + radial * draft_offset;
    world
        .is_finite()
        .then_some((world, base_top, radial, radial_length, height))
}

fn apply_extrusion_draft_grip(value: &mut SolidHistorySweep, apply: GripApply) -> bool {
    let GripApply::Absolute(world) = apply else {
        return false;
    };
    let Some((_, base_top, radial, _, height)) = extrusion_draft_grip(value) else {
        return false;
    };
    let top_offset = (world - base_top).dot(radial);
    if !top_offset.is_finite() {
        return false;
    }
    let limit = 89.0_f64.to_radians();
    let desired = (-top_offset).atan2(height).clamp(-limit, limit);
    let angle = if desired > 0.0 && !extrusion_draft_rebuilds(value, desired) {
        // The maximum inset is profile-dependent. A corner radius is too
        // restrictive for many outlines, while allowing the pointer through
        // a collapsed outline makes the top grow again. Search the actual
        // rebuild boundary so every supported profile reaches its smallest
        // valid top without crossing into an inverted result.
        let mut valid = 0.0;
        let mut invalid = limit;
        for _ in 0..16 {
            let candidate = (valid + invalid) * 0.5;
            if extrusion_draft_rebuilds(value, candidate) {
                valid = candidate;
            } else {
                invalid = candidate;
            }
        }
        valid
    } else {
        desired
    };
    if !angle.is_finite() || (angle - value.draft_angle).abs() <= 1e-12 {
        return false;
    }
    value.draft_angle = angle;
    true
}

fn extrusion_draft_rebuilds(value: &SolidHistorySweep, angle: f64) -> bool {
    let mut candidate = value.clone();
    candidate.draft_angle = angle;
    let Some(profile) = candidate.sweep_entity.as_ref() else {
        return false;
    };
    let Ok((_, _, closed)) =
        ocs_solid::sweep_profile_geometry(profile, candidate.sweep_entity_transform)
    else {
        return false;
    };
    ocs_solid::rebuild_extrusion_with_mode(&candidate, !closed).is_ok()
}

fn grip(id: usize, world: glam::DVec3, shape: GripShape, axis: Option<glam::DVec3>) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: false,
        shape,
        dir: (shape == GripShape::Triangle).then_some(axis).flatten(),
        axis,
    }
}

pub fn fillet_radius_grip(body: &Brep, radius: f64) -> Option<GripDef> {
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    for (face_key, face) in body.faces.iter().enumerate() {
        let ocs_solid::model::r::Surface::Cylinder { frame, radius: cylinder_radius } = &face.surface
        else {
            continue;
        };
        if (cylinder_radius.abs() - radius).abs() > radius.max(1.0) * 1.0e-7 {
            continue;
        }
        let axis = glam::DVec3::from_array(frame.x_axis)
            .cross(glam::DVec3::from_array(frame.y_axis))
            .try_normalize()?;
        let origin = glam::DVec3::from_array(frame.origin);
        let points = ocs_solid::model::face_edges(body, face_key as u32)
            .into_iter()
            .filter_map(|(edge, _)| body.edges.get(edge as usize))
            .flat_map(|edge| edge.vertices)
            .filter_map(|vertex| body.vertices.get(vertex as usize))
            .map(|vertex| glam::DVec3::from_array(vertex.point))
            .collect::<Vec<_>>();
        let minimum = points
            .iter()
            .map(|point| (*point - origin).dot(axis))
            .reduce(f64::min)?;
        let maximum = points
            .iter()
            .map(|point| (*point - origin).dot(axis))
            .reduce(f64::max)?;
        let center = origin + axis * ((minimum + maximum) * 0.5);
        let radial = points
            .iter()
            .map(|point| *point - center - axis * (*point - center).dot(axis))
            .find_map(|radial| radial.try_normalize())?;
        return Some(grip(
            GRIP_FILLET_RADIUS,
            center + radial * radius,
            GripShape::Square,
            Some(radial),
        ));
    }
    None
}

pub fn chamfer_distance_grips(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryChamfer,
) -> Vec<GripDef> {
    // The chamfer's edge ordinals name edges of the solid it was cut from.
    let Some(source) = document
        .solid_history_tree(handle)
        .and_then(|tree| tree.find(value.base.node_id())?.operands.first().cloned())
        .and_then(|operand| ocs_solid::rebuild_history_tree(&operand).ok())
    else {
        return Vec::new();
    };
    let Some(edge) = value
        .edges
        .first()
        .and_then(|ordinal| usize::try_from(*ordinal).ok())
        .and_then(|ordinal| source.edges.get(ordinal))
    else {
        return Vec::new();
    };
    let Some(base_face) = u32::try_from(value.base_face)
        .ok()
        .filter(|face| (*face as usize) < source.faces.len())
    else {
        return Vec::new();
    };
    let Some(other_face) = edge.uses.iter().map(|edge_use| edge_use.face).find(|face| *face != base_face)
    else {
        return Vec::new();
    };
    let outward = |face| {
        let (_, normal) = ocs_solid::model::face_plane(&source, face)?;
        glam::DVec3::from_array(normal).try_normalize()
    };
    let Some(base_normal) = outward(base_face) else {
        return Vec::new();
    };
    let Some(other_normal) = outward(other_face) else {
        return Vec::new();
    };
    let dot = base_normal.dot(other_normal);
    let Some(base_inward) = (-(other_normal - base_normal * dot)).try_normalize() else {
        return Vec::new();
    };
    let Some(other_inward) = (-(base_normal - other_normal * dot)).try_normalize() else {
        return Vec::new();
    };
    let Some(start) = source.vertices.get(edge.vertices[0] as usize) else {
        return Vec::new();
    };
    let Some(end) = source.vertices.get(edge.vertices[1] as usize) else {
        return Vec::new();
    };
    let midpoint =
        (glam::DVec3::from_array(start.point) + glam::DVec3::from_array(end.point)) * 0.5;
    [
        (GRIP_CHAMFER_DISTANCE1, value.base_distance, base_inward),
        (GRIP_CHAMFER_DISTANCE2, value.other_distance, other_inward),
    ]
    .into_iter()
    .filter(|(_, distance, _)| distance.is_finite() && *distance > 0.0)
    .map(|(id, distance, axis)| {
        grip(
            id,
            midpoint + axis * distance,
            GripShape::Square,
            Some(axis),
        )
    })
    .collect()
}

/// The grips of a solid, gathered in its own frame.
#[derive(Default)]
struct Grips(Vec<GripDef>);

impl Grips {
    /// A grip at `point` of the frame `transform`, left out where that has no
    /// place in the world.
    fn add(
        &mut self,
        id: usize,
        transform: [f64; 16],
        point: [f64; 3],
        shape: GripShape,
        axis: Option<[f64; 3]>,
    ) {
        if let Some(world) = world_point(transform, point) {
            self.0.push(grip(
                id,
                world,
                shape,
                axis.and_then(|vector| world_vector(transform, vector)),
            ));
        }
    }
}

fn box_grips(grips: &mut Grips, value: &SolidHistoryBox) {
    for corner in 0..8 {
        grips.add(
            GRIP_BOX_CORNER_FIRST + corner,
            value.base.transform,
            [
                if corner & 1 == 0 { 0.0 } else { value.length },
                if corner & 2 == 0 { 0.0 } else { value.width },
                if corner & 4 == 0 { 0.0 } else { value.height },
            ],
            GripShape::Square,
            None,
        );
    }
    for (id, point, axis) in [
        (
            GRIP_BOX_FACE_X_MIN,
            [0.0, value.width * 0.5, value.height * 0.5],
            [-1.0, 0.0, 0.0],
        ),
        (
            GRIP_BOX_FACE_X_MAX,
            [value.length, value.width * 0.5, value.height * 0.5],
            [1.0, 0.0, 0.0],
        ),
        (
            GRIP_BOX_FACE_Y_MIN,
            [value.length * 0.5, 0.0, value.height * 0.5],
            [0.0, -1.0, 0.0],
        ),
        (
            GRIP_BOX_FACE_Y_MAX,
            [value.length * 0.5, value.width, value.height * 0.5],
            [0.0, 1.0, 0.0],
        ),
        (
            GRIP_BOX_FACE_Z_MIN,
            [value.length * 0.5, value.width * 0.5, 0.0],
            [0.0, 0.0, -1.0],
        ),
        (
            GRIP_BOX_FACE_Z_MAX,
            [value.length * 0.5, value.width * 0.5, value.height],
            [0.0, 0.0, 1.0],
        ),
    ] {
        grips.add(
            id,
            value.base.transform,
            point,
            GripShape::Triangle,
            Some(axis),
        );
    }
}

fn wedge_grips(grips: &mut Grips, value: &SolidHistoryBox) {
    grips.add(
        GRIP_LENGTH,
        value.base.transform,
        [value.length, value.width * 0.5, 0.0],
        GripShape::Square,
        None,
    );
    grips.add(
        GRIP_WIDTH,
        value.base.transform,
        [value.length * 0.5, value.width, 0.0],
        GripShape::Square,
        None,
    );
    grips.add(
        GRIP_HEIGHT,
        value.base.transform,
        [value.length * 0.5, value.width * 0.5, value.height],
        GripShape::Square,
        Some([0.0, 0.0, 1.0]),
    );
}

fn cylinder_grips(grips: &mut Grips, value: &SolidHistoryCylinder) {
    let scale = value
        .major_radius
        .abs()
        .max(value.minor_radius.abs())
        .max(1.0);
    if (value.major_radius - value.minor_radius).abs() > 1e-9 * scale {
        grips.add(
            GRIP_MAJOR_RADIUS,
            value.base.transform,
            [value.major_radius, 0.0, value.height * 0.5],
            GripShape::Square,
            None,
        );
        grips.add(
            GRIP_MINOR_RADIUS,
            value.base.transform,
            [0.0, value.minor_radius, value.height * 0.5],
            GripShape::Square,
            None,
        );
    } else {
        grips.add(
            GRIP_RADIUS,
            value.base.transform,
            [value.major_radius, 0.0, value.height * 0.5],
            GripShape::Square,
            None,
        );
    }
    grips.add(
        GRIP_HEIGHT,
        value.base.transform,
        [0.0, 0.0, value.height],
        GripShape::Square,
        Some([0.0, 0.0, 1.0]),
    );
}

fn pyramid_grips(grips: &mut Grips, value: &SolidHistoryPyramid) {
    grips.add(
        GRIP_RADIUS,
        value.base.transform,
        [value.radius, 0.0, 0.0],
        GripShape::Square,
        None,
    );
    grips.add(
        GRIP_TOP_RADIUS,
        value.base.transform,
        [value.top_radius, 0.0, value.height],
        GripShape::Square,
        None,
    );
    grips.add(
        GRIP_HEIGHT,
        value.base.transform,
        [0.0, 0.0, value.height],
        GripShape::Square,
        Some([0.0, 0.0, 1.0]),
    );
    let angle = (value.sides.clamp(3, 32) as f64 * 5.0).to_radians();
    grips.add(
        GRIP_SIDES,
        value.base.transform,
        [value.radius * angle.cos(), value.radius * angle.sin(), 0.0],
        GripShape::Triangle,
        None,
    );
}

fn extrusion_grips(grips: &mut Grips, value: &SolidHistorySweep, is_surface: bool) {
    let (profile_grips, profile_center) = extrusion_profile_grips(value);
    if !is_surface {
        grips.0.extend(profile_grips);
    }
    let direction = [value.direction.x, value.direction.y, value.direction.z];
    if value.path_entity.is_none() {
        if let (Some(center), Some(base)) = (profile_center, matrix(value.base.transform)) {
            let direction = base.transform_vector3(glam::DVec3::from_array(direction));
            if direction.length_squared() > 1e-12 {
                let mut height_grip = grip(
                    GRIP_HEIGHT,
                    center + direction,
                    GripShape::Triangle,
                    Some(direction.normalize()),
                );
                if is_surface {
                    // Surface construction arrows keep one stable screen
                    // orientation while their world-space axis continues to
                    // constrain the edit.
                    height_grip.dir = None;
                }
                grips.0.push(height_grip);
            }
        }
        if let Some((world, _, radial, _, _)) = extrusion_draft_grip(value) {
            let mut draft_grip = grip(GRIP_DRAFT, world, GripShape::Triangle, Some(radial));
            if is_surface {
                draft_grip.dir = None;
            }
            grips.0.push(draft_grip);
        }
    }
}

pub fn primitive_grips(document: &document::Document, handle: document::Handle) -> Vec<GripDef> {
    let Some(mut operation) = edit_operand(document, handle)
        .or_else(|| document.solid_history_operation(handle).cloned())
    else {
        return Vec::new();
    };
    corner_frame(&mut operation);
    let operation = &operation;
    if let SolidHistoryOperation::Fillet(value) = operation {
        let Some(radius) = value.radii.first().copied() else {
            return Vec::new();
        };
        let Some(EntityType::Solid3D(solid)) = document.get_entity(handle) else {
            return Vec::new();
        };
        return crate::scene::convert::solid3d_tess::solid_record(solid)
            .and_then(|body| fillet_radius_grip(&body, radius))
            .into_iter()
            .collect();
    }
    if let SolidHistoryOperation::Chamfer(value) = operation {
        return chamfer_distance_grips(document, handle, value);
    }
    let is_surface = matches!(document.get_entity(handle), Some(EntityType::Surface(_)));
    let mut grips = Grips::default();
    match operation {
        SolidHistoryOperation::Box(value) => box_grips(&mut grips, value),
        SolidHistoryOperation::Wedge(value) => wedge_grips(&mut grips, value),
        SolidHistoryOperation::Cylinder(value) => cylinder_grips(&mut grips, value),
        SolidHistoryOperation::Cone(value) => {
            grips.add(
                GRIP_RADIUS,
                value.base.transform,
                [value.base_x_radius, 0.0, 0.0],
                GripShape::Square,
                None,
            );
            grips.add(
                GRIP_HEIGHT,
                value.base.transform,
                [0.0, 0.0, value.height],
                GripShape::Square,
                Some([0.0, 0.0, 1.0]),
            );
        }
        SolidHistoryOperation::Sphere(value) => grips.add(
            GRIP_RADIUS,
            value.base.transform,
            [value.radius, 0.0, 0.0],
            GripShape::Square,
            None,
        ),
        SolidHistoryOperation::Torus(value) => {
            grips.add(
                GRIP_MAJOR_RADIUS,
                value.base.transform,
                [value.major_radius, 0.0, 0.0],
                GripShape::Square,
                None,
            );
            grips.add(
                GRIP_MINOR_RADIUS,
                value.base.transform,
                [value.major_radius, 0.0, value.minor_radius],
                GripShape::Square,
                Some([0.0, 0.0, 1.0]),
            );
        }
        SolidHistoryOperation::Pyramid(value) => pyramid_grips(&mut grips, value),
        SolidHistoryOperation::Sweep(value) => {
            if let Some((profile, path)) = sweep_placement_matrices(value) {
                grips.0.extend(sweep_embedded_grips(
                    value.sweep_entity.as_ref(),
                    profile,
                    GRIP_SWEEP_PROFILE_FIRST,
                ));
                grips.0.extend(sweep_embedded_grips(
                    value.path_entity.as_ref(),
                    path,
                    GRIP_SWEEP_PATH_FIRST,
                ));
            }
        }
        SolidHistoryOperation::Loft(value) => grips.0.extend(loft_section_grips(value)),
        SolidHistoryOperation::Revolve(value) => {
            grips.add(
                GRIP_REVOLVE_AXIS,
                value.base.transform,
                [value.axis_point.x, value.axis_point.y, value.axis_point.z],
                GripShape::Square,
                None,
            );
            grips.0.extend(revolve_profile_grips(value));
        }
        SolidHistoryOperation::Extrusion(value) => extrusion_grips(&mut grips, value, is_surface),
        _ => {}
    }
    grips.0
}

pub fn apply_primitive_grip(
    operation: &mut SolidHistoryOperation,
    grip_id: usize,
    apply: GripApply,
) -> bool {
    corner_frame(operation);
    let applied = apply_primitive_grip_at_corner(operation, grip_id, apply);
    centre_frame(operation);
    applied
}

/// The edit of a grip on the profile, path or section curves of a solid, or on
/// its taper. `None` for any other grip.
fn apply_profile_grip(
    operation: &mut SolidHistoryOperation,
    grip_id: usize,
    apply: &GripApply,
) -> Option<bool> {
    if let SolidHistoryOperation::Revolve(value) = operation {
        if let Some(index) = grip_id.checked_sub(GRIP_REVOLVE_PROFILE_FIRST) {
            return Some(apply_revolve_profile_grip(value, index, apply.clone()));
        }
    }
    if let SolidHistoryOperation::Loft(value) = operation {
        if let Some(index) = grip_id.checked_sub(GRIP_LOFT_SECTION_FIRST) {
            return Some(apply_loft_section_grip(value, index, apply.clone()));
        }
    }
    if let SolidHistoryOperation::Sweep(value) = operation {
        let Some((profile, path)) = sweep_placement_matrices(value) else {
            return Some(false);
        };
        if let Some(index) = grip_id.checked_sub(GRIP_SWEEP_PATH_FIRST) {
            return Some(apply_sweep_embedded_grip(&mut value.path_entity, path, index, apply.clone()));
        }
        if let Some(index) = grip_id
            .checked_sub(GRIP_SWEEP_PROFILE_FIRST)
            .filter(|_| grip_id < GRIP_SWEEP_PATH_FIRST)
        {
            return Some(apply_sweep_embedded_grip(&mut value.sweep_entity, profile, index, apply.clone()));
        }
    }
    if let SolidHistoryOperation::Extrusion(value) = operation {
        if let Some(index) = grip_id.checked_sub(GRIP_PROFILE_FIRST) {
            return Some(apply_extrusion_profile_grip(value, index, apply.clone()));
        }
        if grip_id == GRIP_DRAFT {
            return Some(apply_extrusion_draft_grip(value, apply.clone()));
        }
    }
    None
}

/// `local` is where the grip goes, in the box's own frame.
fn apply_box_grip(value: &mut SolidHistoryBox, grip_id: usize, local: glam::DVec3) -> bool {
    let positive = |value: f64| value.abs().max(1e-6);
    let old_size = glam::DVec3::new(value.length, value.width, value.height);
    if !old_size.is_finite() || old_size.min_element() < 1e-6 {
        return false;
    }
    let mut low = glam::DVec3::ZERO;
    let mut high = old_size;
    if (GRIP_BOX_CORNER_FIRST..GRIP_BOX_CORNER_FIRST + 8).contains(&grip_id) {
        let corner = grip_id - GRIP_BOX_CORNER_FIRST;
        for axis in 0..3 {
            let opposite = if corner & (1 << axis) == 0 {
                old_size[axis]
            } else {
                0.0
            };
            low[axis] = local[axis].min(opposite);
            high[axis] = local[axis].max(opposite);
        }
    } else {
        match grip_id {
            GRIP_BOX_FACE_X_MIN => low.x = local.x.min(old_size.x - 1e-6),
            GRIP_BOX_FACE_X_MAX => high.x = local.x.max(1e-6),
            GRIP_BOX_FACE_Y_MIN => low.y = local.y.min(old_size.y - 1e-6),
            GRIP_BOX_FACE_Y_MAX => high.y = local.y.max(1e-6),
            GRIP_BOX_FACE_Z_MIN => low.z = local.z.min(old_size.z - 1e-6),
            GRIP_BOX_FACE_Z_MAX => high.z = local.z.max(1e-6),
            GRIP_LENGTH => high.x = positive(local.x),
            GRIP_WIDTH => high.y = positive(local.y),
            GRIP_HEIGHT => high.z = local.z.max(1e-6),
            _ => return false,
        }
    }
    let size = high - low;
    if !size.is_finite() || size.min_element() < 1e-6 {
        return false;
    }
    if low.abs().max_element() <= 1e-12 && (size - old_size).abs().max_element() <= 1e-12 {
        return false;
    }
    let Some(current) = matrix(value.base.transform) else {
        return false;
    };
    value.base.transform = (current * glam::DMat4::from_translation(low)).to_cols_array();
    value.length = size.x;
    value.width = size.y;
    value.height = size.z;
    true
}

fn apply_extrusion_height_grip(value: &mut SolidHistorySweep, world: glam::DVec3) -> bool {
    if value.path_entity.is_some() {
        return false;
    }
    let (_, Some(profile_center)) = extrusion_profile_grips(value) else {
        return false;
    };
    let Some(current) = matrix(value.base.transform) else {
        return false;
    };
    let direction = current.inverse().transform_vector3(world - profile_center);
    let height = direction.length();
    if !direction.is_finite() || !height.is_finite() || height <= 1e-6 {
        return false;
    }
    let current =
        glam::DVec3::new(value.direction.x, value.direction.y, value.direction.z);
    if (direction - current).length_squared() <= 1e-24 {
        return false;
    }
    value.direction =
        document::types::Vector3::new(direction.x, direction.y, direction.z);
    value.end_draft_distance = height;
    true
}

fn apply_primitive_grip_at_corner(
    operation: &mut SolidHistoryOperation,
    grip_id: usize,
    apply: GripApply,
) -> bool {
    if let Some(applied) = apply_profile_grip(operation, grip_id, &apply) {
        return applied;
    }
    let GripApply::Absolute(world) = apply else {
        return false;
    };
    let Some(transform) = operation.base().map(|base| base.transform) else {
        return false;
    };
    let Some(local) = local_point(transform, world) else {
        return false;
    };
    if !local.is_finite() {
        return false;
    }
    let positive = |value: f64| value.abs().max(1e-6);
    match operation {
        SolidHistoryOperation::Box(value) => return apply_box_grip(value, grip_id, local),
        SolidHistoryOperation::Wedge(value) => match grip_id {
            GRIP_LENGTH => value.length = positive(local.x),
            GRIP_WIDTH => value.width = positive(local.y),
            GRIP_HEIGHT => value.height = local.z.max(1e-6),
            _ => return false,
        },
        SolidHistoryOperation::Cylinder(value) => match grip_id {
            GRIP_RADIUS => {
                let radius = local.x.hypot(local.y).max(1e-6);
                value.major_radius = radius;
                value.minor_radius = radius;
                value.x_radius = radius;
            }
            GRIP_MAJOR_RADIUS => {
                value.major_radius = local.x.abs().max(1e-6);
                if !canonicalize_cylinder_radii(value) {
                    return false;
                }
            }
            GRIP_MINOR_RADIUS => {
                value.minor_radius = local.y.abs().max(1e-6);
                if !canonicalize_cylinder_radii(value) {
                    return false;
                }
            }
            GRIP_HEIGHT => value.height = local.z.max(1e-6),
            _ => return false,
        },
        SolidHistoryOperation::Cone(value) => match grip_id {
            GRIP_RADIUS => {
                let radius = local.x.hypot(local.y).max(1e-6);
                let ratio = if value.base_x_radius > 1e-9 {
                    value.base_y_radius / value.base_x_radius
                } else {
                    1.0
                };
                value.base_x_radius = radius;
                value.base_y_radius = radius * ratio;
            }
            GRIP_HEIGHT => value.height = local.z.max(1e-6),
            _ => return false,
        },
        SolidHistoryOperation::Sphere(value) if grip_id == GRIP_RADIUS => {
            value.radius = local.length().max(1e-6);
        }
        SolidHistoryOperation::Torus(value) => match grip_id {
            GRIP_MAJOR_RADIUS => value.major_radius = local.x.hypot(local.y).max(1e-6),
            GRIP_MINOR_RADIUS => value.minor_radius = local.z.abs().max(1e-6),
            _ => return false,
        },
        SolidHistoryOperation::Pyramid(value) => match grip_id {
            GRIP_RADIUS => value.radius = local.x.hypot(local.y).max(1e-6),
            GRIP_TOP_RADIUS => {
                value.top_radius = local.x.hypot(local.y).max(0.0);
            }
            GRIP_HEIGHT => value.height = local.z.max(1e-6),
            GRIP_SIDES => {
                let angle = local.y.atan2(local.x).rem_euclid(std::f64::consts::TAU);
                let sides = ((angle.to_degrees() / 5.0).round() as i32).clamp(3, 32);
                if !set_pyramid_sides(value, sides) {
                    return false;
                }
            }
            _ => return false,
        },
        SolidHistoryOperation::Revolve(value) if grip_id == GRIP_REVOLVE_AXIS => {
            value.axis_point = document::types::Vector3::new(local.x, local.y, local.z);
        }
        SolidHistoryOperation::Extrusion(value) if grip_id == GRIP_HEIGHT => {
            return apply_extrusion_height_grip(value, world)
        }
        _ => return false,
    }
    true
}
