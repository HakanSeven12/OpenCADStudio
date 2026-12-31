//! What a loaded reference leaves in the drawing: its content, its symbols and
//! its layers, with the changes made to those.

use super::*;

/// Drop from a save copy what resolving each xref merged into the host but
/// the file never stores: the reference's own geometry, its nested block
/// definitions and its text and dimension styles. Dependent layers and
/// linetypes stay (flagged), so layer overrides kept under VISRETAIN persist.
pub fn strip_resolved_xref_content(doc: &mut Document) {
    let xrefs: Vec<(String, Handle)> = doc
        .block_records
        .iter()
        .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
        .map(|br| (br.name.clone(), br.handle))
        .collect();
    for (name, handle) in xrefs {
        // Before the copies go: what refers to them is written by the
        // handles their objects have in the xref's drawing.
        store_references_by_source(doc, handle);
        let inserts = xref_inserts(doc, handle);
        crate::entities::follow_line::relink(doc, |h| inserts.contains(&h), false, |_| None);
        let (begin, end) = doc
            .block_records
            .get(&name)
            .map(|br| (br.block_entity_handle, br.block_end_handle))
            .unwrap_or((Handle::NULL, Handle::NULL));
        let owned: Vec<Handle> = doc
            .entities()
            .filter(|e| e.common().owner_handle == handle)
            .map(|e| e.common().handle)
            .filter(|h| *h != begin && *h != end)
            .collect();
        remove_entities(doc, owned);
        if let Some(br) = doc.block_records.get_mut(&name) {
            br.entity_handles.clear();
        }
        remove_dependent_symbols(doc, &name, false);
    }
}

/// Remove many entities as [`Document::remove_entity`] removes each one.
///
/// `remove_entity` sweeps every object of the drawing for the ones the entity
/// owns, so removing a large xref's content one entity at a time costs
/// entities × objects (seconds on a cadastral map) and deep-copies each entity
/// a save copy still shares. One pass over the objects finds the entities
/// that own any; only those, and the Arch-capable extended entities whose
/// anchored entities go with them, take `remove_entity`. Every other one
/// leaves exactly as `remove_entity` would remove it, through
/// [`Document::remove_entity_arc`].
///
/// This mirrors acadrust's `remove_entity` (its `owned_by` chain rule, 24
/// steps deep, and `is_architecture_entity`, both crate-private): re-check it
/// when acadrust changes them. An xref made mostly of extended entities still
/// pays one object sweep for each of them.
pub(super) fn remove_entities(doc: &mut Document, handles: Vec<Handle>) {
    if handles.is_empty() {
        return;
    }
    let doomed: HashSet<Handle> = handles.iter().copied().collect();
    let mut owners: HashSet<Handle> = HashSet::default();
    for &object in doc.objects.keys() {
        // The owner chain `remove_entity` follows, objects up to an entity.
        let mut handle = object;
        for _ in 0..24 {
            let Some(owner) = doc.object_owner(handle) else {
                break;
            };
            if doomed.contains(&owner) {
                owners.insert(owner);
                break;
            }
            if owner.is_null() || owner == handle {
                break;
            }
            handle = owner;
        }
    }
    for handle in handles {
        let cascades = owners.contains(&handle)
            || matches!(doc.get_entity(handle), Some(EntityType::Extended(_)));
        if cascades {
            doc.remove_entity(handle);
        } else {
            doc.remove_entity_arc(handle);
        }
    }
}

/// Text styles a kept linetype draws its shapes or text with.
fn linetype_styles(doc: &Document) -> HashSet<Handle> {
    doc.line_types
        .iter()
        .flat_map(|linetype| linetype.elements.iter())
        .filter_map(|element| element.complex.as_ref().map(|complex| complex.style_handle))
        .filter(|handle| !handle.is_null())
        .collect()
}

/// Remove one xref's `name|*` dependent symbols (case-insensitive): layers,
/// linetypes, text styles, dim styles, and nested block records — plus every
/// entity and draw-order table owned by those dependent blocks.
///
/// Shared by Detach (which then also erases the BlockRecord itself) and BIND
/// (which drops the previous merge before re-merging under `$N$` names). The
/// xref BlockRecord itself, its INSERTs, and non-prefixed symbols stay.
pub(super) fn remove_pipe_symbols(doc: &mut Document, name: &str) {
    remove_dependent_symbols(doc, name, true);
}

fn remove_dependent_symbols(doc: &mut Document, name: &str, layers_too: bool) {
    let owner = doc
        .block_records
        .get(name)
        .map(|br| br.handle)
        .filter(|h| !h.is_null());
    let prefix = format!("{}|", name.to_uppercase());
    let is_dep = |n: &str| n.to_uppercase().starts_with(&prefix);
    // Dependent blocks first — their handles route the owned-entity cleanup.
    let dep_brs: HashSet<Handle> = doc
        .block_records
        .iter()
        .filter(|b| is_dep(&b.name))
        .map(|b| b.handle)
        .collect();
    if !dep_brs.is_empty() {
        let owned = doc
            .entities()
            .filter(|e| dep_brs.contains(&e.common().owner_handle))
            .map(|e| e.common().handle)
            .collect();
        remove_entities(doc, owned);
    }
    {
        use document::objects::ObjectType;
        let dead: Vec<Handle> = doc
            .objects
            .iter()
            .filter_map(|(h, o)| match o {
                ObjectType::SortEntitiesTable(t) if dep_brs.contains(&t.block_owner_handle) => {
                    Some(*h)
                }
                ObjectType::ImageDefinition(def) if Some(def.owner) == owner => Some(*h),
                ObjectType::UnderlayDefinition(def) if Some(def.owner_handle) == owner => Some(*h),
                _ => None,
            })
            .collect();
        for h in dead {
            doc.objects.remove(&h);
        }
    }
    if layers_too {
        remove_xref_layers(doc, is_dep);
    }
    let lts: Vec<String> = doc
        .line_types
        .names()
        .filter(|n| layers_too && is_dep(n))
        .map(|s| s.to_string())
        .collect();
    for n in lts {
        doc.line_types.remove(&n);
    }
    // Styles a kept dependent linetype still draws with stay, flagged.
    let used = if layers_too {
        HashSet::default()
    } else {
        linetype_styles(doc)
    };
    let styles: Vec<String> = doc
        .text_styles
        .iter()
        .filter(|style| is_dep(&style.name) && !used.contains(&style.handle))
        .map(|style| style.name.clone())
        .collect();
    for n in styles {
        doc.text_styles.remove(&n);
    }
    let owner = doc
        .block_records
        .get(name)
        .map(|br| br.handle)
        .unwrap_or(Handle::NULL);
    for style in doc.text_styles.iter_mut() {
        if is_dep(&style.name) {
            style.xref_dependent = true;
            style.xref_block_record_handle = owner;
        }
    }
    let dims: Vec<String> = doc
        .dim_styles
        .names()
        .filter(|n| is_dep(n))
        .map(|s| s.to_string())
        .collect();
    for n in dims {
        doc.dim_styles.remove(&n);
    }
    let brs: Vec<String> = doc
        .block_records
        .iter()
        .map(|b| b.name.clone())
        .filter(|n| is_dep(n))
        .collect();
    for n in brs {
        doc.block_records.remove(&n);
    }
}

fn remove_xref_layers(doc: &mut Document, is_dep: impl Fn(&str) -> bool) {
    let mut layers = Vec::new();
    let mut shifts = 0usize;
    for (index, name) in doc.layers.names().enumerate() {
        if is_dep(name) {
            layers.push(name.to_owned());
            shifts = shifts.saturating_add(doc.layers.len() - index - 1);
        }
    }
    // Each ordered removal shifts the following records. Rebuilding paid off
    // around 100 table lengths of shifts on large plans. Keep cheap removals
    // near the tail and preserve name lookup for stale or duplicate keys.
    if shifts > doc.layers.len().saturating_mul(100)
        && doc.layers.iter().all(|layer| {
            doc.layers
                .get(&layer.name)
                .is_some_and(|entry| std::ptr::eq(entry, layer))
        })
    {
        let kept: Vec<_> = doc
            .layers
            .iter()
            .filter(|l| !is_dep(&l.name))
            .cloned()
            .collect();
        doc.layers.clear();
        for layer in kept {
            doc.layers.add_or_replace(layer);
        }
    } else {
        for n in layers {
            doc.layers.remove(&n);
        }
    }
}

/// The handles of one xref's `name|*` layers and linetypes, by name. A reload
/// (every open is one) removes these records and merges new ones, but the host
/// names them by handle: a viewport's frozen layers, a layer's extension
/// dictionary with its viewport overrides, a viewport linetype override.
/// Whatever VISRETAIN says, those are the host's own data.
pub(super) struct DependentHandles {
    pub(super) layers: Vec<(String, Handle)>,
    pub(super) linetypes: Vec<(String, Handle)>,
}

impl DependentHandles {
    pub(super) fn of(doc: &Document, name: &str) -> Self {
        let prefix = format!("{}|", name.to_uppercase());
        let kept = |name: &str, handle: Handle| {
            (!handle.is_null() && name.to_uppercase().starts_with(&prefix))
                .then(|| (name.to_string(), handle))
        };
        Self {
            layers: doc
                .layers
                .iter()
                .filter_map(|l| kept(&l.name, l.handle))
                .collect(),
            linetypes: doc
                .line_types
                .iter()
                .filter_map(|l| kept(&l.name, l.handle))
                .collect(),
        }
    }

    /// Give the merged records of the same names their handles back.
    pub(super) fn put_back(self, doc: &mut Document) {
        for (name, handle) in self.layers {
            if let Some(layer) = doc.layers.get_mut(&name) {
                layer.handle = handle;
            }
        }
        for (name, handle) in self.linetypes {
            if let Some(linetype) = doc.line_types.get_mut(&name) {
                linetype.handle = handle;
            }
        }
    }
}

/// Snapshot one xref's dependent-layer overrides for VISRETAIN=1 reloads.
///
/// Returns `name|*` layers keyed by uppercased name. The reload path purges
/// these entries and re-merges file defaults; without the snapshot the
/// user's frozen/off/color tweaks would be silently lost on every reload.
pub(super) fn snapshot_dependent_layers(
    doc: &Document,
    name: &str,
) -> HashMap<String, document::tables::Layer> {
    let prefix = format!("{}|", name.to_uppercase());
    doc.layers
        .names()
        .filter(|n| n.to_uppercase().starts_with(&prefix))
        .filter_map(|n| {
            doc.layers
                .get(n)
                .cloned()
                .map(|l| (l.name.to_uppercase(), l))
        })
        .collect()
}

/// Re-apply a [`snapshot_dependent_layers`] snapshot onto freshly merged
/// layers. Only layers present post-merge are touched (deleted-in-file layers
/// stay deleted); handles and file-structural links (material, plotstyle,
/// xref block-record pointer) stay on the fresh entries — everything a user
/// can tweak in a layer UI is restored.
pub(super) fn restore_dependent_layers(
    doc: &mut Document,
    name: &str,
    kept: HashMap<String, document::tables::Layer>,
) {
    if kept.is_empty() {
        return;
    }
    let prefix = format!("{}|", name.to_uppercase());
    let targets: Vec<String> = doc
        .layers
        .names()
        .filter(|n| n.to_uppercase().starts_with(&prefix))
        .map(|s| s.to_string())
        .collect();
    for n in targets {
        let Some(old) = kept.get(&n.to_uppercase()) else {
            continue;
        };
        // Older saves name the file's own linetype on `X|L`, which the host
        // may not have: take its dependent copy `X|LT` then.
        let dependent = format!("{prefix}{}", old.line_type);
        let line_type = if is_sentinel_linetype(&old.line_type)
            || doc.line_types.get(&old.line_type).is_some()
        {
            old.line_type.clone()
        } else if let Some(copy) = doc.line_types.get(&dependent) {
            copy.name.clone()
        } else {
            old.line_type.clone()
        };
        let Some(cur) = doc.layers.get_mut(&n) else {
            continue;
        };
        cur.flags = old.flags;
        cur.color = old.color;
        cur.color_name = old.color_name.clone();
        cur.book_name = old.book_name.clone();
        cur.line_type = line_type;
        cur.line_weight = old.line_weight;
        cur.plot_style = old.plot_style.clone();
        cur.is_plottable = old.is_plottable;
        cur.transparency = old.transparency;
    }
}
