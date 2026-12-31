//! The associative actions behind the edges constraints read from loops,
//! sweeps and extrusions: written with the network and read back.

use super::*;

/// The surface an associative surface action writes.
pub(super) fn action_surface(document: &Document, action: Handle) -> Option<Handle> {
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::Action(action),
        ..
    })) = document.objects.get(&action)
    else {
        return None;
    };
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::SurfaceActionBody(body),
        ..
    })) = document.objects.get(&action.action_body)
    else {
        return None;
    };
    match document.objects.get(&body.surface_body.dependency) {
        Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::Dependency(dependency),
            ..
        })) => Some(dependency.dependent_on),
        _ => None,
    }
}

/// A value of a surface action: name, unit type, values, and whether an
/// expression may drive it.
type ActionValue = (&'static str, i32, Vec<AssocEvalVariant>, bool);

/// Associative swept surfaces made here that the drawing's network does
/// not carry yet: (surface, profile, path).
pub(super) fn pending_swept_surfaces(document: &Document) -> Vec<(Handle, Handle, Handle)> {
    use crate::scene::model::sweep_model;
    let carried: Vec<Handle> = document
        .objects
        .keys()
        .filter_map(|handle| action_surface(document, *handle))
        .collect();
    let mut pending = document
        .entities()
        .filter(|entity| {
            matches!(entity, document::EntityType::Surface(surface)
            if matches!(surface.surface_data, document::entities::SurfaceData::Swept { .. }))
        })
        .filter_map(|entity| {
            let (profile, path) = sweep_model::sweep_sources(entity)?;
            let surface = entity.common().handle;
            (!carried.contains(&surface)
                && document
                    .get_entity(profile)
                    .is_some_and(sweep_model::assoc_source_supported)
                && document
                    .get_entity(path)
                    .is_some_and(sweep_model::assoc_source_supported))
            .then_some((surface, profile, path))
        })
        .collect::<Vec<_>>();
    pending.sort_by_key(|(surface, _, _)| surface.value());
    pending
}

/// Associative extruded, revolved and lofted surfaces made here that the
/// drawing's network does not carry yet, with their sources.
pub(super) fn pending_source_surfaces(
    document: &Document,
) -> Vec<(Handle, crate::scene::model::surface_sources::SurfaceSources)> {
    use crate::scene::model::{surface_sources, sweep_model};
    let carried: Vec<Handle> = document
        .objects
        .keys()
        .filter_map(|handle| action_surface(document, *handle))
        .collect();
    let mut pending = document
        .entities()
        .filter(|entity| matches!(entity, document::EntityType::Surface(_)))
        .filter_map(|entity| {
            let sources = surface_sources::surface_sources(entity)?;
            let surface = entity.common().handle;
            (!carried.contains(&surface)
                && sources.handles().iter().all(|handle| {
                    document
                        .get_entity(*handle)
                        .is_some_and(sweep_model::assoc_source_supported)
                }))
            .then_some((surface, sources))
        })
        .collect::<Vec<_>>();
    pending.sort_by_key(|(surface, _)| surface.value());
    pending
}

/// Named-objects dictionary key of the drawing's persistent subentity manager.
pub(super) const SUBENT_MANAGER_KEY: &str = "ACAD_ASSOCPERSSUBENTMANAGER";

/// An edge action parameter reading `curve` through dependency `read`.
fn edge_action_param(
    read: Handle,
    (action_type, subcurve_kind, curve): crate::scene::model::sweep_model::AssocCurve,
) -> AssociativeData {
    use document::objects::{
        AssocActionParam, AssocEdgeActionParam, AssocSingleDependencyActionParam,
    };
    AssociativeData::EdgeActionParam(AssocEdgeActionParam {
        single_dependency: AssocSingleDependencyActionParam {
            action_param: AssocActionParam {
                is_r2013: 1,
                version: 0,
                name: String::new(),
            },
            dependency_class_version: 0,
            dependency: read,
            class_version: 0,
        },
        parameter: Handle::NULL,
        has_action: true,
        action_type,
        subcurve_kind,
        curve,
    })
}

/// The subentity manager's record of a region's edges: one entry per edge
/// id from `first_id`, in the order the region's dependencies read them,
/// each naming the edge (and, between edges, its two vertices) by the
/// region's face and edge numbers. `loops` holds each loop's edge count.
fn region_subent_entries(
    loops: &[usize],
    step: i32,
    first_id: i32,
) -> Vec<document::objects::AssocPersSubentStep> {
    use document::objects::AssocPersSubentStep;
    const BODY: i32 = 1_000_000_000;
    const FACE: i32 = 1001;
    let mut entries = Vec::new();
    let mut offset = 0usize;
    for &count in loops {
        let edge = |index: usize| 51001 + 100_000 * (offset + index % count) as i32;
        let vertex = |a: i32, b: i32| {
            [
                1, 3, 1, BODY, FACE, 1, BODY, a, 1, BODY, b, 0, 0, 0, 900, 0, 900, 0,
            ]
        };
        for read in 0..count {
            let id = first_id + (offset + read) as i32;
            let (ids, integers) = if count == 1 {
                let mut data = vec![0, 0, 1, BODY, edge(0), 0, 0, 1, 1, BODY, FACE];
                data.resize(24, 0);
                (vec![id, step, step, 0, 0], data)
            } else {
                // The dependencies start at the loop's second edge.
                let index = read + 1;
                let mut data = vec![
                    0,
                    0,
                    1,
                    BODY,
                    edge(index),
                    0,
                    0,
                    1,
                    1,
                    BODY,
                    FACE,
                    0,
                    0,
                    0,
                    0,
                ];
                data.extend(vertex(edge(index), edge(index + count - 1)));
                data.extend([0, 0, 0]);
                data.extend(vertex(edge(index + 1), edge(index)));
                (vec![id, step, step, 0, 2, 2, 2, 0, 2, 2, 2], data)
            };
            entries.push(AssocPersSubentStep {
                kind: 4,
                status: 0,
                ids,
                integers,
                reals: Vec::new(),
            });
        }
        offset += count;
    }
    entries
}

/// Reserve two ids for the action and the region, then one per edge.
/// Keep earlier steps, including the real values of surface trims.
pub(super) fn register_region_subents(document: &mut Document, loops: &[usize]) -> Option<Vec<i32>> {
    use document::objects::AssocPersSubentManager;
    let edges = loops
        .iter()
        .try_fold(0usize, |n, &count| n.checked_add(count))?;
    if edges == 0 || loops.contains(&0) {
        return None;
    }
    let edges = i32::try_from(edges).ok()?;
    // The highest edge number must fit in the integer record.
    (edges - 1).checked_mul(100_000)?.checked_add(51001)?;

    let root = document.header.named_objects_dict_handle;
    let existing = match document.objects.get(&root) {
        Some(ObjectType::Dictionary(dictionary)) => dictionary.get(SUBENT_MANAGER_KEY),
        _ => return None,
    };
    let handle = match existing {
        Some(handle) => handle,
        None => {
            let handle = document.allocate_handle();
            let mut object =
                AssociativeObject::new("ACDBASSOCPERSSUBENTMANAGER", "AcDbAssocPersSubentManager");
            object.handle = handle;
            object.owner = root;
            object.reactors = vec![root];
            object.data = AssociativeData::PersSubentManager(AssocPersSubentManager {
                class_version: 2,
                markers: [3, 0, 2],
                values: vec![0, 0, 0],
                ..Default::default()
            });
            document
                .objects
                .insert(handle, ObjectType::Associative(object));
            set_dictionary_entry(document, root, SUBENT_MANAGER_KEY, handle);
            handle
        }
    };
    let ObjectType::Associative(object) = document.objects.get_mut(&handle)? else {
        return None;
    };
    let AssociativeData::PersSubentManager(manager) = &mut object.data else {
        return None;
    };
    // Only extend the known closing list: count, all ids, two zeroes.
    let last = manager.last_id;
    let end = last.checked_add(2)?.checked_add(edges)?;
    let count = usize::try_from(last).ok()?;
    let list = &mut manager.values;
    if last == 0 && manager.steps.is_empty() && list.iter().all(|&id| id == 0) {
        // An unused manager can have an empty or zero-filled list.
        list.resize(1, 0);
    } else if list.len() != count + 3
        || list[0] != last
        || !list[1..1 + count].iter().copied().eq(1..=last)
        || list[1 + count..] != [0, 0]
    {
        return None;
    }
    let first = last + 3;
    manager
        .steps
        .extend(region_subent_entries(loops, last + 2, first));
    manager.last_id = end;
    list[0] = end;
    list.truncate(1 + count);
    list.extend(last + 1..=end);
    list.extend([0, 0]);
    Some((first..=end).collect())
}

/// How an action reads one source through `parameter`: one read dependency
/// on a curve; on a region one geometry dependency per edge, naming the
/// edge by its persistent subentity id and chained on the region. Adds the
/// dependencies (owned by `action`) and edge parameters to `objects` with
/// ids from `first_id`; returns (edge parameter, dependency) pairs.
pub(super) fn source_reads(
    document: &mut Document,
    action: Handle,
    parameter: Handle,
    source: Handle,
    first_id: i32,
    objects: &mut Vec<(Handle, Handle, &'static str, &'static str, AssociativeData)>,
) -> Option<Vec<(Handle, Handle)>> {
    use crate::scene::model::sweep_model;
    let entity = document.get_entity(source)?;
    let Some(loops) = sweep_model::region_edge_curves(entity) else {
        let curve = sweep_model::assoc_edge_curve(entity)?;
        let (edge, read) = (document.allocate_handle(), document.allocate_handle());
        objects.push((
            edge,
            parameter,
            "ACDBASSOCEDGEACTIONPARAM",
            "AcDbAssocEdgeActionParam",
            edge_action_param(read, curve),
        ));
        objects.push((
            read,
            action,
            "ACDBASSOCDEPENDENCY",
            "AcDbAssocDependency",
            AssociativeData::Dependency(read_dependency(source, first_id)),
        ));
        return Some(vec![(edge, read)]);
    };
    let sizes = loops.iter().map(Vec::len).collect::<Vec<_>>();
    let ids = register_region_subents(document, &sizes)?;
    // The region carries the step its edge names belong to; without it (and
    // without named edges in its modeler data) the reference cannot find
    // the edges again.
    crate::entities::dispatch::set_entity_xdata(
        document,
        source,
        "ACAD_STEPID",
        Some(vec![document::xdata::XDataValue::Integer32(
            ids.first()? - 1,
        )]),
    );
    let curves = loops.into_iter().flatten().collect::<Vec<_>>();
    let pairs = curves
        .iter()
        .map(|_| (document.allocate_handle(), document.allocate_handle()))
        .collect::<Vec<_>>();
    for (index, (curve, (edge, read))) in curves.into_iter().zip(pairs.iter().copied()).enumerate()
    {
        let mut dependency = read_dependency(source, first_id + index as i32);
        dependency.read_dependency = index
            .checked_sub(1)
            .map_or(Handle::NULL, |previous| pairs[previous].1);
        dependency.node = pairs.get(index + 1).map_or(Handle::NULL, |next| next.1);
        objects.push((
            edge,
            parameter,
            "ACDBASSOCEDGEACTIONPARAM",
            "AcDbAssocEdgeActionParam",
            edge_action_param(read, curve),
        ));
        objects.push((
            read,
            action,
            "ACDBASSOCGEOMDEPENDENCY",
            "AcDbAssocGeomDependency",
            AssociativeData::GeomDependency(Box::new(AssocGeomDependency {
                dependency,
                class_version: 0,
                enabled: true,
                persistent_subent: AssocPersistentSubentId {
                    class_name: "AcDbAssocAsmBasedEntityPersSubentId".to_string(),
                    dependent_on_compound_object: false,
                    class_code: 5,
                    values: vec![0, 2, ids[index]],
                    leading_flag: false,
                },
            })),
        ));
    }
    Some(pairs)
}

/// The objects and the reactors one new surface action adds to the drawing.
#[derive(Default)]
struct ActionObjects {
    /// Handle, owner, DXF name, class name and data of each object.
    objects: Vec<(Handle, Handle, &'static str, &'static str, AssociativeData)>,
    /// Each target with the dependency that watches it.
    reactors: Vec<(Handle, Handle)>,
}

impl ActionObjects {
    fn insert(self, allocator: &mut Allocator) {
        for (handle, owner, dxf, class, data) in self.objects {
            allocator.insert_associative_at(handle, owner, dxf, class, data);
        }
        for (target, reactor) in self.reactors {
            let document = &mut *allocator.document;
            if let Some(entity) = document.get_entity_mut(target) {
                entity.common_mut().reactors.push(reactor);
            } else if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&target)
            {
                object.reactors.push(reactor);
            }
        }
    }
}

/// The objects of a surface action body that writes through `written`.
fn surface_action_body(
    kind: document::objects::AssocSurfaceActionKind,
    written: Handle,
) -> AssociativeData {
    use document::objects::*;
    AssociativeData::SurfaceActionBody(Box::new(AssocSurfaceActionBody {
        kind,
        action_body: AssocActionBody { version: 2 },
        surface_body: AssocSurfaceBody {
            version: 0,
            dependency: written,
            is_semi_associative: false,
            marker: 1,
            is_semi_override: false,
            grip_status: 0,
        },
        ..Default::default()
    }))
}

/// A path parameter that reads the edges `children` hold.
fn path_parameter(name: &str, children: Vec<Handle>) -> AssociativeData {
    use document::objects::*;
    AssociativeData::PathActionParam(AssocPathActionParam {
        compound: AssocCompoundActionParam {
            action_param: AssocActionParam {
                is_r2013: 1,
                version: 0,
                name: name.to_string(),
            },
            class_version: 0,
            status: 0,
            parameters: children,
            child_parameter: None,
        },
        version: 0,
    })
}

/// The write dependency of an action on the surface it makes.
fn write_dependency(surface: Handle) -> AssocDependency {
    AssocDependency {
        is_read_dependency: false,
        is_write_dependency: true,
        order: i32::MIN,
        ..read_dependency(surface, 1)
    }
}

/// An action of `network` that owns `dependencies` and `owned_parameters`.
fn surface_action(
    network: Handle,
    body: Handle,
    dependencies: &[Handle],
    owned_parameters: Vec<Handle>,
    values: Vec<document::objects::AssocValueParam>,
) -> AssociativeData {
    AssociativeData::Action(AssocAction {
        class_version: 2,
        geometry_status: 0,
        owning_network: network,
        action_body: body,
        action_index: 0,
        max_dependency_index: dependencies.len() as i32,
        dependencies: dependencies
            .iter()
            .map(|handle| AssocActionDependency {
                is_owned: true,
                dependency: *handle,
            })
            .collect(),
        owned_parameters,
        values,
    })
}

/// Number a network's new actions on from `first_index`.
fn number_actions(allocator: &mut Allocator, added: &[Handle], first_index: i32) {
    for (offset, handle) in added.iter().copied().enumerate() {
        if let Some(ObjectType::Associative(object)) = allocator.document.objects.get_mut(&handle) {
            let action = match &mut object.data {
                AssociativeData::Action(action) => action,
                AssociativeData::Variable(variable) => &mut variable.action,
                _ => continue,
            };
            action.action_index = first_index + offset as i32 + 1;
        }
    }
}

/// How the action behind a surface made from sources is written.
struct SourceAction {
    kind: document::objects::AssocSurfaceActionKind,
    class: &'static str,
    dxf: &'static str,
    values: Vec<ActionValue>,
    /// The path parameters: name and source.
    params: Vec<(&'static str, Option<Handle>)>,
}

fn source_action(
    document: &Document,
    surface: Handle,
    sources: &crate::scene::model::surface_sources::SurfaceSources,
) -> SourceAction {
    use crate::scene::model::surface_sources::SurfaceSources;
    use document::objects::*;
    let real = |value: f64| AssocEvalVariant {
        code: 40,
        value: AssocEvalValue::Real(value),
    };
    let short = |value: i32| AssocEvalVariant {
        code: 70,
        value: AssocEvalValue::Short(value as i16),
    };
    let (kind, class, dxf, values, params) = match sources {
        SurfaceSources::Extrude {
            profile,
            height,
            taper,
            ..
        } => (
            AssocSurfaceActionKind::Extruded,
            "AcDbAssocExtrudedSurfaceActionBody",
            "ACDBASSOCEXTRUDEDSURFACEACTIONBODY",
            vec![
                ("ExtrusionHeight", 1, vec![real(*height)], true),
                ("ExtrusionTaperAngle", 2, vec![real(*taper)], true),
            ],
            vec![("ExtrudeProfile", Some(*profile))],
        ),
        SurfaceSources::Revolve {
            profile,
            axis,
            angle,
            ..
        } => (
            AssocSurfaceActionKind::Revolved,
            "AcDbAssocRevolvedSurfaceActionBody",
            "ACDBASSOCREVOLVEDSURFACEACTIONBODY",
            vec![("RevolveAngle", 2, vec![real(*angle)], true)],
            vec![("RevolveProfile", Some(*profile)), ("RevolvePath", *axis)],
        ),
        SurfaceSources::Loft { sections } => {
            let loft = document
                .solid_history_operations(surface)
                .and_then(|operations| {
                    operations
                        .into_iter()
                        .find_map(|operation| match operation {
                            SolidHistoryOperation::Loft(record) => record.parameters,
                            _ => None,
                        })
                });
            let (continuity, bulge) = loft.map_or(((1, 1), (0.5, 0.5)), |p| {
                (
                    (p.start_continuity, p.end_continuity),
                    (p.start_bulge, p.end_bulge),
                )
            });
            (
                AssocSurfaceActionKind::Lofted,
                "AcDbAssocLoftedSurfaceActionBody",
                "ACDBASSOCLOFTEDSURFACEACTIONBODY",
                // One value per cross section: the start and end
                // settings at the ends, the defaults between them.
                vec![
                    (
                        "Continuity",
                        0,
                        (0..sections.len())
                            .map(|index| {
                                short(if index == 0 {
                                    continuity.0
                                } else if index + 1 == sections.len() {
                                    continuity.1
                                } else {
                                    1
                                })
                            })
                            .collect(),
                        false,
                    ),
                    (
                        "Bulge",
                        0,
                        (0..sections.len())
                            .map(|index| {
                                real(if index == 0 {
                                    bulge.0
                                } else if index + 1 == sections.len() {
                                    bulge.1
                                } else {
                                    0.5
                                })
                            })
                            .collect(),
                        false,
                    ),
                ],
                sections
                    .iter()
                    .map(|section| ("CrossSection", Some(*section)))
                    .chain(std::iter::once(("PathCurve", None)))
                    .collect(),
            )
        }
    };
    SourceAction {
        kind,
        class,
        dxf,
        values,
        params,
    }
}

/// The reference's associative network for each pending extruded, revolved
/// or lofted surface: an action with the matching surface action body that
/// writes the surface and reads its sources through path parameters (an
/// empty one for a revolve axis given by points and for a loft without a
/// path), with the surface's values as value parameters. Returns the
/// network's new actions in order.
pub(super) fn materialize_source_surface_actions(
    allocator: &mut Allocator,
    network: Handle,
    pending: &[(Handle, crate::scene::model::surface_sources::SurfaceSources)],
    first_index: i32,
) -> Vec<Handle> {
    use document::objects::*;
    let mut added = Vec::new();
    for (surface, sources) in pending.iter() {
        let surface = *surface;
        let SourceAction {
            kind,
            class,
            dxf,
            values,
            params,
        } = source_action(allocator.document, surface, sources);
        let document = &mut *allocator.document;
        let (action, body, written) = (
            document.allocate_handle(),
            document.allocate_handle(),
            document.allocate_handle(),
        );
        let mut new = ActionObjects::default();
        new.reactors.push((surface, written));
        let mut dependencies = vec![written];
        let mut owned = Vec::new();
        new.objects.push((
            written,
            action,
            "ACDBASSOCDEPENDENCY",
            "AcDbAssocDependency",
            AssociativeData::Dependency(write_dependency(surface)),
        ));
        let mut complete = true;
        for (name, source) in params.iter() {
            let parameter = document.allocate_handle();
            let mut children = Vec::new();
            if let Some(source) = source {
                let Some(reads) = source_reads(
                    document,
                    action,
                    parameter,
                    *source,
                    dependencies.len() as i32 + 1,
                    &mut new.objects,
                ) else {
                    complete = false;
                    break;
                };
                for (edge, read) in reads {
                    new.reactors.push((*source, read));
                    dependencies.push(read);
                    children.push(edge);
                }
            }
            new.objects.push((
                parameter,
                action,
                "ACDBASSOCPATHACTIONPARAM",
                "AcDbAssocPathActionParam",
                path_parameter(name, children),
            ));
            owned.push(parameter);
        }
        if !complete {
            continue;
        }
        let values = values
            .into_iter()
            .map(|(name, unit_type, amounts, controls)| AssocValueParam {
                class_version: 0,
                name: name.to_string(),
                unit_type,
                variables: amounts
                    .into_iter()
                    .map(|value| AssocValueParamVariable {
                        value,
                        handle: Handle::NULL,
                    })
                    .collect(),
                controlled_object_dependency: if controls { written } else { Handle::NULL },
            })
            .collect();
        new.objects.push((
            action,
            network,
            "ACDBASSOCACTION",
            "AcDbAssocAction",
            surface_action(network, body, &dependencies, owned, values),
        ));
        new.objects.push((
            body,
            action,
            dxf,
            class,
            surface_action_body(kind, written),
        ));
        new.insert(allocator);
        added.push(action);
    }
    number_actions(allocator, &added, first_index);
    added
}

/// Add an unnamed variable for a scale or twist expression, with what it reads
/// and the dependency `id` of the action on it. Returns the variable and that
/// dependency; `None` when the expression has no value.
fn expression_variable(
    allocator: &mut Allocator,
    network: Handle,
    parameters: &ParameterTable,
    action: Handle,
    expression: &str,
    id: i32,
    new: &mut ActionObjects,
) -> Option<(Handle, Handle)> {
    use document::objects::*;
    let mut table = parameters.clone();
    table.set("sweepExpression", expression).ok()?;
    let value = table
        .resolve("sweepExpression")
        .ok()
        .filter(|value| value.is_finite())?;
    let document = &mut *allocator.document;
    let (variable, read_by_action) =
        (document.allocate_handle(), document.allocate_handle());
    let mut variable_dependencies = Vec::new();
    for (index, name) in expression_names(expression).iter().enumerate() {
        let Some(named) = allocator.variables.get(name).copied() else {
            continue;
        };
        let reads = document.allocate_handle();
        let named_value = parameters.resolve(name).unwrap_or(0.0);
        new.objects.push((
            reads,
            variable,
            "ACDBASSOCVALUEDEPENDENCY",
            "AcDbAssocValueDependency",
            AssociativeData::ValueDependency(Box::new(AssocValueDependency {
                dependency: read_dependency(named, index as i32 + 1),
                class_version: 0,
                name: String::new(),
                value: Allocator::numeric_eval(named_value),
            })),
        ));
        new.reactors.push((named, reads));
        variable_dependencies.push(AssocVariableDependency {
            dependency: reads,
            flags: 0,
        });
    }
    new.objects.push((
        variable,
        network,
        "ACDBASSOCVARIABLE",
        "AcDbAssocVariable",
        AssociativeData::Variable(Box::new(AssocVariable {
            action: AssocAction {
                class_version: 2,
                owning_network: network,
                max_dependency_index: variable_dependencies.len() as i32,
                ..Default::default()
            },
            class_version: 2,
            name: String::new(),
            expression: expression.to_string(),
            evaluator: "AcDbCalc:1.0".to_string(),
            description: String::new(),
            value: Allocator::numeric_eval(value),
            has_cached_value: false,
            cached_value: String::new(),
            flag: false,
            dependencies: variable_dependencies,
        })),
    ));
    new.objects.push((
        read_by_action,
        action,
        "ACDBASSOCVALUEDEPENDENCY",
        "AcDbAssocValueDependency",
        AssociativeData::ValueDependency(Box::new(AssocValueDependency {
            dependency: read_dependency(variable, id),
            class_version: 0,
            name: String::new(),
            value: Allocator::numeric_eval(value),
        })),
    ));
    new.reactors.push((variable, read_by_action));
    Some((variable, read_by_action))
}

/// The reference's associative network for each pending swept surface: an
/// action with a swept-surface body that writes the surface and reads its
/// profile and path, with the rotation, scale and twist as value
/// parameters; a scale or twist expression is an unnamed variable reading
/// the named ones. Returns the network's new actions in order.
pub(super) fn materialize_swept_surface_actions(
    allocator: &mut Allocator,
    network: Handle,
    parameters: &ParameterTable,
    pending: &[(Handle, Handle, Handle)],
    first_index: i32,
) -> Vec<Handle> {
    use crate::scene::model::sweep_model;
    use document::objects::*;
    let mut added = Vec::new();
    for (surface, profile, path) in pending.iter().copied() {
        let document = &*allocator.document;
        let Some(surface_entity) = document.get_entity(surface) else {
            continue;
        };
        let document::EntityType::Surface(surface_value) = surface_entity else {
            continue;
        };
        let document::entities::SurfaceData::Swept { options, .. } = &surface_value.surface_data
        else {
            continue;
        };
        let (rotation, scale, twist) = (
            options.align_angle,
            options.scale_factor,
            options.twist_angle,
        );
        let expressions = sweep_model::sweep_expressions(surface_entity).unwrap_or([None, None]);
        let document = &mut *allocator.document;
        let mut next = || document.allocate_handle();
        let (action, body, written, profile_param, path_param) =
            (next(), next(), next(), next(), next());
        let mut new = ActionObjects::default();
        // The profile (a region by its edges) and the path, read in that order.
        let Some(profile_reads) =
            source_reads(document, action, profile_param, profile, 2, &mut new.objects)
        else {
            continue;
        };
        let Some(path_reads) = source_reads(
            document,
            action,
            path_param,
            path,
            profile_reads.len() as i32 + 2,
            &mut new.objects,
        ) else {
            continue;
        };
        new.reactors.push((surface, written));
        new.reactors.extend(profile_reads.iter().map(|(_, read)| (profile, *read)));
        new.reactors.extend(path_reads.iter().map(|(_, read)| (path, *read)));
        let mut dependencies = vec![written];
        dependencies.extend(
            profile_reads
                .iter()
                .chain(&path_reads)
                .map(|(_, read)| *read),
        );
        let mut value_handles = [Handle::NULL, Handle::NULL];
        let mut network_actions = vec![action];
        // Scale (slot 0) and twist (slot 1) expressions.
        for (slot, expression) in expressions.iter().enumerate() {
            let Some(expression) = expression else {
                continue;
            };
            let id = dependencies.len() as i32 + 1;
            let Some((variable, read_by_action)) = expression_variable(
                allocator, network, parameters, action, expression, id, &mut new,
            ) else {
                continue;
            };
            dependencies.push(read_by_action);
            value_handles[slot] = read_by_action;
            network_actions.push(variable);
        }
        let real = |value: f64| AssocEvalVariant {
            code: 40,
            value: AssocEvalValue::Real(value),
        };
        let value = |name: &str, unit_type: i32, amount: f64, handle: Handle| AssocValueParam {
            class_version: 0,
            name: name.to_string(),
            unit_type,
            variables: vec![AssocValueParamVariable {
                value: real(amount),
                handle,
            }],
            controlled_object_dependency: written,
        };
        let values = vec![
            value("RotationAngle", 2, rotation, Handle::NULL),
            value("ScaleFactor", 0, scale, value_handles[0]),
            value("TwistAngle", 2, twist, value_handles[1]),
        ];
        new.objects.push((
            action,
            network,
            "ACDBASSOCACTION",
            "AcDbAssocAction",
            surface_action(
                network,
                body,
                &dependencies,
                vec![profile_param, path_param],
                values,
            ),
        ));
        new.objects.push((
            body,
            action,
            "ACDBASSOCSWEPTSURFACEACTIONBODY",
            "AcDbAssocSweptSurfaceActionBody",
            surface_action_body(AssocSurfaceActionKind::Swept, written),
        ));
        new.objects.push((
            written,
            action,
            "ACDBASSOCDEPENDENCY",
            "AcDbAssocDependency",
            AssociativeData::Dependency(write_dependency(surface)),
        ));
        new.objects.push((
            profile_param,
            action,
            "ACDBASSOCPATHACTIONPARAM",
            "AcDbAssocPathActionParam",
            path_parameter(
                "SweepProfile",
                profile_reads.iter().map(|(edge, _)| *edge).collect(),
            ),
        ));
        new.objects.push((
            path_param,
            action,
            "ACDBASSOCPATHACTIONPARAM",
            "AcDbAssocPathActionParam",
            path_parameter(
                "SweepPath",
                path_reads.iter().map(|(edge, _)| *edge).collect(),
            ),
        ));
        new.insert(allocator);
        added.extend(network_actions);
    }
    number_actions(allocator, &added, first_index);
    added
}
