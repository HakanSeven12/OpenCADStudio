//! One scope's network written into the drawing's associative objects, and what
//! stays of the network it replaces.

use super::*;

/// What a scope keeps from the network a rebuild replaces.
#[derive(Default)]
pub(super) struct PreservedScope {
    /// The variables still read, by name.
    variables: FxHashMap<String, Handle>,
    pub(super) groups: Vec<Handle>,
    foreign_actions: Vec<Handle>,
}

/// Where a scope's network goes: the root network and its number there.
pub(super) struct NetworkSlot {
    pub(super) root: Handle,
    pub(super) action_index: i32,
}

/// Actions the constraint graph does not rebuild (a swept surface's
/// action and the unnamed variables holding its expressions) stay in the
/// network with everything they own.
fn kept_foreign_actions(document: &Document, network_handle: Handle) -> Vec<Handle> {
    let foreign_actions: Vec<Handle> = match document.objects.get(&network_handle) {
        Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::Network(network),
            ..
        })) => network
            .actions
            .iter()
            .map(|action| action.dependency)
            .filter(|handle| match document.objects.get(handle) {
                Some(ObjectType::Associative(object)) => match &object.data {
                    AssociativeData::ConstraintGroup(_) | AssociativeData::Network(_) => false,
                    AssociativeData::Variable(variable) => variable.name.trim().is_empty(),
                    // A surface action whose surface was erased goes with it,
                    // and an array action whose array reference was.
                    AssociativeData::Action(_) => {
                        action_surface(document, *handle)
                            .is_none_or(|surface| document.get_entity(surface).is_some())
                            && !crate::scene::assoc_array::orphaned_array_action(document, *handle)
                    }
                    _ => true,
                },
                _ => false,
            })
            .collect(),
        _ => Vec::new(),
    };
    // Unnamed variables stay only while a kept action reads them.
    let read_variables: Vec<Handle> = foreign_actions
        .iter()
        .filter_map(|handle| match document.objects.get(handle) {
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Action(action),
                ..
            })) => Some(action),
            _ => None,
        })
        .flat_map(|action| {
            action
                .values
                .iter()
                .flat_map(|value| value.variables.iter().map(|variable| variable.handle))
        })
        .filter_map(|handle| match document.objects.get(&handle) {
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::ValueDependency(value),
                ..
            })) => Some(value.dependency.dependent_on),
            _ => None,
        })
        .collect();
    foreign_actions
        .into_iter()
        .filter(|handle| match document.objects.get(handle) {
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Variable(_),
                ..
            })) => read_variables.contains(handle),
            _ => true,
        })
        .collect()
}

/// Takes what survives a rebuild out of the network of `owner`: the groups
/// this program cannot rewrite, foreign actions and the variables they read.
pub(super) fn detach_preserved_scope(document: &mut Document, owner: Handle) -> PreservedScope {
    let Some(network_handle) = native_scope_network_handle(document, owner) else {
        return PreservedScope::default();
    };
    let foreign_actions = kept_foreign_actions(document, network_handle);
    let preserved_groups: Vec<_> = native_group_handles(document, owner)
        .into_iter()
        .filter(|handle| {
            matches!(
                document.objects.get(handle),
                Some(ObjectType::Associative(AssociativeObject {
                    data: AssociativeData::ConstraintGroup(group),
                    ..
                })) if group_requires_preservation(document, group)
            )
        })
        .collect();
    let mut variable_handles = variables_read_by_name_or_handle(document, network_handle);
    if preserved_groups.is_empty() && foreign_actions.is_empty() && variable_handles.is_empty() {
        return PreservedScope::default();
    }

    // The named variables the kept actions read keep their handles.
    for object in document.objects.values() {
        let ObjectType::Associative(AssociativeObject {
            owner,
            data: AssociativeData::ValueDependency(value),
            ..
        }) = object
        else {
            continue;
        };
        let handle = value.dependency.dependent_on;
        let named = matches!(
            document.objects.get(&handle),
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Variable(variable),
                ..
            })) if !variable.name.trim().is_empty()
        );
        if named && foreign_actions.contains(owner) && !variable_handles.contains(&handle) {
            variable_handles.push(handle);
        }
    }
    for group_handle in &preserved_groups {
        let Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::ConstraintGroup(group),
            ..
        })) = document.objects.get(group_handle)
        else {
            continue;
        };
        for dependency in &group.actions {
            let Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::ValueDependency(value),
                ..
            })) = document.objects.get(dependency)
            else {
                continue;
            };
            let handle = value.dependency.dependent_on;
            if !handle.is_null() && !variable_handles.contains(&handle) {
                variable_handles.push(handle);
            }
        }
    }

    // A retained variable can itself read other variables through owned value
    // dependencies. Keep that transitive closure before removing the network.
    let mut index = 0;
    while index < variable_handles.len() {
        let variable = variable_handles[index];
        index += 1;
        for object in document.objects.values() {
            let ObjectType::Associative(AssociativeObject {
                owner,
                data: AssociativeData::ValueDependency(value),
                ..
            }) = object
            else {
                continue;
            };
            if *owner != variable {
                continue;
            }
            let handle = value.dependency.dependent_on;
            if matches!(document.objects.get(&handle), Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Variable(value), ..
            })) if value.action.owning_network == network_handle)
                && !variable_handles.contains(&handle)
            {
                variable_handles.push(handle);
            }
        }
    }

    let dictionary = document
        .extension_dictionary_handle(owner)
        .unwrap_or(Handle::NULL);
    for handle in preserved_groups.iter().chain(&foreign_actions) {
        if let Some(ObjectType::Associative(object)) = document.objects.get_mut(handle) {
            object.owner = dictionary;
        }
    }
    let mut variables = FxHashMap::default();
    for handle in variable_handles {
        let Some(ObjectType::Associative(object)) = document.objects.get_mut(&handle) else {
            continue;
        };
        object.owner = dictionary;
        if let AssociativeData::Variable(variable) = &object.data {
            variables.insert(variable.name.clone(), handle);
        }
    }

    debug_assert!(document.objects.contains_key(&network_handle));
    PreservedScope {
        variables,
        groups: preserved_groups,
        foreign_actions,
    }
}

/// The constraint graph of a scope before its handles are allocated.
struct ScopeNodes {
    nodes: Vec<AssocConstraintNode>,
    entities: FxHashMap<Handle, EntityNodes>,
    referenced_entities: Vec<Handle>,
    /// Constraint nodes with a value, and what drives it.
    needs_value_dependency: Vec<(i32, Option<DrivingValue>)>,
    /// Constraint nodes shown by a dimension.
    dimension_links: Vec<(i32, Handle)>,
}

fn scope_nodes(document: &Document, set: &ParametricConstraintSet) -> ScopeNodes {
    let mut needs_value_dependency = Vec::new();
    let mut dimension_links = Vec::new();
    let mut builder = GroupBuilder::new(document);
    for constraint in &set.constraints {
        let node_id = constraint_node(
            &mut builder,
            document,
            constraint,
            &mut needs_value_dependency,
        );
        if let Some((node_id, dimension)) = node_id.zip(set.dimensions.get(&constraint.id)) {
            if document.get_entity(*dimension).is_some() {
                dimension_links.push((node_id, *dimension));
            }
        }
    }
    let GroupBuilder {
        mut nodes,
        entities,
        referenced_entities,
        ..
    } = builder;
    // Node 0 stands for "no node".
    if !nodes.is_empty() {
        nodes.insert(
            0,
            AssocConstraintNode {
                node_id: 0,
                status: 0,
                connections: Vec::new(),
                class_name: String::new(),
                registry_flag: false,
                data: AssocConstraintNodeData::None,
            },
        );
    }
    ScopeNodes {
        nodes,
        entities,
        referenced_entities,
        needs_value_dependency,
        dimension_links,
    }
}

/// Puts the variables kept from the old network under the new one, with the
/// current expressions and values of their parameters.
fn adopt_variables(allocator: &mut Allocator, network_handle: Handle, parameters: &ParameterTable) {
    allocator.variable_actions.sort();
    for (index, handle) in allocator.variable_actions.iter().copied().enumerate() {
        if let Some(ObjectType::Associative(object)) = allocator.document.objects.get_mut(&handle) {
            object.owner = network_handle;
            if let AssociativeData::Variable(variable) = &mut object.data {
                variable.action.owning_network = network_handle;
                variable.action.action_index = index as i32 + 1;
                if let Some(parameter) = parameters.get(&variable.name) {
                    variable.expression = parameter.source.clone();
                    variable.description = parameters.description(&parameter.name).to_string();
                    if let Ok(resolved) = parameters.resolve(&parameter.name) {
                        variable.value = Allocator::numeric_eval(resolved);
                    }
                }
            }
        }
    }
}

/// Creates the dependency of each constrained entity and links its nodes to it.
fn link_geometry(
    allocator: &mut Allocator,
    group_handle: Option<Handle>,
    shapes: &mut ScopeNodes,
) -> Option<Vec<Handle>> {
    let mut geometry_dependencies = Vec::with_capacity(shapes.referenced_entities.len());
    for (index, entity_handle) in shapes.referenced_entities.iter().enumerate() {
        let Some(entity_nodes) = shapes.entities.get(entity_handle) else {
            continue;
        };
        if entity_nodes.geometry_node_id == 0
            && entity_nodes.segments.is_empty()
            && entity_nodes.axes.is_empty()
        {
            continue;
        }
        let dep_handle = allocator.geom_dependency(group_handle?, *entity_handle, index as i32 + 1);
        geometry_dependencies.push(dep_handle);
        for node_id in std::iter::once(entity_nodes.geometry_node_id)
            .filter(|node_id| *node_id != 0)
            .chain(entity_nodes.segments.values().copied())
            .chain(entity_nodes.axes.values().copied())
        {
            if let Some(node) = shapes.nodes.iter_mut().find(|node| node.node_id == node_id) {
                set_geometry_dependency(&mut node.data, dep_handle);
            }
        }
    }
    Some(geometry_dependencies)
}

/// Creates the variables, value dependencies and dimension dependencies of the
/// constraints with a value, and links their nodes to them.
fn link_values(
    allocator: &mut Allocator,
    group_handle: Option<Handle>,
    network_handle: Handle,
    parameters: &ParameterTable,
    shapes: &mut ScopeNodes,
    group_dependencies: &mut Vec<Handle>,
) -> Option<()> {
    let mut node_names: FxHashMap<i32, String> = FxHashMap::default();
    for (node_id, driving) in std::mem::take(&mut shapes.needs_value_dependency) {
        let Some(driving) = driving else { continue };
        let Ok(resolved) = driving.resolve(parameters) else {
            continue;
        };
        let (name, formula) = match &driving {
            DrivingValue::Named(name) => {
                let formula = parameters
                    .get(name)
                    .map(|p| p.source.clone())
                    .unwrap_or_default();
                (name.clone(), formula)
            }
            DrivingValue::Literal(_) => (format!("d{node_id}"), resolved.to_string()),
        };
        // As the dimension reads: `width=10`.
        node_names.insert(node_id, format!("{name}={formula}"));
        let variable_handle = allocator.variable(
            network_handle,
            &name,
            &formula,
            resolved,
            parameters.description(&name),
        );
        let dependency_id = group_dependencies.len() as i32 + 1;
        let dep_handle =
            allocator.value_dependency(group_handle?, variable_handle, resolved, dependency_id);
        group_dependencies.push(dep_handle);
        if let Some(node) = shapes.nodes.iter_mut().find(|n| n.node_id == node_id) {
            set_value_dependency(&mut node.data, dep_handle);
        }
    }
    for (node_id, dimension) in shapes.dimension_links.iter().copied() {
        let Some(name) = node_names.get(&node_id) else {
            continue;
        };
        let dependency_id = group_dependencies.len() as i32 + 1;
        let dep_handle =
            allocator.dimension_dependency(group_handle?, dimension, name, dependency_id);
        group_dependencies.push(dep_handle);
        if let Some(node) = shapes.nodes.iter_mut().find(|n| n.node_id == node_id) {
            set_dimension_dependency(&mut node.data, dep_handle);
        }
    }
    Some(())
}

/// Puts the preserved groups and foreign actions under the new network, numbered
/// after `first_kept`. Returns the number of the last group.
fn adopt_kept_actions(
    allocator: &mut Allocator,
    network_handle: Handle,
    first_kept: i32,
    preserved_groups: &[Handle],
    foreign_actions: &[Handle],
) -> i32 {
    for (offset, handle) in preserved_groups.iter().copied().enumerate() {
        if let Some(ObjectType::Associative(object)) = allocator.document.objects.get_mut(&handle) {
            object.owner = network_handle;
            if let AssociativeData::ConstraintGroup(group) = &mut object.data {
                group.action.owning_network = network_handle;
                group.action.action_index = first_kept + offset as i32 + 1;
            }
        }
    }

    let first_foreign = first_kept + preserved_groups.len() as i32;
    for (offset, handle) in foreign_actions.iter().copied().enumerate() {
        if let Some(ObjectType::Associative(object)) = allocator.document.objects.get_mut(&handle) {
            object.owner = network_handle;
            let action = match &mut object.data {
                AssociativeData::Action(action) => Some(action),
                AssociativeData::Variable(variable) => Some(&mut variable.action),
                _ => None,
            };
            if let Some(action) = action {
                action.owning_network = network_handle;
                action.action_index = first_foreign + offset as i32 + 1;
            }
        }
    }
    first_foreign
}

/// Stores a scope's constraint group.
fn store_group(
    allocator: &mut Allocator,
    group_handle: Handle,
    network_handle: Handle,
    dependencies: Vec<Handle>,
    nodes: Vec<AssocConstraintNode>,
) {
    let group = Assoc2dConstraintGroup {
        action: AssocAction {
            class_version: 2,
            owning_network: network_handle,
            action_index: allocator.variable_actions.len() as i32 + 1,
            max_dependency_index: dependencies.len() as i32 + 1,
            ..Default::default()
        },
        version: 2,
        flag: false,
        work_plane: [Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y],
        dependency: Handle::NULL,
        actions: dependencies,
        next_node_id: 0,
        nodes,
    };
    allocator.insert_associative_at(
        group_handle,
        network_handle,
        "ACDBASSOC2DCONSTRAINTGROUP",
        "AcDbAssoc2dConstraintGroup",
        AssociativeData::ConstraintGroup(Box::new(group)),
    );
}

/// Materializes one scope into the drawing's associative object graph.
pub(super) fn materialize_scope(
    document: &mut Document,
    owner: Handle,
    set: &ParametricConstraintSet,
    parameters: &ParameterTable,
    slot: NetworkSlot,
    preserved: PreservedScope,
    materialize_all_parameters: bool,
) -> Option<Handle> {
    let PreservedScope {
        variables: existing_variables,
        groups: preserved_groups,
        foreign_actions,
    } = preserved;
    let dictionary_handle = ensure_extension_dictionary(document, owner);
    remove_dictionary_entry(document, dictionary_handle, NETWORK_DICTIONARY_KEY);

    // Pass 1 (read-only): constraint-node shapes.
    let mut shapes = scope_nodes(document, set);
    if shapes.nodes.is_empty()
        && parameters.is_empty()
        && existing_variables.is_empty()
        && preserved_groups.is_empty()
        && foreign_actions.is_empty()
        && !(materialize_all_parameters && has_pending_surfaces(document))
    {
        return None;
    }

    // Pass 2 (mutable): allocate handles for everything the node shapes
    // above still reference as `Handle::NULL`. The group and network
    // reference each other, so both handles are reserved up front.
    let group_handle = (!shapes.nodes.is_empty()).then(|| document.allocate_handle());
    let network_handle = document.allocate_handle();
    let mut allocator = Allocator {
        document,
        variable_actions: existing_variables.values().copied().collect(),
        variables: existing_variables,
    };
    adopt_variables(&mut allocator, network_handle, parameters);

    if materialize_all_parameters || !set.local_parameters.is_empty() {
        for parameter in parameters.iter() {
            let resolved = parameters.resolve(&parameter.name).unwrap_or(0.0);
            allocator.variable(
                network_handle,
                &parameter.name,
                &parameter.source,
                resolved,
                parameters.description(&parameter.name),
            );
        }
    }

    let mut group_dependencies = link_geometry(&mut allocator, group_handle, &mut shapes)?;
    link_values(
        &mut allocator,
        group_handle,
        network_handle,
        parameters,
        &mut shapes,
        &mut group_dependencies,
    )?;

    if let Some(group_handle) = group_handle {
        store_group(
            &mut allocator,
            group_handle,
            network_handle,
            group_dependencies,
            shapes.nodes,
        );
    }

    let first_kept = allocator.variable_actions.len() as i32 + i32::from(group_handle.is_some());
    let first_foreign = adopt_kept_actions(
        &mut allocator,
        network_handle,
        first_kept,
        &preserved_groups,
        &foreign_actions,
    );
    refresh_foreign_values(allocator.document, &foreign_actions, parameters);
    let pending = if materialize_all_parameters {
        pending_swept_surfaces(allocator.document)
    } else {
        Vec::new()
    };
    let mut surface_actions = materialize_swept_surface_actions(
        &mut allocator,
        network_handle,
        parameters,
        &pending,
        first_foreign + foreign_actions.len() as i32,
    );
    let pending_sources = if materialize_all_parameters {
        pending_source_surfaces(allocator.document)
    } else {
        Vec::new()
    };
    let source_actions = materialize_source_surface_actions(
        &mut allocator,
        network_handle,
        &pending_sources,
        first_foreign + (foreign_actions.len() + surface_actions.len()) as i32,
    );
    surface_actions.extend(source_actions);

    let network = AssocNetwork {
        action: AssocAction {
            class_version: 2,
            owning_network: slot.root,
            action_index: slot.action_index,
            ..Default::default()
        },
        network_version: 0,
        network_action_index: first_foreign
            + (foreign_actions.len() + surface_actions.len()) as i32,
        actions: allocator
            .variable_actions
            .iter()
            .copied()
            .chain(group_handle)
            .chain(preserved_groups)
            .chain(foreign_actions)
            .chain(surface_actions)
            .map(|dependency| AssocActionDependency {
                is_owned: true,
                dependency,
            })
            .collect(),
        owned_actions: Vec::new(),
    };
    store_network(&mut allocator, dictionary_handle, network_handle, network);
    Some(network_handle)
}

/// Stores a scope's network under the extension dictionary of its owner.
fn store_network(
    allocator: &mut Allocator,
    dictionary_handle: Handle,
    network_handle: Handle,
    network: AssocNetwork,
) {
    // The reference holds a scope's network through a dictionary of its own
    // under the owner's extension dictionary; its parameter commands do not
    // find a network stored directly there.
    let holder_handle = allocator.document.allocate_handle();
    let mut holder = document::objects::Dictionary::new();
    holder.handle = holder_handle;
    holder.owner = dictionary_handle;
    holder.duplicate_cloning = 1;
    holder.reactors.push(dictionary_handle);
    holder.add_entry(NETWORK_DICTIONARY_KEY, network_handle);
    allocator
        .document
        .objects
        .insert(holder_handle, ObjectType::Dictionary(holder));
    allocator.insert_associative_at(
        network_handle,
        holder_handle,
        "ACDBASSOCNETWORK",
        "AcDbAssocNetwork",
        AssociativeData::Network(Box::new(network)),
    );
    if let Some(ObjectType::Associative(network)) =
        allocator.document.objects.get_mut(&network_handle)
    {
        network.reactors.push(holder_handle);
    }

    set_dictionary_entry(
        allocator.document,
        dictionary_handle,
        NETWORK_DICTIONARY_KEY,
        holder_handle,
    );
}
