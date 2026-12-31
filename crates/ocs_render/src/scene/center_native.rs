//! Centre marks and centre lines as the drawing file stores them: an
//! anonymous block reference whose lines are driven by an associative action
//! (an AcDbCenterMarkActionBody or AcDbCenterLineActionBody body, a geometry
//! dependency on each source edge, an edge parameter caching that edge and a
//! read/write dependency on the block reference).
//!
//! The scene edits a centre object as one carrier LINE holding its
//! association in xdata. [`export`] turns every carrier of a document about to
//! be saved into the stored form; [`import`] turns the stored form of an
//! opened drawing back into carriers, so objects made by other applications
//! are edited, follow their sources and keep their properties alike.

use document::entities::{CenterLineAssociation, CenterLineSource, CenterLineSourceKind, CenterMarkAssociation, CenterMarkSource, EntityType, Insert, Line};
use document::objects::{AssocAction, AssocActionBody, AssocActionDependency, AssocActionParam, AssocCurveValue, AssocDependency, AssocEdgeActionParam, AssocEvalValue, AssocGeomDependency, AssocPersistentSubentId, AssocSingleDependencyActionParam, AssocSmartCenterActionBody, AssocSubcurveKind, AssocValueParam, AssociativeData};
use document::types::Vector3;
use document::{Document, Handle};
use glam::DVec3;

use crate::scene::assoc_array::{
    append_network_action, associative, block_network, next_anonymous_name,
};
pub use crate::entities::center_native::{MARK_BODY, UNSET, dvec, text, tuple, variant, vector};

const LINE_BODY: &str = "AcDbCenterLineActionBody";

/// Class records of the stored form, with the values the reference product
/// writes: (DXF name, class name, application, proxy flags, DWG version,
/// maintenance version).
const CLASSES: &[(&str, &str, &str, u16, i32, i32)] = &[
    (
        "ACDBASSOCNETWORK",
        "AcDbAssocNetwork",
        "ObjectDBX Classes",
        1025,
        27,
        45,
    ),
    (
        "ACDBASSOCACTION",
        "AcDbAssocAction",
        "ObjectDBX Classes",
        1025,
        27,
        45,
    ),
    (MARK_BODY, MARK_BODY, "AcDbSmartCenter", 1153, 33, 377),
    (LINE_BODY, LINE_BODY, "AcDbSmartCenter", 1153, 33, 377),
    (
        "ACDBASSOCEDGEACTIONPARAM",
        "AcDbAssocEdgeActionParam",
        "ObjectDBX Classes",
        1025,
        27,
        50,
    ),
    (
        "ACDBASSOCGEOMDEPENDENCY",
        "AcDbAssocGeomDependency",
        "ObjectDBX Classes",
        1025,
        27,
        50,
    ),
    (
        "ACDBASSOCDEPENDENCY",
        "AcDbAssocDependency",
        "ObjectDBX Classes",
        1025,
        27,
        50,
    ),
];

fn register_classes(document: &mut Document) {
    for &(dxf_name, cpp_class_name, application, proxy, dwg_version, maintenance_version) in CLASSES
    {
        if document.classes.get_by_name(dxf_name).is_some() {
            continue;
        }
        document.classes.add_or_update(document::classes::DxfClass {
            dxf_name: dxf_name.to_string(),
            cpp_class_name: cpp_class_name.to_string(),
            application_name: application.to_string(),
            proxy_flags: document::classes::ProxyFlags(proxy),
            instance_count: 0,
            was_zombie: false,
            is_an_entity: false,
            class_number: 0,
            item_class_id: 0x1F3,
            dwg_version,
            maintenance_version,
            unknown1: 0,
            unknown2: 0,
        });
    }
}

fn real(name: &str, value: f64) -> AssocValueParam {
    variant(name, vec![(40, AssocEvalValue::Real(value))])
}

/// A centre mark's cross size or gap as the reference stores it: a factor
/// of the diameter (`0.1x`) or a length.
fn measure_expression(value: f64, relative: bool, diameter: f64) -> String {
    if relative && diameter > 1.0e-12 {
        let factor = value / diameter;
        let rounded = (factor * 1.0e8).round() / 1.0e8;
        format!("{rounded}x")
    } else {
        let rounded = (value * 1.0e8).round() / 1.0e8;
        format!("{rounded}")
    }
}

/// The line work of one stored centre object, in block coordinates, with a
/// flag per line: `true` for the extension (patterned) lines.
struct Picture {
    insert_point: DVec3,
    rotation: f64,
    normal: DVec3,
    lines: Vec<([DVec3; 2], bool, bool)>,
}

/// Mark directions in the order the stored form keeps them: left, right,
/// bottom, top, as indexes into the carrier's `[+x, -x, +y, -y]`.
const STORED_DIRECTIONS: [usize; 4] = [1, 0, 3, 2];

fn mark_picture(association: &CenterMarkAssociation) -> Picture {
    let center = dvec(association.center);
    let x = dvec(association.plane_x).normalize_or(DVec3::X);
    let y = dvec(association.plane_y).normalize_or(DVec3::Y);
    let normal = x.cross(y).normalize_or(DVec3::Z);
    let (ocs_x, _) = crate::entities::transform::ocs_axes(tuple(normal));
    let ocs_x = DVec3::new(ocs_x.0, ocs_x.1, ocs_x.2);
    let rotation = normal.cross(ocs_x).dot(x).atan2(ocs_x.dot(x));
    let half = (association.cross_size * 0.5).max(0.0);
    let start = half + association.cross_gap.max(0.0);
    let local = [-DVec3::X, DVec3::X, -DVec3::Y, DVec3::Y];
    let mut lines = vec![
        (
            [DVec3::new(-half, 0.0, 0.0), DVec3::new(half, 0.0, 0.0)],
            false,
            true,
        ),
        (
            [DVec3::new(0.0, -half, 0.0), DVec3::new(0.0, half, 0.0)],
            false,
            true,
        ),
    ];
    for (slot, index) in STORED_DIRECTIONS.into_iter().enumerate() {
        let end = (association.radius
            + association.extension_length
            + association.length_adjustments[index]
            + association.overshoots[index])
            .max(start);
        let direction = local[slot];
        let near = direction * start;
        let far = direction * end;
        // The negative sides run from the far end in, as stored.
        let line = if slot % 2 == 0 {
            [far, near]
        } else {
            [near, far]
        };
        lines.push((line, true, association.show_extensions));
    }
    Picture {
        insert_point: center,
        rotation,
        normal,
        lines,
    }
}

fn line_picture(line: &Line) -> Picture {
    let start = dvec(line.start);
    let end = dvec(line.end);
    let middle = (start + end) * 0.5;
    Picture {
        insert_point: middle,
        rotation: 0.0,
        normal: DVec3::Z,
        lines: vec![([start - middle, end - middle], true, true)],
    }
}

/// The source edge a stored dependency reads, as the reference identifies it.
fn subent(source_kind_segment: Option<(usize, usize)>) -> AssocPersistentSubentId {
    match source_kind_segment {
        Some((index, vertices)) => AssocPersistentSubentId {
            class_name: "AcDbAssocEdgePersSubentId".to_string(),
            class_code: 3,
            values: vec![
                0,
                index as i32 + 1,
                ((index + 1) % vertices.max(1)) as i32 + 1,
            ],
            ..Default::default()
        },
        None => AssocPersistentSubentId {
            class_name: "AcDbAssocSingleEdgePersSubentId".to_string(),
            class_code: 1,
            ..Default::default()
        },
    }
}

fn vertex_count(document: &Document, handle: Handle) -> usize {
    match document.get_entity(handle) {
        Some(EntityType::LwPolyline(polyline)) => polyline.vertices.len(),
        Some(EntityType::Polyline2D(polyline)) => polyline.vertices.len(),
        _ => 0,
    }
}

/// The cached edge of a centre mark source: centre, normal, reference axis,
/// radius and the arc's angles.
fn arc_curve(
    document: &Document,
    source: &CenterMarkSource,
    center: DVec3,
    radius: f64,
) -> Vec<AssocCurveValue> {
    let (normal, start, end) = match document.get_entity(source.handle) {
        Some(EntityType::Arc(arc)) => (dvec(arc.normal), arc.start_angle, arc.end_angle),
        Some(EntityType::Circle(circle)) => (dvec(circle.normal), 0.0, std::f64::consts::TAU),
        Some(EntityType::LwPolyline(polyline)) => {
            (dvec(polyline.normal), 0.0, std::f64::consts::TAU)
        }
        Some(EntityType::Polyline2D(polyline)) => {
            (dvec(polyline.normal), 0.0, std::f64::consts::TAU)
        }
        _ => (DVec3::Z, 0.0, std::f64::consts::TAU),
    };
    let (x, _) = crate::entities::transform::ocs_axes(tuple(normal));
    vec![
        AssocCurveValue::Point(vector(center)),
        AssocCurveValue::Point(vector(normal)),
        AssocCurveValue::Point(Vector3::new(x.0, x.1, x.2)),
        AssocCurveValue::Real(radius),
        AssocCurveValue::Real(start),
        AssocCurveValue::Real(end),
        AssocCurveValue::Real(0.0),
    ]
}

/// Where the source line's start lies on the centre line's own direction:
/// 1 on its start side. A polyline segment counts the other way round, as
/// the reference writes it.
fn direction_ending(document: &Document, source: &CenterLineSource, axis: DVec3) -> i32 {
    let Some((start, end)) = crate::entities::centerline::source_segment(document, source) else {
        return 0;
    };
    let forward = (end - start).dot(axis) > 0.0;
    let polyline = !matches!(source.kind, CenterLineSourceKind::Line);
    i32::from(forward != polyline)
}

struct Source {
    handle: Handle,
    segment: Option<(usize, usize)>,
    curve: (i32, AssocSubcurveKind, Vec<AssocCurveValue>),
}

/// Turn every carrier of `document` (a copy about to be saved) into the
/// stored form.
pub fn export(document: &mut Document) {
    let carriers: Vec<Handle> = document
        .entities()
        .filter_map(|entity| {
            let EntityType::Line(line) = entity else {
                return None;
            };
            let data = &line.common.extended_data;
            (CenterMarkAssociation::read(data).is_some()
                || CenterLineAssociation::read(data).is_some())
            .then_some(line.common.handle)
        })
        .collect();
    if carriers.is_empty() {
        return;
    }
    register_classes(document);
    for handle in carriers {
        export_one(document, handle);
    }
}

/// The edges a centre object is drawn from, with the curve each one has now.
/// None when the carrier has no association.
fn center_sources(
    document: &Document,
    mark: Option<&CenterMarkAssociation>,
    center_line: Option<&CenterLineAssociation>,
) -> Option<Vec<Source>> {
    Some(match (mark, center_line) {
        (Some(association), _) => vec![Source {
            handle: association.source.handle,
            segment: (association.source.segment_index >= 0).then(|| {
                (
                    association.source.segment_index as usize,
                    vertex_count(document, association.source.handle),
                )
            }),
            curve: (
                11,
                AssocSubcurveKind::Arc,
                arc_curve(
                    document,
                    &association.source,
                    dvec(association.center),
                    association.radius,
                ),
            ),
        }],
        (None, Some(association)) => [&association.first, &association.second]
            .into_iter()
            .map(|source| {
                let (start, end) = crate::entities::centerline::source_segment(document, source)
                    .unwrap_or((dvec(source.pick_point), dvec(source.pick_point)));
                Source {
                    handle: source.handle,
                    segment: (source.segment_index >= 0).then(|| {
                        (
                            source.segment_index as usize,
                            vertex_count(document, source.handle),
                        )
                    }),
                    curve: (
                        23,
                        AssocSubcurveKind::LineSegment3d,
                        vec![
                            AssocCurveValue::Point(vector(start)),
                            AssocCurveValue::Point(vector(end - start)),
                        ],
                    ),
                }
            })
            .collect(),
        _ => return None,
    })
}

/// Define the anonymous block that draws the centre object `handle`. Returns
/// its name.
fn define_picture_block(
    document: &mut Document,
    handle: Handle,
    line: &Line,
    picture: &Picture,
) -> Option<String> {
    let name = next_anonymous_name(document);
    let mut record = document::tables::BlockRecord::new(&name);
    record.flags.anonymous = true;
    record.explodable = true;
    let record_handle = document.allocate_handle();
    let block_handle = document.allocate_handle();
    record.handle = record_handle;
    record.block_entity_handle = block_handle;
    record.insert_handles = vec![handle];
    if document.block_records.add(record).is_err() {
        return None;
    }
    let mut block = document::entities::Block::new(&name, Vector3::ZERO);
    block.common.handle = block_handle;
    block.common.owner_handle = record_handle;
    block.common.layer = line.common.layer.clone();
    let _ = document.add_entity(EntityType::Block(Box::new(block)));
    for (points, patterned, visible) in &picture.lines {
        let mut part = Line::from_points(vector(points[0]), vector(points[1]));
        part.common.owner_handle = record_handle;
        part.common.layer = line.common.layer.clone();
        part.common.color = document::types::Color::ByBlock;
        part.common.transparency = document::types::Transparency::ByBlock;
        part.common.linetype_scale = line.common.linetype_scale;
        part.common.line_weight = line.common.line_weight;
        part.common.linetype = if *patterned {
            line.common.linetype.clone()
        } else {
            "Continuous".to_string()
        };
        part.common.invisible = !visible;
        let _ = document.add_entity(EntityType::Line(part));
    }
    // The terminator is allocated after the picture so handle order matches
    // record order inside the definition.
    let end_handle = document.allocate_handle();
    let mut block_end = document::entities::BlockEnd::new();
    block_end.common.handle = end_handle;
    block_end.common.owner_handle = record_handle;
    block_end.common.layer = line.common.layer.clone();
    let _ = document.add_entity(EntityType::BlockEnd(block_end));
    if let Some(record) = document.block_records.get_mut(&name) {
        record.block_end_handle = end_handle;
    }
    Some(name)
}

/// One dependency per source edge, each noted on the object it watches.
fn add_geometry_dependencies(
    document: &mut Document,
    action: Handle,
    sources: &[Source],
    geometry: &[Handle],
) {
    for (index, dependency) in geometry.iter().enumerate() {
        let source = &sources[index];
        // Dependencies on the same object are chained to each other.
        let previous = if index > 0 && sources[index - 1].handle == source.handle {
            geometry[index - 1]
        } else {
            Handle::NULL
        };
        let next = if index + 1 < sources.len() && sources[index + 1].handle == source.handle {
            geometry[index + 1]
        } else {
            Handle::NULL
        };
        document.objects.insert(
            *dependency,
            associative(
                *dependency,
                action,
                "ACDBASSOCGEOMDEPENDENCY",
                "AcDbAssocGeomDependency",
                AssociativeData::GeomDependency(Box::new(AssocGeomDependency {
                    dependency: AssocDependency {
                        class_version: 2,
                        is_read_dependency: true,
                        is_attached_to_object: true,
                        is_delegating_to_owning_action: true,
                        dependent_on: source.handle,
                        read_dependency: previous,
                        node: next,
                        dependency_body_id: index as i32 + 1,
                        ..Default::default()
                    },
                    enabled: true,
                    persistent_subent: subent(source.segment),
                    ..Default::default()
                })),
            ),
        );
        if let Some(entity) = document.get_entity_mut(source.handle) {
            entity.common_mut().reactors.push(*dependency);
        }
    }
}

/// One parameter per source edge, keeping its curve while the centre object
/// is associated.
fn add_edge_params(
    document: &mut Document,
    action: Handle,
    sources: &[Source],
    edges: &[Handle],
    geometry: &[Handle],
    associated: bool,
) {
    for (index, edge) in edges.iter().enumerate() {
        let (action_type, subcurve_kind, curve) = if associated {
            sources[index].curve.clone()
        } else {
            (0, AssocSubcurveKind::None, Vec::new())
        };
        document.objects.insert(
            *edge,
            associative(
                *edge,
                action,
                "ACDBASSOCEDGEACTIONPARAM",
                "AcDbAssocEdgeActionParam",
                AssociativeData::EdgeActionParam(AssocEdgeActionParam {
                    single_dependency: AssocSingleDependencyActionParam {
                        action_param: AssocActionParam {
                            is_r2013: 1,
                            version: 0,
                            name: "InputEdge".to_string(),
                        },
                        dependency: geometry.get(index).copied().unwrap_or(Handle::NULL),
                        ..Default::default()
                    },
                    has_action: associated,
                    action_type,
                    subcurve_kind,
                    curve,
                    ..Default::default()
                }),
            ),
        );
    }
}

/// The action values only a centre mark has.
fn mark_values(association: &CenterMarkAssociation, insert_dependency: Handle) -> Vec<AssocValueParam> {
    let mut values = Vec::new();
    for (name, index) in [
        ("HorizontalStartExtension", 1),
        ("HorizontalEndExtension", 0),
        ("VerticalStartExtension", 3),
        ("VerticalEndExtension", 2),
    ] {
        let adjustment = association.length_adjustments[index];
        values.push(real(
            name,
            if adjustment.abs() <= 1.0e-12 {
                UNSET
            } else {
                association.radius + adjustment
            },
        ));
    }
    for (name, index) in [
        ("HorizontalStartOvershoot", 1),
        ("HorizontalEndOvershoot", 0),
        ("VerticalStartOvershoot", 3),
        ("VerticalEndOvershoot", 2),
    ] {
        values.push(real(
            name,
            association.extension_length + association.overshoots[index],
        ));
    }
    let diameter = association.radius * 2.0;
    values.push(text(
        "CrossHairLengthExpression",
        &measure_expression(
            association.cross_size,
            association.cross_size_relative,
            diameter,
        ),
    ));
    values.push(text(
        "CrossHairGapExpression",
        &measure_expression(
            association.cross_gap,
            association.cross_gap_relative,
            diameter,
        ),
    ));
    values.push(variant(
        "CenterDepId",
        vec![(330, AssocEvalValue::Handle(insert_dependency))],
    ));
    values.push(real("CachedCircleRadius", association.radius));
    values
}

/// The action values only a centre line has.
fn line_values(
    document: &Document,
    line: &Line,
    association: &CenterLineAssociation,
    insert_dependency: Handle,
) -> Vec<AssocValueParam> {
    let start = dvec(line.start);
    let end = dvec(line.end);
    let axis = (end - start).normalize_or(DVec3::X);
    let length = (end - start).length()
        - association.start_extension
        - association.end_extension
        - association.start_length_adjustment
        - association.end_length_adjustment;
    let ext_length = |adjustment: f64| {
        if adjustment.abs() <= 1.0e-12 {
            UNSET
        } else {
            length * 0.5 + adjustment
        }
    };
    vec![
        real(
            "StartExtLength",
            ext_length(association.start_length_adjustment),
        ),
        real(
            "EndExtLength",
            ext_length(association.end_length_adjustment),
        ),
        real("StartOvershoot", association.start_extension),
        real("EndOvershoot", association.end_extension),
        variant(
            "EdgeRefDirectionEnding",
            vec![
                (
                    90,
                    AssocEvalValue::Long(direction_ending(
                        document,
                        &association.first,
                        axis,
                    )),
                ),
                (
                    90,
                    AssocEvalValue::Long(direction_ending(
                        document,
                        &association.second,
                        axis,
                    )),
                ),
            ],
        ),
        variant(
            "CenterDepId",
            vec![(330, AssocEvalValue::Handle(insert_dependency))],
        ),
        real("CachedCenterLineLength", length.max(0.0)),
        real("CachedCenterLineDirectionX", axis.x),
        real("CachedCenterLineDirectionY", axis.y),
        real("CachedCenterLineDirectionZ", axis.z),
    ]
}

/// The block reference that draws a carrier's picture.
fn picture_insert(line: &Line, picture: &Picture, name: String) -> Insert {
    let insert_ocs = crate::entities::transform::wcs_point_to_ocs(
        tuple(picture.insert_point),
        tuple(picture.normal),
    );
    let mut insert = Insert::new(name, Vector3::new(insert_ocs.0, insert_ocs.1, insert_ocs.2));
    insert.rotation = picture.rotation;
    insert.normal = vector(picture.normal);
    insert.common = line.common.clone();
    insert
        .common
        .extended_data
        .remove_record(document::entities::CENTERMARK_XDATA_APPLICATION);
    insert
        .common
        .extended_data
        .remove_record(document::entities::CENTERLINE_XDATA_APPLICATION);
    insert
}

fn export_one(document: &mut Document, handle: Handle) {
    let Some(EntityType::Line(line)) = document.get_entity(handle).cloned() else {
        return;
    };
    let mark = CenterMarkAssociation::read(&line.common.extended_data);
    let center_line = CenterLineAssociation::read(&line.common.extended_data);
    let owner = line.common.owner_handle;
    let picture = match &mark {
        Some(association) => mark_picture(association),
        None => line_picture(&line),
    };
    let Some(sources) = center_sources(document, mark.as_ref(), center_line.as_ref()) else {
        return;
    };
    let associated = mark
        .as_ref()
        .map(|association| association.associated)
        .or(center_line
            .as_ref()
            .map(|association| association.associated))
        .unwrap_or(false)
        && sources
            .iter()
            .all(|source| document.get_entity(source.handle).is_some());

    // The picture block.
    let Some(name) = define_picture_block(document, handle, &line, &picture) else {
        return;
    };

    // The block reference takes the carrier's place and handle.
    let mut insert = picture_insert(&line, &picture, name);

    // The action.
    let network = block_network(document, owner);
    let action = document.allocate_handle();
    let body = document.allocate_handle();
    let geometry: Vec<Handle> = if associated {
        sources.iter().map(|_| document.allocate_handle()).collect()
    } else {
        Vec::new()
    };
    let edges: Vec<Handle> = sources.iter().map(|_| document.allocate_handle()).collect();
    let insert_dependency = document.allocate_handle();
    insert.common.reactors.push(insert_dependency);
    if let Some(entity) = document.get_entity_mut(handle) {
        *entity = EntityType::Insert(Box::new(insert));
    }
    add_geometry_dependencies(document, action, &sources, &geometry);
    add_edge_params(document, action, &sources, &edges, &geometry, associated);
    document.objects.insert(
        insert_dependency,
        associative(
            insert_dependency,
            action,
            "ACDBASSOCDEPENDENCY",
            "AcDbAssocDependency",
            AssociativeData::Dependency(AssocDependency {
                class_version: 2,
                is_read_dependency: true,
                is_write_dependency: true,
                is_attached_to_object: true,
                is_delegating_to_owning_action: true,
                dependent_on: handle,
                dependency_body_id: sources.len() as i32 + 1,
                ..Default::default()
            }),
        ),
    );
    let linetype = line.common.linetype.clone();
    let weight = f64::from(line.common.line_weight.value());
    let mut values = match (&mark, &center_line) {
        (Some(association), _) => mark_values(association, insert_dependency),
        (None, Some(association)) => line_values(document, &line, association, insert_dependency),
        _ => return,
    };
    values.push(text("SubentLineType", &linetype));
    values.push(real("SubentLineWeight", weight));
    values.push(real("SubentLinetypeScale", line.common.linetype_scale));
    values.push(real(
        "CachedAssociateStatus",
        if associated { 1.0 } else { 0.0 },
    ));
    if !associated {
        values.push(real("IsExplicitlyDeassociatived", 1.0));
    }
    let (body_name, max_index) = if mark.is_some() {
        (MARK_BODY, 2)
    } else {
        (LINE_BODY, 3)
    };
    document.objects.insert(
        body,
        associative(
            body,
            action,
            body_name,
            body_name,
            AssociativeData::SmartCenterActionBody(AssocSmartCenterActionBody {
                action_body: AssocActionBody { version: 2 },
                ..Default::default()
            }),
        ),
    );
    let action_index = append_network_action(document, network, action).unwrap_or(1);
    let mut dependencies: Vec<AssocActionDependency> = geometry
        .iter()
        .map(|dependency| AssocActionDependency {
            is_owned: true,
            dependency: *dependency,
        })
        .collect();
    dependencies.push(AssocActionDependency {
        is_owned: true,
        dependency: insert_dependency,
    });
    document.objects.insert(
        action,
        associative(
            action,
            network,
            "ACDBASSOCACTION",
            "AcDbAssocAction",
            AssociativeData::Action(AssocAction {
                class_version: 2,
                owning_network: network,
                action_body: body,
                action_index,
                max_dependency_index: max_index,
                dependencies,
                owned_parameters: edges,
                values: std::mem::take(&mut values),
                ..Default::default()
            }),
        ),
    );
}

