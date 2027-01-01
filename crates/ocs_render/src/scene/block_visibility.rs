//! Visibility states of a dynamic block, authored in the Block Editor and
//! stored the way the format keeps them: a BLOCKVISIBILITYPARAMETER in the
//! block's `ACAD_ENHANCEDBLOCK` evaluation graph (with its grip and the
//! grip's two location expressions), `AcDbBlockRepETag` tags on the
//! definition and on each of its objects, and, behind every reference that
//! shows a state other than the definition's, an evaluated `*U` copy tagged
//! `AcDbBlockRepBTag` and linked back by `AcDbBlockRepresentationData`.
//!
//! The definition itself shows the first state, so a reference to it needs
//! no copy until another state is picked for it.

use document::objects::{
    BlockElement, BlockEvalExpression, BlockEvalValue, BlockGrip, BlockGripExpression,
    BlockParameterPropertyInfo, BlockRepresentationData, BlockVisibilityParameter,
    BlockVisibilityState, DynamicBlockData, ObjectType,
};
use document::types::Vector3;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};

use super::Scene;

use super::block_authoring::*;

/// Gives `target`'s members the draw order their `source` members have
/// (`pairs` = source member → target member), so a representation keeps
/// a wipeout the definition sent behind its lines behind them too (#4838).
/// Members that already draw in that order by handle need no table.
pub(crate) fn follow_draw_order(
    doc: &mut Document,
    source: Handle,
    target: Handle,
    pairs: &[(Handle, Handle)],
) {
    let table_of = |doc: &Document, block: Handle| {
        doc.objects.iter().find_map(|(handle, object)| match object {
            ObjectType::SortEntitiesTable(t) if t.block_owner_handle == block => Some(*handle),
            _ => None,
        })
    };
    let order = match table_of(doc, source).and_then(|h| doc.objects.get(&h)) {
        Some(ObjectType::SortEntitiesTable(t)) => Some(t),
        _ => None,
    };
    let key = |from: Handle| order.map_or(from, |t| t.effective_sort_handle(from)).value();
    let mut ranked: Vec<(u64, Handle)> = pairs.iter().map(|&(from, to)| (key(from), to)).collect();
    ranked.sort_by_key(|&(key, to)| (key, to.value()));
    let mut slots: Vec<Handle> = pairs.iter().map(|&(_, to)| to).collect();
    slots.sort_by_key(|h| h.value());
    let existing = table_of(doc, target);
    if ranked.iter().zip(&slots).all(|((_, to), slot)| to == slot) {
        if let Some(ObjectType::SortEntitiesTable(t)) = existing.and_then(|h| doc.objects.get_mut(&h)) {
            t.clear();
        }
        return;
    }
    let handle = existing.unwrap_or_else(|| {
        let xdict = doc.ensure_extension_dictionary(target);
        let handle = doc.allocate_handle();
        let mut table = document::objects::SortEntitiesTable::for_block(target);
        table.handle = handle;
        table.owner_handle = xdict;
        doc.objects.insert(handle, ObjectType::SortEntitiesTable(table));
        if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&xdict) {
            d.entries
                .retain(|(k, _)| !k.eq_ignore_ascii_case(document::objects::SortEntitiesTable::DICTIONARY_KEY));
            d.add_entry(document::objects::SortEntitiesTable::DICTIONARY_KEY, handle);
        }
        handle
    });
    if let Some(ObjectType::SortEntitiesTable(t)) = doc.objects.get_mut(&handle) {
        t.clear();
        for ((_, to), slot) in ranked.into_iter().zip(slots) {
            if to != slot {
                t.add_entry(to, slot);
            }
        }
    }
}

impl Scene {
    /// BVMODE and BVSHOW picking reveal only state-controlled members of BEDIT.
    pub fn visibility_revealed(&self, handle: Handle) -> bool {
        if self
            .session.document
            .get_entity(handle)
            .is_some_and(|entity| super::block_construction::is_construction(entity.common()))
        {
            return self.construction_revealed(handle);
        }
        self.session.visibility.block_visibility_reveal
            && self.block_edit.block_edit_block.is_some_and(|definition| {
                self.session.document.get_entity(handle).is_some_and(|entity| {
                    entity.common().owner_handle == definition && entity.common().invisible
                }) && parameter(&self.session.document, definition)
                    .is_some_and(|parameter| parameter.all_blocks.contains(&handle))
            })
    }

    pub fn visibility_reveal_handles(&self) -> rustc_hash::FxHashSet<Handle> {
        let mut handles: rustc_hash::FxHashSet<Handle> = self
            .block_edit.block_edit_block
            .and_then(|definition| parameter(&self.session.document, definition))
            .filter(|_| self.session.visibility.block_visibility_reveal)
            .map(|parameter| {
                parameter
                    .all_blocks
                    .iter()
                    .copied()
                    .filter(|handle| self.visibility_revealed(*handle))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(definition) = self.block_edit.block_edit_block {
            if let Some(record) = self
                .session.document
                .block_records
                .iter()
                .find(|record| record.handle == definition)
            {
                handles.extend(
                    record
                        .entity_handles
                        .iter()
                        .copied()
                        .filter(|handle| self.construction_revealed(*handle)),
                );
            }
        }
        handles
    }

    pub fn display_entity_invisible(
        &self,
        common: &document::entities::EntityCommon,
    ) -> bool {
        if super::block_construction::is_construction(common) {
            return !self.construction_revealed(common.handle);
        }
        common.invisible
            && !self.visibility_revealed(common.handle)
            && !self.session.is_revealed(common.handle)
    }

    fn visibility_reveal_member_handles(&self) -> Vec<Handle> {
        let Some(definition) = self.block_edit.block_edit_block else {
            return Vec::new();
        };
        let Some(param) = parameter(&self.session.document, definition) else {
            return Vec::new();
        };
        param
            .all_blocks
            .iter()
            .copied()
            .filter(|&handle| {
                self.session.document.get_entity(handle).is_some_and(|entity| {
                    let common = entity.common();
                    common.owner_handle == definition
                        && common.invisible
                        && !super::block_construction::is_construction(common)
                })
            })
            .collect()
    }

    pub fn set_block_visibility_reveal(&mut self, reveal: bool) {
        if self.session.visibility.block_visibility_reveal != reveal {
            self.session.visibility.block_visibility_reveal = reveal;
            let affected = self.visibility_reveal_member_handles();
            if !affected.is_empty() {
                self.recolor_meshes_for_handles(&affected);
                let changes: Vec<(Handle, super::ChangeKind)> = affected
                    .into_iter()
                    .map(|h| (h, super::ChangeKind::Modified))
                    .collect();
                self.bump_entities_restyled(&changes);
            }
        }
    }
}

/// (DXF name, class, DWG maintenance version) of the classes used here.
const CLASSES: &[(&str, &str, i32)] = &[
    ("ACAD_EVALUATION_GRAPH", "AcDbEvalGraph", 55),
    (
        "BLOCKVISIBILITYPARAMETER",
        "AcDbBlockVisibilityParameter",
        55,
    ),
    ("BLOCKVISIBILITYGRIP", "AcDbBlockVisibilityGrip", 55),
    ("BLOCKGRIPLOCATIONCOMPONENT", "AcDbBlockGripExpr", 20),
    (
        "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION",
        "AcDbDynamicBlockPurgePreventer",
        61,
    ),
    (
        "ACDB_BLOCKREPRESENTATION_DATA",
        "AcDbBlockRepresentationData",
        58,
    ),
];

/// The visibility parameter of block definition `definition`.
pub fn parameter(document: &Document, definition: Handle) -> Option<&BlockVisibilityParameter> {
    document.block_visibility_param_for_def(definition)
}

/// Store an edited parameter in the document and its lookup view.
pub fn store(document: &mut Document, parameter: BlockVisibilityParameter) {
    document
        .block_visibility_params
        .insert(parameter.handle, parameter.clone());
    document.objects.insert(
        parameter.handle,
        ObjectType::BlockVisibilityParameter(Box::new(parameter)),
    );
}

/// Commit a staged state list while retaining the parameter's graph and identity.
pub fn replace_states(
    document: &mut Document,
    definition: Handle,
    edited: BlockVisibilityParameter,
) {
    debug_assert_eq!(
        parameter(document, definition).map(|p| p.handle),
        Some(edited.handle)
    );
    store(document, edited);
    tag_members(document, definition);
}

/// Why another visibility parameter cannot be placed in this definition.
/// Existing evaluation graphs must be composed, never replaced by a new graph.
pub fn placement_error(document: &Document, definition: Handle) -> Option<&'static str> {
    if parameter(document, definition).is_some() {
        return Some("This block already has a visibility parameter.");
    }
    super::block_authoring::graph(document, definition).err()
}

/// Make block definition `definition` dynamic with a visibility parameter
/// whose grip sits at `location`, one state showing every object. Returns
/// the parameter, or the one the block has already.
pub fn create(document: &mut Document, definition: Handle, location: Vector3) -> Option<Handle> {
    if let Some(existing) = parameter(document, definition) {
        return Some(existing.handle);
    }
    if placement_error(document, definition).is_some()
        || !location.x.is_finite()
        || !location.y.is_finite()
        || !location.z.is_finite()
    {
        return None;
    }
    let (graph, slots) = super::block_authoring::prepare(document, definition).ok()?;
    register_classes(document, CLASSES);
    let [parameter, grip, x, y] = [(); 4].map(|_| document.allocate_handle());
    // The copy matches governed objects by their representation tag and drops
    // the untagged ones, and preparing only tags when the graph is new, so a
    // definition that already carries a graph is tagged here.
    super::block_authoring::tag_members(document, definition);
    // The state set governs the objects the definition itself leaves on screen.
    // A member hidden at the definition level stays outside the set: a state
    // hides what the set governs and does not name, so admitting it would put
    // an object the definition owns under the state's rule, and the reveal
    // display would offer it as a state-hidden object.
    let members: Vec<Handle> = definition_members(document, definition)
        .into_iter()
        .filter(|(_, shown)| *shown)
        .map(|(handle, _)| handle)
        .collect();

    store(
        document,
        BlockVisibilityParameter {
            handle: parameter,
            owner: graph,
            eval_parent_id: BlockEvalExpression::NO_PARENT,
            eval_major: MAJOR,
            eval_minor: MINOR,
            eval_value_code: NO_VALUE,
            eval_value: BlockEvalValue::None,
            eval_node_id: slots.eval,
            element_name: "Visibility State".to_string(),
            element_major: MAJOR,
            element_minor: MINOR,
            element_eed_1071: 0,
            show_properties: true,
            chain_actions: false,
            name: "Visibility1".to_string(),
            description: String::new(),
            def_point: location,
            property_info: [
                BlockParameterPropertyInfo::default(),
                BlockParameterPropertyInfo::default(),
            ],
            property_info_count: slots.eval + 1,
            is_initialized: true,
            unknown_bool: false,
            all_blocks: members.clone(),
            states: vec![BlockVisibilityState {
                name: "VisibilityState0".to_string(),
                visible_blocks: members,
                ..Default::default()
            }],
        },
    );
    let grip_object = dynamic(
        grip,
        graph,
        "BLOCKVISIBILITYGRIP",
        "AcDbBlockVisibilityGrip",
        DynamicBlockData::VisibilityGrip(BlockGrip {
            element: BlockElement {
                eval: expression(slots.eval + 1, NO_VALUE, BlockEvalValue::None),
                name: "Grip".to_string(),
                major: MAJOR,
                minor: MINOR,
                eed_1071: 0,
            },
            flags_91: slots.eval + 2,
            flags_92: slots.eval + 3,
            location,
            insert_cycling: false,
            insert_cycling_weight: -1,
        }),
    );
    document
        .objects
        .insert(grip, ObjectType::DynamicBlock(grip_object));
    for (handle, node, axis) in [
        (x, slots.eval + 2, "UpdatedX"),
        (y, slots.eval + 3, "UpdatedY"),
    ] {
        let component = dynamic(
            handle,
            graph,
            "BLOCKGRIPLOCATIONCOMPONENT",
            "AcDbBlockGripExpr",
            DynamicBlockData::GripLocationComponent(BlockGripExpression {
                eval: expression(node, 40, BlockEvalValue::Real(0.0)),
                grip_type: slots.eval,
                expression: axis.to_string(),
            }),
        );
        document
            .objects
            .insert(handle, ObjectType::DynamicBlock(component));
    }
    super::block_authoring::append(document, graph, slots, [parameter, grip, x, y]).ok()?;
    Some(parameter)
}

/// Carry the parameter and its grip through a change of definition coordinates.
/// Expressions read UpdatedX/UpdatedY from the parameter; their cached scalar
/// values are not geometry and must not receive the point transform.
pub fn reframe(
    document: &mut Document,
    definition: Handle,
    transform: &document::types::Transform,
) -> usize {
    let Some(mut parameter) = parameter(document, definition).cloned() else {
        return 0;
    };
    parameter.def_point = transform.apply(parameter.def_point);
    let graph = parameter.owner;
    let handle = parameter.handle;
    match document.objects.get_mut(&handle) {
        Some(ObjectType::BlockVisibilityParameter(stored)) => {
            stored.def_point = parameter.def_point
        }
        Some(ObjectType::DynamicBlock(object)) => {
            if let DynamicBlockData::VisibilityParameter(stored) = &mut object.data {
                stored.def_point = parameter.def_point;
            }
        }
        _ => {}
    }
    document.block_visibility_params.insert(handle, parameter);
    let mut changed = 1;
    for object in document.objects.values_mut() {
        if let ObjectType::DynamicBlock(object) = object {
            if object.owner == graph {
                if let DynamicBlockData::VisibilityGrip(grip) = &mut object.data {
                    grip.location = transform.apply(grip.location);
                    changed += 1;
                }
            }
        }
    }
    changed
}

/// The names of the states of `parameter`, in list order.
pub fn state_names(document: &Document, parameter: Handle) -> Vec<String> {
    match document.objects.get(&parameter) {
        Some(ObjectType::BlockVisibilityParameter(parameter)) => parameter
            .states
            .iter()
            .map(|state| state.name.clone())
            .collect(),
        _ => Vec::new(),
    }
}

fn edit<R>(
    document: &mut Document,
    parameter: Handle,
    change: impl FnOnce(&mut BlockVisibilityParameter) -> R,
) -> Option<R> {
    let Some(ObjectType::BlockVisibilityParameter(current)) = document.objects.get(&parameter)
    else {
        return None;
    };
    let mut edited = current.clone();
    let result = change(&mut edited);
    store(document, *(edited));
    Some(result)
}

/// Add state `name`, showing what state `like` shows. Returns its index, or
/// `None` when the name is taken.
pub fn add_state(
    document: &mut Document,
    parameter: Handle,
    name: &str,
    like: usize,
) -> Option<usize> {
    edit(document, parameter, |parameter| {
        if parameter
            .states
            .iter()
            .any(|state| state.name.eq_ignore_ascii_case(name))
        {
            return None;
        }
        let visible_blocks = parameter
            .states
            .get(like)
            .map(|state| state.visible_blocks.clone())
            .unwrap_or_default();
        parameter.states.push(BlockVisibilityState {
            name: name.to_string(),
            visible_blocks,
            visible_params: Vec::new(),
        });
        Some(parameter.states.len() - 1)
    })
    .flatten()
}

/// How a new state treats objects the visibility parameter did not govern yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewStateVisibility {
    Keep,
    Show,
    Hide,
}

impl std::fmt::Display for NewStateVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            crate::t!(match self {
                Self::Keep => "Keep current visibility",
                Self::Show => "Show all objects",
                Self::Hide => "Hide all objects",
            })
            .as_ref(),
        )
    }
}

/// Every object of `definition`, paired with whether it is currently visible.
pub fn definition_members(document: &Document, definition: Handle) -> Vec<(Handle, bool)> {
    document
        .block_records
        .iter()
        .find(|record| record.handle == definition)
        .map(|record| {
            record
                .entity_handles
                .iter()
                .map(|&handle| {
                    let visible = document
                        .get_entity(handle)
                        .is_some_and(|entity| !entity.common().invisible);
                    (handle, visible)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Append state `name`, starting from state `like`. `Show`/`Hide` govern
/// every member: a member not governed before is shown in the states that
/// already exist, as it was, and the new state shows all of them or none.
/// Returns false when the name is taken.
pub fn append_state(
    parameter: &mut BlockVisibilityParameter,
    name: &str,
    like: usize,
    mode: NewStateVisibility,
    members: &[(Handle, bool)],
) -> bool {
    if parameter
        .states
        .iter()
        .any(|state| state.name.eq_ignore_ascii_case(name))
    {
        return false;
    }
    let mut new = parameter.states.get(like).cloned().unwrap_or_default();
    new.name = name.to_string();
    if mode != NewStateVisibility::Keep {
        for &(handle, visible) in members {
            if parameter.all_blocks.contains(&handle) {
                continue;
            }
            parameter.all_blocks.push(handle);
            if visible {
                for old in &mut parameter.states {
                    old.visible_blocks.push(handle);
                }
            }
        }
        new.visible_blocks = if mode == NewStateVisibility::Show {
            parameter.all_blocks.clone()
        } else {
            Vec::new()
        };
    }
    parameter.states.push(new);
    true
}

/// Add state `name` through the document, with the visibility `mode` asks for.
pub fn add_state_with(
    document: &mut Document,
    definition: Handle,
    parameter: Handle,
    name: &str,
    like: usize,
    mode: NewStateVisibility,
) -> Option<usize> {
    let members = definition_members(document, definition);
    edit(document, parameter, |parameter| {
        append_state(parameter, name, like, mode, &members).then(|| parameter.states.len() - 1)
    })
    .flatten()
}

/// Rename state `index`; false when the new name is taken.
pub fn rename_state(document: &mut Document, parameter: Handle, index: usize, name: &str) -> bool {
    edit(document, parameter, |parameter| {
        let taken = parameter
            .states
            .iter()
            .enumerate()
            .any(|(other, state)| other != index && state.name.eq_ignore_ascii_case(name));
        match parameter.states.get_mut(index) {
            Some(state) if !taken => {
                state.name = name.to_string();
                true
            }
            _ => false,
        }
    })
    .unwrap_or(false)
}

/// Delete state `index`; the last state stays.
pub fn delete_state(document: &mut Document, parameter: Handle, index: usize) -> bool {
    edit(document, parameter, |parameter| {
        if parameter.states.len() <= 1 || index >= parameter.states.len() {
            return false;
        }
        parameter.states.remove(index);
        true
    })
    .unwrap_or(false)
}

/// Show (`visible`) or hide `handles` in state `index`. An object the
/// parameter did not govern yet is shown in every other state, as it was.
pub fn set_visible(
    document: &mut Document,
    parameter: Handle,
    index: usize,
    handles: &[Handle],
    visible: bool,
) {
    let definition = owner_definition(document, parameter);
    edit(document, parameter, |parameter| {
        for &handle in handles {
            if !parameter.all_blocks.contains(&handle) {
                parameter.all_blocks.push(handle);
                for state in &mut parameter.states {
                    state.visible_blocks.push(handle);
                }
            }
            let Some(state) = parameter.states.get_mut(index) else {
                continue;
            };
            state.visible_blocks.retain(|other| *other != handle);
            if visible {
                state.visible_blocks.push(handle);
            }
        }
    });
    if let Some(definition) = definition {
        tag_members(document, definition);
    }
}

/// An object drawn while state `index` is current joins that state: it is
/// shown there and every other state hides it. Only an object the definition
/// leaves on screen joins the set, and only when it is one of its members.
pub fn admit_member(
    document: &mut Document,
    definition: Handle,
    handle: Handle,
    index: usize,
) {
    if !definition_members(document, definition)
        .iter()
        .any(|(member, _)| *member == handle)
    {
        return;
    }
    let Some(current) = parameter(document, definition).cloned() else {
        return;
    };
    let shown = document.get_entity(handle).is_some_and(|entity| {
        !entity.common().invisible && !super::block_construction::is_construction(entity.common())
    });
    if !shown || current.all_blocks.contains(&handle) {
        return;
    }
    let index = if index < current.states.len() {
        index
    } else {
        shown_state(document, current.handle)
    };
    edit(document, current.handle, |parameter| {
        parameter.all_blocks.push(handle);
        if let Some(state) = parameter.states.get_mut(index) {
            state.visible_blocks.push(handle);
        }
    });
}

/// The block definition `parameter` belongs to (graph, dictionary, record).
fn owner_definition(document: &Document, parameter: Handle) -> Option<Handle> {
    let graph = match document.objects.get(&parameter)? {
        ObjectType::BlockVisibilityParameter(parameter) => parameter.owner,
        _ => return None,
    };
    let dictionary = match document.objects.get(&graph)? {
        ObjectType::DynamicBlock(graph) => graph.owner,
        _ => return None,
    };
    match document.objects.get(&dictionary)? {
        ObjectType::Dictionary(dictionary) => Some(dictionary.owner),
        _ => None,
    }
}

/// Show the definition's objects as state `index` does.
pub fn apply_state(document: &mut Document, parameter: Handle, index: usize) {
    let _ = apply_state_changes(document, parameter, index);
}

/// Apply visibility state `index` and return the handles of entities whose
/// `invisible` flag changed.
pub fn apply_state_changes(
    document: &mut Document,
    parameter: Handle,
    index: usize,
) -> Vec<Handle> {
    let Some(ObjectType::BlockVisibilityParameter(current)) = document.objects.get(&parameter)
    else {
        return Vec::new();
    };
    let Some(state) = current.states.get(index) else {
        return Vec::new();
    };
    let shown: Vec<(Handle, bool)> = current
        .all_blocks
        .iter()
        .map(|handle| (*handle, state.visible_blocks.contains(handle)))
        .collect();
    let mut changed = Vec::new();
    for (handle, visible) in shown {
        if let Some(entity) = document.get_entity_mut(handle) {
            let next_invisible =
                !visible || super::block_construction::is_construction(entity.common());
            let common = entity.common_mut();
            if common.invisible != next_invisible {
                common.invisible = next_invisible;
                changed.push(handle);
            }
        }
    }
    changed
}

/// Per-member rule of state `index`, in definition member order. A member the
/// parameter does not govern is `None`: a state decides only what its set
/// controls, so everything else stays as the definition shows it.
pub fn state_visibility(document: &Document, parameter: Handle, index: usize) -> Vec<Option<bool>> {
    let Some(ObjectType::BlockVisibilityParameter(parameter)) = document.objects.get(&parameter)
    else {
        return Vec::new();
    };
    let Some(state) = parameter.states.get(index) else {
        return Vec::new();
    };
    let Some(definition) = owner_definition(document, parameter.handle) else {
        return Vec::new();
    };
    members(document, definition)
        .into_iter()
        .map(|handle| {
            parameter
                .all_blocks
                .contains(&handle)
                .then(|| state.visible_blocks.contains(&handle))
        })
        .collect()
}

/// The state whose objects are the ones the definition shows now.
pub fn shown_state(document: &Document, parameter: Handle) -> usize {
    let Some(ObjectType::BlockVisibilityParameter(parameter)) = document.objects.get(&parameter)
    else {
        return 0;
    };
    parameter
        .states
        .iter()
        .position(|state| {
            parameter.all_blocks.iter().all(|handle| {
                let shown = document
                    .get_entity(*handle)
                    .is_some_and(|entity| !entity.common().invisible);
                if document.get_entity(*handle).is_some_and(|entity| {
                    super::block_construction::is_construction(entity.common())
                }) {
                    return true;
                }
                shown == state.visible_blocks.contains(handle)
            })
        })
        .unwrap_or(0)
}

/// After the Block Editor: drop objects that were erased, tag new ones and
/// leave the definition showing its first state.
pub fn finish_editing(document: &mut Document, definition: Handle) {
    let Some(handle) = parameter(document, definition).map(|parameter| parameter.handle) else {
        return;
    };
    let live: Vec<Handle> = members(document, definition);
    edit(document, handle, |parameter| {
        parameter.all_blocks.retain(|handle| live.contains(handle));
        for state in &mut parameter.states {
            state.visible_blocks.retain(|handle| live.contains(handle));
        }
    });
    tag_members(document, definition);
    apply_state(document, handle, 0);
}

impl Scene {
    /// Give a reference to a dynamic definition its own evaluated copy, so a
    /// state picked for it leaves the definition and the other references
    /// alone. A copy shared with other references (after COPY) is copied
    /// again with its current state. Returns the copy's name; a reference
    /// already showing its own copy, or not dynamic, gets `None`.
    pub fn visibility_representation(&mut self, insert: Handle) -> Option<String> {
        let definition = self.session.document.dynamic_definition_for_insert(insert)?;
        parameter(&self.session.document, definition)?;
        let name = self.dynamic_representation(insert)?;
        self.bump_block_visibility(insert, &name);
        Some(name)
    }

    /// Isolate an evaluated dynamic reference, including copies sharing a
    /// representation. The caller publishes the edit to the live scene.
    pub fn dynamic_representation(&mut self, insert: Handle) -> Option<String> {
        let Some(EntityType::Insert(reference)) = self.session.document.get_entity(insert) else {
            return None;
        };
        let source = self
            .session.document
            .block_records
            .get(&reference.block_name)?
            .handle;
        let definition = self.session.document.dynamic_definition_for_insert(insert)?;
        let direct = source == definition;
        let shared = || {
            self.session.document.entities().any(|entity| {
                matches!(entity, EntityType::Insert(other)
                    if other.common.handle != insert
                        && other.block_name == reference.block_name)
            })
        };
        if !direct && !shared() {
            return None;
        }
        let name = {
            let next = self
                .session.document
                .block_records
                .iter()
                .filter_map(|record| record.name.strip_prefix("*U")?.parse::<u64>().ok())
                .max()
                .map_or(1, |n| n + 1);
            format!("*U{next}")
        };
        let base = super::render_graph::block_base_point(&self.session.document, &reference.block_name);
        let originals = members(&self.session.document, source);
        let copies: Vec<EntityType> = originals
            .iter()
            .filter_map(|handle| self.session.document.get_entity(*handle).cloned())
            .collect();
        self.define_block_raw_unbumped(&name, base, copies);
        let record = self.session.document.block_records.get_mut(&name)?;
        record.flags.anonymous = true;
        let copy = record.handle;
        let copies = members(&self.session.document, copy);
        let pairs: Vec<_> = originals.iter().copied().zip(copies.iter().copied()).collect();
        self.session.own_copied_xdicts(originals, copies);
        // The copies keep their element ids, now naming themselves.
        super::block_authoring::retag_members(&mut self.session.document, copy);
        let mut tag = ExtendedDataRecord::new(REPRESENTATION_TAG);
        tag.add_value(XDataValue::Integer16(1));
        tag.add_value(XDataValue::Handle(definition));
        self.session.document.set_object_xdata_record(copy, tag);
        self.session.document.ensure_extension_dictionary(copy);
        follow_draw_order(&mut self.session.document, source, copy, &pairs);
        if !direct {
            // Already linked to its definition; only its block changes.
            self.session.repoint_representation(insert, source, copy, &name);
            return Some(name);
        }

        // The reference: AcDbBlockRepresentation / AcDbRepData names the
        // definition it was evaluated from.
        let holder = self.session.document.ensure_extension_dictionary(insert);
        let existing = match self.session.document.objects.get(&holder) {
            Some(ObjectType::Dictionary(d)) => d
                .entries
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("AcDbBlockRepresentation"))
                .map(|(_, handle)| *handle),
            _ => None,
        };
        let representation = existing.unwrap_or_else(|| self.session.document.allocate_handle());
        let data = self.session.document.allocate_handle();
        if existing.is_none() {
            let mut dictionary = document::objects::Dictionary::new();
            dictionary.handle = representation;
            dictionary.owner = holder;
            dictionary.reactors.push(holder);
            self.session.document
                .objects
                .insert(representation, ObjectType::Dictionary(dictionary));
            if let Some(ObjectType::Dictionary(holder)) = self.session.document.objects.get_mut(&holder) {
                holder.add_entry("AcDbBlockRepresentation", representation);
            }
        }
        if let Some(ObjectType::Dictionary(dictionary)) =
            self.session.document.objects.get_mut(&representation)
        {
            dictionary
                .entries
                .retain(|(key, _)| !key.eq_ignore_ascii_case("AcDbRepData"));
            dictionary.add_entry("AcDbRepData", data);
        }
        let mut link = dynamic(
            data,
            representation,
            "ACDB_BLOCKREPRESENTATION_DATA",
            "AcDbBlockRepresentationData",
            DynamicBlockData::Representation(BlockRepresentationData {
                flags: 1,
                block: definition,
            }),
        );
        link.reactors.push(representation);
        self.session.document
            .objects
            .insert(data, ObjectType::DynamicBlock(link));
        self.session.document.block_representations.insert(data, definition);
        self.session.repoint_representation(insert, source, copy, &name);
        Some(name)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Circle, Insert, Line};

    #[test]
    fn visibility_ribbon_reveal_respects_layers_uncontrolled_flags_and_nested_states() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "nested",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            ))],
        );
        let nested = scene.session.document.block_records.get("nested").unwrap().handle;
        let child = members(&scene.session.document, nested)[0];
        scene
            .session.document
            .get_entity_mut(child)
            .unwrap()
            .common_mut()
            .invisible = true;
        scene.define_block_raw(
            "editor",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X)),
                EntityType::Line(Line::from_points(
                    Vector3::UNIT_Y,
                    Vector3::UNIT_X + Vector3::UNIT_Y,
                )),
                EntityType::Insert(Box::new(Insert::new("nested", Vector3::ZERO))),
            ],
        );
        let definition = scene.session.document.block_records.get("editor").unwrap().handle;
        let controlled = members(&scene.session.document, definition)[0];
        let independent = members(&scene.session.document, definition)[1];
        scene
            .session.document
            .get_entity_mut(independent)
            .unwrap()
            .common_mut()
            .invisible = true;
        let parameter = create(&mut scene.session.document, definition, Vector3::ZERO).unwrap();
        set_visible(&mut scene.session.document, parameter, 0, &[controlled], false);
        apply_state(&mut scene.session.document, parameter, 0);
        scene.block_edit.block_edit_block = Some(definition);
        let before = scene.session.document.clone();
        scene.set_block_visibility_reveal(true);
        let wires = scene.entity_wires();
        assert!(wires
            .iter()
            .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(controlled)));
        assert!(!scene.visibility_revealed(independent));
        assert!(!scene.visibility_revealed(child));
        assert_eq!(scene.visibility_reveal_handles().len(), 1);
        assert_eq!(
            scene.select_all_visible(),
            2,
            "only revealed line and the insert can be selected"
        );
        let color = scene.count_color(controlled, [1.0; 4], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(color, [0.5, 0.5, 0.5, 1.0]);
        scene.session.document.layers.get_mut("0").unwrap().flags.off = true;
        scene.bump_geometry();
        assert_eq!(
            scene.select_all_visible(),
            0,
            "mode never overrides a hidden layer"
        );
        scene.session.document.layers.get_mut("0").unwrap().flags.off = false;
        scene.set_block_visibility_reveal(false);
        assert_eq!(scene.session.document, before);
        assert!(!scene.visibility_revealed(controlled));
    }

    /// The first state describes the definition as it stands: every object the
    /// definition leaves on screen is governed and shown, and an object the
    /// definition itself hides is governed by no state.
    #[test]
    fn create_seeds_the_state_with_the_members_the_definition_shows() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "cabinet",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 4.0, 0.0, 0.0)),
                EntityType::Line(Line::from_coords(0.0, 1.0, 0.0, 4.0, 1.0, 0.0)),
                EntityType::Circle(Circle::from_center_radius(Vector3::new(1.0, 2.0, 0.0), 0.5)),
            ],
        );
        let definition = scene.session.document.block_records.get("cabinet").unwrap().handle;
        let hidden = members(&scene.session.document, definition)[2];
        scene
            .session.document
            .get_entity_mut(hidden)
            .unwrap()
            .common_mut()
            .invisible = true;
        create(&mut scene.session.document, definition, Vector3::ZERO).unwrap();
        let parameter = parameter(&scene.session.document, definition).unwrap();
        let shown: Vec<Handle> = members(&scene.session.document, definition)
            .into_iter()
            .filter(|handle| *handle != hidden)
            .collect();
        assert_eq!(shown.len(), 2, "two members stay on screen");
        for handle in &shown {
            assert!(
                parameter.all_blocks.contains(handle),
                "a member the definition shows has to be governed"
            );
            assert!(
                parameter.states[0].visible_blocks.contains(handle),
                "and shown by the first state"
            );
        }
        assert!(
            !parameter.all_blocks.contains(&hidden),
            "a member the definition hides stays outside the state set"
        );
        assert_eq!(
            parameter.states[0].visible_blocks, parameter.all_blocks,
            "the first state shows the governed set and nothing else"
        );
    }

    /// A state hides only what its set governs and does not list, so the other
    /// members of the definition keep showing.
    #[test]
    fn a_state_hides_only_the_members_the_parameter_controls() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "opening",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)),
                EntityType::Line(Line::from_coords(0.0, 1.0, 0.0, 1.0, 1.0, 0.0)),
                EntityType::Line(Line::from_coords(0.0, 2.0, 0.0, 1.0, 2.0, 0.0)),
            ],
        );
        let definition = scene.session.document.block_records.get("opening").unwrap().handle;
        let parameter = create(&mut scene.session.document, definition, Vector3::ZERO).unwrap();
        let hidden = add_state(&mut scene.session.document, parameter, "WindowHidden", 0).unwrap();
        let frame = members(&scene.session.document, definition)[1];
        set_visible(&mut scene.session.document, parameter, hidden, &[frame], false);

        let handles = members(&scene.session.document, definition);
        let shown = state_visibility(&scene.session.document, parameter, hidden);
        assert_eq!(
            shown,
            vec![Some(true), Some(false), Some(true)],
            "the frame is the only object the state does not list"
        );
        assert_eq!(
            state_visibility(&scene.session.document, parameter, 0),
            vec![Some(true); 3],
            "the first state shows everything the set governs"
        );

        apply_state(&mut scene.session.document, parameter, hidden);
        let visible = |handle: Handle| {
            !scene
                .session.document
                .get_entity(handle)
                .expect("member")
                .common()
                .invisible
        };
        assert!(visible(handles[0]), "the door stays visible");
        assert!(!visible(handles[1]), "the window frame is hidden");
        assert!(visible(handles[2]), "the cat stays visible");
    }

    /// A block given visibility states round-trips them, and a reference
    /// given its own copy still finds the definition and its states.
    #[test]
    fn states_and_a_reference_copy_survive_dwg_and_dxf() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "door",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)),
                EntityType::Circle(Circle::from_center_radius(
                    Vector3::new(0.5, 0.5, 0.0),
                    0.25,
                )),
            ],
        );
        let definition = scene.session.document.block_records.get("door").unwrap().handle;
        let parameter = create(&mut scene.session.document, definition, Vector3::ZERO).unwrap();
        let open = add_state(&mut scene.session.document, parameter, "Open", 0).unwrap();
        let circle = members(&scene.session.document, definition)[1];
        set_visible(&mut scene.session.document, parameter, open, &[circle], false);
        finish_editing(&mut scene.session.document, definition);

        let insert = scene.add_entity(EntityType::Insert(Box::new(Insert::new("door", Vector3::ZERO))));
        let copy = scene.visibility_representation(insert).expect("a copy");
        assert!(copy.starts_with("*U"));

        for ext in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
                .unwrap_or_else(|error| panic!("save {ext}: {error}"));
            let read = crate::io::load_bytes(&format!("door.{ext}"), bytes)
                .unwrap_or_else(|error| panic!("load {ext}: {error}"));
            let insert = read
                .entities()
                .find_map(|entity| match entity {
                    EntityType::Insert(insert) if insert.block_name.starts_with("*U") => {
                        Some(insert.common.handle)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{ext}: reference to the copy"));
            let (found, parameter) = read
                .dynamic_visibility_for_insert(insert)
                .unwrap_or_else(|| panic!("{ext}: no visibility parameter"));
            let record = read
                .block_records
                .iter()
                .find(|r| r.handle == found)
                .unwrap();
            assert_eq!(record.name, "door", "{ext}");
            let names: Vec<&str> = parameter.states.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(names, ["VisibilityState0", "Open"], "{ext}");
            assert_eq!(
                parameter.states[0].visible_blocks.len(),
                2,
                "{ext}: the first state keeps every member the definition shows"
            );
            assert_eq!(
                parameter.states[1].visible_blocks.len(),
                1,
                "{ext}: Open keeps one member and hides the other"
            );
            assert!(
                matches!(
                    read.get_entity(parameter.states[1].visible_blocks[0]),
                    Some(EntityType::Line(_))
                ),
                "{ext}: the member Open keeps is the line, not the circle"
            );
        }
    }

    /// A centred attribute that shows the visibility state starts where the
    /// letters of the state's name do: other programs draw it from there.
    #[test]
    fn a_centred_attribute_starts_where_the_state_it_shows_does() {
        use document::entities::{
            AttributeEntity, HorizontalAlignment, Text, TextHorizontalAlignment,
        };
        let mut scene = Scene::new();
        scene.define_block_raw(
            "door",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0))],
        );
        let document = &mut scene.session.document;
        let definition = document.block_records.get("door").unwrap().handle;
        create(document, definition, Vector3::ZERO).unwrap();
        let node = parameter(document, definition).unwrap().eval_node_id;
        finish_editing(document, definition);

        let at = Vector3::new(100.0, 50.0, 0.0);
        let start_of = |document: &Document, value: &str| {
            let mut text = Text::with_value(value, at).with_height(10.0);
            text.horizontal_alignment = TextHorizontalAlignment::Center;
            text.alignment_point = Some(at);
            crate::entities::text::text_run_placement_at_scale(&text, document, 1.0).origin
        };
        let mut attribute = AttributeEntity::new("STATE".into(), "-".into());
        attribute.horizontal_alignment = HorizontalAlignment::Center;
        attribute.height = 10.0;
        attribute.alignment_point = at;
        let [x, y] = start_of(document, "-");
        attribute.insertion_point = Vector3::new(x, y, 0.0);
        attribute.common.handle = document.allocate_handle();
        let host = attribute.common.handle;
        let mut insert = Insert::new("door", Vector3::ZERO);
        insert.attributes.push(attribute);
        let insert = scene.add_entity(EntityType::Insert(Box::new(insert)));
        let document = &mut scene.session.document;
        let code = format!(r"\AcObjProp Object(?BlockRefId).Parameter({node}).VisibilityState");
        crate::entities::field::set_text_field(document, host, Some((code, vec![insert])), "-");

        let shown = crate::scene::block_actions::instance::refresh_all_visibility_fields(document);
        assert_eq!(shown, [host]);
        let Some(EntityType::Insert(insert)) = document.get_entity(insert) else {
            panic!("the reference");
        };
        let attribute = &insert.attributes[0];
        assert_eq!(attribute.value, "VisibilityState0");
        let [x, y] = start_of(document, "VisibilityState0");
        let start = attribute.insertion_point;
        assert!(
            (start.x - x).hypot(start.y - y) < 1e-6,
            "starts at {start:?}, not at {x}, {y}"
        );
    }

    /// An object drawn after the state set exists joins the state that was
    /// current when it was drawn, and every other state hides it.
    #[test]
    fn a_member_drawn_after_the_set_exists_joins_the_current_state() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "shutter",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_coords(
                0.0, 0.0, 0.0, 4.0, 0.0, 0.0,
            ))],
        );
        let definition = scene.session.document.block_records.get("shutter").unwrap().handle;
        let handle = create(&mut scene.session.document, definition, Vector3::ZERO).unwrap();
        let second = add_state(&mut scene.session.document, handle, "Open", 0).unwrap();
        scene.block_edit.block_edit_block = Some(definition);
        scene.session.visibility.visibility_states.insert(definition, second);
        let drawn = scene.add_entity(EntityType::Circle(Circle::from_center_radius(
            Vector3::new(1.0, 1.0, 0.0),
            0.5,
        )));
        assert_eq!(
            members(&scene.session.document, definition).last(),
            Some(&drawn),
            "the drawn object is a definition member"
        );
        let parameter = parameter(&scene.session.document, definition).unwrap();
        assert!(
            parameter.all_blocks.contains(&drawn),
            "the drawn object joins the state set"
        );
        assert!(
            parameter.states[second].visible_blocks.contains(&drawn),
            "the state that was current when it was drawn shows it"
        );
        assert!(
            !parameter.states[0].visible_blocks.contains(&drawn),
            "no other state shows it"
        );
        apply_state(&mut scene.session.document, handle, 0);
        assert!(
            scene.session.document.get_entity(drawn).unwrap().common().invisible,
            "switching to the other state hides it"
        );
        apply_state(&mut scene.session.document, handle, second);
        assert!(
            !scene.session.document.get_entity(drawn).unwrap().common().invisible,
            "the creation state shows it again"
        );
    }
}

#[cfg(test)]
mod placement_fixtures {
    use super::*;
    use document::entities::Line;

    #[test]
    fn visibility_parameter_in_multiblock_document_roundtrips() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "BLOCK_A",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            ))],
        );
        let a = scene.session.document.block_records.get("BLOCK_A").unwrap().handle;
        crate::scene::block_point_parameter::create(
            &mut scene.session.document,
            a,
            Vector3::ZERO,
            Vector3::UNIT_X,
        )
        .unwrap();
        let a_graph = super::super::block_authoring::graph(&scene.session.document, a)
            .unwrap()
            .unwrap();
        if let Some(ObjectType::DynamicBlock(object)) = scene.session.document.objects.get_mut(&a_graph) {
            if let DynamicBlockData::EvaluationGraph(graph) = &mut object.data {
                graph.first_node_id = i32::MAX;
            }
        }
        assert!(parameter(&scene.session.document, a).is_none());
        assert!(placement_error(&scene.session.document, a).is_some());
        let before = scene.session.document.clone();
        assert!(create(&mut scene.session.document, a, Vector3::ZERO).is_none());
        assert_eq!(scene.session.document, before, "existing graphs remain untouched");

        scene.define_block_raw(
            "BLOCK_B",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_Y,
            ))],
        );
        let b = scene.session.document.block_records.get("BLOCK_B").unwrap().handle;
        let loc = Vector3::new(3.25, -4.5, 0.0);
        create(&mut scene.session.document, b, loc).unwrap();
        for (handle, object) in &before.objects {
            assert_eq!(
                scene.session.document.objects.get(handle),
                Some(object),
                "preserved object {handle}"
            );
        }
        for ext in ["dwg", "dxf"] {
            let bytes =
                crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version).unwrap();
            let read = crate::io::load_bytes(&format!("multi.{ext}"), bytes).unwrap();
            let owner = read.block_records.get("BLOCK_B").unwrap().handle;
            assert_eq!(parameter(&read, owner).unwrap().def_point, loc);
        }
    }
}

#[cfg(test)]
mod representation_xdict_tests {
    use super::*;
    use document::entities::{Insert, Line};
    use document::objects::{XRecord, XRecordValue};

    #[test]
    fn visibility_representation_deep_clones_member_xdict() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "V",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X)),
                EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_Y)),
            ],
        );
        let definition = scene.session.document.block_records.get("V").unwrap().handle;
        let originals = members(&scene.session.document, definition);
        let source = originals[0];
        let root = scene.session.document.ensure_extension_dictionary(source);
        let record = scene.session.document.allocate_handle();
        let mut xrecord = XRecord::named("TEST");
        xrecord.handle = record;
        xrecord.owner = root;
        xrecord.reactors.push(root);
        xrecord.add_string(1, "payload");
        xrecord.add_handle(330, root);
        xrecord.add_handle(340, source);
        xrecord.add_handle(350, originals[1]);
        scene
            .session.document
            .objects
            .insert(record, ObjectType::XRecord(xrecord));
        if let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get_mut(&root) {
            dictionary.add_entry("TEST", record);
            dictionary.reactors.push(source);
        }
        let parameter = create(&mut scene.session.document, definition, Vector3::ZERO).unwrap();
        let other = add_state(&mut scene.session.document, parameter, "Other", 0).unwrap();
        set_visible(
            &mut scene.session.document,
            parameter,
            other,
            &[originals[1]],
            false,
        );
        finish_editing(&mut scene.session.document, definition);
        let insert = scene.add_entity(EntityType::Insert(Box::new(Insert::new("V", Vector3::ZERO))));
        scene
            .session.document
            .get_entity_mut(source)
            .unwrap()
            .common_mut()
            .reactors = vec![originals[1], insert];
        let before = scene.session.document.get_entity(source).unwrap().clone();
        let root_before = scene.session.document.objects[&root].clone();
        let record_before = scene.session.document.objects[&record].clone();
        scene.begin_undo_recording();
        let name = scene
            .visibility_representation(insert)
            .expect("anonymous representation");
        assert!(name.starts_with("*U"));
        let copy_definition = scene.session.document.block_records.get(&name).unwrap().handle;
        let copies = members(&scene.session.document, copy_definition);
        let copy = scene.session.document.get_entity(copies[0]).unwrap();
        let copy_root = copy.common().xdictionary_handle.expect("copied dictionary");
        assert_ne!(
            copy_root, root,
            "copy must not share the source extension dictionary"
        );
        assert_eq!(copy.common().reactors, vec![copies[1]]);
        let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get(&copy_root)
        else {
            panic!("copied extension dictionary must exist");
        };
        assert_eq!(dictionary.handle, copy_root);
        assert_eq!(dictionary.owner, copies[0]);
        assert_eq!(dictionary.reactors, vec![copies[0]]);
        let copy_record = dictionary
            .entries
            .iter()
            .find(|(key, _)| key == "TEST")
            .unwrap()
            .1;
        assert_ne!(copy_record, record);
        let Some(ObjectType::XRecord(xrecord)) = scene.session.document.objects.get(&copy_record) else {
            panic!("copied TEST XRECORD must exist");
        };
        assert_eq!(xrecord.handle, copy_record);
        assert_eq!(xrecord.owner, copy_root);
        assert_eq!(xrecord.reactors, vec![copy_root]);
        assert_eq!(xrecord.get_string(1), Some("payload"));
        for (code, handle) in [(330, copy_root), (340, copies[0]), (350, copies[1])] {
            assert!(xrecord
                .entries
                .iter()
                .any(|entry| entry.code == code && entry.value == XRecordValue::Handle(handle)));
        }
        assert_eq!(scene.session.document.get_entity(source), Some(&before));
        assert_eq!(scene.session.document.objects.get(&root), Some(&root_before));
        assert_eq!(scene.session.document.objects.get(&record), Some(&record_before));
        assert!(scene.session.take_undo_recording().unwrap().is_poisoned());
    }
}
