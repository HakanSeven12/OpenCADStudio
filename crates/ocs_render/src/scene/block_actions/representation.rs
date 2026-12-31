//! Synchronize evaluated members by native element identity, never by position.
use super::*;
use crate::scene::Scene;
use rustc_hash::FxHashMap;

fn sync_nested_cache(
    doc: &mut Document,
    source: Handle,
    target: Handle,
    mapping: &FxHashMap<Handle, Handle>,
) -> Result<(), &'static str> {
    const KEY: &str = "AcDbBlockRepresentation";
    let Some(source_root) = doc.extension_dictionary_handle(source) else {
        return Ok(());
    };
    let Some(source_cache) = instance::entry(doc, source_root, KEY)? else {
        return Ok(());
    };
    let target_root = doc.ensure_extension_dictionary(target);
    if doc.object_owner(source_root) != Some(source)
        || doc.object_owner(source_cache) != Some(source_root)
        || doc.object_owner(target_root) != Some(target)
    {
        return Err("The reference parameter dictionary has an invalid owner.");
    }
    let old = instance::entry(doc, target_root, KEY)?;
    let cache = ocs_session::Session::clone_xdict_tree(
        doc,
        source_root,
        source_cache,
        target_root,
        mapping,
        &FxHashMap::default(),
        &mut vec![],
    )
    .ok_or("Could not copy the new member's extension dictionary.")?;
    let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get_mut(&target_root) else {
        return Err("The reference contains an invalid parameter dictionary.");
    };
    dictionary.insert(KEY, cache);
    if let Some(old) = old.filter(|&old| doc.object_owner(old) == Some(target_root)) {
        instance::remove_owned_cache(doc, old);
    }
    Ok(())
}

/// Give an evaluated member the handles, dictionaries and state of the
/// representation member it replaces. For a nested reference whose block
/// changed, returns the old and the new block name.
fn keep_member_identity(
    scene: &mut Scene,
    def: Handle,
    from: Handle,
    to: Handle,
    entity: &mut EntityType,
) -> Result<Option<(String, String)>, &'static str> {
    let mut changed_insert = None;
    let previous = scene
        .session.document
        .get_entity(to)
        .cloned()
        .ok_or("Missing representation member.")?;
    let current = previous.common();
    match (&mut *entity, &previous) {
        (EntityType::Insert(insert), EntityType::Insert(old)) => {
            if insert.block_name != old.block_name {
                changed_insert = Some((old.block_name.clone(), insert.block_name.clone()));
            }
            let mut used = std::collections::BTreeSet::new();
            for attribute in &mut insert.attributes {
                let retained = old.attributes.iter().find(|a| {
                    a.tag.eq_ignore_ascii_case(&attribute.tag)
                        && !used.contains(&a.common.handle)
                });
                attribute.common.handle = retained
                    .map(|a| a.common.handle)
                    .unwrap_or_else(|| scene.session.document.allocate_handle());
                attribute.common.owner_handle = to;
                attribute.common.xdictionary_handle =
                    retained.and_then(|a| a.common.xdictionary_handle);
                attribute.common.raw_record = None;
                used.insert(attribute.common.handle);
            }
            insert.seqend_handle = if insert.attributes.is_empty() {
                None
            } else {
                old.seqend_handle
                    .or_else(|| Some(scene.session.document.allocate_handle()))
            };
            for attribute in &old.attributes {
                if !used.contains(&attribute.common.handle) {
                    scene.session.document.remove_entity_arc(attribute.common.handle);
                }
            }
        }
        (EntityType::Polyline3D(poly), EntityType::Polyline3D(old)) => {
            for (i, v) in poly.vertices.iter_mut().enumerate() {
                v.handle = old
                    .vertices
                    .get(i)
                    .map(|v| v.handle)
                    .unwrap_or_else(|| scene.session.document.allocate_handle());
            }
        }
        _ => {}
    }
    entity.common_mut().xdictionary_handle = current.xdictionary_handle;
    entity.common_mut().reactors = current.reactors.clone();
    if crate::scene::block_visibility::parameter(&scene.session.document, def)
        .is_some_and(|p| p.all_blocks.contains(&from))
    {
        entity.common_mut().invisible = current.invisible;
    }
    Ok(changed_insert)
}

/// A member the representation does not hold yet gets handles of its own.
fn prepare_new_member(scene: &mut Scene, to: Handle, entity: &mut EntityType) {
    Scene::reset_clone_subhandles(&mut scene.session.document, entity);
    if let EntityType::Insert(insert) = &mut *entity {
        for attribute in &mut insert.attributes {
            attribute.common.owner_handle = to;
        }
        if insert.seqend_handle.is_some() || !insert.attributes.is_empty() {
            insert.seqend_handle = Some(scene.session.document.allocate_handle());
        }
    }
    entity.common_mut().xdictionary_handle = None;
    entity.common_mut().reactors.clear();
}

/// Point a nested reference at the block it now shows, and carry its cache over
/// when it shows an evaluated representation of its own.
fn repoint_nested(
    scene: &mut Scene,
    from: Handle,
    to: Handle,
    (old, name): (&str, &str),
    mapping: &FxHashMap<Handle, Handle>,
) -> Result<(), &'static str> {
    let old = scene
        .session.document
        .block_records
        .get(old)
        .map_or(Handle::NULL, |b| b.handle);
    if let Some(new) = scene.session.document.block_records.get(name).map(|b| b.handle) {
        scene.session.repoint_representation(to, old, new, name);
        if scene
            .session.document
            .dynamic_definition_for_insert(from)
            .is_some_and(|def| def != new)
        {
            sync_nested_cache(&mut scene.session.document, from, to, mapping)?;
        }
    }
    Ok(())
}

fn copy_extension_dictionary(
    scene: &mut Scene,
    from: Handle,
    root: Handle,
    to: Handle,
    mapping: &FxHashMap<Handle, Handle>,
) -> Result<(), &'static str> {
    let cloned = ocs_session::Session::clone_xdict_tree(
        &mut scene.session.document,
        from,
        root,
        to,
        mapping,
        &FxHashMap::default(),
        &mut vec![],
    )
    .ok_or("Could not copy the new member's extension dictionary.")?;
    scene
        .session.document
        .get_entity_mut(to)
        .ok_or("Missing representation member.")?
        .common_mut()
        .xdictionary_handle = Some(cloned);
    Ok(())
}

/// Remove the members the evaluated definition no longer has.
fn remove_dropped(scene: &mut Scene, old: Vec<Handle>, ordered: &[Handle]) {
    for h in old {
        if !ordered.contains(&h) {
            let attrs = match scene.session.document.get_entity(h) {
                Some(EntityType::Insert(i)) => i
                    .attributes
                    .iter()
                    .map(|a| a.common.handle)
                    .collect::<Vec<_>>(),
                _ => vec![],
            };
            for attr in attrs {
                scene.session.document.remove_entity_arc(attr);
            }
            scene.session.document.remove_entity_arc(h);
        }
    }
}

pub(super) fn reconcile(
    scene: &mut Scene,
    def: Handle,
    name: &str,
    evaluated: &Document,
) -> Result<(), &'static str> {
    authoring::tag_members(&mut scene.session.document, def);
    let rep = scene
        .session.document
        .block_records
        .get(name)
        .ok_or("Missing representation.")?
        .handle;
    let sources = authoring::members(evaluated, def);
    let old = scene
        .session.document
        .entities()
        .filter(|e| {
            e.common().owner_handle == rep
                && !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_))
        })
        .map(|e| e.common().handle)
        .collect::<Vec<_>>();
    let mut by_id = std::collections::BTreeMap::new();
    for h in &old {
        let e = scene
            .session.document
            .get_entity(*h)
            .ok_or("Missing representation member.")?;
        // A representation loaded from a file may carry no element tag, or
        // repeat one across members. Such members cannot be matched to a
        // definition source by ID; leave them out of the map so they are
        // recreated from the evaluated source and removed below, instead
        // of failing the whole refresh.
        if let Some(id) = authoring::element_id(e) {
            by_id.entry(id).or_insert(*h);
        }
    }
    let mut mapping = FxHashMap::default();
    let mut pairs = vec![];
    for &from in &sources {
        let source = evaluated
            .get_entity(from)
            .ok_or("Missing definition member.")?;
        let id =
            authoring::element_id(source).ok_or("A definition member has no native element ID.")?;
        let existing = by_id.get(&id).copied().filter(|h| {
            scene
                .session.document
                .get_entity(*h)
                .is_some_and(|e| std::mem::discriminant(e) == std::mem::discriminant(source))
        });
        let to = existing.unwrap_or_else(|| scene.session.document.allocate_handle());
        mapping.insert(from, to);
        pairs.push((from, to, id, existing.is_some()));
    }
    let mut ordered = vec![];
    for (from, to, id, existing) in pairs {
        let mut entity = evaluated
            .get_entity(from)
            .cloned()
            .ok_or("Missing evaluated member.")?;
        if let EntityType::Hatch(hatch) = &mut entity {
            for boundary in hatch
                .paths
                .iter_mut()
                .flat_map(|path| &mut path.boundary_handles)
            {
                if let Some(&evaluated_boundary) = mapping.get(boundary) {
                    *boundary = evaluated_boundary;
                }
            }
        }
        let source_xdict = entity.common().xdictionary_handle;
        let changed_insert = if existing {
            keep_member_identity(scene, def, from, to, &mut entity)?
        } else {
            prepare_new_member(scene, to, &mut entity);
            None
        };
        entity.common_mut().handle = to;
        entity.common_mut().owner_handle = rep;
        if crate::scene::block_construction::is_construction(entity.common()) {
            entity.common_mut().invisible = true;
        }
        entity.common_mut().raw_record = None;
        if existing {
            *scene
                .session.document
                .get_entity_mut(to)
                .ok_or("Missing representation member.")? = entity;
            if let Some((old, name)) = changed_insert {
                repoint_nested(scene, from, to, (&old, &name), &mapping)?;
            }
        } else {
            scene
                .session.document
                .add_entity(entity)
                .map_err(|_| "Could not add a representation member.")?;
            if let Some(root) = source_xdict {
                copy_extension_dictionary(scene, from, root, to, &mapping)?;
            }
        }
        let attributes = match scene.session.document.get_entity(to) {
            Some(EntityType::Insert(i)) => i.attributes.clone(),
            _ => vec![],
        };
        for attribute in attributes {
            if let Some(stored) = scene.session.document.get_entity_mut(attribute.common.handle) {
                *stored = EntityType::AttributeEntity(Box::new(attribute));
            }
        }
        authoring::set_entity_tag(&mut scene.session.document, to, authoring::element_tag(id, to));
        ordered.push(to);
    }
    remove_dropped(scene, old, &ordered);
    let pairs: Vec<_> = sources.iter().map(|from| (*from, mapping[from])).collect();
    crate::scene::block_visibility::follow_draw_order(&mut scene.session.document, def, rep, &pairs);
    scene
        .session.document
        .block_records
        .get_mut(name)
        .ok_or("Missing representation.")?
        .entity_handles = ordered;
    // New members were allocated above the terminator written with the
    // representation; keep it after the members the record now lists. A
    // representation loaded without one gains it here.
    scene
        .reterminate_block_definition(name)
        .map_err(|_| "Could not re-terminate the representation.")?;
    place_base_point(scene, def, name, evaluated)
}

fn place_base_point(
    scene: &mut Scene,
    def: Handle,
    name: &str,
    evaluated: &Document,
) -> Result<(), &'static str> {
    // A Stretch action can move the evaluated Base Point for this reference.
    let source_name = evaluated
        .block_records
        .iter()
        .find(|b| b.handle == def)
        .ok_or("The block definition is no longer available.")?
        .name
        .as_str();
    let def_origin = crate::scene::render_graph::block_base_point(evaluated, source_name);
    let base = match (
        crate::scene::block_basepoint::parameter(&scene.session.document, def),
        crate::scene::block_basepoint::parameter(evaluated, def),
    ) {
        (Some((_, baseline_bp)), Some((_, evaluated_bp))) => {
            def_origin + (evaluated_bp.point - baseline_bp.point)
        }
        _ => def_origin,
    };
    let marker = scene
        .session.document
        .block_records
        .get(name)
        .ok_or("Missing representation.")?
        .block_entity_handle;
    if let Some(EntityType::Block(block)) = scene.session.document.get_entity_mut(marker) {
        block.base_point = base;
    }
    scene
        .session.document
        .block_records
        .get_mut(name)
        .ok_or("Missing representation.")?
        .base_point = base;
    Ok(())
}

fn state_name(doc: &Document, def: Handle, insert: Handle) -> Option<(String, usize)> {
    let parameter = crate::scene::block_visibility::parameter(doc, def)?;
    let EntityType::Insert(reference) = doc.get_entity(insert)? else {
        return None;
    };
    if let Some(saved) = super::instance::saved_visibility_name(doc, insert, parameter.eval_node_id) {
        if let Some(index) = parameter.states.iter().position(|s| s.name == saved) {
            return Some((saved.to_owned(), index));
        }
    }
    let rep = doc.block_records.get(&reference.block_name)?;
    // Array copies in a loaded representation may repeat the source
    // member's element ID with differing visibility; the first member
    // carrying an ID is the source the state was authored against.
    let mut by_id = std::collections::BTreeMap::new();
    for h in &rep.entity_handles {
        if let Some(e) = doc.get_entity(*h) {
            if let Some(id) = authoring::element_id(e) {
                by_id.entry(id).or_insert(!e.common().invisible);
            }
        }
    }
    parameter.states.iter().enumerate().find_map(|(i, state)| {
        let matches = parameter.all_blocks.iter().all(|h| {
            doc.get_entity(*h)
                .and_then(authoring::element_id)
                .and_then(|id| by_id.get(&id))
                .is_some_and(|shown| *shown == state.visible_blocks.contains(h))
        });
        matches.then(|| (state.name.clone(), i))
    })
}

pub(super) fn visibility_state(
    doc: &Document,
    before: &Document,
    def: Handle,
    insert: Handle,
) -> Option<usize> {
    let current = crate::scene::block_visibility::parameter(doc, def)?;
    let (name, index) = state_name(before, def, insert).or_else(|| state_name(doc, def, insert))?;
    Some(
        current
            .states
            .iter()
            .position(|s| s.name == name)
            .unwrap_or(index.min(current.states.len().saturating_sub(1))),
    )
}

pub(super) fn apply_visibility(
    doc: &mut Document,
    def: Handle,
    insert: Handle,
    state: usize,
) -> Result<(), &'static str> {
    let parameter = crate::scene::block_visibility::parameter(doc, def)
        .ok_or("Missing visibility parameter.")?;
    let index = state;
    let state = parameter
        .states
        .get(index)
        .ok_or("Missing visibility state.")?;
    let flags = parameter
        .all_blocks
        .iter()
        .filter_map(|h| {
            Some((
                authoring::element_id(doc.get_entity(*h)?)?,
                !state.visible_blocks.contains(h),
            ))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let EntityType::Insert(reference) = doc.get_entity(insert).ok_or("Missing reference.")? else {
        return Err("Missing reference.");
    };
    let members = doc
        .block_records
        .get(&reference.block_name)
        .ok_or("Missing representation.")?
        .entity_handles
        .clone();
    let (node, point, name) = (parameter.eval_node_id, parameter.def_point, state.name.clone());
    super::instance::save_visibility_name(doc, insert, node, point, &name);
    super::instance::update_attribute_visibility(doc, insert, index);
    for h in members {
        let id = doc.get_entity(h).and_then(authoring::element_id);
        // Array copies carry legacy tags (source id + cell * 100000);
        // they follow their source member's visibility.
        let hidden = id.and_then(|id| {
            flags.get(&id).or_else(|| {
                (100_000..1_000_000_000)
                    .contains(&id)
                    .then(|| flags.get(&(id % 100_000)))
                    .flatten()
            })
        });
        if let Some(hidden) = hidden {
            let Some(entity) = doc.get_entity_mut(h) else {
                continue;
            };
            entity.common_mut().invisible =
                *hidden || crate::scene::block_construction::is_construction(entity.common());
        }
    }
    Ok(())
}
