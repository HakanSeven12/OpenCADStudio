//! Maps parametric constraints to the drawing format's associative object graph.

use document::objects::{
    Assoc2dConstraintGroup, AssocAction, AssocActionDependency, AssocConstraintNode,
    AssocConstraintNodeData, AssocDependency, AssocDimDependencyBody, AssocEvalValue,
    AssocEvalVariant, AssocGeomDependency, AssocNetwork, AssocPersistentSubentId,
    AssocValueDependency, AssocVariable, AssociativeData, AssociativeObject, ObjectType,
};
use document::types::{Handle, Vector3};
use document::{Document, EntityType};
use rustc_hash::{FxHashMap, FxHashSet};
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};

use super::named_parameters::{DrivingValue, ParameterTable};
use super::parametric_constraints::{
    distance_direction_type, ConstraintKind, NativeConstraintOrigin, ParametricConstraint,
    ParametricConstraintSet, ParametricRef, ParametricScope,
};
use super::Scene;

mod surface_actions;
use surface_actions::{
    action_surface, materialize_source_surface_actions, materialize_swept_surface_actions,
    pending_source_surfaces, pending_swept_surfaces,
};
#[cfg(test)]
use surface_actions::{register_region_subents, source_reads, SUBENT_MANAGER_KEY};

mod nodes;
use nodes::{constraint_node, EntityNodes, GroupBuilder};

mod materialize;
use materialize::{detach_preserved_scope, materialize_scope, NetworkSlot, PreservedScope};

mod read;
use read::{
    constraint_is_implied, constraint_kind, group_requires_preservation,
    native_scope_network_handle, numeric_value,
};
#[cfg(test)]
use read::{constraint_is_active, owning_composite};
pub(super) use read::native_constraint_set;

/// Default sub-dictionary key used for an associative network.
const NETWORK_DICTIONARY_KEY: &str = "ACAD_ASSOCNETWORK";

/// `AcConstraintGroupNode::GroupNodeId::kNullGroupNodeId` — node id 0 is
/// reserved as "no node", so real node ids start at 1.
const FIRST_NODE_ID: i32 = 1;

/// Native implicit-point type values.
mod implicit_point_type {
    pub const START: u8 = 0;
    pub const END: u8 = 1;
    #[allow(dead_code)] // reserved for ParametricRef marker -2, not wired up yet
    pub const MID: u8 = 2;
    pub const CENTER: u8 = 3;
    pub const DEFINE: u8 = 4;
}

/// Everything a scope's native graph needs beyond the group's own object:
/// the `AssocGeomDependency` and `AssocValueDependency`/`AssocVariable`
/// objects it references by handle, and the network/dictionary wiring.
struct Allocator<'a> {
    document: &'a mut Document,
    /// One shared variable per distinct parameter in this scope.
    variables: FxHashMap<String, Handle>,
    variable_actions: Vec<Handle>,
}

impl Allocator<'_> {
    fn numeric_eval(value: f64) -> AssocEvalVariant {
        if value.fract() == 0.0 && value >= i32::MIN as f64 && value <= i32::MAX as f64 {
            AssocEvalVariant {
                code: 90,
                value: AssocEvalValue::Long(value as i32),
            }
        } else {
            AssocEvalVariant {
                code: 40,
                value: AssocEvalValue::Real(value),
            }
        }
    }

    fn insert_associative(
        &mut self,
        owner: Handle,
        dxf_name: &str,
        cpp_class_name: &str,
        data: AssociativeData,
    ) -> Handle {
        let handle = self.document.allocate_handle();
        self.insert_associative_at(handle, owner, dxf_name, cpp_class_name, data);
        handle
    }

    /// Like [`Allocator::insert_associative`], but for a handle already
    /// allocated up front — needed for the group/network pair, which
    /// reference each other (`AssocAction::owning_network` /
    /// `AssocNetwork::owned_actions`) and so must both have real handles
    /// before either object is actually built.
    fn insert_associative_at(
        &mut self,
        handle: Handle,
        owner: Handle,
        dxf_name: &str,
        cpp_class_name: &str,
        data: AssociativeData,
    ) {
        let object = AssociativeObject {
            handle,
            owner,
            dxf_name: dxf_name.to_string(),
            cpp_class_name: cpp_class_name.to_string(),
            data,
            ..Default::default()
        };
        self.document
            .objects
            .insert(handle, ObjectType::Associative(object));
    }

    fn geom_dependency(
        &mut self,
        group_handle: Handle,
        entity: Handle,
        dependency_id: i32,
    ) -> Handle {
        let handle = self.insert_associative(
            group_handle,
            "ACDBASSOCGEOMDEPENDENCY",
            "AcDbAssocGeomDependency",
            AssociativeData::GeomDependency(Box::new(AssocGeomDependency {
                dependency: AssocDependency {
                    class_version: 2,
                    is_read_dependency: true,
                    is_write_dependency: true,
                    is_attached_to_object: true,
                    is_delegating_to_owning_action: true,
                    order: -10_000,
                    dependent_on: entity,
                    dependency_body_id: dependency_id,
                    ..Default::default()
                },
                class_version: 0,
                enabled: true,
                // Point and curve addressing lives on constraint-node data;
                // the dependency names the whole curve, as single-edge
                // subentities do in authored constraint groups. An empty id
                // (no class) crashes strict readers loading the drawing.
                // ponytail: polyline segments get the single-edge id too;
                // authored files address them with an index subentity (class
                // code 3) whose fields are not decoded yet.
                persistent_subent: AssocPersistentSubentId {
                    class_name: "AcDbAssocSingleEdgePersSubentId".to_string(),
                    class_code: 1,
                    ..Default::default()
                },
            })),
        );
        self.attach_reactor(entity, handle);
        handle
    }

    /// Have `entity` name the dependency `handle` on it as a reactor; without
    /// it the reference application drops the constraint.
    fn attach_reactor(&mut self, entity: Handle, handle: Handle) {
        // Earlier materializations' dependencies are gone by now; drop
        // their reactor entries before adding this one.
        let live: Vec<Handle> = self
            .document
            .get_entity(entity)
            .map(|entity| {
                entity
                    .common()
                    .reactors
                    .iter()
                    .copied()
                    .filter(|reactor| self.document.objects.contains_key(reactor))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(entity) = self.document.get_entity_mut(entity) {
            let reactors = &mut entity.common_mut().reactors;
            *reactors = live;
            reactors.push(handle);
        }
    }

    /// Returns the `AssocVariable` handle for `name`, creating it once per scope.
    fn variable(
        &mut self,
        network_handle: Handle,
        name: &str,
        formula: &str,
        resolved: f64,
        description: &str,
    ) -> Handle {
        if let Some(&handle) = self.variables.get(name) {
            if let Some(ObjectType::Associative(object)) = self.document.objects.get_mut(&handle) {
                object.owner = network_handle;
                if let AssociativeData::Variable(variable) = &mut object.data {
                    variable.action.owning_network = network_handle;
                    variable.expression = formula.to_string();
                    variable.value = Self::numeric_eval(resolved);
                }
            }
            return handle;
        }
        let handle = self.insert_associative(
            network_handle,
            "ACDBASSOCVARIABLE",
            "AcDbAssocVariable",
            AssociativeData::Variable(Box::new(AssocVariable {
                action: AssocAction {
                    class_version: 2,
                    owning_network: network_handle,
                    action_index: self.variable_actions.len() as i32 + 1,
                    ..Default::default()
                },
                class_version: 2,
                name: name.to_string(),
                expression: formula.to_string(),
                evaluator: "AcDbCalc:1.0".to_string(),
                description: description.to_string(),
                value: Self::numeric_eval(resolved),
                has_cached_value: false,
                cached_value: String::new(),
                flag: false,
                dependencies: Vec::new(),
            })),
        );
        self.variables.insert(name.to_string(), handle);
        self.variable_actions.push(handle);
        handle
    }

    fn value_dependency(
        &mut self,
        group_handle: Handle,
        variable_handle: Handle,
        resolved: f64,
        dependency_id: i32,
    ) -> Handle {
        let value = Self::numeric_eval(resolved);
        let handle = self.insert_associative(
            group_handle,
            "ACDBASSOCVALUEDEPENDENCY",
            "AcDbAssocValueDependency",
            AssociativeData::ValueDependency(Box::new(AssocValueDependency {
                dependency: AssocDependency {
                    class_version: 2,
                    is_read_dependency: true,
                    is_write_dependency: false,
                    is_attached_to_object: true,
                    is_delegating_to_owning_action: true,
                    dependent_on: variable_handle,
                    dependency_body_id: dependency_id,
                    ..Default::default()
                },
                class_version: 0,
                name: String::new(),
                value,
            })),
        );
        if let Some(ObjectType::Associative(variable)) =
            self.document.objects.get_mut(&variable_handle)
        {
            variable.reactors.push(handle);
        }
        handle
    }

    /// The `AcDbAssocDependency` + `AcDbAssocDimDependencyBody` pair that
    /// ties a dimensional constraint to the dynamic dimension showing it.
    fn dimension_dependency(
        &mut self,
        group_handle: Handle,
        dimension: Handle,
        name: &str,
        dependency_id: i32,
    ) -> Handle {
        let handle = self.document.allocate_handle();
        let body = self.insert_associative(
            handle,
            "ACDBASSOCDIMDEPENDENCYBODY",
            "AcDbAssocDimDependencyBody",
            AssociativeData::DimDependencyBody(AssocDimDependencyBody {
                dependency_body_version: 1,
                base_version: 1,
                name: name.to_string(),
                class_version: 1,
            }),
        );
        self.insert_associative_at(
            handle,
            group_handle,
            "ACDBASSOCDEPENDENCY",
            "AcDbAssocDependency",
            AssociativeData::Dependency(AssocDependency {
                class_version: 2,
                is_read_dependency: true,
                is_write_dependency: true,
                is_attached_to_object: true,
                is_delegating_to_owning_action: true,
                dependent_on: dimension,
                dependency_body: body,
                dependency_body_id: dependency_id,
                ..Default::default()
            }),
        );
        self.attach_reactor(dimension, handle);
        handle
    }
}

/// Sets the dependency on whole-geometry nodes. Implicit points retain a
/// null dependency and refer to their owning geometry node by `curve_id`.
fn set_geometry_dependency(data: &mut AssocConstraintNodeData, handle: Handle) {
    match data {
        AssocConstraintNodeData::Point {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Line {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::BoundedLine {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Circle {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Arc {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Ellipse {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::BoundedEllipse {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Spline {
            geometry_dependency,
            ..
        } => {
            *geometry_dependency = handle;
        }
        _ => {}
    }
}

/// Patches a dimensional-constraint node's `value_dependency` field
/// (`Distance`/`Angle`/`RadiusDiameter` — the three kinds
/// [`constraint_node`] defers to `needs_value_dependency`).
fn set_value_dependency(data: &mut AssocConstraintNodeData, handle: Handle) {
    match data {
        AssocConstraintNodeData::Distance {
            value_dependency, ..
        }
        | AssocConstraintNodeData::Angle {
            value_dependency, ..
        }
        | AssocConstraintNodeData::RadiusDiameter {
            value_dependency, ..
        } => {
            *value_dependency = handle;
        }
        _ => {}
    }
}

/// Patches a dimensional-constraint node's `dimension_dependency` field.
fn set_dimension_dependency(data: &mut AssocConstraintNodeData, handle: Handle) {
    match data {
        AssocConstraintNodeData::Distance {
            dimension_dependency,
            ..
        }
        | AssocConstraintNodeData::Angle {
            dimension_dependency,
            ..
        }
        | AssocConstraintNodeData::RadiusDiameter {
            dimension_dependency,
            ..
        } => {
            *dimension_dependency = handle;
        }
        _ => {}
    }
}

/// Associative classes that must have real class numbers in DWG/DXF.
const ASSOC_CLASSES: &[(&str, &str, i32)] = &[
    (
        "ACDBASSOC2DCONSTRAINTGROUP",
        "AcDbAssoc2dConstraintGroup",
        45,
    ),
    ("ACDBASSOCNETWORK", "AcDbAssocNetwork", 45),
    ("ACDBASSOCVARIABLE", "AcDbAssocVariable", 45),
    ("ACDBASSOCGEOMDEPENDENCY", "AcDbAssocGeomDependency", 29),
    ("ACDBASSOCVALUEDEPENDENCY", "AcDbAssocValueDependency", 29),
    ("ACDBASSOCDEPENDENCY", "AcDbAssocDependency", 29),
    (
        "ACDBASSOCDIMDEPENDENCYBODY",
        "AcDbAssocDimDependencyBody",
        45,
    ),
];

pub(super) fn ensure_associative_classes_registered(document: &mut Document) {
    for (dxf_name, cpp_class_name, maintenance_version) in ASSOC_CLASSES {
        if document.classes.get_by_name(dxf_name).is_some() {
            continue;
        }
        document.classes.add_or_update(document::classes::DxfClass {
            dxf_name: dxf_name.to_string(),
            cpp_class_name: cpp_class_name.to_string(),
            application_name: "ObjectDBX Classes".to_string(),
            proxy_flags: document::classes::ProxyFlags(
                document::classes::ProxyFlags::ERASE_ALLOWED.0
                    | document::classes::ProxyFlags::CLONING_ALLOWED.0
                    | document::classes::ProxyFlags::DISABLES_PROXY_WARNING_DIALOG.0,
            ),
            instance_count: 0,
            was_zombie: false,
            is_an_entity: false,
            class_number: 0,
            // 499 = "object" (non-entity) — every class here is one.
            item_class_id: 0x1F3,
            dwg_version: 27,
            maintenance_version: *maintenance_version,
            unknown1: 0,
            unknown2: 0,
        });
    }
}

fn ensure_extension_dictionary(document: &mut Document, owner: Handle) -> Handle {
    document.ensure_extension_dictionary(owner)
}

/// Removes a dictionary entry and its owned object tree.
fn remove_dictionary_entry(document: &mut Document, dictionary_handle: Handle, key: &str) {
    let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&dictionary_handle)
    else {
        return;
    };
    let Some(index) = dictionary
        .entries
        .iter()
        .position(|(name, _)| name.eq_ignore_ascii_case(key))
    else {
        return;
    };
    let (_, target) = dictionary.entries.remove(index);
    remove_owned_recursive(document, target);
}

fn set_dictionary_entry(
    document: &mut Document,
    dictionary_handle: Handle,
    key: &str,
    target: Handle,
) {
    let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&dictionary_handle)
    else {
        return;
    };
    if let Some((_, handle)) = dictionary
        .entries
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
    {
        *handle = target;
    } else {
        dictionary.add_entry(key, target);
    }
}

fn ensure_global_network_dictionary(document: &mut Document) -> Handle {
    let root_handle = document.header.named_objects_dict_handle;
    if let Some(ObjectType::Dictionary(root)) = document.objects.get(&root_handle) {
        if let Some(handle) = root.get(NETWORK_DICTIONARY_KEY) {
            if matches!(
                document.objects.get(&handle),
                Some(ObjectType::Dictionary(_))
            ) {
                return handle;
            }
        }
    }

    remove_dictionary_entry(document, root_handle, NETWORK_DICTIONARY_KEY);
    let dictionary_handle = document.allocate_handle();
    let mut dictionary = document::objects::Dictionary::new();
    dictionary.handle = dictionary_handle;
    dictionary.owner = root_handle;
    dictionary.reactors.push(root_handle);
    document
        .objects
        .insert(dictionary_handle, ObjectType::Dictionary(dictionary));
    set_dictionary_entry(
        document,
        root_handle,
        NETWORK_DICTIONARY_KEY,
        dictionary_handle,
    );
    dictionary_handle
}

/// Removes `root` and every object transitively owned by it so rebuilding the
/// graph cannot accumulate orphaned dependency or variable objects.
fn remove_owned_recursive(document: &mut Document, root: Handle) {
    if root.is_null() {
        return;
    }
    // One ownership pass for the whole tree: rescanning every object per
    // removed node made a graph rebuild quadratic in the drawing's objects.
    let mut children: FxHashMap<Handle, Vec<Handle>> = FxHashMap::default();
    for &handle in document.objects.keys() {
        if let Some(owner) = document.object_owner(handle) {
            children.entry(owner).or_default().push(handle);
        }
    }
    let mut seen = FxHashSet::default();
    let mut stack = vec![root];
    while let Some(handle) = stack.pop() {
        if !seen.insert(handle) {
            continue;
        }
        document.objects.remove(&handle);
        if let Some(owned) = children.get(&handle) {
            stack.extend_from_slice(owned);
        }
    }
}

fn native_group_handles(document: &Document, owner: Handle) -> Vec<Handle> {
    let Some(network_handle) = native_scope_network_handle(document, owner) else {
        return Vec::new();
    };
    let mut handles = Vec::new();
    if let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::Network(network),
        ..
    })) = document.objects.get(&network_handle)
    {
        handles.extend(network.actions.iter().filter_map(|action| {
            matches!(
                document.objects.get(&action.dependency),
                Some(ObjectType::Associative(AssociativeObject {
                    data: AssociativeData::ConstraintGroup(_),
                    ..
                }))
            )
            .then_some(action.dependency)
        }));
    }
    for (handle, object) in &document.objects {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::ConstraintGroup(group) = &object.data else {
            continue;
        };
        if (object.owner == network_handle || group.action.owning_network == network_handle)
            && !handles.contains(handle)
        {
            handles.push(*handle);
        }
    }
    handles
}

fn set_constraint_active(data: &mut AssocConstraintNodeData, active: bool) {
    match data {
        AssocConstraintNodeData::Geometrical { is_active, .. }
        | AssocConstraintNodeData::Composite { is_active, .. }
        | AssocConstraintNodeData::Angle { is_active, .. }
        | AssocConstraintNodeData::Parallel { is_active, .. }
        | AssocConstraintNodeData::Distance { is_active, .. }
        | AssocConstraintNodeData::RadiusDiameter { is_active, .. } => *is_active = active,
        _ => {}
    }
}

fn clear_removed_geometry_owner(data: &mut AssocConstraintNodeData, removed: &[i32]) {
    let owner = match data {
        AssocConstraintNodeData::ImplicitPoint {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::Point {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::RigidSet {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::Line {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::BoundedLine {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::Circle {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::Arc {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::Ellipse {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::BoundedEllipse {
            geometry_node_id, ..
        }
        | AssocConstraintNodeData::Spline {
            geometry_node_id, ..
        } => geometry_node_id,
        _ => return,
    };
    if removed.contains(owner) {
        *owner = 0;
    }
}

fn sync_retained_group_constraints(document: &mut Document, set: &ParametricConstraintSet) {
    let retained: FxHashMap<(Handle, i32), bool> = set
        .constraints
        .iter()
        .filter_map(|constraint| {
            constraint
                .native_origin
                .map(|origin| ((origin.group, origin.node), constraint.enabled))
        })
        .collect();
    for &group_handle in &set.retained_standard_groups {
        let Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::ConstraintGroup(group),
            ..
        })) = document.objects.get_mut(&group_handle)
        else {
            continue;
        };
        let mut removed = Vec::new();
        for node in &mut group.nodes {
            if constraint_kind(node).is_none() || constraint_is_implied(&node.data) {
                continue;
            }
            match retained.get(&(group_handle, node.node_id)) {
                Some(active) => set_constraint_active(&mut node.data, *active),
                None => removed.push(node.node_id),
            }
        }
        if removed.is_empty() {
            continue;
        }
        group.nodes.retain(|node| !removed.contains(&node.node_id));
        for node in &mut group.nodes {
            node.connections.retain(|id| !removed.contains(id));
            clear_removed_geometry_owner(&mut node.data, &removed);
        }
    }
}

/// The named variables of a network that have to stay as they are (#6379):
/// those a user parameter of the block refers to by handle, and those whose
/// value is no number, which the parameter table can't hold and which a placed
/// copy of the block is read by name for.
fn variables_read_by_name_or_handle(document: &Document, network: Handle) -> Vec<Handle> {
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::Network(network),
        ..
    })) = document.objects.get(&network)
    else {
        return Vec::new();
    };
    let named: Vec<(Handle, bool)> = network
        .actions
        .iter()
        .filter_map(|action| match document.objects.get(&action.dependency) {
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Variable(variable),
                ..
            })) if !variable.name.trim().is_empty() => Some((
                action.dependency,
                !matches!(
                    variable.value.value,
                    AssocEvalValue::Real(_)
                        | AssocEvalValue::Long(_)
                        | AssocEvalValue::Short(_)
                        | AssocEvalValue::Byte(_)
                ),
            )),
            _ => None,
        })
        .collect();
    if named.is_empty() {
        return Vec::new();
    }
    let by_handle: rustc_hash::FxHashSet<Handle> = document
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::DynamicBlock(object) => match &object.data {
                document::objects::DynamicBlockData::UserParameter(user) => {
                    Some(user.associated_variable)
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    named
        .into_iter()
        .filter(|(handle, other)| *other || by_handle.contains(handle))
        .map(|(handle, _)| handle)
        .collect()
}

/// Whether the drawing has associative surfaces its network has to carry.
fn has_pending_surfaces(document: &Document) -> bool {
    !pending_swept_surfaces(document).is_empty() || !pending_source_surfaces(document).is_empty()
}

/// A read dependency of an action on `dependent_on`.
fn read_dependency(dependent_on: Handle, id: i32) -> AssocDependency {
    AssocDependency {
        class_version: 2,
        status: 0,
        is_read_dependency: true,
        is_write_dependency: false,
        is_attached_to_object: true,
        is_delegating_to_owning_action: true,
        order: 0,
        dependent_on,
        name: None,
        read_dependency: Handle::NULL,
        node: Handle::NULL,
        dependency_body: Handle::NULL,
        dependency_body_id: id,
    }
}

/// The names an expression reads.
fn expression_names(expression: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = String::new();
    for character in expression.chars().chain(std::iter::once(' ')) {
        if character.is_alphanumeric() || character == '_' {
            current.push(character);
        } else if !current.is_empty() {
            if current.chars().next().is_some_and(|c| c.is_alphabetic())
                && !names.contains(&current)
            {
                names.push(current.clone());
            }
            current.clear();
        }
    }
    names
}

/// Re-evaluates the unnamed variables of kept actions (a swept surface's
/// scale or twist expression) and the values their actions cache, so the
/// file carries the values the named parameters give.
fn refresh_foreign_values(
    document: &mut Document,
    foreign_actions: &[Handle],
    parameters: &ParameterTable,
) {
    let value_of = |document: &Document, handle: Handle| match document.objects.get(&handle) {
        Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::Variable(variable),
            ..
        })) => {
            let mut table = parameters.clone();
            table.set("foreignExpression", &variable.expression).ok()?;
            table
                .resolve("foreignExpression")
                .ok()
                .filter(|value| value.is_finite())
        }
        _ => None,
    };
    let dependencies: Vec<(Handle, Handle)> = document
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            ObjectType::Associative(AssociativeObject {
                owner,
                data: AssociativeData::ValueDependency(value),
                ..
            }) if foreign_actions.contains(owner) => Some((*handle, value.dependency.dependent_on)),
            _ => None,
        })
        .collect();
    for &handle in foreign_actions {
        if let Some(value) = value_of(document, handle) {
            if let Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Variable(variable),
                ..
            })) = document.objects.get_mut(&handle)
            {
                variable.value = Allocator::numeric_eval(value);
            }
        }
    }
    for (dependency, source) in dependencies {
        let Some(value) = value_of(document, source) else {
            continue;
        };
        if let Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::ValueDependency(dependency),
            ..
        })) = document.objects.get_mut(&dependency)
        {
            dependency.value = Allocator::numeric_eval(value);
        }
    }
    for &handle in foreign_actions {
        let Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::Action(action),
            ..
        })) = document.objects.get(&handle)
        else {
            continue;
        };
        let mut updates = Vec::new();
        for (index, param) in action.values.iter().enumerate() {
            for (slot, variable) in param.variables.iter().enumerate() {
                let Some(ObjectType::Associative(AssociativeObject {
                    data: AssociativeData::ValueDependency(dependency),
                    ..
                })) = document.objects.get(&variable.handle)
                else {
                    continue;
                };
                let Some(value) = value_of(document, dependency.dependency.dependent_on) else {
                    continue;
                };
                // Angle parameters are cached in radians.
                let value = if param.unit_type == 2 {
                    value.to_radians()
                } else {
                    value
                };
                updates.push((index, slot, value));
            }
        }
        if let Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::Action(action),
            ..
        })) = document.objects.get_mut(&handle)
        {
            for (index, slot, value) in updates {
                action.values[index].variables[slot].value = AssocEvalVariant {
                    code: 40,
                    value: AssocEvalValue::Real(value),
                };
            }
        }
    }
}

/// A scope whose network is written anew.
struct ScopeRebuild {
    owner: Handle,
    set: ParametricConstraintSet,
    preserved: PreservedScope,
}

impl Scene {
    /// Attach staged copied scope networks to this document's global network.
    /// Existing scopes retain their objects and action indices.
    pub fn register_copied_constraint_networks(
        document: &mut Document,
        handles: &FxHashMap<Handle, Handle>,
    ) -> Result<(), String> {
        let mut scopes: Vec<_> = handles.values().copied().filter(|handle| {
            matches!(document.objects.get(handle), Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Network(network), ..
            })) if network.action.owning_network.is_null())
        }).collect();
        if scopes.is_empty() {
            return Ok(());
        }
        scopes.sort();
        let dictionary = ensure_global_network_dictionary(document);
        let root = match document.objects.get(&dictionary) {
            Some(ObjectType::Dictionary(value)) => value.get(NETWORK_DICTIONARY_KEY),
            _ => unreachable!(),
        };
        let root = if let Some(root) = root {
            if !matches!(
                document.objects.get(&root),
                Some(ObjectType::Associative(AssociativeObject {
                    data: AssociativeData::Network(_),
                    ..
                }))
            ) {
                return Err("The drawing's associative root network is invalid.".into());
            }
            root
        } else {
            let root = document.allocate_handle();
            let mut object = AssociativeObject::new("ACDBASSOCNETWORK", "AcDbAssocNetwork");
            object.handle = root;
            object.owner = dictionary;
            object.reactors.push(dictionary);
            object.data = AssociativeData::Network(Box::new(AssocNetwork {
                action: AssocAction {
                    class_version: 2,
                    ..Default::default()
                },
                ..Default::default()
            }));
            document
                .objects
                .insert(root, ObjectType::Associative(object));
            set_dictionary_entry(document, dictionary, NETWORK_DICTIONARY_KEY, root);
            root
        };
        for scope in scopes {
            let Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Network(network),
                ..
            })) = document.objects.get_mut(&root)
            else {
                unreachable!()
            };
            network.network_action_index = network
                .network_action_index
                .checked_add(1)
                .ok_or("The drawing's associative action index is exhausted.")?;
            let index = network.network_action_index;
            network.actions.push(AssocActionDependency {
                is_owned: false,
                dependency: scope,
            });
            let Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Network(network),
                ..
            })) = document.objects.get_mut(&scope)
            else {
                unreachable!()
            };
            network.action.owning_network = root;
            network.action.action_index = index;
        }
        Ok(())
    }

    pub fn load_named_parameters_from_document(&mut self) {
        self.session.named_parameters = model_network_parameters(&self.session.document);
    }

    pub fn load_parametric_constraints_from_document(&mut self) {
        self.session.parametric_constraints.clear();
        // Dynamic dimensions read from the file get their screen size on the
        // first tick after the view is known.
        self.parametrics.dynamic_dimension_camera_gen = None;
        let owners: Vec<_> = self
            .session.document
            .block_records
            .iter()
            .map(|record| record.handle)
            .collect();
        let dictionary_owners = super::block_authoring::DictionaryOwners::publish(&self.session.document);
        for owner in owners {
            if let Some(set) =
                native_constraint_set(&self.session.document, owner, &mut self.session.named_parameters)
            {
                self.session.parametric_constraints.push(set);
            }
        }
        drop(dictionary_owners);
        // Whole-set replace (file open / reload): covers the DWG-import
        // `enabled` / `axis_direction` / `distance_direction` / `angle_sector`
        // writes, which happen on the local set during decode.
        self.bump_constraints_epoch();
        self.import_sweep_expression_links();
        self.refresh_hidden_dynamic_dimensions();
    }

    /// A freshly opened drawing already holds the graph we just decoded.
    /// Record its model so an unrelated first edit does not rewrite it.
    pub fn mark_loaded_native_graph_current(&mut self) {
        self.parametrics.native_graph_fingerprint = Some(self.constraint_model_fingerprint());
    }

    /// Makes the standard associative graph match the live command model.
    ///
    /// Primary consumers flush with this call itself (save/export,
    /// parameter and constraint commands, undo replay when the constraint
    /// model changed); `bump_entities` also calls it whenever the stored
    /// model fingerprint no longer matches.
    /// `pub` so external benches can drive the same flush point.
    pub fn sync_native_parametric_graph(&mut self) {
        self.sync_native_parametric_graph_inner();
        // Recorded after the rebuild, not before: the rebuild itself can
        // adopt graph variables into `named_parameters`
        // (`native_constraint_set` inside), so the stored hash must reflect
        // the post-sync state to compare equal on the next unchanged edit.
        self.parametrics.native_graph_fingerprint = Some(self.constraint_model_fingerprint());
    }

    /// The scopes among `owners` whose network has to be written anew, each with
    /// what stays of its old one, and the stored networks kept as they are.
    fn scopes_to_rebuild(
        &mut self,
        owners: Vec<Handle>,
        model_owner: Handle,
    ) -> (Vec<ScopeRebuild>, Vec<Handle>) {
        // Whether each owner already holds a network is a read of the
        // untouched document, and a drawing can have tens of thousands of
        // block definitions, so ask for all of them across the cores first.
        let existing_networks: Vec<bool> = {
            use crate::par::prelude::*;
            owners
                .par_iter()
                .map(|&owner| native_scope_network_handle(&self.session.document, owner).is_some())
                .collect()
        };
        let raw_dependents = networks_raw_objects_depend_on(&self.session.document);
        let mut kept_networks = Vec::new();
        let mut scopes = Vec::new();
        for (owner, existing) in owners.into_iter().zip(existing_networks) {
            let runtime = self
                .session.parametric_constraints
                .iter()
                .find(|set| set.scope.owner_handle(&self.session.document) == owner)
                .cloned();
            if existing {
                if let Some(network) = stored_network_to_keep(
                    &self.session.document,
                    owner,
                    runtime.as_ref(),
                    &self.session.named_parameters,
                    &raw_dependents,
                ) {
                    kept_networks.push(network);
                    continue;
                }
            }
            let set = match runtime {
                Some(set) => Some(set),
                None if existing => {
                    native_constraint_set(&self.session.document, owner, &mut self.session.named_parameters)
                }
                None => None,
            };
            if set.is_none()
                && !existing
                && (owner != model_owner
                    || (self.session.named_parameters.is_empty() && !has_pending_surfaces(&self.session.document)))
            {
                continue;
            }
            if let Some(set) = &set {
                sync_retained_group_constraints(&mut self.session.document, set);
            }
            let preserved = detach_preserved_scope(&mut self.session.document, owner);
            let mut set = set.unwrap_or_else(|| {
                if owner == model_owner {
                    ParametricConstraintSet::new(ParametricScope::ModelSpace)
                } else {
                    ParametricConstraintSet::new(ParametricScope::Block(owner))
                }
            });
            set.constraints.retain(|constraint| {
                constraint
                    .native_origin
                    .is_none_or(|origin| !preserved.groups.contains(&origin.group))
            });
            for constraint in &mut set.constraints {
                constraint.native_origin = None;
            }
            scopes.push(ScopeRebuild {
                owner,
                set,
                preserved,
            });
        }
        (scopes, kept_networks)
    }

    fn sync_native_parametric_graph_inner(&mut self) {
        let mut owners: Vec<_> = self
            .session.document
            .block_records
            .iter()
            .map(|record| record.handle)
            .collect();
        for set in &self.session.parametric_constraints {
            let owner = set.scope.owner_handle(&self.session.document);
            if !owner.is_null() && !owners.contains(&owner) {
                owners.push(owner);
            }
        }
        let model_owner = self.session.document.header.model_space_block_handle;
        if !owners.contains(&model_owner) {
            owners.push(model_owner);
        }

        let (scopes, kept_networks) = self.scopes_to_rebuild(owners, model_owner);
        if scopes.is_empty() {
            return;
        }

        ensure_associative_classes_registered(&mut self.session.document);
        let global_dictionary = ensure_global_network_dictionary(&mut self.session.document);
        remove_dictionary_entry(
            &mut self.session.document,
            global_dictionary,
            NETWORK_DICTIONARY_KEY,
        );
        let root_network_handle = self.session.document.allocate_handle();
        let mut child_networks = Vec::new();
        let rebuilt_scopes = scopes.len();
        for (index, scope) in scopes.into_iter().enumerate() {
            let ScopeRebuild {
                owner,
                set,
                preserved,
            } = scope;
            let parameters = if set.local_parameters.is_empty() {
                &self.session.named_parameters
            } else {
                &set.local_parameters
            };
            if let Some(handle) = materialize_scope(
                &mut self.session.document,
                owner,
                &set,
                parameters,
                NetworkSlot {
                    root: root_network_handle,
                    action_index: index as i32 + 1,
                },
                preserved,
                owner == model_owner,
            ) {
                child_networks.push(handle);
            }
        }
        // The kept networks go under the new root after the rebuilt ones,
        // unchanged apart from where they sit in it.
        for (offset, network) in kept_networks.into_iter().enumerate() {
            if let Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Network(kept),
                ..
            })) = self.session.document.objects.get_mut(&network)
            {
                kept.action.owning_network = root_network_handle;
                kept.action.action_index = (rebuilt_scopes + offset) as i32 + 1;
                child_networks.push(network);
            }
        }
        if child_networks.is_empty() {
            return;
        }

        let root_network = AssociativeObject {
            handle: root_network_handle,
            owner: global_dictionary,
            reactors: vec![global_dictionary],
            dxf_name: "ACDBASSOCNETWORK".to_string(),
            cpp_class_name: "AcDbAssocNetwork".to_string(),
            data: AssociativeData::Network(Box::new(AssocNetwork {
                action: AssocAction {
                    class_version: 2,
                    ..Default::default()
                },
                network_version: 0,
                network_action_index: child_networks.len() as i32,
                actions: child_networks
                    .into_iter()
                    .map(|dependency| AssocActionDependency {
                        is_owned: false,
                        dependency,
                    })
                    .collect(),
                owned_actions: Vec::new(),
            })),
            ..Default::default()
        };
        self.session.document
            .objects
            .insert(root_network_handle, ObjectType::Associative(root_network));
        set_dictionary_entry(
            &mut self.session.document,
            global_dictionary,
            NETWORK_DICTIONARY_KEY,
            root_network_handle,
        );
    }

    /// Content hash of everything `sync_native_parametric_graph_inner`
    /// materializes the standard associative graph from: both parameter
    /// tables plus, per scope, the constraints' complete state, the scope's
    /// local parameters, its dimension links, and its retained groups.
    ///
    /// Geometry edits change none of these, so the per-edit path can skip
    /// the rebuild when this hash still equals the one recorded by the last
    /// sync, while any constraint add/remove/toggle/value edit or parameter
    /// change diverges it and syncs on that same bump — which is what
    /// keeps constraint commands (no explicit flush of their own) working.
    /// Derived caches (`dof`, `conflicts`, the lazy indexes) are excluded:
    /// the solver refreshes them every solve and they never feed the graph.
    pub(super) fn constraint_model_fingerprint(&self) -> u64 {
        // FxHasher throughout: the fingerprint is only equality-compared
        // in-session against the last sync's (see fn doc above).
        let mut hasher = FxHasher::default();
        hash_parameter_table(&self.session.named_parameters, &mut hasher);
        for set in &self.session.parametric_constraints {
            hash_constraint_set(set, &mut hasher);
        }
        hasher.finish()
    }
}

/// Hashes one scope's share of the model `constraint_model_fingerprint`
/// covers. Dimension links fold commutatively (wrapping add of per-link
/// hashes, plus the count), so two sets with the same links hash alike
/// whatever order their maps hold them in.
fn hash_constraint_set(set: &ParametricConstraintSet, hasher: &mut FxHasher) {
    set.scope.hash(hasher);
    for constraint in &set.constraints {
        constraint.id.hash(hasher);
        (constraint.kind as u16).hash(hasher);
        constraint.refs.hash(hasher);
        match &constraint.driving_param {
            None => 0u8.hash(hasher),
            Some(DrivingValue::Literal(value)) => {
                1u8.hash(hasher);
                value.to_bits().hash(hasher);
            }
            Some(DrivingValue::Named(name)) => {
                2u8.hash(hasher);
                name.hash(hasher);
            }
        }
        constraint.enabled.hash(hasher);
        match constraint.native_origin {
            None => 0u8.hash(hasher),
            Some(origin) => {
                1u8.hash(hasher);
                origin.group.hash(hasher);
                origin.node.hash(hasher);
            }
        }
        constraint.rigid_points.len().hash(hasher);
        for (reference, point) in &constraint.rigid_points {
            reference.hash(hasher);
            hash_vector(point, hasher);
        }
        constraint.distance_direction_type.hash(hasher);
        match constraint.distance_direction {
            None => 0u8.hash(hasher),
            Some(direction) => {
                1u8.hash(hasher);
                hash_vector(&direction, hasher);
            }
        }
        match constraint.axis_direction {
            None => 0u8.hash(hasher),
            Some(direction) => {
                1u8.hash(hasher);
                hash_vector(&direction, hasher);
            }
        }
        constraint.angle_sector.hash(hasher);
    }
    hash_parameter_table(&set.local_parameters, hasher);
    // Commutative fold over the dimension links: same partition as the old
    // collect+sort+sequential hash, without the per-bump allocation/sort.
    set.dimensions.len().hash(hasher);
    let mut combined: u64 = 0;
    for (id, dimension) in &set.dimensions {
        let mut entry = FxHasher::default();
        id.hash(&mut entry);
        dimension.hash(&mut entry);
        combined = combined.wrapping_add(entry.finish());
    }
    combined.hash(hasher);
    set.retained_standard_groups.hash(hasher);
}

fn constraint_set_hash(set: &ParametricConstraintSet) -> u64 {
    let mut hasher = FxHasher::default();
    hash_constraint_set(set, &mut hasher);
    hasher.finish()
}

/// The networks whose variables an object kept only as its raw record lists
/// as a reactor. Such an object reaches the variables by handle and cannot be
/// re-pointed, so rebuilding the network under new handles would leave it
/// pointing at erased objects. BricsCAD keeps the visibility states and other
/// parameters of its parametric blocks this way: its own objects, which this
/// program reads as raw records, read and drive the block's variables.
fn networks_raw_objects_depend_on(document: &Document) -> FxHashSet<Handle> {
    document
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Associative(AssociativeObject {
                reactors,
                data: AssociativeData::Variable(variable),
                ..
            }) if reactors.iter().any(|reactor| {
                matches!(
                    document.objects.get(reactor),
                    Some(ObjectType::Unknown { .. })
                )
            }) =>
            {
                Some(variable.action.owning_network)
            }
            _ => None,
        })
        .collect()
}

/// The stored network of `owner` when it is written back as it was read: raw
/// objects depend on it (see `networks_raw_objects_depend_on`) and the
/// editor's model of the scope still equals the one the network holds. For
/// model space that includes the drawing's parameter table, which is read
/// from the model-space network. A scope the user changed is rebuilt as
/// before.
fn stored_network_to_keep(
    document: &Document,
    owner: Handle,
    runtime: Option<&ParametricConstraintSet>,
    named_parameters: &ParameterTable,
    raw_dependents: &FxHashSet<Handle>,
) -> Option<Handle> {
    if raw_dependents.is_empty() {
        return None;
    }
    let network = native_scope_network_handle(document, owner)?;
    if !raw_dependents.contains(&network) {
        return None;
    }
    let mut parameters = if owner == document.header.model_space_block_handle {
        let loaded = loaded_named_parameters(document);
        if has_pending_surfaces(document) || *named_parameters != loaded {
            return None;
        }
        loaded
    } else {
        // A block scope reads its parameters into a table of its own.
        ParameterTable::new()
    };
    let Some(runtime) = runtime else {
        return Some(network);
    };
    let stored = native_constraint_set(document, owner, &mut parameters)?;
    (constraint_set_hash(runtime) == constraint_set_hash(&stored)).then_some(network)
}

/// The drawing's parameter table as opening the drawing builds it: the
/// variables of the model-space network, then whatever reading each scope's
/// constraints adopts into it.
fn loaded_named_parameters(document: &Document) -> ParameterTable {
    let mut parameters = model_network_parameters(document);
    for record in document.block_records.iter() {
        native_constraint_set(document, record.handle, &mut parameters);
    }
    parameters
}

/// The named variables of the model-space network as a parameter table.
fn model_network_parameters(document: &Document) -> ParameterTable {
    let mut parameters = ParameterTable::new();
    let Some(model_network) =
        native_scope_network_handle(document, document.header.model_space_block_handle)
    else {
        return parameters;
    };
    let mut variables: Vec<_> = document
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Associative(AssociativeObject {
                handle,
                data: AssociativeData::Variable(variable),
                ..
            }) if variable.action.owning_network == model_network => Some((*handle, variable)),
            _ => None,
        })
        .collect();
    variables.sort_by_key(|(handle, _)| handle.value());
    for (_, variable) in variables {
        let source = if variable.expression.trim().is_empty() {
            numeric_value(&variable.value).map(|value| value.to_string())
        } else {
            Some(variable.expression.clone())
        };
        if let Some(source) = source {
            let _ = parameters.set(&variable.name, &source);
        }
    }
    parameters
}

/// Hashes a parameter table in insertion order: each parameter's name,
/// formula source, and description.
fn hash_parameter_table(table: &ParameterTable, hasher: &mut FxHasher) {
    for parameter in table.iter() {
        parameter.name.hash(hasher);
        parameter.source.hash(hasher);
        table.description(&parameter.name).hash(hasher);
    }
}

/// `Vector3` has no `Hash`; exact bits keep -0.0 distinct from 0.0 so a
/// direction flip is still a change.
fn hash_vector(vector: &Vector3, hasher: &mut FxHasher) {
    vector.x.to_bits().hash(hasher);
    vector.y.to_bits().hash(hasher);
    vector.z.to_bits().hash(hasher);
}

#[cfg(test)]
mod raw_dependents_tests;
#[cfg(test)]
mod user_parameter_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod region_manager_tests;
