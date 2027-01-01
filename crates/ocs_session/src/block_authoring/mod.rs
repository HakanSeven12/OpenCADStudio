//! Shared native graph construction for Block Editor authoring objects.
pub mod graph;
use document::objects::{
    BlockEvalExpression, BlockEvalValue, DynamicBlockData, DynamicBlockObject, ObjectType,
};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
pub use crate::entities::dictionary_owners::{definition_dictionary, DictionaryOwners};

pub const MAJOR: i32 = 33;
pub const MINOR: i32 = 329;
pub const NO_VALUE: i16 = -9999;
pub const ELEMENT_TAG: &str = "AcDbBlockRepETag";
pub const REPRESENTATION_TAG: &str = "AcDbBlockRepBTag";
pub const TRUE_NAME: &str = "AcDbDynamicBlockTrueName";
pub const GUID: &str = "AcDbDynamicBlockGUID";
pub const PURGE_PREVENTER: &str = "AcDbDynamicBlockRoundTripPurgePreventer";

/// Re-key a definition in place, keeping its handle, table order and BLOCK
/// marker. Callers validate which definitions can be edited and repoint the
/// affected instances (one block, or a reference and its dependent blocks).
pub fn rename_definition(doc: &mut Document, old: &str, new: &str) -> Result<Handle, String> {
    doc.block_records.rename(old, new).map_err(|e| e.to_string())?;
    let Some(br) = doc.block_records.get(new) else {
        return Err(format!("Entry '{new}' does not exist in table"));
    };
    let (record, block_marker) = (br.handle, br.block_entity_handle);
    // Every reader resolves the definition's authored name through this
    // XData first, so its name slot must not keep spelling the old name.
    if let Some(mut authored) = doc
        .object_xdata(record)
        .and_then(|xdata| xdata.get_record(TRUE_NAME))
        .cloned()
    {
        if let Some(name) = authored.values.iter_mut().find(|value| {
            matches!(value, document::xdata::XDataValue::String(text) if !text.trim().is_empty())
        }) {
            *name = document::xdata::XDataValue::String(new.to_string());
        }
        doc.set_object_xdata_record(record, authored);
    }
    // Keep the Block marker entity's name in sync (used on DXF/DWG save).
    if let Some(EntityType::Block(b)) = doc.get_entity_mut(block_marker) {
        b.name = new.to_string();
    }
    Ok(record)
}

#[derive(Clone, Copy)]
pub struct Slots {
    pub node: i32,
    pub eval: i32,
    pub edge: i32,
}

/// The definition's graph as a list needs it: the authoring object its own
/// extension dictionary names, without the checks that decide whether the graph
/// can be edited. A definition whose graph will not take an edit still holds the
/// parameters that hang off the graph itself — its lookup and visibility ones —
/// and listing those cannot wait on the checks. The links between the definition,
/// its dictionary and the graph are still required: they are what keeps another
/// definition's parameters off this list.
pub fn listed_graph(document: &Document, definition: Handle) -> Option<Handle> {
    let dictionary = definition_dictionary(document, definition)?;
    let ObjectType::Dictionary(record) = document.objects.get(&dictionary)? else {
        return None;
    };
    let handle = record.get("ACAD_ENHANCEDBLOCK")?;
    match document.objects.get(&handle) {
        Some(ObjectType::DynamicBlock(object))
            if object.owner == dictionary
                && matches!(object.data, DynamicBlockData::EvaluationGraph(_)) =>
        {
            Some(handle)
        }
        _ => None,
    }
}

/// Resolve a graph without touching it. Reject malformed/opaque relationships
/// before opening a history transaction or allocating any new native objects.
pub fn graph(
    document: &Document,
    definition: Handle,
) -> Result<Option<Handle>, &'static str> {
    if !document
        .block_records
        .iter()
        .any(|record| record.handle == definition)
    {
        return Err("The block definition is no longer available.");
    }
    let Some(dictionary) = definition_dictionary(document, definition) else {
        return Ok(None);
    };
    let Some(ObjectType::Dictionary(record)) = document.objects.get(&dictionary) else {
        return Err("The block extension dictionary is unavailable.");
    };
    let Some(handle) = record.get("ACAD_ENHANCEDBLOCK") else {
        return Ok(None);
    };
    let Some(ObjectType::DynamicBlock(object)) = document.objects.get(&handle) else {
        return Err("The block authoring graph cannot be edited.");
    };
    let DynamicBlockData::EvaluationGraph(graph) = &object.data else {
        return Err("The block authoring graph cannot be edited.");
    };
    if object.owner != dictionary {
        return Err("The block authoring graph has an invalid owner.");
    }
    let nodes: rustc_hash::FxHashSet<_> = graph.nodes.iter().map(|node| node.id).collect();
    // An erased edge keeps its slot with id -1; it links nothing.
    let live = || graph.edges.iter().filter(|edge| edge.id != -1);
    let edges: rustc_hash::FxHashSet<_> = live().map(|edge| edge.id).collect();
    if nodes.len() != graph.nodes.len()
        || edges.len() != live().count()
        || graph
            .nodes
            .iter()
            .any(|node| node.id < 0 || !document.objects.contains_key(&node.expression))
        || live().any(|edge| {
            edge.id < 0
                || !nodes.contains(&edge.source_node)
                || !nodes.contains(&edge.destination_node)
        })
    {
        return Err("The block authoring graph has invalid node relationships.");
    }
    slots(Some(graph))?;
    Ok(Some(handle))
}

fn slots(graph: Option<&document::objects::BlockEvaluationGraph>) -> Result<Slots, &'static str> {
    let node = graph
        .and_then(|graph| graph.nodes.iter().map(|node| node.id).max())
        .unwrap_or(-1)
        .checked_add(1);
    let eval = graph
        .map(|graph| {
            graph.first_node_id.max(graph.first_node_id_copy).max(
                graph
                    .nodes
                    .iter()
                    .map(|node| node.next_id)
                    .max()
                    .unwrap_or(0),
            )
        })
        .unwrap_or(0)
        .checked_add(1);
    let edge = graph
        .and_then(|graph| graph.edges.iter().map(|edge| edge.id).max())
        .unwrap_or(-1)
        .checked_add(1);
    match (node, eval, edge) {
        (Some(node), Some(eval), Some(edge))
            if node.checked_add(3).is_some()
                && eval.checked_add(3).is_some()
                && edge.checked_add(2).is_some() =>
        {
            Ok(Slots { node, eval, edge })
        }
        _ => Err("The block authoring graph has no free node IDs."),
    }
}

/// Prepare an existing graph for appending, or create the native graph and
/// definition metadata once. Existing nodes, edges, GUIDs and relationships stay.
pub fn prepare(
    document: &mut Document,
    definition: Handle,
) -> Result<(Handle, Slots), &'static str> {
    if let Some(handle) = graph(document, definition)? {
        let Some(ObjectType::DynamicBlock(DynamicBlockObject {
            data: DynamicBlockData::EvaluationGraph(graph),
            ..
        })) = document.objects.get(&handle)
        else {
            return Err("The authoring graph is unavailable.");
        };
        return Ok((handle, slots(Some(graph))?));
    }
    register_classes(
        document,
        &[
            ("ACAD_EVALUATION_GRAPH", "AcDbEvalGraph", 55),
            (
                "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION",
                "AcDbDynamicBlockPurgePreventer",
                61,
            ),
        ],
    );
    for app in [ELEMENT_TAG, REPRESENTATION_TAG, TRUE_NAME, GUID] {
        ensure_app_id(document, app);
    }
    let name = document
        .block_records
        .iter()
        .find(|record| record.handle == definition)
        .ok_or("The block definition is no longer available.")?
        .name
        .clone();
    let dictionary = document.ensure_extension_dictionary(definition);
    let handle = document.allocate_handle();
    let preventer = document.allocate_handle();
    let mut object = dynamic(
        handle,
        dictionary,
        "ACAD_EVALUATION_GRAPH",
        "AcDbEvalGraph",
        DynamicBlockData::EvaluationGraph(Default::default()),
    );
    object.reactors.push(dictionary);
    document
        .objects
        .insert(handle, ObjectType::DynamicBlock(object));
    let mut object = dynamic(
        preventer,
        dictionary,
        "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION",
        "AcDbDynamicBlockPurgePreventer",
        DynamicBlockData::Representation(document::objects::BlockRepresentationData {
            flags: 1,
            block: definition,
        }),
    );
    object.reactors.push(dictionary);
    document
        .objects
        .insert(preventer, ObjectType::DynamicBlock(object));
    if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&dictionary) {
        dictionary.add_entry("ACAD_ENHANCEDBLOCK", handle);
        dictionary.add_entry(PURGE_PREVENTER, preventer);
    }
    let mut name_record = ExtendedDataRecord::new(TRUE_NAME);
    name_record.add_value(XDataValue::String(name));
    document.set_object_xdata_record(definition, name_record);
    let mut guid = ExtendedDataRecord::new(GUID);
    guid.add_value(XDataValue::String(new_guid()));
    document.set_object_xdata_record(definition, guid);
    tag_members(document, definition);
    Ok((handle, slots(None)?))
}

/// Preflight the larger subgraph needed by parameters with state expressions.
pub fn capacity(
    document: &Document,
    definition: Handle,
    nodes: i32,
    edges: i32,
) -> Result<(), &'static str> {
    let graph = graph(document, definition)?.and_then(|handle| match &document.objects[&handle] {
        ObjectType::DynamicBlock(object) => match &object.data {
            DynamicBlockData::EvaluationGraph(graph) => Some(graph),
            _ => None,
        },
        _ => None,
    });
    let start = slots(graph)?;
    if start.node.checked_add(nodes - 1).is_none()
        || start.eval.checked_add(nodes - 1).is_none()
        || start.edge.checked_add(edges - 1).is_none()
    {
        return Err("The block authoring graph has no free node IDs.");
    }
    Ok(())
}

/// A parameter, its single grip and two position expressions. Supports one-point
/// parameters and two-point parameters configured with one end grip.
/// Graph node IDs, expression IDs and edge IDs are separate namespaces.
pub fn append(
    document: &mut Document,
    handle: Handle,
    slots: Slots,
    expressions: [Handle; 4],
) -> Result<(), &'static str> {
    append_components(document, handle, slots, &expressions, &[2, 3])
}

/// Basepoint parameters and action objects can be standalone expressions.
pub fn append_single(
    document: &mut Document,
    handle: Handle,
    slots: Slots,
    expression: Handle,
) -> Result<(), &'static str> {
    let graph = graph_mut(document, handle)?;
    graph.nodes.push(document::objects::BlockEvaluationNode {
        id: slots.node,
        next_id: slots.eval,
        expression,
        edge_flags: 32,
        node_data: [-1; 4],
        active_cycles: None,
    });
    graph.first_node_id = slots.eval;
    graph.first_node_id_copy = slots.eval;
    Ok(())
}

/// The graph `handle` holds, to append to.
fn graph_mut(
    document: &mut Document,
    handle: Handle,
) -> Result<&mut document::objects::BlockEvaluationGraph, &'static str> {
    match document.objects.get_mut(&handle) {
        Some(ObjectType::DynamicBlock(DynamicBlockObject {
            data: DynamicBlockData::EvaluationGraph(graph),
            ..
        })) => Ok(graph),
        _ => Err("The authoring graph is unavailable."),
    }
}

/// Append a parameter and grip, followed by its location/state expressions.
/// `components` gives the expression offsets in native dependency order.
pub fn append_components(
    document: &mut Document,
    handle: Handle,
    slots: Slots,
    expressions: &[Handle],
    components: &[usize],
) -> Result<(), &'static str> {
    use document::objects::{BlockEvaluationEdge, BlockEvaluationNode};
    let graph = graph_mut(document, handle)?;
    let n = slots.node;
    let e = slots.edge;
    let mut links = vec![[-1; 4]; expressions.len()];
    links[0] = [e, e, e + 1, e + components.len() as i32];
    links[1] = [-1, -1, e, e];
    for (index, component) in components.iter().enumerate() {
        let edge = e + 1 + index as i32;
        links[*component] = [edge, edge, -1, -1];
    }
    for (offset, expression) in expressions.iter().copied().enumerate() {
        graph.nodes.push(BlockEvaluationNode {
            id: n + offset as i32,
            edge_flags: 32,
            next_id: slots.eval + offset as i32,
            expression,
            node_data: links[offset],
            active_cycles: None,
        });
    }
    let dependencies = std::iter::once((0, n + 1, n, [-1; 5])).chain(
        components.iter().enumerate().map(|(index, component)| {
            let offset = index as i32 + 1;
            let previous = if index == 0 { -1 } else { e + offset - 1 };
            let next = if index + 1 == components.len() {
                -1
            } else {
                e + offset + 1
            };
            (
                offset,
                n,
                n + *component as i32,
                [-1, -1, previous, next, -1],
            )
        }),
    );
    for (offset, source_node, destination_node, outgoing_edges) in dependencies {
        graph.edges.push(BlockEvaluationEdge {
            id: e + offset,
            next_id: 0,
            incoming_edge: 1,
            source_node,
            destination_node,
            outgoing_edges,
        });
    }
    graph.first_node_id = slots.eval + (expressions.len() as i32 - 1);
    graph.first_node_id_copy = graph.first_node_id;
    Ok(())
}

pub fn register_classes(document: &mut Document, classes: &[(&str, &str, i32)]) {
    for &(dxf_name, cpp_class_name, maintenance_version) in classes {
        if let Some(existing) = document.classes.get_mut_by_name(dxf_name) {
            existing.proxy_flags = document::classes::ProxyFlags(1153);
            existing.dwg_version = 25;
            existing.maintenance_version = maintenance_version;
            continue;
        }
        document.classes.add_or_update(document::classes::DxfClass {
            dxf_name: dxf_name.to_string(),
            cpp_class_name: cpp_class_name.to_string(),
            application_name: "ObjectDBX Classes".to_string(),
            proxy_flags: document::classes::ProxyFlags(1153),
            instance_count: 0,
            was_zombie: false,
            is_an_entity: false,
            class_number: 0,
            item_class_id: 0x1F3,
            dwg_version: 25,
            maintenance_version,
            unknown1: 0,
            unknown2: 0,
        });
    }
}

pub fn ensure_app_id(document: &mut Document, name: &str) {
    if !document.app_ids.contains(name) {
        let mut app = document::tables::AppId::new(name);
        app.handle = document.allocate_handle();
        let _ = document.app_ids.add(app);
    }
}

pub fn expression(
    node_id: i32,
    value_code: i16,
    value: BlockEvalValue,
) -> BlockEvalExpression {
    BlockEvalExpression {
        parent_id: BlockEvalExpression::NO_PARENT,
        major: MAJOR,
        minor: MINOR,
        value_code,
        value,
        node_id,
    }
}

pub fn dynamic(
    handle: Handle,
    owner: Handle,
    dxf_name: &str,
    cpp_class_name: &str,
    data: DynamicBlockData,
) -> DynamicBlockObject {
    let mut object = DynamicBlockObject::new(dxf_name, cpp_class_name);
    object.handle = handle;
    object.owner = owner;
    object.data = data;
    object
}

/// `definition`'s object graph, for a copy of the definition to carry. An
/// object the export cannot move (an associative network, data of another
/// program) used to drop the whole graph of a dynamic block,
/// parameters and actions included; the dictionary entry it hangs on is left
/// behind instead.
pub fn export_graph(
    document: &Document,
    definition: Handle,
) -> Option<document::BlockGraph> {
    if let Some(graph) = document.export_block_graph(definition) {
        return Some(graph);
    }
    let root = document.extension_dictionary_handle(definition)?;
    let Some(ObjectType::Dictionary(dictionary)) = document.objects.get(&root) else {
        return None;
    };
    let dynamic = |key: &str| key == "ACAD_ENHANCEDBLOCK";
    let entries = dictionary.entries.clone();
    if !entries.iter().any(|(key, _)| dynamic(key)) {
        return None;
    }
    let mut document = document.clone();
    let hang = |document: &mut Document, entries: Vec<(String, Handle)>| {
        if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&root) {
            dictionary.entries = entries;
        }
    };
    // An entry that cannot be exported on its own is the one in the way.
    let (kept, dropped): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| {
        dynamic(&entry.0) || {
            hang(&mut document, vec![entry.clone()]);
            document.export_block_graph(definition).is_some()
        }
    });
    // Other graph objects may still name them (reactors), so drop the
    // objects themselves, not just their entries.
    let gone: Vec<Handle> = document
        .objects
        .keys()
        .copied()
        .filter(|handle| {
            dropped
                .iter()
                .any(|(_, top)| document.owner_chain_reaches(*handle, *top))
        })
        .collect();
    for handle in gone {
        document.objects.remove(&handle);
    }
    hang(&mut document, kept);
    document.export_block_graph(definition)
}

/// Whether `definition` holds parameters or other data of its own that a copy
/// carries. A draw order alone is not that: any block may have one.
pub fn carries_data(document: &Document, definition: Handle) -> bool {
    let order_only = document.object_xdata(definition).is_none()
        && document
            .extension_dictionary_handle(definition)
            .and_then(|root| match document.objects.get(&root) {
                Some(ObjectType::Dictionary(dictionary)) => Some(&dictionary.entries),
                _ => None,
            })
            .is_some_and(|entries| {
                let order = document::objects::SortEntitiesTable::DICTIONARY_KEY;
                !entries.is_empty() && entries.iter().all(|(key, _)| key.eq_ignore_ascii_case(order))
            });
    !order_only && export_graph(document, definition).is_some()
}

/// Take the dynamic parameters, actions and states off `definition`: they name
/// members that a redefinition replaced.
pub fn detach_graph(document: &mut Document, definition: Handle) {
    let Some(root) = document.extension_dictionary_handle(definition) else {
        return;
    };
    let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&root) else {
        return;
    };
    let Some(at) = dictionary
        .entries
        .iter()
        .position(|(key, _)| key == "ACAD_ENHANCEDBLOCK")
    else {
        return;
    };
    let (_, graph) = dictionary.entries.remove(at);
    let gone: Vec<Handle> = document
        .objects
        .keys()
        .copied()
        .filter(|handle| document.owner_chain_reaches(*handle, graph))
        .collect();
    for handle in gone {
        document.objects.remove(&handle);
        document.block_visibility_params.remove(&handle);
    }
}

pub fn members(document: &Document, definition: Handle) -> Vec<Handle> {
    document
        .block_records
        .iter()
        .find(|record| record.handle == definition)
        .map(|record| {
            record
                .entity_handles
                .iter()
                .copied()
                .filter(|handle| {
                    !matches!(
                        document.get_entity(*handle),
                        None | Some(EntityType::Block(_) | EntityType::BlockEnd(_))
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn element_tag(id: i32, handle: Handle) -> ExtendedDataRecord {
    let mut tag = ExtendedDataRecord::new(ELEMENT_TAG);
    tag.add_value(XDataValue::Integer16(1));
    tag.add_value(XDataValue::Integer32(id));
    tag.add_value(XDataValue::Handle(handle));
    tag
}

pub fn element_id(entity: &EntityType) -> Option<i32> {
    entity
        .common()
        .extended_data
        .get_record(ELEMENT_TAG)?
        .values
        .iter()
        .find_map(|value| match value {
            XDataValue::Integer32(id) => Some(*id),
            _ => None,
        })
}

pub fn set_entity_tag(document: &mut Document, handle: Handle, record: ExtendedDataRecord) {
    let app = document
        .app_ids
        .get(&record.application_name)
        .map(|app| app.handle.value());
    if let Some(entity) = document.get_entity_mut(handle) {
        let xdata = &mut entity.common_mut().extended_data;
        // The fresh record, not bytes kept from a read, is what gets written.
        if let Some(app) = app {
            xdata.raw_dwg_eed.retain(|(owner, _)| *owner != app);
        }
        xdata.upsert_record(record);
    }
}

/// Point each tagged member's element tag back at the member itself, after
/// the definition was copied onto new handles.
pub fn retag_members(document: &mut Document, definition: Handle) {
    for handle in members(document, definition) {
        if let Some(id) = document.get_entity(handle).and_then(element_id) {
            let tagged = document.get_entity(handle).is_some_and(|entity| {
                element_id(entity) == Some(id)
                    && entity
                        .common()
                        .extended_data
                        .get_record(ELEMENT_TAG)
                        .is_some_and(|record| {
                            record
                                .values
                                .iter()
                                .any(|v| matches!(v,XDataValue::Handle(h) if *h==handle))
                        })
            });
            if !tagged {
                set_entity_tag(document, handle, element_tag(id, handle));
            }
        }
    }
}

/// A copied definition owns its identity even when its evaluation IDs are retained.
pub fn refresh_copied_identity(document: &mut Document, definition: Handle, name: &str) {
    if !matches!(graph(document, definition), Ok(Some(_))) {
        return;
    }
    let mut true_name = ExtendedDataRecord::new(TRUE_NAME);
    true_name.add_value(XDataValue::String(name.to_owned()));
    document.set_object_xdata_record(definition, true_name);
    let mut guid = ExtendedDataRecord::new(GUID);
    guid.add_value(XDataValue::String(new_guid()));
    document.set_object_xdata_record(definition, guid);
    retag_members(document, definition);
}

/// Give every object of the definition its element tag, numbering the new
/// ones after the highest id in use, and record the next id on the block.
pub fn tag_members(document: &mut Document, definition: Handle) {
    let members = members(document, definition);
    let stored_next = document
        .object_xdata(definition)
        .and_then(|data| data.get_record(ELEMENT_TAG))
        .and_then(|record| {
            record.values.iter().find_map(|v| match v {
                XDataValue::Integer32(n) => Some(*n),
                _ => None,
            })
        })
        .unwrap_or(0);
    let mut next = members
        .iter()
        .filter_map(|handle| document.get_entity(*handle).and_then(element_id))
        .max()
        .map_or(0, |id| id.saturating_add(1))
        .max(stored_next);
    let mut checked = std::collections::BTreeSet::new();
    let needs_ids = members.iter().any(|h| {
        document.get_entity(*h).is_none_or(|e| {
            element_id(e).is_none_or(|id| {
                !checked.insert(id)
                    || !e
                        .common()
                        .extended_data
                        .get_record(ELEMENT_TAG)
                        .is_some_and(|r| {
                            r.values
                                .iter()
                                .any(|v| matches!(v,XDataValue::Handle(link) if link==h))
                        })
            })
        })
    });
    if needs_ids {
        // Undo can restore an older definition counter while evaluated copies
        // still contain newer IDs. Never recycle any of those live identities.
        let representations = document
            .block_records
            .iter()
            .filter(|b| {
                document
                    .object_xdata(b.handle)
                    .and_then(|d| d.get_record(REPRESENTATION_TAG))
                    .is_some_and(|r| {
                        r.values
                            .iter()
                            .any(|v| matches!(v,XDataValue::Handle(h) if *h==definition))
                    })
            })
            .map(|b| b.handle)
            .collect::<std::collections::BTreeSet<_>>();
        if let Some(high) = document
            .entities()
            .filter(|e| representations.contains(&e.common().owner_handle))
            .filter_map(element_id)
            .max()
        {
            next = next.max(high.saturating_add(1));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for handle in members {
        let stored = document
            .get_entity(handle)
            .and_then(|entity| Some((element_id(entity)?, entity)));
        let id = match stored {
            Some((id, entity))
                if id >= 0
                    && entity
                        .common()
                        .extended_data
                        .get_record(ELEMENT_TAG)
                        .is_some_and(|r| {
                            r.values
                                .iter()
                                .any(|v| matches!(v,XDataValue::Handle(h) if *h==handle))
                        })
                    && seen.insert(id) =>
            {
                id
            }
            _ => {
                let id = next;
                next = next.saturating_add(1);
                seen.insert(id);
                id
            }
        };
        let tagged = document.get_entity(handle).is_some_and(|entity| {
            element_id(entity) == Some(id)
                && entity
                    .common()
                    .extended_data
                    .get_record(ELEMENT_TAG)
                    .is_some_and(|record| {
                        record
                            .values
                            .iter()
                            .any(|v| matches!(v,XDataValue::Handle(h) if *h==handle))
                    })
        });
        if !tagged {
            set_entity_tag(document, handle, element_tag(id, handle));
        }
    }
    let mut tag = ExtendedDataRecord::new(ELEMENT_TAG);
    tag.add_value(XDataValue::Integer16(1));
    tag.add_value(XDataValue::Integer32(next));
    if stored_next != next
        || document
            .object_xdata(definition)
            .and_then(|d| d.get_record(ELEMENT_TAG))
            .is_none()
    {
        document.set_object_xdata_record(definition, tag);
    }
}

pub fn new_guid() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        bytes = seed.to_le_bytes();
    }
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!(
        "{{{}-{}-{}-{}-{}}}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
