//! What the properties palette shows of a solid with a history.

use super::*;

fn history_prop(label: &str, field: &'static str, value: impl ToString) -> Property {
    Property {
        label: label.to_string(),
        field,
        value: PropValue::EditText(value.to_string()),
    }
}

fn compact_surface_number(mut value: String) -> String {
    if value.ends_with('°') {
        value.pop();
    }
    if let Some(decimal) = value.rfind('.') {
        if value[decimal + 1..]
            .chars()
            .all(|character| character.is_ascii_digit())
        {
            while value.ends_with('0') {
                value.pop();
            }
            if value.ends_with('.') {
                value.pop();
            }
        }
    }
    value
}

pub(super) fn history_flags(
    document: &document::Document,
    handle: document::Handle,
) -> Option<(bool, bool, i16)> {
    let graph = document.solid_history_graph(handle)?;
    let ObjectType::DynamicBlock(object) = document.objects.get(&graph.root)? else {
        return None;
    };
    let DynamicBlockData::SolidHistory(history) = &object.data else {
        return None;
    };
    Some((
        history.record_history,
        history.show_history,
        document.header.show_solid_history.clamp(0, 2),
    ))
}

pub(super) fn displayed_history_state(object_show_history: bool, show_history_mode: i16) -> (bool, bool) {
    match show_history_mode {
        0 => (false, false),
        2 => (true, false),
        _ => (object_show_history, true),
    }
}

fn revolve_profile_world_normal(value: &SolidHistoryRevolve) -> Option<glam::DVec3> {
    let profile = value.sweep_entity.as_ref().and_then(embedded_entity)?;
    let normal = crate::entities::curve::entity_curve(&profile)?
        .plane
        .normal()?;
    let inverse_transpose = matrix(value.base.transform)?.inverse().transpose();
    inverse_transpose
        .transform_vector3(glam::DVec3::from_array(normal))
        .try_normalize()
}

pub(super) fn revolve_position_component_editable(value: &SolidHistoryRevolve, axis: usize) -> bool {
    revolve_profile_world_normal(value).is_some_and(|normal| normal[axis].abs() <= 1e-9)
}

pub(super) fn revolve_direction_component_capacity(
    value: &SolidHistoryRevolve,
    axis: usize,
) -> Option<(glam::DVec3, f64)> {
    let normal = revolve_profile_world_normal(value)?;
    let capacity = (1.0 - normal[axis] * normal[axis]).max(0.0).sqrt();
    Some((normal, capacity))
}

fn revolve_direction_component_editable(value: &SolidHistoryRevolve, axis: usize) -> bool {
    revolve_direction_component_capacity(value, axis).is_some_and(|(_, capacity)| capacity > 1e-9)
}

fn revolve_position_property(
    value: &SolidHistoryRevolve,
    axis: usize,
    label: &str,
    field: &'static str,
    position: f64,
) -> Property {
    if revolve_position_component_editable(value, axis) {
        crate::entities::common::edit_prop(label, field, position)
    } else {
        Property {
            label: label.to_string(),
            field,
            value: PropValue::ReadOnly(crate::entities::common::format_length(position)),
        }
    }
}

fn revolve_direction_property(
    value: &SolidHistoryRevolve,
    axis: usize,
    label: &str,
    field: &'static str,
    direction: f64,
) -> Property {
    if revolve_direction_component_editable(value, axis) {
        crate::entities::common::edit_scalar_prop(label, field, direction)
    } else {
        Property {
            label: label.to_string(),
            field,
            value: PropValue::ReadOnly(if direction == 0.0 {
                "0".to_string()
            } else {
                direction.to_string()
            }),
        }
    }
}

pub fn has_specialized_primitive_properties(
    document: &document::Document,
    handle: document::Handle,
) -> bool {
    matches!(
        primitive_property_operation(document, handle).as_ref(),
        Some(
            SolidHistoryOperation::Box(_)
                | SolidHistoryOperation::Wedge(_)
                | SolidHistoryOperation::Sphere(_)
                | SolidHistoryOperation::Cone(_)
                | SolidHistoryOperation::Cylinder(_)
                | SolidHistoryOperation::Torus(_)
                | SolidHistoryOperation::Pyramid(_)
                | SolidHistoryOperation::Sweep(_)
                | SolidHistoryOperation::Loft(_)
                | SolidHistoryOperation::Extrusion(_)
                | SolidHistoryOperation::Revolve(_)
        )
    )
}

/// Return the primitive that owns the public Geometry rows. Later edge
/// operations refine that primitive without replacing its editable type,
/// position, or dimensions.
pub fn primitive_property_operation(
    document: &document::Document,
    handle: document::Handle,
) -> Option<SolidHistoryOperation> {
    if let Some(operand) = edit_operand(document, handle) {
        return Some(operand);
    }
    document
        .solid_history_operations(handle)
        .and_then(|operations| operations.into_iter().next())
        .or_else(|| document.solid_history_operation(handle).cloned())
}

/// Solid history results whose public Properties palette is fully described by
/// the common entity rows plus [`primitive_properties`].  A generic B-rep has
/// no stable primitive dimensions to expose, but it still uses the compact
/// Solid History palette rather than the internal ACIS/cache diagnostics.
pub fn has_compact_solid_properties(
    document: &document::Document,
    handle: document::Handle,
) -> bool {
    match document.get_entity(handle) {
        Some(document::EntityType::Solid3D(_)) => true,
        Some(document::EntityType::Surface(_)) => matches!(
            primitive_property_operation(document, handle),
            Some(SolidHistoryOperation::Extrusion(_))
        ),
        _ => false,
    }
}

pub fn reference_point(operation: &SolidHistoryOperation) -> Option<glam::DVec3> {
    match operation {
        SolidHistoryOperation::Box(value) | SolidHistoryOperation::Wedge(value) => {
            world_point(value.base.transform, [0.0, 0.0, -value.height * 0.5])
        }
        SolidHistoryOperation::Sphere(value) => world_point(value.base.transform, [0.0, 0.0, 0.0]),
        SolidHistoryOperation::Cone(value) => world_point(value.base.transform, [0.0; 3]),
        SolidHistoryOperation::Cylinder(value) => world_point(value.base.transform, [0.0; 3]),
        SolidHistoryOperation::Sweep(value) => ocs_solid::sweep_history_reference_point(value)
            .ok()
            .map(glam::DVec3::from_array),
        SolidHistoryOperation::Extrusion(value) => world_point(
            value.base.transform,
            [
                value.reference_point.x,
                value.reference_point.y,
                value.reference_point.z,
            ],
        ),
        SolidHistoryOperation::Torus(value) => world_point(value.base.transform, [0.0; 3]),
        SolidHistoryOperation::Pyramid(value) => world_point(value.base.transform, [0.0; 3]),
        SolidHistoryOperation::Revolve(value) => world_point(
            value.base.transform,
            [value.axis_point.x, value.axis_point.y, value.axis_point.z],
        ),
        _ => None,
    }
}

fn revolve_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryRevolve,
) -> Vec<PropSection> {
    let Some(axis_position) = world_point(
        value.base.transform,
        [value.axis_point.x, value.axis_point.y, value.axis_point.z],
    ) else {
        return Vec::new();
    };
    let Some(axis_direction) = world_vector(
        value.base.transform,
        [value.direction.x, value.direction.y, value.direction.z],
    ) else {
        return Vec::new();
    };
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!("Revolve").into_owned()),
                },
                Property {
                    label: t!("Angle of revolution").into_owned(),
                    field: PROP_REVOLVE_ANGLE,
                    value: PropValue::EditText(crate::entities::common::format_angle(
                        value.revolve_angle,
                    )),
                },
                revolve_position_property(
                    value,
                    0,
                    t!("Axis position X").as_ref(),
                    PROP_AXIS_POSITION_X,
                    axis_position.x,
                ),
                revolve_position_property(
                    value,
                    1,
                    t!("Axis position Y").as_ref(),
                    PROP_AXIS_POSITION_Y,
                    axis_position.y,
                ),
                revolve_position_property(
                    value,
                    2,
                    t!("Axis position Z").as_ref(),
                    PROP_AXIS_POSITION_Z,
                    axis_position.z,
                ),
                revolve_direction_property(
                    value,
                    0,
                    t!("Axis direction X").as_ref(),
                    PROP_AXIS_DIRECTION_X,
                    axis_direction.x,
                ),
                revolve_direction_property(
                    value,
                    1,
                    t!("Axis direction Y").as_ref(),
                    PROP_AXIS_DIRECTION_Y,
                    axis_direction.y,
                ),
                revolve_direction_property(
                    value,
                    2,
                    t!("Axis direction Z").as_ref(),
                    PROP_AXIS_DIRECTION_Z,
                    axis_direction.z,
                ),
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["None".to_string(), "Record".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

fn extrusion_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistorySweep,
) -> Vec<PropSection> {
    let direction = matrix(value.base.transform)
        .map(|transform| {
            transform.transform_vector3(glam::DVec3::new(
                value.direction.x,
                value.direction.y,
                value.direction.z,
            ))
        })
        .filter(|direction| direction.is_finite());
    let direction_property = |label: &str, field: &'static str, axis: usize| Property {
        label: label.to_string(),
        field,
        value: PropValue::ReadOnly(direction.map_or_else(
            || t!("Unavailable").into_owned(),
            |direction| crate::entities::common::format_length(direction[axis]),
        )),
    };
    let path_length = sweep_path_length(value);
    let height_value = path_length.unwrap_or(value.end_draft_distance);
    let height = if value.path_entity.is_some() {
        PropValue::ReadOnly(crate::entities::common::format_length(height_value))
    } else {
        PropValue::EditText(crate::entities::common::format_length(height_value))
    };
    let taper = if value.path_entity.is_some() {
        PropValue::ReadOnly(crate::entities::common::format_angle(value.draft_angle))
    } else {
        PropValue::EditText(crate::entities::common::format_angle(value.draft_angle))
    };
    if let Some(EntityType::Surface(surface)) = document.get_entity(handle) {
        return extruded_surface_properties(surface, value, direction, height_value);
    }
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!("Extrusion").into_owned()),
                },
                Property {
                    label: t!("Height").into_owned(),
                    field: PROP_EXTRUSION_HEIGHT,
                    value: height,
                },
                Property {
                    label: t!("Taper angle").into_owned(),
                    field: PROP_TAPER_ANGLE,
                    value: taper,
                },
                direction_property(t!("Direction X").as_ref(), PROP_EXTRUSION_DIRECTION_X, 0),
                direction_property(t!("Direction Y").as_ref(), PROP_EXTRUSION_DIRECTION_Y, 1),
                direction_property(t!("Direction Z").as_ref(), PROP_EXTRUSION_DIRECTION_Z, 2),
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["Record".to_string(), "None".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: if show_history { "Yes" } else { "No" }.to_string(),
                            options: vec!["Yes".to_string(), "No".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(if show_history { "Yes" } else { "No" }.to_string())
                    },
                },
            ],
        },
    ]
}

/// [`extrusion_properties`] of an extruded surface; `direction` is the
/// extrusion's in the world.
fn extruded_surface_properties(
    surface: &document::entities::Surface,
    value: &SolidHistorySweep,
    direction: Option<glam::DVec3>,
    height_value: f64,
) -> Vec<PropSection> {
    let state = crate::entities::solid3d::surface_property_state(surface);
    let surface_height = if value.path_entity.is_some() {
        PropValue::ReadOnly(compact_surface_number(
            crate::entities::common::format_length(height_value),
        ))
    } else {
        PropValue::EditText(compact_surface_number(
            crate::entities::common::format_length(height_value),
        ))
    };
    let surface_taper = if value.path_entity.is_some() {
        PropValue::ReadOnly(compact_surface_number(
            crate::entities::common::format_angle(value.draft_angle),
        ))
    } else {
        PropValue::EditText(compact_surface_number(
            crate::entities::common::format_angle(value.draft_angle),
        ))
    };
    let surface_direction_property = |label: &str, field: &'static str, axis: usize| Property {
        label: label.to_string(),
        field,
        value: PropValue::ReadOnly(direction.map_or_else(
            || t!("Unavailable").into_owned(),
            |direction| {
                compact_surface_number(crate::entities::common::format_length(direction[axis]))
            },
        )),
    };
    let yes_no_choice = |selected: bool| PropValue::Choice {
        selected: if selected { "Yes" } else { "No" }.to_string(),
        options: vec!["Yes".to_string(), "No".to_string()],
    };
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Surface Type").into_owned(),
                    field: PROP_SURFACE_TYPE,
                    value: PropValue::ReadOnly(t!("Extrusion").into_owned()),
                },
                Property {
                    label: t!("Height").into_owned(),
                    field: PROP_EXTRUSION_HEIGHT,
                    value: surface_height,
                },
                Property {
                    label: t!("Taper angle").into_owned(),
                    field: PROP_TAPER_ANGLE,
                    value: surface_taper,
                },
                surface_direction_property(
                    t!("Direction X").as_ref(),
                    PROP_EXTRUSION_DIRECTION_X,
                    0,
                ),
                surface_direction_property(
                    t!("Direction Y").as_ref(),
                    PROP_EXTRUSION_DIRECTION_Y,
                    1,
                ),
                surface_direction_property(
                    t!("Direction Z").as_ref(),
                    PROP_EXTRUSION_DIRECTION_Z,
                    2,
                ),
                Property {
                    label: t!("Wireframe type").into_owned(),
                    field: PROP_SURFACE_WIREFRAME_TYPE,
                    value: PropValue::Choice {
                        selected: if state.isolines {
                            "Isolines"
                        } else {
                            "Isoparms"
                        }
                        .to_string(),
                        options: vec!["Isolines".to_string(), "Isoparms".to_string()],
                    },
                },
                Property {
                    label: t!("U isolines").into_owned(),
                    field: PROP_SURFACE_U_ISOLINES,
                    value: PropValue::EditText(surface.u_isolines.max(0).to_string()),
                },
                Property {
                    label: t!("V isolines").into_owned(),
                    field: PROP_SURFACE_V_ISOLINES,
                    value: PropValue::EditText(surface.v_isolines.max(0).to_string()),
                },
            ],
        },
        PropSection {
            title: t!("Surface Associativity").into_owned(),
            props: vec![
                Property {
                    label: t!("Maintain associativity").into_owned(),
                    field: PROP_SURFACE_MAINTAIN_ASSOCIATIVITY,
                    value: yes_no_choice(state.maintain_associativity),
                },
                Property {
                    label: t!("Show associativity").into_owned(),
                    field: PROP_SURFACE_SHOW_ASSOCIATIVITY,
                    value: yes_no_choice(state.show_associativity),
                },
            ],
        },
        PropSection {
            title: t!("Trims").into_owned(),
            props: vec![
                Property {
                    label: t!("Trimmed surface").into_owned(),
                    field: PROP_SURFACE_TRIMMED,
                    value: PropValue::ReadOnly("No".to_string()),
                },
                Property {
                    label: t!("Trimming edges").into_owned(),
                    field: PROP_SURFACE_TRIMMING_EDGES,
                    value: PropValue::ReadOnly("0".to_string()),
                },
            ],
        },
    ]
}

/// Native surface construction data mirrors the same local profile, placement,
/// direction and taper used by the extrusion history rebuild.
pub fn extrusion_surface_data(
    value: &SolidHistorySweep,
) -> Option<document::entities::SurfaceData> {
    use document::entities::{SurfaceData, SurfaceSweepOptions};

    if value.path_entity.is_some() {
        return None;
    }
    let profile = value.sweep_entity.clone()?;
    matrix(value.base.transform)?;
    matrix(value.sweep_entity_transform)?;
    Some(SurfaceData::Extruded {
        sweep_entity: Some(profile),
        options: SurfaceSweepOptions {
            draft_angle: value.draft_angle,
            // The reference keeps no draft distances on an extruded
            // surface; a distance there reads as a taper when it
            // re-extrudes the surface from a changed profile.
            draft_start_distance: 0.0,
            draft_end_distance: 0.0,
            twist_angle: value.twist_angle,
            scale_factor: value.scale_factor,
            align_angle: value.align_angle,
            sweep_entity_transform: value.sweep_entity_transform,
            path_entity_transform: value.path_entity_transform,
            is_solid: false,
            sweep_alignment_flags: value.align_option as i16,
            align_start: value.align_start,
            bank: value.bank,
            base_point_set: true,
            reference_vector: value.reference_point,
            ..SurfaceSweepOptions::default()
        },
        sweep_vector: value.direction,
        sweep_transform: value.base.transform,
    })
}

fn sweep_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistorySweep,
) -> Vec<PropSection> {
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    let length = ocs_solid::sweep_history_path_length(value)
        .ok()
        .map(crate::entities::common::format_length)
        .unwrap_or_default();
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!("Sweep").into_owned()),
                },
                Property {
                    label: t!("Profile rotation").into_owned(),
                    field: PROP_PROFILE_ROTATION,
                    value: PropValue::EditText(crate::entities::common::format_angle(
                        value.align_angle,
                    )),
                },
                Property {
                    label: t!("Bank").into_owned(),
                    field: PROP_BANK,
                    value: PropValue::ReadOnly(if value.bank { "Yes" } else { "No" }.to_string()),
                },
                Property {
                    label: t!("Twist along path").into_owned(),
                    field: PROP_TWIST_ALONG_PATH,
                    value: PropValue::EditText(crate::entities::common::format_angle(
                        value.twist_angle,
                    )),
                },
                Property {
                    label: t!("Scale along path").into_owned(),
                    field: PROP_SCALE_ALONG_PATH,
                    value: PropValue::EditText(value.scale_factor.to_string()),
                },
                Property {
                    label: t!("Length").into_owned(),
                    field: PROP_SWEEP_LENGTH,
                    value: PropValue::ReadOnly(length),
                },
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["Record".to_string(), "None".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["Yes".to_string(), "No".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

pub(super) const LOFT_NORMAL_CHOICES: [&str; 7] = [
    "Ruled",
    "Smooth",
    "First normal",
    "Last normal",
    "Ends normal",
    "All normal",
    "Use draft angles",
];

pub(super) fn loft_parameters(value: &SolidHistoryLoft) -> SolidHistoryLoftParameters {
    value
        .parameters
        .clone()
        .unwrap_or_else(|| SolidHistoryLoftParameters {
            // Older history predates the options extension and rebuilds as ruled.
            // Displaying or editing it must not silently change it to smooth.
            normals: 0,
            ..SolidHistoryLoftParameters::default()
        })
}

pub fn loft_section_count(value: &SolidHistoryLoft) -> usize {
    value
        .parameters
        .as_ref()
        .filter(|parameters| !parameters.section_counts.is_empty())
        .map_or(value.cross_sections.len(), |parameters| {
            parameters.section_counts.len()
        })
}

pub fn loft_closed_editable(value: &SolidHistoryLoft) -> bool {
    loft_section_count(value) >= 3
        && !value
            .cross_sections
            .iter()
            .any(|section| matches!(section, EmbeddedEntity::Point(_)))
}

fn loft_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryLoft,
) -> Vec<PropSection> {
    let parameters = loft_parameters(value);
    let kind = if parameters.path_entity.is_some() {
        t!("Loft with path").into_owned()
    } else if !value.guides.is_empty() {
        t!("Loft with guides").into_owned()
    } else {
        t!("Loft with cross sections only").into_owned()
    };
    let mut geometry = vec![
        Property {
            label: t!("Solid type").into_owned(),
            field: PROP_LOFT_TYPE,
            value: PropValue::ReadOnly(kind),
        },
        Property {
            label: t!("Number of Cross sections").into_owned(),
            field: PROP_LOFT_SECTION_COUNT,
            value: PropValue::ReadOnly(loft_section_count(value).to_string()),
        },
        Property {
            label: t!("Surface Normals").into_owned(),
            field: PROP_LOFT_NORMALS,
            value: PropValue::Choice {
                selected: LOFT_NORMAL_CHOICES
                    .get(parameters.normals as usize)
                    .map_or_else(
                        || parameters.normals.to_string(),
                        |name| (*name).to_string(),
                    ),
                options: LOFT_NORMAL_CHOICES
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect(),
            },
        },
    ];
    if parameters.normals == 6 {
        geometry.extend([
            Property {
                label: t!("Start draft angle").into_owned(),
                field: PROP_LOFT_START_DRAFT_ANGLE,
                value: PropValue::EditText(crate::entities::common::format_angle(
                    parameters.start_draft_angle,
                )),
            },
            Property {
                label: t!("End draft angle").into_owned(),
                field: PROP_LOFT_END_DRAFT_ANGLE,
                value: PropValue::EditText(crate::entities::common::format_angle(
                    parameters.end_draft_angle,
                )),
            },
            Property {
                label: t!("Start magnitude").into_owned(),
                field: PROP_LOFT_START_MAGNITUDE,
                value: PropValue::EditText(parameters.start_magnitude.to_string()),
            },
            Property {
                label: t!("End magnitude").into_owned(),
                field: PROP_LOFT_END_MAGNITUDE,
                value: PropValue::EditText(parameters.end_magnitude.to_string()),
            },
        ]);
    }
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" }.to_string();
    let closed_value = if parameters.closed { "Yes" } else { "No" }.to_string();
    let mut sections = vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: geometry,
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["Record".to_string(), "None".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value,
                            options: vec!["Yes".to_string(), "No".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value)
                    },
                },
            ],
        },
        PropSection {
            title: t!("Misc").into_owned(),
            props: vec![Property {
                label: t!("Closed").into_owned(),
                field: PROP_LOFT_CLOSED,
                value: if loft_closed_editable(value) {
                    PropValue::Choice {
                        selected: closed_value,
                        options: vec!["Yes".to_string(), "No".to_string()],
                    }
                } else {
                    PropValue::ReadOnly(closed_value)
                },
            }],
        },
    ];
    if parameters.closed {
        sections[2].props.push(Property {
            label: t!("Periodic").into_owned(),
            field: PROP_LOFT_PERIODIC,
            value: PropValue::Choice {
                selected: if parameters.periodic { "Yes" } else { "No" }.to_string(),
                options: vec!["Yes".to_string(), "No".to_string()],
            },
        });
    }
    sections
}

fn sweep_path_length(value: &SolidHistorySweep) -> Option<f64> {
    use document::entities::EmbeddedEntity;
    use document::EntityType;

    let path_entity = value.path_entity.as_ref()?;
    if let EmbeddedEntity::Spline(path) = path_entity {
        if path.degree == 1 && path.control_points.len() >= 2 && path.weights.is_empty() {
            let transform = glam::DMat4::from_cols_array(&value.path_entity_transform);
            if !transform.is_finite() || transform.determinant().abs() <= 1e-12 {
                return None;
            }
            return Some(
                path.control_points
                    .windows(2)
                    .map(|pair| {
                        let start = transform
                            .transform_point3(glam::DVec3::new(pair[0].x, pair[0].y, pair[0].z));
                        let end = transform
                            .transform_point3(glam::DVec3::new(pair[1].x, pair[1].y, pair[1].z));
                        end.distance(start)
                    })
                    .sum(),
            );
        }
    }
    let entity = match path_entity {
        EmbeddedEntity::Line(value) => EntityType::Line(value.clone()),
        EmbeddedEntity::Arc(value) => EntityType::Arc(value.clone()),
        EmbeddedEntity::Circle(value) => EntityType::Circle(value.clone()),
        EmbeddedEntity::Ellipse(value) => EntityType::Ellipse(Box::new(value.clone())),
        EmbeddedEntity::Spline(value) => EntityType::Spline(Box::new(value.clone())),
        EmbeddedEntity::LwPolyline(value) => EntityType::LwPolyline(value.clone()),
        _ => return None,
    };
    let curve = crate::entities::curve::entity_curve(&entity)?;
    let transform = value.path_entity_transform;
    if transform.iter().any(|value| !value.is_finite())
        || transform[3].abs() > 1e-9
        || transform[7].abs() > 1e-9
        || transform[11].abs() > 1e-9
        || (transform[15] - 1.0).abs() > 1e-9
    {
        return None;
    }
    let placement = ocs_solid::model::Placement {
        x_axis: [transform[0], transform[1], transform[2]],
        y_axis: [transform[4], transform[5], transform[6]],
        z_axis: [transform[8], transform[9], transform[10]],
        origin: [transform[12], transform[13], transform[14]],
    };
    let length = curve.curve.length() * placement.scale()?;
    (length.is_finite() && length >= 0.0).then_some(length)
}

fn torus_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryTorus,
) -> Vec<PropSection> {
    let Some(position) = world_point(value.base.transform, [0.0; 3]) else {
        return Vec::new();
    };
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, _) = displayed_history_state(object_show_history, show_history_mode);
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!("Torus").into_owned()),
                },
                crate::entities::common::edit_prop(
                    t!("Position X").as_ref(),
                    PROP_POSITION_X,
                    position.x,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Y").as_ref(),
                    PROP_POSITION_Y,
                    position.y,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Z").as_ref(),
                    PROP_POSITION_Z,
                    position.z,
                ),
                history_prop(
                    t!("Torus radius").as_ref(),
                    PROP_MAJOR_RADIUS,
                    value.major_radius,
                ),
                history_prop(
                    t!("Tube radius").as_ref(),
                    PROP_MINOR_RADIUS,
                    value.minor_radius,
                ),
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::ReadOnly(
                        if record_history { "Record" } else { "None" }.to_string(),
                    ),
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: PropValue::ReadOnly(if show_history { "Yes" } else { "No" }.to_string()),
                },
            ],
        },
    ]
}

fn cone_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryCone,
) -> Vec<PropSection> {
    let Some(position) = world_point(value.base.transform, [0.0; 3]) else {
        return Vec::new();
    };
    let scale = value
        .base_x_radius
        .abs()
        .max(value.base_y_radius.abs())
        .max(1.0);
    let elliptical = (value.base_x_radius - value.base_y_radius).abs() > 1e-9 * scale;
    let rotation = matrix(value.base.transform)
        .map(|matrix| matrix.x_axis.y.atan2(matrix.x_axis.x))
        .unwrap_or(0.0);
    let top_minor_radius = if value.base_x_radius.abs() > 1e-9 {
        value.top_radius * value.base_y_radius / value.base_x_radius
    } else {
        0.0
    };
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    let mut geometry = vec![
        Property {
            label: t!("Solid type").into_owned(),
            field: "solid_history_type",
            value: PropValue::ReadOnly(t!("Cone").into_owned()),
        },
        crate::entities::common::edit_prop(t!("Position X").as_ref(), PROP_POSITION_X, position.x),
        crate::entities::common::edit_prop(t!("Position Y").as_ref(), PROP_POSITION_Y, position.y),
        crate::entities::common::edit_prop(t!("Position Z").as_ref(), PROP_POSITION_Z, position.z),
        Property {
            label: t!("Elliptical").into_owned(),
            field: PROP_ELLIPTICAL,
            value: PropValue::ReadOnly(if elliptical { "Yes" } else { "No" }.to_string()),
        },
    ];
    if elliptical {
        geometry.extend([
            history_prop(
                t!("Base major radius").as_ref(),
                PROP_BASE_MAJOR_RADIUS,
                value.base_x_radius,
            ),
            history_prop(
                t!("Base minor radius").as_ref(),
                PROP_BASE_MINOR_RADIUS,
                value.base_y_radius,
            ),
            history_prop(
                t!("Top major radius").as_ref(),
                PROP_TOP_MAJOR_RADIUS,
                value.top_radius,
            ),
            history_prop(
                t!("Top minor radius").as_ref(),
                PROP_TOP_MINOR_RADIUS,
                top_minor_radius,
            ),
            Property {
                label: t!("Rotation").into_owned(),
                field: PROP_ROTATION,
                value: PropValue::ReadOnly(crate::entities::common::format_direction(rotation)),
            },
        ]);
    } else {
        geometry.extend([
            history_prop(
                t!("Base radius").as_ref(),
                PROP_BASE_RADIUS,
                value.base_x_radius,
            ),
            history_prop(t!("Top radius").as_ref(), PROP_TOP_RADIUS, value.top_radius),
        ]);
    }
    geometry.push(history_prop(
        t!("Height").as_ref(),
        PROP_HEIGHT,
        value.height,
    ));
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: geometry,
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["None".to_string(), "Record".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

fn brep_properties(document: &document::Document, handle: document::Handle) -> Vec<PropSection> {
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    vec![PropSection {
        title: t!("Solid History").into_owned(),
        props: vec![
            Property {
                label: t!("History").into_owned(),
                field: PROP_HISTORY,
                value: PropValue::Choice {
                    selected: if record_history { "Record" } else { "None" }.to_string(),
                    options: vec!["None".to_string(), "Record".to_string()],
                },
            },
            Property {
                label: t!("Show History").into_owned(),
                field: PROP_SHOW_HISTORY,
                value: if show_history_editable {
                    PropValue::Choice {
                        selected: if show_history { "Yes" } else { "No" }.to_string(),
                        options: vec!["No".to_string(), "Yes".to_string()],
                    }
                } else {
                    PropValue::ReadOnly(if show_history { "Yes" } else { "No" }.to_string())
                },
            },
        ],
    }]
}

fn cylinder_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryCylinder,
) -> Vec<PropSection> {
    let Some(position) = world_point(value.base.transform, [0.0; 3]) else {
        return Vec::new();
    };
    let scale = value
        .major_radius
        .abs()
        .max(value.minor_radius.abs())
        .max(1.0);
    let elliptical = (value.major_radius - value.minor_radius).abs() > 1e-9 * scale;
    let rotation = matrix(value.base.transform)
        .map(|matrix| matrix.x_axis.y.atan2(matrix.x_axis.x))
        .unwrap_or(0.0);
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    let mut geometry = vec![
        Property {
            label: t!("Solid type").into_owned(),
            field: "solid_history_type",
            value: PropValue::ReadOnly(t!("Cylinder").into_owned()),
        },
        crate::entities::common::edit_prop(t!("Position X").as_ref(), PROP_POSITION_X, position.x),
        crate::entities::common::edit_prop(t!("Position Y").as_ref(), PROP_POSITION_Y, position.y),
        crate::entities::common::edit_prop(t!("Position Z").as_ref(), PROP_POSITION_Z, position.z),
        Property {
            label: t!("Elliptical").into_owned(),
            field: PROP_ELLIPTICAL,
            value: PropValue::ReadOnly(if elliptical { "Yes" } else { "No" }.to_string()),
        },
    ];
    if elliptical {
        geometry.extend([
            history_prop(
                t!("Major radius").as_ref(),
                PROP_MAJOR_RADIUS,
                value.major_radius,
            ),
            history_prop(
                t!("Minor radius").as_ref(),
                PROP_MINOR_RADIUS,
                value.minor_radius,
            ),
            Property {
                label: t!("Rotation").into_owned(),
                field: PROP_ROTATION,
                value: PropValue::ReadOnly(crate::entities::common::format_direction(rotation)),
            },
        ]);
    } else {
        geometry.push(history_prop(
            t!("Radius").as_ref(),
            PROP_RADIUS,
            value.major_radius,
        ));
    }
    geometry.push(history_prop(
        t!("Height").as_ref(),
        PROP_HEIGHT,
        value.height,
    ));
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: geometry,
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["None".to_string(), "Record".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

pub(super) fn pyramid_is_inscribed(value: &SolidHistoryPyramid) -> bool {
    value.operation_minor == -1
}

pub(super) fn pyramid_apothem_factor(sides: i32) -> f64 {
    (std::f64::consts::PI / sides.clamp(3, 32) as f64).cos()
}

fn pyramid_display_radius(value: &SolidHistoryPyramid, radius: f64) -> f64 {
    if pyramid_is_inscribed(value) {
        radius
    } else {
        radius * pyramid_apothem_factor(value.sides)
    }
}

fn pyramid_display_rotation(value: &SolidHistoryPyramid) -> Option<f64> {
    let vertex_rotation =
        matrix(value.base.transform).map(|matrix| matrix.x_axis.y.atan2(matrix.x_axis.x))?;
    if pyramid_is_inscribed(value) {
        Some(vertex_rotation)
    } else {
        Some(vertex_rotation + std::f64::consts::PI / value.sides.clamp(3, 32) as f64)
    }
}

fn pyramid_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryPyramid,
) -> Vec<PropSection> {
    let Some(position) = world_point(value.base.transform, [0.0; 3]) else {
        return Vec::new();
    };
    let rotation = pyramid_display_rotation(value).unwrap_or(0.0);
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!("Pyramid").into_owned()),
                },
                crate::entities::common::edit_prop(
                    t!("Position X").as_ref(),
                    PROP_POSITION_X,
                    position.x,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Y").as_ref(),
                    PROP_POSITION_Y,
                    position.y,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Z").as_ref(),
                    PROP_POSITION_Z,
                    position.z,
                ),
                Property {
                    label: t!("Type").into_owned(),
                    field: PROP_PYRAMID_TYPE,
                    value: PropValue::Choice {
                        selected: if pyramid_is_inscribed(value) {
                            "Inscribed"
                        } else {
                            "Circumscribed"
                        }
                        .to_string(),
                        options: vec!["Circumscribed".to_string(), "Inscribed".to_string()],
                    },
                },
                history_prop(
                    t!("Base radius").as_ref(),
                    PROP_BASE_RADIUS,
                    pyramid_display_radius(value, value.radius),
                ),
                history_prop(
                    t!("Top radius").as_ref(),
                    PROP_TOP_RADIUS,
                    pyramid_display_radius(value, value.top_radius),
                ),
                history_prop(t!("Sides").as_ref(), PROP_SIDES, value.sides),
                Property {
                    label: t!("Rotation").into_owned(),
                    field: PROP_ROTATION,
                    value: PropValue::EditText(crate::entities::common::format_direction(rotation)),
                },
                history_prop(t!("Height").as_ref(), PROP_HEIGHT, value.height),
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["None".to_string(), "Record".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

fn sphere_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistorySphere,
) -> Vec<PropSection> {
    let Some(position) = world_point(value.base.transform, [0.0; 3]) else {
        return Vec::new();
    };
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!("Sphere").into_owned()),
                },
                crate::entities::common::edit_prop(
                    t!("Position X").as_ref(),
                    PROP_POSITION_X,
                    position.x,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Y").as_ref(),
                    PROP_POSITION_Y,
                    position.y,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Z").as_ref(),
                    PROP_POSITION_Z,
                    position.z,
                ),
                crate::entities::common::edit_prop(
                    t!("Radius").as_ref(),
                    PROP_RADIUS,
                    value.radius,
                ),
                crate::entities::common::edit_prop(
                    t!("Diameter").as_ref(),
                    PROP_DIAMETER,
                    value.radius * 2.0,
                ),
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["None".to_string(), "Record".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

fn rectangular_properties(
    document: &document::Document,
    handle: document::Handle,
    value: &SolidHistoryBox,
    solid_type: &str,
) -> Vec<PropSection> {
    let Some(position) = world_point(
        value.base.transform,
        [value.length * 0.5, value.width * 0.5, 0.0],
    ) else {
        return Vec::new();
    };
    let rotation = matrix(value.base.transform)
        .map(|matrix| matrix.x_axis.y.atan2(matrix.x_axis.x))
        .unwrap_or(0.0);
    let (record_history, object_show_history, show_history_mode) =
        history_flags(document, handle).unwrap_or((false, false, 1));
    let (show_history, show_history_editable) =
        displayed_history_state(object_show_history, show_history_mode);
    let show_value = if show_history { "Yes" } else { "No" };
    vec![
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Solid type").into_owned(),
                    field: "solid_history_type",
                    value: PropValue::ReadOnly(t!(solid_type).into_owned()),
                },
                crate::entities::common::edit_prop(
                    t!("Position X").as_ref(),
                    PROP_POSITION_X,
                    position.x,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Y").as_ref(),
                    PROP_POSITION_Y,
                    position.y,
                ),
                crate::entities::common::edit_prop(
                    t!("Position Z").as_ref(),
                    PROP_POSITION_Z,
                    position.z,
                ),
                crate::entities::common::edit_prop(
                    t!("Length").as_ref(),
                    PROP_LENGTH,
                    value.length,
                ),
                crate::entities::common::edit_prop(t!("Width").as_ref(), PROP_WIDTH, value.width),
                crate::entities::common::edit_prop(
                    t!("Height").as_ref(),
                    PROP_HEIGHT,
                    value.height,
                ),
                Property {
                    label: t!("Rotation").into_owned(),
                    field: PROP_ROTATION,
                    value: PropValue::EditText(crate::entities::common::format_direction(rotation)),
                },
            ],
        },
        PropSection {
            title: t!("Solid History").into_owned(),
            props: vec![
                Property {
                    label: t!("History").into_owned(),
                    field: PROP_HISTORY,
                    value: PropValue::Choice {
                        selected: if record_history { "Record" } else { "None" }.to_string(),
                        options: vec!["None".to_string(), "Record".to_string()],
                    },
                },
                Property {
                    label: t!("Show History").into_owned(),
                    field: PROP_SHOW_HISTORY,
                    value: if show_history_editable {
                        PropValue::Choice {
                            selected: show_value.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        }
                    } else {
                        PropValue::ReadOnly(show_value.to_string())
                    },
                },
            ],
        },
    ]
}

pub fn primitive_properties(
    document: &document::Document,
    handle: document::Handle,
) -> Vec<PropSection> {
    if !matches!(
        document.get_entity(handle),
        Some(document::EntityType::Solid3D(_) | document::EntityType::Surface(_))
    ) {
        return Vec::new();
    }
    let Some(mut operation) = primitive_property_operation(document, handle) else {
        return brep_properties(document, handle);
    };
    corner_frame(&mut operation);
    let mut sections = operation_properties(document, handle, &operation);
    let operands = composite_operands(document, handle);
    let selected = operation
        .base()
        .and_then(|base| operands.iter().find(|(id, _)| *id == base.node_id()));
    if let (Some((_, selected)), Some(first)) = (selected, sections.first_mut()) {
        first.props.insert(
            0,
            Property {
                label: t!("Operand").into_owned(),
                field: PROP_OPERAND,
                value: PropValue::Choice {
                    selected: selected.clone(),
                    options: operands.iter().map(|(_, label)| label.clone()).collect(),
                },
            },
        );
    }
    sections
}

fn operation_properties(
    document: &document::Document,
    handle: document::Handle,
    operation: &SolidHistoryOperation,
) -> Vec<PropSection> {
    match operation {
        SolidHistoryOperation::Box(value) => rectangular_properties(document, handle, value, "Box"),
        SolidHistoryOperation::Wedge(value) => {
            rectangular_properties(document, handle, value, "Wedge")
        }
        SolidHistoryOperation::Sphere(value) => sphere_properties(document, handle, value),
        SolidHistoryOperation::Cone(value) => cone_properties(document, handle, value),
        SolidHistoryOperation::Cylinder(value) => cylinder_properties(document, handle, value),
        SolidHistoryOperation::Pyramid(value) => pyramid_properties(document, handle, value),
        SolidHistoryOperation::Torus(value) => torus_properties(document, handle, value),
        SolidHistoryOperation::Sweep(value) => sweep_properties(document, handle, value),
        SolidHistoryOperation::Loft(value) => loft_properties(document, handle, value),
        SolidHistoryOperation::Extrusion(value) => extrusion_properties(document, handle, value),
        SolidHistoryOperation::Revolve(value) => revolve_properties(document, handle, value),
        SolidHistoryOperation::Brep(_) => brep_properties(document, handle),
        _ => brep_properties(document, handle),
    }
}
