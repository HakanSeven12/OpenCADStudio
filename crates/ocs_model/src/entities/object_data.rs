//! OCS-facing integration for non-graphical DWG object graphs.
//!
//! Dynamic-block evaluation records, solid construction history and
//! associative networks do not draw standalone geometry. Their native place in
//! OCS is the selected entity's semantic/property view, while the evaluated
//! entity geometry continues through the normal render pipeline.

use document::objects::{
    AssociativeData, BlockAlignmentParameter, BlockBasePointAction, BlockBasePointParameter,
    BlockEvalExpression, BlockEvalValue, BlockFlipGrip, BlockGrip,
    BlockLinearConstraintParameter, BlockLinearParameter, BlockLookupAction, BlockMoveAction,
    BlockOrientedGrip, BlockPointParameter, BlockPolarStretchAction, BlockRotationParameter,
    BlockStretchAction, BlockVisibilityParameter, BlockXYParameter, DynamicBlockData,
    ObjectType, SolidHistory, SolidHistoryNodeBase, SolidHistoryOperation,
};
use document::{Document, EntityType, Handle};

use crate::entities::object::{PropSection, PropValue, Property};

mod class_objects;

use class_objects::{class_object_section, geo_data_section};

#[derive(Debug, Clone, Default)]
pub struct ObjectDataCache {
    document_sections: std::sync::Arc<Vec<PropSection>>,
    dynamic_objects: std::sync::Arc<Vec<Handle>>,
    associative_objects: std::sync::Arc<Vec<Handle>>,
    light_entities: std::sync::Arc<Vec<Handle>>,
    sun_objects: std::sync::Arc<Vec<Handle>>,
    geo_objects: std::sync::Arc<Vec<Handle>>,
    render_environments: std::sync::Arc<Vec<Handle>>,
    render_settings: std::sync::Arc<Vec<Handle>>,
}

pub fn build_cache(document: &Document) -> ObjectDataCache {
    let mut dynamic_objects = Vec::new();
    let mut associative_objects = Vec::new();
    let mut ordered_lights = Vec::new();
    let mut sun_objects = Vec::new();
    let mut geo_objects = Vec::new();
    let mut render_environments = Vec::new();
    let mut render_settings = Vec::new();
    for (handle, object) in &document.objects {
        match object {
            ObjectType::DynamicBlock(_) => dynamic_objects.push(*handle),
            ObjectType::Associative(_) => associative_objects.push(*handle),
            ObjectType::GeoData(_) => geo_objects.push(*handle),
            ObjectType::ClassObject(value) => match &value.data {
                document::objects::ClassObjectData::LightList(list) => {
                    ordered_lights.extend(list.lights.iter().map(|entry| entry.handle));
                }
                document::objects::ClassObjectData::Sun(_) => sun_objects.push(*handle),
                document::objects::ClassObjectData::RenderEnvironment(_) => {
                    render_environments.push(*handle);
                }
                document::objects::ClassObjectData::RenderSettings(_)
                | document::objects::ClassObjectData::MentalRayRenderSettings(_)
                | document::objects::ClassObjectData::RapidRtRenderSettings(_) => {
                    render_settings.push(*handle);
                }
                _ => {}
            },
            _ => {}
        }
    }
    let mut seen_lights = rustc_hash::FxHashSet::default();
    ordered_lights.retain(|handle| seen_lights.insert(*handle));
    for entity in document.entities() {
        if let EntityType::Light(light) = entity {
            if seen_lights.insert(light.common.handle) {
                ordered_lights.push(light.common.handle);
            }
        }
    }
    dynamic_objects.sort_by_key(|handle| handle.value());
    associative_objects.sort_by_key(|handle| handle.value());
    sun_objects.sort_by_key(|handle| handle.value());
    geo_objects.sort_by_key(|handle| handle.value());
    render_environments.sort_by_key(|handle| handle.value());
    render_settings.sort_by_key(|handle| handle.value());
    ObjectDataCache {
        document_sections: std::sync::Arc::new(build_document_sections(document)),
        dynamic_objects: std::sync::Arc::new(dynamic_objects),
        associative_objects: std::sync::Arc::new(associative_objects),
        light_entities: std::sync::Arc::new(ordered_lights),
        sun_objects: std::sync::Arc::new(sun_objects),
        geo_objects: std::sync::Arc::new(geo_objects),
        render_environments: std::sync::Arc::new(render_environments),
        render_settings: std::sync::Arc::new(render_settings),
    }
}

pub fn cache_is_prepared(cache: &ObjectDataCache) -> bool {
    !cache.document_sections.is_empty()
}

pub fn light_entities(cache: &ObjectDataCache) -> &[Handle] {
    &cache.light_entities
}

pub fn sun_objects(cache: &ObjectDataCache) -> &[Handle] {
    &cache.sun_objects
}

pub fn geo_objects(cache: &ObjectDataCache) -> &[Handle] {
    &cache.geo_objects
}

/// A GEODATA's coordinate system for the status bar: its name, and the
/// details its tooltip lists (#2686).
pub fn geo_system_label(geo: &document::objects::GeoData) -> (String, String) {
    let name = coordinate_system_name(&geo.coordinate_system_definition)
        .or_else(|| coordinate_system_name(&geo.coordinate_system_wkt))
        .unwrap_or_else(|| crate::t!("Unnamed").into_owned());
    let kind = match geo.coordinate_type {
        1 => crate::t!("Local grid"),
        2 => crate::t!("Projected grid"),
        3 => crate::t!("Geographic"),
        _ => crate::t!("Unknown"),
    };
    let r = geo.reference_point;
    let d = geo.design_point;
    let details = format!(
        "{}\n{}: {name}\n{}: {kind}\n{}: {:.6}, {:.6}\n{}: {:.4}, {:.4}",
        crate::t!("GIS Coordinates"),
        crate::t!("Coordinate system"),
        crate::t!("Type"),
        crate::t!("Reference point"),
        r.x,
        r.y,
        crate::t!("Design point"),
        d.x,
        d.y,
    );
    (name, details)
}

/// The name a coordinate system definition gives itself: the `id` of a
/// MapGuide XML `...CoordinateSystem` element, else the first quoted name of
/// a WKT (`PROJCS["name"`, `GEOGCS["name"`).
fn coordinate_system_name(definition: &str) -> Option<String> {
    let text = definition.trim();
    if text.is_empty() {
        return None;
    }
    let quoted = |rest: &str, quote: char| {
        let rest = rest.strip_prefix(quote)?;
        let end = rest.find(quote)?;
        Some(rest[..end].trim().to_string()).filter(|s| !s.is_empty())
    };
    if text.starts_with('<') {
        let mut at = 0;
        while let Some(found) = text[at..].find("CoordinateSystem") {
            let start = at + found;
            let tag_end = text[start..].find('>').map_or(text.len(), |e| start + e);
            if let Some(id) = text[start..tag_end].find("id=") {
                let rest = &text[start + id + 3..tag_end];
                if let Some(name) = quoted(rest, '"').or_else(|| quoted(rest, '\'')) {
                    return Some(name);
                }
            }
            at = start + "CoordinateSystem".len();
        }
        return None;
    }
    let open = text.find('[')?;
    quoted(&text[open + 1..], '"')
}

pub fn render_environments(cache: &ObjectDataCache) -> &[Handle] {
    &cache.render_environments
}

pub fn render_settings(cache: &ObjectDataCache) -> &[Handle] {
    &cache.render_settings
}

pub fn update_light_entity(cache: &mut ObjectDataCache, handle: Handle, exists: bool) {
    let lights = std::sync::Arc::make_mut(&mut cache.light_entities);
    if exists {
        if !lights.contains(&handle) {
            lights.push(handle);
        }
    } else {
        lights.retain(|candidate| *candidate != handle);
    }
}

fn ro(label: impl Into<String>, value: impl Into<String>) -> Property {
    Property {
        label: label.into(),
        field: "dwg_object_data",
        value: PropValue::ReadOnly(value.into()),
    }
}

fn handle_text(handle: Handle) -> String {
    if handle.is_valid() {
        format!("{:X}", handle.value())
    } else {
        "None".to_string()
    }
}

fn entity_history_handle(entity: &EntityType) -> Option<Handle> {
    match entity {
        EntityType::Solid3D(value) => value.history_handle,
        EntityType::Region(value) => value.history_handle,
        EntityType::Body(value) => value.history_handle,
        EntityType::Surface(value) => value.history_handle,
        _ => None,
    }
    .filter(|handle| handle.is_valid())
}

pub fn history_operation_name(operation: &SolidHistoryOperation) -> &'static str {
    match operation {
        SolidHistoryOperation::Unknown => "Unknown",
        SolidHistoryOperation::Box(_) => "Box",
        SolidHistoryOperation::Wedge(_) => "Wedge",
        SolidHistoryOperation::Sphere(_) => "Sphere",
        SolidHistoryOperation::Cylinder(_) => "Cylinder",
        SolidHistoryOperation::Cone(_) => "Cone",
        SolidHistoryOperation::Pyramid(_) => "Pyramid",
        SolidHistoryOperation::Torus(_) => "Torus",
        SolidHistoryOperation::Boolean(_) => "Boolean",
        SolidHistoryOperation::Brep(_) => "Brep",
        SolidHistoryOperation::Fillet(_) => "Fillet",
        SolidHistoryOperation::Chamfer(_) => "Chamfer",
        SolidHistoryOperation::Sweep(_) => "Sweep",
        SolidHistoryOperation::Extrusion(_) => "Extrusion",
        SolidHistoryOperation::Loft(_) => "Loft",
        SolidHistoryOperation::Revolve(_) => "Revolve",
        SolidHistoryOperation::SubentColor(_) => "Face Color",
        SolidHistoryOperation::SubentMaterial(_) => "Face Material",
    }
}

fn history_step_id(operation: &SolidHistoryOperation) -> Option<i32> {
    let base = match operation {
        SolidHistoryOperation::Unknown => return None,
        SolidHistoryOperation::Box(value) | SolidHistoryOperation::Wedge(value) => &value.base,
        SolidHistoryOperation::Sphere(value) => &value.base,
        SolidHistoryOperation::Cylinder(value) => &value.base,
        SolidHistoryOperation::Cone(value) => &value.base,
        SolidHistoryOperation::Pyramid(value) => &value.base,
        SolidHistoryOperation::Torus(value) => &value.base,
        SolidHistoryOperation::Boolean(value) => &value.base,
        SolidHistoryOperation::Brep(value) => &value.base,
        SolidHistoryOperation::Fillet(value) => &value.base,
        SolidHistoryOperation::Chamfer(value) => &value.base,
        SolidHistoryOperation::Sweep(value) | SolidHistoryOperation::Extrusion(value) => {
            &value.base
        }
        SolidHistoryOperation::Loft(value) => &value.base,
        SolidHistoryOperation::Revolve(value) => &value.base,
        SolidHistoryOperation::SubentColor(value) => &value.base,
        SolidHistoryOperation::SubentMaterial(value) => &value.base,
    };
    Some(base.step_id)
}

fn history_base_text(base: &SolidHistoryNodeBase) -> String {
    format!(
        "node {}; version {}.{}; material {}; color {:?}; transform [{:.4}, {:.4}, {:.4}, {:.4}; {:.4}, {:.4}, {:.4}, {:.4}; {:.4}, {:.4}, {:.4}, {:.4}; {:.4}, {:.4}, {:.4}, {:.4}]",
        base.eval.node_id,
        base.major,
        base.minor,
        handle_text(base.material),
        base.color,
        base.transform[0],
        base.transform[1],
        base.transform[2],
        base.transform[3],
        base.transform[4],
        base.transform[5],
        base.transform[6],
        base.transform[7],
        base.transform[8],
        base.transform[9],
        base.transform[10],
        base.transform[11],
        base.transform[12],
        base.transform[13],
        base.transform[14],
        base.transform[15],
    )
}

fn embedded_name(value: Option<&document::entities::EmbeddedEntity>) -> &'static str {
    match value {
        Some(document::entities::EmbeddedEntity::Point(_)) => "Point",
        Some(document::entities::EmbeddedEntity::Line(_)) => "Line",
        Some(document::entities::EmbeddedEntity::Arc(_)) => "Arc",
        Some(document::entities::EmbeddedEntity::Circle(_)) => "Circle",
        Some(document::entities::EmbeddedEntity::Ellipse(_)) => "Ellipse",
        Some(document::entities::EmbeddedEntity::Spline(_)) => "Spline",
        Some(document::entities::EmbeddedEntity::LwPolyline(_)) => "Polyline",
        // A 2D / 3D polyline profile the modeler keeps as a wire body.
        Some(document::entities::EmbeddedEntity::Body { .. }) => "Polyline",
        Some(document::entities::EmbeddedEntity::Region(_)) => "Region",
        Some(document::entities::EmbeddedEntity::Ray(_)) => "Ray",
        Some(document::entities::EmbeddedEntity::XLine(_)) => "XLine",
        Some(document::entities::EmbeddedEntity::Unknown { .. }) => "Unknown",
        None => "None",
    }
}

fn history_operation_text(operation: &SolidHistoryOperation) -> String {
    match operation {
        SolidHistoryOperation::Unknown => "Unknown operation".to_string(),
        SolidHistoryOperation::Box(value) | SolidHistoryOperation::Wedge(value) => format!(
            "{}; length {:.6}; width {:.6}; height {:.6}",
            history_base_text(&value.base),
            value.length,
            value.width,
            value.height
        ),
        SolidHistoryOperation::Sphere(value) => format!(
            "{}; radius {:.6}",
            history_base_text(&value.base),
            value.radius
        ),
        SolidHistoryOperation::Cylinder(value) => format!(
            "{}; height {:.6}; radii {:.6}/{:.6}; x-radius {:.6}",
            history_base_text(&value.base),
            value.height,
            value.major_radius,
            value.minor_radius,
            value.x_radius
        ),
        SolidHistoryOperation::Cone(value) => format!(
            "{}; height {:.6}; base radii {:.6}/{:.6}; top radius {:.6}",
            history_base_text(&value.base),
            value.height,
            value.base_x_radius,
            value.base_y_radius,
            value.top_radius
        ),
        SolidHistoryOperation::Pyramid(value) => format!(
            "{}; height {:.6}; sides {}; radii {:.6}/{:.6}",
            history_base_text(&value.base),
            value.height,
            value.sides,
            value.radius,
            value.top_radius
        ),
        SolidHistoryOperation::SubentColor(value) => format!(
            "{}; color {:?}; face of step {}",
            history_base_text(&value.base),
            value.color,
            value.operand
        ),
        SolidHistoryOperation::SubentMaterial(value) => format!(
            "{}; material {}; face of step {}",
            history_base_text(&value.base),
            handle_text(value.material),
            value.operand
        ),
        SolidHistoryOperation::Torus(value) => format!(
            "{}; radii {:.6}/{:.6}",
            history_base_text(&value.base),
            value.major_radius,
            value.minor_radius
        ),
        SolidHistoryOperation::Boolean(value) => format!(
            "{}; operation {}; operands {}/{}",
            history_base_text(&value.base),
            value.operation,
            value.first_operand,
            value.second_operand
        ),
        SolidHistoryOperation::Brep(value) => format!(
            "{}; ACIS {} bytes; materials {}",
            history_base_text(&value.base),
            value.acis_data.sat_data.len() + value.acis_data.sab_data.len(),
            value.acis_data.materials.len()
        ),
        SolidHistoryOperation::Fillet(value) => format!(
            "{}; method {}; edges {}; radii {}; setbacks {}/{}",
            history_base_text(&value.base),
            value.method,
            value.edges.len(),
            value.radii.len(),
            value.start_setbacks.len(),
            value.end_setbacks.len()
        ),
        SolidHistoryOperation::Chamfer(value) => format!(
            "{}; method {}; distances {:.6}/{:.6}; edges {}; base face {}",
            history_base_text(&value.base),
            value.method,
            value.base_distance,
            value.other_distance,
            value.edges.len(),
            value.base_face
        ),
        SolidHistoryOperation::Sweep(value) | SolidHistoryOperation::Extrusion(value) => format!(
            "{}; sweep {}; path {}; direction {:.6},{:.6},{:.6}; draft {:.6}; scale {:.6}; twist {:.6}; align {:.6}; align start {}; bank {}",
            history_base_text(&value.base),
            embedded_name(value.sweep_entity.as_ref()),
            embedded_name(value.path_entity.as_ref()),
            value.direction.x,
            value.direction.y,
            value.direction.z,
            value.draft_angle,
            value.scale_factor,
            value.twist_angle,
            value.align_angle,
            value.align_start,
            value.bank
        ),
        SolidHistoryOperation::Loft(value) => format!(
            "{}; cross sections {}; guides {}",
            history_base_text(&value.base),
            value.cross_sections.len(),
            value.guides.len()
        ),
        SolidHistoryOperation::Revolve(value) => format!(
            "{}; profile {}; axis point {:.6},{:.6},{:.6}; direction {:.6},{:.6}; angle {:.6}; start {:.6}; draft {:.6}; twist {:.6}; close-to-axis {}",
            history_base_text(&value.base),
            embedded_name(value.sweep_entity.as_ref()),
            value.axis_point.x,
            value.axis_point.y,
            value.axis_point.z,
            value.direction.x,
            value.direction.y,
            value.revolve_angle,
            value.start_angle,
            value.draft_angle,
            value.twist_angle,
            value.close_to_axis
        ),
    }
}

fn solid_history_sections(
    document: &Document,
    cache: &ObjectDataCache,
    entity: &EntityType,
) -> Vec<PropSection> {
    let Some(history_handle) = entity_history_handle(entity) else {
        return Vec::new();
    };
    let Some(ObjectType::DynamicBlock(history_object)) = document.objects.get(&history_handle)
    else {
        return vec![PropSection {
            title: "Solid History".to_string(),
            props: vec![
                ro("Handle", handle_text(history_handle)),
                ro("Status", "Referenced history object is unresolved"),
            ],
        }];
    };
    let DynamicBlockData::SolidHistory(history) = &history_object.data else {
        return vec![PropSection {
            title: "Solid History".to_string(),
            props: vec![
                ro("Handle", handle_text(history_handle)),
                ro("Status", "Referenced object is not a solid history"),
            ],
        }];
    };
    let mut nodes = cache
        .dynamic_objects
        .iter()
        .filter_map(|handle| match document.objects.get(handle) {
            Some(ObjectType::DynamicBlock(value))
                if document.owner_chain_reaches(value.owner, history_handle) =>
            {
                match &value.data {
                    DynamicBlockData::SolidHistoryNode(node) => Some(node),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    nodes.sort_by_key(|node| history_step_id(node).unwrap_or(i32::MAX));

    let mut sections = vec![PropSection {
        title: "Solid History".to_string(),
        props: vec![
            ro("Handle", handle_text(history_handle)),
            ro("Version", format!("{}.{}", history.major, history.minor)),
            ro("Root node", history.history_node_id.to_string()),
            ro("Show history", history.show_history.to_string()),
            ro("Record history", history.record_history.to_string()),
            ro("Steps", nodes.len().to_string()),
        ],
    }];
    if !nodes.is_empty() {
        sections.push(PropSection {
            title: "Construction Steps".to_string(),
            props: nodes
                .into_iter()
                .map(|node| {
                    let step = history_step_id(node)
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "?".to_string());
                    ro(
                        format!("Step {step} · {}", history_operation_name(node)),
                        history_operation_text(node),
                    )
                })
                .collect(),
        });
    }
    sections
}

fn block_value_text(value: &BlockEvalValue) -> String {
    match value {
        BlockEvalValue::None => "None".to_string(),
        BlockEvalValue::Real(value) => format!("{value:.6}"),
        BlockEvalValue::Point(value) => format!("{:.6}, {:.6}", value[0], value[1]),
        BlockEvalValue::Text(value) => value.clone(),
        BlockEvalValue::Long(value) => value.to_string(),
        BlockEvalValue::Handle(value) => handle_text(*value),
        BlockEvalValue::Short(value) => value.to_string(),
    }
}

fn dynamic_data_text(data: &DynamicBlockData) -> String {
    match data {
        DynamicBlockData::Unknown => "Unknown".to_string(),
        DynamicBlockData::Representation(value) => {
            format!("block {}; flags {}", handle_text(value.block), value.flags)
        }
        DynamicBlockData::ProxyNode(value) => proxy_node_text(value),
        DynamicBlockData::GripLocationComponent(value) => format!(
            "grip type {}; expression {}; value {}",
            value.grip_type,
            value.expression,
            block_value_text(&value.eval.value)
        ),
        DynamicBlockData::AlignmentGrip(value) | DynamicBlockData::LinearGrip(value) => oriented_grip_text(value),
        DynamicBlockData::FlipGrip(value) => flip_grip_text(value),
        DynamicBlockData::LookupGrip(value)
        | DynamicBlockData::PolarGrip(value)
        | DynamicBlockData::RotationGrip(value)
        | DynamicBlockData::VisibilityGrip(value)
        | DynamicBlockData::XYGrip(value)
        | DynamicBlockData::PropertiesTableGrip(value) => grip_text(value),
        DynamicBlockData::AlignmentParameter(value) => alignment_parameter_text(value),
        DynamicBlockData::BasePointParameter(value) => base_point_parameter_text(value),
        DynamicBlockData::FlipParameter(value) => format!(
            "{}; labels {}/{}; tooltip {}",
            value.parameter.parameter.element.name,
            value.base_state_label,
            value.flipped_state_label,
            value.tooltip
        ),
        DynamicBlockData::LinearParameter(value) => linear_parameter_text(value),
        DynamicBlockData::PropertiesTable(value) => format!(
            "{}; fields {}",
            value.parameter.parameter.element.name,
            value.fields.len()
        ),
        DynamicBlockData::LookupParameter(value) => format!(
            "{}; {} index {}; description {}",
            value.parameter.parameter.element.name,
            value.lookup_name,
            value.index,
            value.lookup_description
        ),
        DynamicBlockData::PointParameter(value) => point_parameter_text(value),
        DynamicBlockData::PolarParameter(value) => format!(
            "{}; angle {}; distance {}; offset {:.6}",
            value.parameter.parameter.element.name,
            value.angle_name,
            value.distance_name,
            value.offset
        ),
        DynamicBlockData::RotationParameter(value) => rotation_parameter_text(value),
        DynamicBlockData::UserParameter(value) => format!(
            "{}; expression {}; value {}; variable {}",
            value.parameter.parameter.element.name,
            value.expression,
            block_value_text(&value.value),
            handle_text(value.associated_variable)
        ),
        DynamicBlockData::VisibilityParameter(value) => visibility_parameter_text(value),
        DynamicBlockData::XYParameter(value) => xy_parameter_text(value),
        DynamicBlockData::AngularConstraintParameter(value) => format!(
            "{} = {:.6}; dependency {}",
            value.expression_name,
            value.angle,
            handle_text(value.constraint.dependency)
        ),
        DynamicBlockData::DiametricConstraintParameter(value)
        | DynamicBlockData::RadialConstraintParameter(value) => format!(
            "{} = {:.6}; dependency {}",
            value.expression_name,
            value.distance,
            handle_text(value.constraint.dependency)
        ),
        DynamicBlockData::AlignedConstraintParameter(value)
        | DynamicBlockData::LinearConstraintParameter(value)
        | DynamicBlockData::HorizontalConstraintParameter(value)
        | DynamicBlockData::VerticalConstraintParameter(value) => linear_constraint_parameter_text(value),
        DynamicBlockData::ParameterDependencyBody(value) => format!(
            "{}; dependency version {}; dimension version {}; class version {}",
            value.name,
            value.dependency_body_version,
            value.dimension_base_version,
            value.class_version
        ),
        DynamicBlockData::MoveAction(value) => move_action_text(value),
        DynamicBlockData::FlipAction(value) => format!(
            "{}; dependencies {}; parameters {}; connections {}",
            value.action.element.name,
            value.action.dependencies.len(),
            value.action.action_ids.len(),
            value.connections.len()
        ),
        DynamicBlockData::RotateAction(value) | DynamicBlockData::ScaleAction(value) => base_point_action_text(value),
        DynamicBlockData::ArrayAction(value) => format!(
            "{}; dependencies {}; columns offset {:.6}; rows offset {:.6}",
            value.action.element.name,
            value.action.dependencies.len(),
            value.column_offset,
            value.row_offset
        ),
        DynamicBlockData::LookupAction(value) => lookup_action_text(value),
        DynamicBlockData::StretchAction(value) => stretch_action_text(value),
        DynamicBlockData::PolarStretchAction(value) => polar_stretch_action_text(value),
        DynamicBlockData::EvaluationGraph(value) => format!(
            "first node {}; nodes {}; edges {}",
            value.first_node_id,
            value.nodes.len(),
            value.edges.len()
        ),
        DynamicBlockData::AngularConstraintParameterEntity(value) => format!(
            "{} = {:.6}; dependency {}",
            value.expression_name,
            value.angle,
            handle_text(value.constraint.dependency)
        ),
        DynamicBlockData::SolidHistory(value) => solid_history_text(value),
        DynamicBlockData::SolidHistoryNode(value) => history_operation_text(value),
        DynamicBlockData::AlignmentParameterEntity
        | DynamicBlockData::BasePointParameterEntity
        | DynamicBlockData::FlipParameterEntity
        | DynamicBlockData::LinearParameterEntity
        | DynamicBlockData::PointParameterEntity
        | DynamicBlockData::RotationParameterEntity
        | DynamicBlockData::VisibilityParameterEntity
        | DynamicBlockData::XYParameterEntity
        | DynamicBlockData::FlipGripEntity
        | DynamicBlockData::LinearGripEntity
        | DynamicBlockData::PolarGripEntity
        | DynamicBlockData::RotationGripEntity
        | DynamicBlockData::VisibilityGripEntity
        | DynamicBlockData::XYGripEntity => "Semantic entity marker".to_string(),
    }
}

fn proxy_node_text(value: &BlockEvalExpression) -> String {
    format!(
        "node {}; parent {}; version {}.{}; value {}",
        value.node_id,
        value.parent_id,
        value.major,
        value.minor,
        block_value_text(&value.value)
    )
}

fn oriented_grip_text(value: &BlockOrientedGrip) -> String {
    format!(
        "{} at {:.6},{:.6},{:.6}; orientation {:.6},{:.6},{:.6}; cycling {}",
        value.grip.element.name,
        value.grip.location.x,
        value.grip.location.y,
        value.grip.location.z,
        value.orientation.x,
        value.orientation.y,
        value.orientation.z,
        value.grip.insert_cycling
    )
}

fn flip_grip_text(value: &BlockFlipGrip) -> String {
    format!(
        "{} at {:.6},{:.6},{:.6}; state {}; orientation {:.6},{:.6},{:.6}",
        value.grip.element.name,
        value.grip.location.x,
        value.grip.location.y,
        value.grip.location.z,
        value.combined_state,
        value.orientation.x,
        value.orientation.y,
        value.orientation.z
    )
}

fn grip_text(value: &BlockGrip) -> String {
    format!(
        "{} at {:.6},{:.6},{:.6}; flags {}/{}; cycling {} weight {}",
        value.element.name,
        value.location.x,
        value.location.y,
        value.location.z,
        value.flags_91,
        value.flags_92,
        value.insert_cycling,
        value.insert_cycling_weight
    )
}

fn alignment_parameter_text(value: &BlockAlignmentParameter) -> String {
    format!(
        "{}; perpendicular {}; base {:.6},{:.6},{:.6}; end {:.6},{:.6},{:.6}",
        value.parameter.parameter.element.name,
        value.align_perpendicular,
        value.parameter.definition_base_point.x,
        value.parameter.definition_base_point.y,
        value.parameter.definition_base_point.z,
        value.parameter.definition_end_point.x,
        value.parameter.definition_end_point.y,
        value.parameter.definition_end_point.z
    )
}

fn base_point_parameter_text(value: &BlockBasePointParameter) -> String {
    format!(
        "{}; point {:.6},{:.6},{:.6}; base {:.6},{:.6},{:.6}",
        value.parameter.parameter.element.name,
        value.point.x,
        value.point.y,
        value.point.z,
        value.base_point.x,
        value.base_point.y,
        value.base_point.z
    )
}

fn linear_parameter_text(value: &BlockLinearParameter) -> String {
    format!(
        "{}; {} = {:.6}; range {:.6}..{:.6}; increment {:.6}; values {}",
        value.parameter.parameter.element.name,
        value.distance_name,
        value.distance,
        value.value_set.minimum,
        value.value_set.maximum,
        value.value_set.increment,
        value.value_set.values.len()
    )
}

fn point_parameter_text(value: &BlockPointParameter) -> String {
    format!(
        "{}; {}; label at {:.6},{:.6},{:.6}",
        value.parameter.parameter.element.name,
        value.position_name,
        value.definition_label_point.x,
        value.definition_label_point.y,
        value.definition_label_point.z
    )
}

fn rotation_parameter_text(value: &BlockRotationParameter) -> String {
    format!(
        "{}; {} = {:.6}; range {:.6}..{:.6}; values {}",
        value.parameter.parameter.element.name,
        value.angle_name,
        value.angle,
        value.value_set.minimum,
        value.value_set.maximum,
        value.value_set.values.len()
    )
}

fn visibility_parameter_text(value: &BlockVisibilityParameter) -> String {
    format!(
        "{}; states {}; members {}; point {:.6},{:.6},{:.6}",
        value.name,
        value.states.len(),
        value.all_blocks.len(),
        value.def_point.x,
        value.def_point.y,
        value.def_point.z
    )
}

fn xy_parameter_text(value: &BlockXYParameter) -> String {
    format!(
        "{}; {} = {:.6}; {} = {:.6}",
        value.parameter.parameter.element.name,
        value.x_label,
        value.x_value,
        value.y_label,
        value.y_value
    )
}

fn linear_constraint_parameter_text(value: &BlockLinearConstraintParameter) -> String {
    format!(
        "{} = {:.6}; dependency {}",
        value.expression_name,
        value.value,
        handle_text(value.constraint.dependency)
    )
}

fn move_action_text(value: &BlockMoveAction) -> String {
    format!(
        "{}; dependencies {}; parameters {}; distance multiplier {:.6}; angle {:.6}",
        value.action.element.name,
        value.action.dependencies.len(),
        value.action.action_ids.len(),
        value.offsets.distance_multiplier,
        value.offsets.angle_offset
    )
}

fn base_point_action_text(value: &BlockBasePointAction) -> String {
    format!(
        "{}; dependencies {}; parameters {}; base {:.6},{:.6},{:.6}; dependent {}",
        value.action.action.element.name,
        value.action.action.dependencies.len(),
        value.action.action.action_ids.len(),
        value.action.base_point.x,
        value.action.base_point.y,
        value.action.base_point.z,
        value.action.dependent
    )
}

fn lookup_action_text(value: &BlockLookupAction) -> String {
    format!(
        "{}; dependencies {}; table {}×{}; expressions {}; columns {}",
        value.action.element.name,
        value.action.dependencies.len(),
        value.row_count,
        value.column_count,
        value.expressions.len(),
        value.columns.len()
    )
}

fn stretch_action_text(value: &BlockStretchAction) -> String {
    format!(
        "{}; dependencies {}; points {}; handles {}; codes {}",
        value.action.element.name,
        value.action.dependencies.len(),
        value.points.len(),
        value.handles.len(),
        value.codes.len()
    )
}

fn polar_stretch_action_text(value: &BlockPolarStretchAction) -> String {
    format!(
        "{}; dependencies {}; points {}; handles {}; codes {}",
        value.action.element.name,
        value.action.dependencies.len(),
        value.points.len(),
        value.handles.len(),
        value.codes.len()
    )
}

fn solid_history_text(value: &SolidHistory) -> String {
    format!(
        "version {}.{}; root {}; show {}; record {}",
        value.major,
        value.minor,
        value.history_node_id,
        value.show_history,
        value.record_history
    )
}

fn associative_data_text(data: &AssociativeData) -> String {
    match data {
        AssociativeData::Unknown => "Unknown".to_string(),
        AssociativeData::Dependency(value) => format!(
            "status {}; read {}; write {}; attached {}; target {}; body {}",
            value.status,
            value.is_read_dependency,
            value.is_write_dependency,
            value.is_attached_to_object,
            handle_text(value.dependent_on),
            handle_text(value.dependency_body)
        ),
        AssociativeData::ValueDependency(value) => format!(
            "{}; target {}; value {:?}",
            value.name,
            handle_text(value.dependency.dependent_on),
            value.value.value
        ),
        AssociativeData::GeomDependency(value) => format!(
            "target {}; enabled {}; subentity {}",
            handle_text(value.dependency.dependent_on),
            value.enabled,
            value.persistent_subent.class_name
        ),
        AssociativeData::Action(value) => format!(
            "status {}; network {}; body {}; dependencies {}; parameters {}; values {}",
            value.geometry_status,
            handle_text(value.owning_network),
            handle_text(value.action_body),
            value.dependencies.len(),
            value.owned_parameters.len(),
            value.values.len()
        ),
        AssociativeData::Network(value) => format!(
            "actions {}; owned {}; dependencies {}; values {}",
            value.actions.len(),
            value.owned_actions.len(),
            value.action.dependencies.len(),
            value.action.values.len()
        ),
        AssociativeData::ConstraintGroup(value) => format!(
            "status {}; dependency {}; actions {}; nodes {}",
            value.action.geometry_status,
            handle_text(value.dependency),
            value.actions.len(),
            value.nodes.len()
        ),
        AssociativeData::Variable(value) => format!(
            "{} = {:?}; expression {}; evaluator {}; values {}",
            value.name,
            value.value.value,
            value.expression,
            value.evaluator,
            value.action.values.len()
        ),
        AssociativeData::ArrayParameters(value) => format!(
            "{}; items {}; rows {}; levels {}",
            value.class_name,
            value.items.len(),
            value.row_count,
            value.level_count
        ),
        AssociativeData::ArrayActionBody(value) => format!(
            "parameter block {}; dependencies {}; value parameters {}",
            value.parameter_block,
            value.parameter_body.dependencies.len(),
            value.parameter_body.values.len()
        ),
        AssociativeData::ArrayModifyActionBody(value) => format!(
            "items {}; dependencies {}; value parameters {}",
            value.item_locations.len(),
            value.body.parameter_body.dependencies.len(),
            value.body.parameter_body.values.len()
        ),
        AssociativeData::DimensionAssociation(value) => format!(
            "dimension {}; associativity {}; references {}",
            handle_text(value.dimension),
            value.associativity,
            value.references.iter().flatten().count()
        ),
        other => format!("{} semantic payload", associative_data_name(other)),
    }
}

fn associative_data_name(data: &AssociativeData) -> &'static str {
    match data {
        AssociativeData::Unknown => "Unknown",
        AssociativeData::Dependency(_) => "Dependency",
        AssociativeData::ValueDependency(_) => "Value Dependency",
        AssociativeData::GeomDependency(_) => "Geometry Dependency",
        AssociativeData::SurfaceActionBody(_) => "Surface Action",
        AssociativeData::Action(_) => "Action",
        AssociativeData::Network(_) => "Network",
        AssociativeData::AnnotationActionBody(_) => "Annotation Action",
        AssociativeData::PersSubentManager(_) => "Persistent Subentity Manager",
        AssociativeData::EdgeActionParam(_) => "Edge Parameter",
        AssociativeData::ConstraintGroup(_) => "Constraint Group",
        AssociativeData::Variable(_) => "Variable",
        AssociativeData::ActionParam(_) => "Action Parameter",
        AssociativeData::CompoundActionParam(_) => "Compound Parameter",
        AssociativeData::OsnapPointRefActionParam(_) => "Object Snap Parameter",
        AssociativeData::PointRefActionParam(_) => "Point Reference",
        AssociativeData::ObjectActionParam(_) => "Object Parameter",
        AssociativeData::PathActionParam(_) => "Path Parameter",
        AssociativeData::DimDependencyBody(_) => "Dimension Dependency",
        AssociativeData::FaceActionParam(_) => "Face Parameter",
        AssociativeData::VertexActionParam(_) => "Vertex Parameter",
        AssociativeData::AsmBodyActionParam(_) => "ASM Body Parameter",
        AssociativeData::TrimmingPathActionParam(_) => "Trimming Path Parameter",
        AssociativeData::TrimmingBodyActionParam(_) => "Trimming Body Parameter",
        AssociativeData::ImpliedSurfaceActionBody(_) => "Implied Surface Action",
        AssociativeData::ArrayParameters(_) => "Array Parameters",
        AssociativeData::ArrayActionBody(_) => "Array Action",
        AssociativeData::ArrayModifyActionBody(_) => "Array Modify Action",
        AssociativeData::SmartCenterActionBody(_) => "Center Mark/Line Action",
        AssociativeData::DimensionAssociation(_) => "Dimension Association",
        AssociativeData::PersSubentManagerStatic(_) => "Static Subentity Manager",
        AssociativeData::ViewRepActionBody(_) => "View Representation Action",
        AssociativeData::ViewObjectActionParam(_) => "View Object Parameter",
        AssociativeData::ViewRepHatchManager(_) => "View Hatch Manager",
        AssociativeData::ViewRepHatchActionParam(_) => "View Hatch Parameter",
        AssociativeData::ViewLabelActionParam(_) => "View Label Parameter",
    }
}

fn associative_sections(
    document: &Document,
    cache: &ObjectDataCache,
    handle: Handle,
) -> Vec<PropSection> {
    let mut objects = cache
        .associative_objects
        .iter()
        .filter_map(|object_handle| match document.objects.get(object_handle) {
            Some(ObjectType::Associative(value))
                if document.owner_chain_reaches(value.owner, handle)
                    || value.references_handle(handle) =>
            {
                Some(value)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    if objects.is_empty() {
        return Vec::new();
    }
    objects.sort_by_key(|object| object.handle.value());
    vec![PropSection {
        title: "Associative Data".to_string(),
        props: objects
            .into_iter()
            .map(|object| {
                let class = if object.dxf_name.is_empty() {
                    object.cpp_class_name.as_str()
                } else {
                    object.dxf_name.as_str()
                };
                ro(
                    format!("{} · {}", handle_text(object.handle), class),
                    associative_data_text(&object.data),
                )
            })
            .collect(),
    }]
}

/// Semantic DWG object sections connected to one selected entity.
pub fn sections(
    document: &Document,
    cache: &ObjectDataCache,
    handle: Handle,
    entity: &EntityType,
) -> Vec<PropSection> {
    let mut sections = solid_history_sections(document, cache, entity);
    if let EntityType::Table(table) = entity {
        let mut linked = rustc_hash::FxHashSet::default();
        for row in &table.rows {
            for cell in &row.cells {
                if let Some(link_handle) = cell.data_link_handle {
                    if linked.insert(link_handle) {
                        if let Some(ObjectType::ClassObject(object)) =
                            document.objects.get(&link_handle)
                        {
                            if let Some(section) = class_object_section(&object.data) {
                                sections.push(section);
                            }
                        }
                    }
                }
            }
        }
    }
    sections.extend(associative_sections(document, cache, handle));

    // A directly attached typed object can still be useful when its semantic
    // graph contains no backlink (for example a sparse extension dictionary).
    if sections.is_empty() {
        if let Some(ObjectType::DynamicBlock(object)) = document.objects.get(&handle) {
            sections.push(PropSection {
                title: "Dynamic Object".to_string(),
                props: vec![ro("Decoded data", dynamic_data_text(&object.data))],
            });
        }
    }
    sections
}

fn preview_text(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_string();
    }
    let mut preview: String = value.chars().take(limit).collect();
    preview.push_str(&format!("… ({} chars)", value.chars().count()));
    preview
}

fn bounded_join<I>(values: I, limit: usize) -> String
where
    I: IntoIterator<Item = String>,
{
    let mut values = values.into_iter();
    let mut visible = Vec::new();
    for _ in 0..limit {
        let Some(value) = values.next() else {
            break;
        };
        visible.push(value);
    }
    let hidden = values.count();
    let mut result = visible.join("; ");
    if hidden != 0 {
        result.push_str(&format!("; … +{hidden}"));
    }
    result
}


fn semantic_property_text(value: &document::objects::SemanticPropertyValue) -> String {
    use document::objects::SemanticPropertyValue;
    match value {
        SemanticPropertyValue::Text(value) => preview_text(value, 512),
        SemanticPropertyValue::Bool(value) => value.to_string(),
        SemanticPropertyValue::Byte(value) => value.to_string(),
        SemanticPropertyValue::Int16(value) => value.to_string(),
        SemanticPropertyValue::Int32(value) => value.to_string(),
        SemanticPropertyValue::Int64(value) => value.to_string(),
        SemanticPropertyValue::Double(value) => format!("{value:.12}"),
        SemanticPropertyValue::Handle(value) => handle_text(*value),
        SemanticPropertyValue::Binary(value) => format!("{} bytes", value.len()),
    }
}

fn auxiliary_object_property(object: &ObjectType) -> Option<Property> {
    let (label, value) = match object {
        ObjectType::TableContent(table) => (
            format!("Table Content {}", handle_text(table.common.handle)),
            format!(
                "{} rows × {} columns; {} merged ranges; {} fields",
                table.rows.len(),
                table.columns.len(),
                table.merged_ranges.len(),
                table.field_handles.len()
            ),
        ),
        ObjectType::ImageDefinitionReactor(value) => (
            format!("Image Reactor {}", handle_text(value.handle)),
            format!(
                "owner {}; image {}",
                handle_text(value.owner),
                handle_text(value.image_handle)
            ),
        ),
        ObjectType::BookColor(value) => (
            format!("Book Color {}", handle_text(value.handle)),
            format!("{} / {} = {:?}", value.book_name, value.color_name, value.color),
        ),
        ObjectType::PlaceHolder(value) => (
            format!("Placeholder {}", handle_text(value.handle)),
            format!("owner {}", handle_text(value.owner)),
        ),
        ObjectType::FieldList(value) => (
            format!("Field List {}", handle_text(value.handle)),
            format!(
                "owner {}; unknown {}; fields [{}]",
                handle_text(value.owner),
                value.unknown,
                bounded_join(value.fields.iter().map(|handle| handle_text(*handle)), 128)
            ),
        ),
        ObjectType::DataObject(value) => {
            let text = data_object_text(&value.data);
            (
                format!("{} {}", value.dxf_name(), handle_text(value.handle)),
                format!("owner {}; {text}", handle_text(value.owner)),
            )
        }
        ObjectType::RegisteredClass(value) => (
            format!(
                "{} {}",
                if value.dxf_name.is_empty() {
                    value.cpp_class_name.as_str()
                } else {
                    value.dxf_name.as_str()
                },
                handle_text(value.handle)
            ),
            format!(
                "owner {}; properties [{}]; payload {} bits / {} records; references {}",
                handle_text(value.owner),
                bounded_join(
                    value.properties.iter().map(|property| format!(
                        "{}:{}={}",
                        property.subclass,
                        property.code,
                        semantic_property_text(&property.value)
                    )),
                    64
                ),
                value.payload.bit_count,
                value.payload.records.len(),
                value.object_ids.len()
            ),
        ),
        ObjectType::ProxyObject(value) => (
            format!(
                "Proxy Object {}",
                handle_text(value.handle)
            ),
            format!(
                "class {} / id {}; subclass '{}'; version {}/{} maintenance {}; DXF {}; payload {} + {} bits; references {}",
                value.class_id,
                value.proxy_id,
                value.dxf_subclass,
                value.version,
                value.dwg_version,
                value.maintenance_version,
                value.from_dxf,
                value.payload.bit_count,
                value.text_payload.bit_count,
                value.object_ids.len()
            ),
        ),
        ObjectType::Unknown {
            type_name,
            handle,
            owner,
            raw_dxf_codes,
            raw_dwg_data,
            raw_dwg_handle_bits,
            ..
        } => (
            format!("Unknown Object {}", handle_text(*handle)),
            format!(
                "{}; owner {}; DXF codes {}; DWG bytes {}; handle bits {}",
                type_name,
                handle_text(*owner),
                raw_dxf_codes.as_ref().map(Vec::len).unwrap_or_default(),
                raw_dwg_data.as_ref().map(Vec::len).unwrap_or_default(),
                raw_dwg_handle_bits
            ),
        ),
        _ => return None,
    };
    Some(ro(label, value))
}

/// What a data object holds, in one line.
fn data_object_text(data: &document::objects::DataObjectData) -> String {
    use document::objects::DataObjectData;

    match data {
        DataObjectData::BreakPointRef => "break point reference".to_string(),
        DataObjectData::BreakData(data) => format!(
            "v{} dimension {}; reserved {}; point references {}",
            data.version,
            handle_text(data.dimension_reference),
            handle_text(data.reserved_reference),
            data.point_references.len()
        ),
        DataObjectData::CellStyleMap(data) => {
            format!("{} named cell styles", data.cells.len())
        }
        DataObjectData::AcDsRecord => "AcDs record".to_string(),
        DataObjectData::AcDsSchema => "AcDs schema".to_string(),
        DataObjectData::Dummy => "dummy helper".to_string(),
        DataObjectData::IdBuffer(data) => format!(
            "flags {}; objects [{}]",
            data.flags,
            bounded_join(
                data.object_ids.iter().map(|handle| handle_text(*handle)),
                128
            )
        ),
        DataObjectData::Index(data) => format!(
            "updated Julian {} @ {} ms",
            data.last_updated_julian_day, data.last_updated_milliseconds
        ),
        DataObjectData::LayerIndex(data) => format!(
            "updated Julian {} @ {} ms; entries [{}]",
            data.last_updated_julian_day,
            data.last_updated_milliseconds,
            bounded_join(
                data.entries.iter().map(|entry| format!(
                    "{}: {} layers, buffer {}",
                    entry.name,
                    entry.layer_count,
                    handle_text(entry.id_buffer)
                )),
                64
            )
        ),
        DataObjectData::LongTransaction => "long transaction".to_string(),
        DataObjectData::ObjectPointer => "object pointer".to_string(),
        DataObjectData::PartialViewingFilter(_) => {
            "partial viewing filter".to_string()
        }
        DataObjectData::TableGeometry(data) => format!(
            "{} rows × {} columns; {} cell geometry records; {} primitives",
            data.rows,
            data.columns,
            data.cells.len(),
            data.cells.iter().map(|cell| cell.geometry.len()).sum::<usize>()
        ),
    }
}

/// Drawing-level standard object data prepared on the file-open worker.
fn build_document_sections(document: &Document) -> Vec<PropSection> {
    let mut sections = vec![PropSection {
        title: "Drawing".to_string(),
        props: vec![
            ro("Version", format!("{:?}", document.version)),
            ro("Entities", document.entity_count().to_string()),
            ro("Objects", document.objects.len().to_string()),
            ro("Layers", document.layers.len().to_string()),
            ro("Blocks", document.block_records.len().to_string()),
        ],
    }];

    let mut objects = document.objects.iter().collect::<Vec<_>>();
    objects.sort_by_key(|(handle, _)| handle.value());
    for (_, object) in objects {
        match object {
            ObjectType::GeoData(value) => sections.push(geo_data_section(value)),
            ObjectType::RasterVariables(value) => {
                sections.push(PropSection {
                    title: "Raster Settings".to_string(),
                    props: vec![
                        ro("Version", value.class_version.to_string()),
                        ro("Display Frame", value.display_image_frame.to_string()),
                        ro("Quality", value.image_quality.to_string()),
                        ro("Units", value.units.to_string()),
                    ],
                });
            }
            ObjectType::WipeoutVariables(value) => {
                sections.push(PropSection {
                    title: "Wipeout Settings".to_string(),
                    props: vec![ro("Display Frame", value.display_frame.to_string())],
                });
            }
            ObjectType::ClassObject(value) => sections.extend(class_object_section(&value.data)),
            _ => {}
        }
    }

    sections.extend(dgn_line_styles_section(document));
    sections.extend(auxiliary_objects_section(document));
    limit_repeated_sections(&mut sections);
    sections
}

/// The DGN line styles the drawing holds.
fn dgn_line_styles_section(document: &Document) -> Option<PropSection> {
    if document.dgn_ls_definitions.is_empty() {
        return None;
    }
    let mut definitions = document.dgn_ls_definitions.values().collect::<Vec<_>>();
    definitions.sort_by_key(|definition| definition.handle.value());
    let omitted = definitions.len().saturating_sub(128);
    let mut props = definitions
        .into_iter()
        .take(128)
        .map(|definition| {
            ro(
                definition.name.clone(),
                format!(
                    "handle {}; root {}; components {}",
                    handle_text(definition.handle),
                    handle_text(definition.root_component),
                    document.dgn_ls_components.len()
                ),
            )
        })
        .collect::<Vec<_>>();
    if omitted != 0 {
        props.push(ro("More Definitions", format!("{omitted} omitted")));
    }
    Some(PropSection {
        title: "DGN Line Styles".to_string(),
        props,
    })
}

/// The standard objects that have no group of their own, one row each.
fn auxiliary_objects_section(document: &Document) -> Option<PropSection> {
    let mut auxiliary = document
        .objects
        .values()
        .filter_map(auxiliary_object_property)
        .collect::<Vec<_>>();
    auxiliary.sort_by(|left, right| left.label.cmp(&right.label));
    let auxiliary_omitted = auxiliary.len().saturating_sub(256);
    auxiliary.truncate(256);
    if auxiliary_omitted != 0 {
        auxiliary.push(ro(
            "More Standard Objects",
            format!("{auxiliary_omitted} omitted"),
        ));
    }
    if auxiliary.is_empty() {
        return None;
    }
    Some(PropSection {
        title: "Standard Object Data".to_string(),
        props: auxiliary,
    })
}

/// Keep the first four groups of each title and count the others.
fn limit_repeated_sections(sections: &mut Vec<PropSection>) {
    let mut per_title = rustc_hash::FxHashMap::default();
    let mut omitted = rustc_hash::FxHashMap::default();
    sections.retain(|section| {
        if section.title == "Drawing" {
            return true;
        }
        let shown = per_title.entry(section.title.clone()).or_insert(0usize);
        if *shown < 4 {
            *shown += 1;
            true
        } else {
            *omitted.entry(section.title.clone()).or_insert(0usize) += 1;
            false
        }
    });
    if !omitted.is_empty() {
        let mut entries = omitted.into_iter().collect::<Vec<_>>();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        sections.push(PropSection {
            title: "Additional Standard Objects".to_string(),
            props: entries
                .into_iter()
                .map(|(name, count)| ro(name, format!("{count} more records")))
                .collect(),
        });
    }
}
