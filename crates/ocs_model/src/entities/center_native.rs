//! Centre marks and centre lines saved as their native objects: read back
//! into the carrier entities and associations they are edited as.

use document::entities::{
    CenterLineAssociation, CenterLineSource, CenterLineSourceKind, CenterMarkAssociation,
    CenterMarkSource, CenterMarkSourceKind, EntityType, Insert, Line,
};
use document::objects::{AssocAction, AssocEvalValue, AssocEvalVariant, AssocValueParam, AssocValueParamVariable, AssociativeData, ObjectType};
use document::types::Vector3;
use document::{Document, Handle};
use glam::DVec3;

pub const MARK_BODY: &str = "AcDbCenterMarkActionBody";

/// "Not set" for the extension-length parameters: the extension line starts
/// where the source geometry ends.
pub const UNSET: f64 = 1.0e60;

pub fn dvec(point: Vector3) -> DVec3 {
    DVec3::new(point.x, point.y, point.z)
}

pub fn vector(point: DVec3) -> Vector3 {
    Vector3::new(point.x, point.y, point.z)
}

pub fn tuple(point: DVec3) -> (f64, f64, f64) {
    (point.x, point.y, point.z)
}

pub fn text(name: &str, value: &str) -> AssocValueParam {
    variant(name, vec![(1, AssocEvalValue::Text(value.to_string()))])
}

pub fn variant(name: &str, values: Vec<(i16, AssocEvalValue)>) -> AssocValueParam {
    AssocValueParam {
        name: name.to_string(),
        variables: values
            .into_iter()
            .map(|(code, value)| AssocValueParamVariable {
                value: AssocEvalVariant { code, value },
                handle: Handle::NULL,
            })
            .collect(),
        ..Default::default()
    }
}

pub fn param<'a>(values: &'a [AssocValueParam], name: &str) -> Option<&'a AssocEvalValue> {
    values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case(name))
        .and_then(|value| value.variables.first())
        .map(|variable| &variable.value.value)
}

pub fn param_real(values: &[AssocValueParam], name: &str) -> Option<f64> {
    match param(values, name)? {
        AssocEvalValue::Real(value) => Some(*value),
        AssocEvalValue::Long(value) => Some(f64::from(*value)),
        AssocEvalValue::Short(value) => Some(f64::from(*value)),
        AssocEvalValue::Text(value) => value.trim().parse().ok(),
        _ => None,
    }
}

pub fn param_text(values: &[AssocValueParam], name: &str) -> Option<String> {
    match param(values, name)? {
        AssocEvalValue::Text(value) => Some(value.clone()),
        AssocEvalValue::Real(value) => Some(value.to_string()),
        _ => None,
    }
}

/// One stored centre object found in an opened drawing.
pub struct Stored {
    insert: Handle,
    action: Handle,
    mark: bool,
}

pub fn stored_objects(document: &Document) -> Vec<Stored> {
    let mut found = Vec::new();
    for entity in document.entities() {
        let EntityType::Insert(insert) = entity else {
            continue;
        };
        for reactor in &insert.common.reactors {
            let Some(ObjectType::Associative(dependency)) = document.objects.get(reactor) else {
                continue;
            };
            if !matches!(dependency.data, AssociativeData::Dependency(_)) {
                continue;
            }
            let Some(ObjectType::Associative(action)) = document.objects.get(&dependency.owner)
            else {
                continue;
            };
            let AssociativeData::Action(data) = &action.data else {
                continue;
            };
            let Some(ObjectType::Associative(body)) = document.objects.get(&data.action_body)
            else {
                continue;
            };
            if !matches!(body.data, AssociativeData::SmartCenterActionBody(_)) {
                continue;
            }
            found.push(Stored {
                insert: insert.common.handle,
                action: dependency.owner,
                mark: body.dxf_name.eq_ignore_ascii_case(MARK_BODY)
                    || body.cpp_class_name.eq_ignore_ascii_case(MARK_BODY),
            });
            break;
        }
    }
    found
}

/// The source of each geometry dependency of `action`, in dependency order,
/// with the segment its persistent id names on a polyline.
pub fn action_sources(document: &Document, action: &AssocAction) -> Vec<(Handle, i32)> {
    let mut sources: Vec<(i32, Handle, i32)> = action
        .dependencies
        .iter()
        .filter_map(|link| match document.objects.get(&link.dependency) {
            Some(ObjectType::Associative(object)) => match &object.data {
                AssociativeData::GeomDependency(geometry) => {
                    let segment = if geometry.persistent_subent.class_code == 3
                        || geometry
                            .persistent_subent
                            .resolved_class_name()
                            .eq_ignore_ascii_case("AcDbAssocEdgePersSubentId")
                    {
                        geometry
                            .persistent_subent
                            .values
                            .get(1)
                            .map_or(-1, |vertex| vertex - 1)
                    } else {
                        -1
                    };
                    Some((
                        geometry.dependency.dependency_body_id,
                        geometry.dependency.dependent_on,
                        segment,
                    ))
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    sources.sort_by_key(|(id, ..)| *id);
    sources
        .into_iter()
        .map(|(_, handle, segment)| (handle, segment))
        .collect()
}

/// World placement of a block reference: insertion point and the block's x
/// and y axes (scaled).
pub fn insert_frame(insert: &Insert) -> (DVec3, DVec3, DVec3) {
    let normal = dvec(insert.normal).normalize_or(DVec3::Z);
    let origin = crate::entities::transform::ocs_point_to_wcs(
        (
            insert.insert_point.x,
            insert.insert_point.y,
            insert.insert_point.z,
        ),
        tuple(normal),
    );
    let (ocs_x, ocs_y) = crate::entities::transform::ocs_axes(tuple(normal));
    let ocs_x = DVec3::new(ocs_x.0, ocs_x.1, ocs_x.2);
    let ocs_y = DVec3::new(ocs_y.0, ocs_y.1, ocs_y.2);
    let (sin, cos) = insert.rotation.sin_cos();
    let x = ocs_x * cos + ocs_y * sin;
    let y = ocs_y * cos - ocs_x * sin;
    (
        DVec3::new(origin.0, origin.1, origin.2),
        x * insert.x_scale(),
        y * insert.y_scale(),
    )
}

/// The block's lines of a block reference, in world coordinates, with their
/// invisibility.
pub fn block_lines(document: &Document, insert: &Insert) -> Vec<([DVec3; 2], bool)> {
    let Some(record) = document.block_records.get(&insert.block_name) else {
        return Vec::new();
    };
    let (origin, x, y) = insert_frame(insert);
    let z = x.cross(y).normalize_or(DVec3::Z) * insert.z_scale();
    record
        .entity_handles
        .iter()
        .filter_map(|handle| match document.get_entity(*handle) {
            Some(EntityType::Line(line)) => {
                let place = |point: Vector3| origin + x * point.x + y * point.y + z * point.z;
                Some(([place(line.start), place(line.end)], line.common.invisible))
            }
            _ => None,
        })
        .collect()
}

pub fn mark_source_kind(entity: Option<&EntityType>) -> Option<CenterMarkSourceKind> {
    match entity? {
        EntityType::Circle(_) => Some(CenterMarkSourceKind::Circle),
        EntityType::Arc(_) => Some(CenterMarkSourceKind::Arc),
        EntityType::LwPolyline(_) => Some(CenterMarkSourceKind::LwPolylineArcSegment),
        EntityType::Polyline2D(_) => Some(CenterMarkSourceKind::Polyline2DArcSegment),
        _ => None,
    }
}

pub fn line_source_kind(entity: Option<&EntityType>) -> Option<CenterLineSourceKind> {
    match entity? {
        EntityType::Line(_) => Some(CenterLineSourceKind::Line),
        EntityType::LwPolyline(_) => Some(CenterLineSourceKind::LwPolylineSegment),
        EntityType::Polyline2D(_) => Some(CenterLineSourceKind::Polyline2DSegment),
        _ => None,
    }
}

/// Parse a stored cross size or gap: the length and whether it is a factor
/// of the diameter.
pub fn parse_measure(expression: Option<String>, diameter: f64, fallback: f64) -> (f64, bool) {
    let Some(expression) = expression else {
        return (diameter * fallback, true);
    };
    let text = expression.trim();
    if let Some(factor) = text
        .strip_suffix(['x', 'X'])
        .and_then(|value| value.trim().parse::<f64>().ok())
    {
        return (diameter * factor.max(0.0), true);
    }
    match text.parse::<f64>() {
        Ok(value) => (value.max(0.0), false),
        Err(_) => (diameter * fallback, true),
    }
}

/// Turn every stored centre object of an opened drawing into a carrier.
pub fn import(document: &mut Document) {
    let stored = stored_objects(document);
    for object in stored {
        import_one(document, object);
    }
}

pub fn import_one(document: &mut Document, stored: Stored) {
    let Some(EntityType::Insert(insert)) = document.get_entity(stored.insert).cloned() else {
        return;
    };
    let Some(ObjectType::Associative(object)) = document.objects.get(&stored.action) else {
        return;
    };
    let AssociativeData::Action(action) = &object.data else {
        return;
    };
    let action = action.clone();
    let values = &action.values;
    let sources = action_sources(document, &action);
    let associated = !sources.is_empty()
        && param_real(values, "CachedAssociateStatus").unwrap_or(1.0) > 0.5
        && sources
            .iter()
            .all(|(handle, _)| document.get_entity(*handle).is_some());
    let lines = block_lines(document, &insert);
    let (origin, x, y) = insert_frame(&insert);
    let scale = x.length().max(1.0e-12);
    let x_axis = x.normalize_or(DVec3::X);
    let y_axis = y.normalize_or(DVec3::Y);

    let mut carrier = if stored.mark {
        mark_carrier(document, values, &sources, &lines, BlockFrame { origin, x_axis, y_axis, scale }, associated)
    } else {
        let Some(line) = centerline_carrier(document, values, &sources, &lines, scale, associated) else {
            return;
        };
        line
    };

    // The carrier takes the block reference's place, handle and appearance.
    let extended_data = std::mem::take(&mut carrier.common.extended_data);
    carrier.common = insert.common.clone();
    let action_dependencies: Vec<Handle> = action
        .dependencies
        .iter()
        .map(|link| link.dependency)
        .collect();
    carrier
        .common
        .reactors
        .retain(|reactor| !action_dependencies.contains(reactor));
    for record in extended_data.records() {
        carrier.common.extended_data.upsert_record(record.clone());
    }
    if let Some(entity) = document.get_entity_mut(stored.insert) {
        *entity = EntityType::Line(carrier);
    }
    for application in [
        document::entities::CENTERMARK_XDATA_APPLICATION,
        document::entities::CENTERLINE_XDATA_APPLICATION,
    ] {
        if !document.app_ids.contains(application) {
            let mut app = document::tables::AppId::new(application);
            app.handle = document.allocate_handle();
            let _ = document.app_ids.add(app);
        }
    }

    remove_stored_form(document, &action, stored.action, &sources, &action_dependencies, &insert.block_name);
}

/// Take the stored form away: the action's objects, the source reactors, the
/// network's entry and the picture block.
fn remove_stored_form(
    document: &mut Document,
    action: &AssocAction,
    stored: Handle,
    sources: &[(Handle, i32)],
    action_dependencies: &[Handle],
    block_name: &str,
) {
    for (source, _) in sources {
        if let Some(entity) = document.get_entity_mut(*source) {
            entity
                .common_mut()
                .reactors
                .retain(|reactor| !action_dependencies.contains(reactor));
        }
    }
    for handle in action
        .dependencies
        .iter()
        .map(|link| link.dependency)
        .chain(action.owned_parameters.iter().copied())
        .chain([action.action_body, stored])
    {
        document.objects.remove(&handle);
    }
    if let Some(ObjectType::Associative(network)) = document.objects.get_mut(&action.owning_network)
    {
        if let AssociativeData::Network(network) = &mut network.data {
            network
                .actions
                .retain(|link| link.dependency != stored);
        }
    }
    if let Some(record) = document.block_records.get(block_name).cloned() {
        let still_used = document.entities().any(|entity| {
            matches!(entity, EntityType::Insert(other) if other.block_name == block_name)
        });
        if !still_used {
            for handle in record
                .entity_handles
                .iter()
                .copied()
                .chain([record.block_entity_handle, record.block_end_handle])
            {
                document.remove_entity(handle);
            }
            document.block_records.remove(block_name);
        }
    }
}

/// The line that carries a centre line, from the parameters its action stores;
/// `None` when its block holds no line.
fn centerline_carrier(
    document: &Document,
    values: &[AssocValueParam],
    sources: &[(Handle, i32)],
    lines: &[([DVec3; 2], bool)],
    scale: f64,
    associated: bool,
) -> Option<Line> {
    let ([start, end], _) = lines.first().copied()?;
    let middle = (start + end) * 0.5;
    let make_source = |(handle, segment): (Handle, i32)| {
        let kind = line_source_kind(document.get_entity(handle))?;
        let mut source = CenterLineSource {
            handle,
            kind,
            segment_index: segment,
            pick_point: vector(middle),
        };
        // A point on the half of the source the centre line runs along,
        // so the same sector is bisected again.
        if let Some((a, b)) = crate::entities::centerline::source_segment(document, &source) {
            let direction = b - a;
            let t = ((middle - a).dot(direction) / direction.length_squared().max(1.0e-24))
                .clamp(0.0, 1.0);
            source.pick_point = vector(a + direction * t);
        }
        Some(source)
    };
    let first = sources.first().copied().and_then(make_source);
    let second = sources.get(1).copied().and_then(make_source);
    let fallback = |handle: Handle| CenterLineSource {
        handle,
        kind: CenterLineSourceKind::Line,
        segment_index: -1,
        pick_point: vector(middle),
    };
    let association = CenterLineAssociation {
        first: first.unwrap_or_else(|| fallback(Handle::NULL)),
        second: second.unwrap_or_else(|| fallback(Handle::NULL)),
        plane_origin: Vector3::ZERO,
        plane_x: Vector3::new(1.0, 0.0, 0.0),
        plane_y: Vector3::new(0.0, 1.0, 0.0),
        start_extension: param_real(values, "StartOvershoot").unwrap_or(0.0) * scale,
        end_extension: param_real(values, "EndOvershoot").unwrap_or(0.0) * scale,
        start_length_adjustment: 0.0,
        end_length_adjustment: 0.0,
        associated: associated && sources.len() == 2,
    };
    let mut line = Line::from_points(vector(start), vector(end));
    association.write(&mut line.common.extended_data);
    Some(line)
}

/// Where the block of a centre mark stands: its origin, the directions of its
/// axes and their length.
struct BlockFrame {
    origin: DVec3,
    x_axis: DVec3,
    y_axis: DVec3,
    scale: f64,
}

/// The line that carries a centre mark, from the parameters its action stores.
fn mark_carrier(
    document: &Document,
    values: &[AssocValueParam],
    sources: &[(Handle, i32)],
    lines: &[([DVec3; 2], bool)],
    frame: BlockFrame,
    associated: bool,
) -> Line {
    let BlockFrame { origin, x_axis, y_axis, scale } = frame;
    let radius = param_real(values, "CachedCircleRadius").unwrap_or(0.0) * scale;
    let (source_handle, segment) = sources.first().copied().unwrap_or((Handle::NULL, -1));
    let source_entity = document.get_entity(source_handle);
    let kind = mark_source_kind(source_entity).unwrap_or(CenterMarkSourceKind::Circle);
    let pick = origin + x_axis * radius;
    let diameter = radius * 2.0;
    let (cross_size, size_relative) = parse_measure(
        param_text(values, "CrossHairLengthExpression"),
        diameter,
        0.1,
    );
    let (cross_gap, gap_relative) =
        parse_measure(param_text(values, "CrossHairGapExpression"), diameter, 0.05);
    let overshoot = |name: &str| param_real(values, name).unwrap_or(0.0) * scale;
    let extension_length = overshoot("HorizontalEndOvershoot");
    let mut overshoots = [0.0; 4];
    let mut length_adjustments = [0.0; 4];
    for (slot, (extension, over)) in [
        ("HorizontalEndExtension", "HorizontalEndOvershoot"),
        ("HorizontalStartExtension", "HorizontalStartOvershoot"),
        ("VerticalEndExtension", "VerticalEndOvershoot"),
        ("VerticalStartExtension", "VerticalStartOvershoot"),
    ]
    .into_iter()
    .enumerate()
    {
        overshoots[slot] = overshoot(over) - extension_length;
        if let Some(length) = param_real(values, extension).filter(|value| *value < UNSET * 0.5)
        {
            length_adjustments[slot] = length * scale - radius;
        }
    }
    let show_extensions = lines.len() < 6 || lines[2..].iter().any(|(_, invisible)| !invisible);
    let association = CenterMarkAssociation {
        source: CenterMarkSource {
            handle: source_handle,
            kind,
            segment_index: segment,
            pick_point: vector(pick),
        },
        plane_origin: vector(origin),
        plane_x: vector(x_axis),
        plane_y: vector(y_axis),
        center: vector(origin),
        radius,
        cross_size,
        cross_gap,
        cross_size_relative: size_relative,
        cross_gap_relative: gap_relative,
        extension_length,
        length_adjustments,
        overshoots,
        show_extensions,
        associated,
    };
    let mut line = Line::from_points(vector(origin), vector(origin));
    crate::entities::centermark::update_carrier(&mut line, &association);
    line
}
