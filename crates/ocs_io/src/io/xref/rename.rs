//! Rename a direct reference in its host. No source file is opened, and
//! no definition, placement or dependent symbol changes its handle.
use super::{
    find_target, remap_xref_names, xref_layer_plot_styles, HashMap, RefTarget, SymbolKind,
};
use document::objects::{Dictionary, ObjectType};
use document::tables::{normalize_name, Table, TableEntry};
use document::{Document, EntityType, Handle};
use ocs_session::block_authoring::rename_definition;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

fn invalid() -> String {
    crate::t!("Invalid name.").into_owned()
}

fn taken(name: &str) -> String {
    crate::tf!("\"{}\" name already in use", name).into_owned()
}

/// The key is the definition handle, as for detach and reload. An image
/// has its own dictionary namespace, independent of the block table.
pub fn rename_reference(doc: &mut Document, key: u64, new: &str) -> Result<(), String> {
    let new = new.trim();
    if !crate::entities::names::valid_block_name(new) || new.chars().count() > 255 {
        return Err(invalid());
    }
    match find_target(doc, key) {
        Some(RefTarget::DwgXref { handle, name })
            if !name.contains('|') && !name.starts_with('*') =>
        {
            rename_drawing(doc, handle, &name, new)
        }
        Some(RefTarget::Image { handle, .. }) => rename_image(doc, handle, new),
        _ => Err(crate::t!("XREF: no loaded reference with that key.").into_owned()),
    }
}

fn image_dictionary(doc: &Document) -> Option<&Dictionary> {
    let ObjectType::Dictionary(root) = doc.objects.get(&doc.header.named_objects_dict_handle)?
    else {
        return None;
    };
    let ObjectType::Dictionary(dict) = doc.objects.get(&root.get("ACAD_IMAGE_DICT")?)? else {
        return None;
    };
    Some(dict)
}

/// Build the reverse index once per scan, including when scanning a child DWG.
pub(super) fn image_names(doc: &Document) -> HashMap<Handle, &str> {
    image_dictionary(doc)
        .into_iter()
        .flat_map(|dict| &dict.entries)
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, handle)| (*handle, name.as_str()))
        .collect()
}

fn rename_image(doc: &mut Document, handle: Handle, new: &str) -> Result<(), String> {
    let Some(ObjectType::ImageDefinition(def)) = doc.objects.get(&handle) else {
        return Err(invalid());
    };
    // Definitions copied for display from another drawing belong to its
    // block, never to the host's image dictionary.
    if doc.block_records.iter().any(|br| {
        br.handle == def.owner
            && (br.flags.is_xref || br.flags.is_xref_overlay || br.flags.is_external)
    }) {
        return Err(invalid());
    }
    if let Some(dict) = image_dictionary(doc) {
        let key = normalize_name(new);
        if dict
            .entries
            .iter()
            .any(|(name, h)| *h != handle && normalize_name(name) == key)
        {
            return Err(taken(new));
        }
    }
    // Older files can have an IMAGEDEF without a dictionary entry.
    let owner = ocs_session::clipboard::kernel::ensure_image_dictionary(doc).ok_or_else(invalid)?;
    let Some(ObjectType::Dictionary(dict)) = doc.objects.get_mut(&owner) else {
        return Err(invalid());
    };
    if let Some((old, _)) = dict.entries.iter_mut().find(|(_, h)| *h == handle) {
        for key in &mut dict.hard_owner_entries {
            if key == old {
                *key = new.to_owned();
            }
        }
        *old = new.to_owned();
    } else {
        dict.add_entry(new, handle);
    }
    if let Some(ObjectType::ImageDefinition(def)) = doc.objects.get_mut(&handle) {
        def.owner = owner;
        if !def.reactors.contains(&owner) {
            def.reactors.push(owner);
        }
    }
    Ok(())
}

pub(super) fn remove_image_name(doc: &mut Document, handle: Handle) {
    let Some(owner) = image_dictionary(doc).map(|d| d.handle) else {
        return;
    };
    if let Some(ObjectType::Dictionary(dict)) = doc.objects.get_mut(&owner) {
        dict.entries.retain(|(name, h)| {
            if *h == handle {
                dict.hard_owner_entries.retain(|key| key != name);
            }
            *h != handle
        });
    }
}

/// Split at the first bar so OLD|child|wall keeps its entire suffix.
/// Use the tables' case folding, including for non-ASCII reference names.
struct Rename<'a> {
    old_key: String,
    new: &'a str,
}

impl Rename<'_> {
    fn dependent<'a>(&self, name: &'a str) -> Option<&'a str> {
        let (owner, suffix) = name.split_once('|')?;
        (normalize_name(owner) == self.old_key).then_some(suffix)
    }

    fn rewrite(&self, kind: SymbolKind, name: &mut String) {
        if let Some(suffix) = self.dependent(name) {
            *name = format!("{}|{suffix}", self.new);
        } else if kind == SymbolKind::Block && normalize_name(name) == self.old_key {
            *name = self.new.to_owned();
        }
    }

    fn plan<T: TableEntry>(&self, table: &Table<T>) -> Result<Vec<(String, String)>, String> {
        let mut pairs = Vec::new();
        for row in table.iter() {
            let old = row.name();
            let Some(suffix) = self.dependent(old) else {
                continue;
            };
            let new = format!("{}|{suffix}", self.new);
            if new.chars().count() > 255
                || !table.get(old).is_some_and(|entry| std::ptr::eq(row, entry))
            {
                return Err(invalid());
            }
            if table.contains(&new) && normalize_name(old) != normalize_name(&new) {
                return Err(taken(&new));
            }
            pairs.push((old.to_owned(), new));
        }
        Ok(pairs)
    }

    // Only borrow affected entities mutably. A mutable walk would put
    // every unrelated host entity in the undo record and drop its raw DWG data.
    fn affects(&self, e: &EntityType) -> bool {
        let dep = |s: &str| self.dependent(s).is_some();
        let block = |s: &str| dep(s) || normalize_name(s) == self.old_key;
        let common = |c: &document::entities::EntityCommon| dep(&c.layer) || dep(&c.linetype);
        let text = |m: &document::entities::MText| dep(&m.style);
        common(e.common())
            || match e {
                EntityType::Insert(i) => {
                    block(&i.block_name)
                        || i.attributes.iter().any(|a| {
                            common(&a.common)
                                || dep(&a.text_style)
                                || a.embedded_mtext.as_deref().is_some_and(text)
                        })
                }
                EntityType::Text(t) => dep(&t.style),
                EntityType::MText(m) => text(m),
                EntityType::AttributeDefinition(a) => {
                    dep(&a.text_style) || a.embedded_mtext.as_deref().is_some_and(text)
                }
                EntityType::AttributeEntity(a) => {
                    dep(&a.text_style) || a.embedded_mtext.as_deref().is_some_and(text)
                }
                EntityType::Dimension(d) => {
                    dep(&d.base().style_name) || block(&d.base().block_name)
                }
                EntityType::Leader(l) => dep(&l.dimension_style),
                EntityType::Tolerance(t) => dep(&t.dimension_style_name),
                EntityType::Table(t) => block(&t.block_name),
                _ => false,
            }
    }
}

fn rename_drawing(doc: &mut Document, handle: Handle, old: &str, new: &str) -> Result<(), String> {
    let rename = Rename {
        old_key: normalize_name(old),
        new,
    };
    if doc.block_records.get(old).map(|br| br.handle) != Some(handle) {
        return Err(invalid());
    }
    if doc.block_records.contains(new) && rename.old_key != normalize_name(new) {
        return Err(taken(new));
    }

    // Preflight every table before changing the first one. Table::rename
    // preserves table order, handles, host overrides and viewport freezes.
    let blocks = rename.plan(&doc.block_records)?;
    let layers = rename.plan(&doc.layers)?;
    let lines = rename.plan(&doc.line_types)?;
    let texts = rename.plan(&doc.text_styles)?;
    let dims = rename.plan(&doc.dim_styles)?;
    rename_definition(doc, old, new)?;
    for (from, to) in blocks {
        rename_definition(doc, &from, &to)?;
    }
    fn apply<T: TableEntry>(
        table: &mut Table<T>,
        pairs: &[(String, String)],
    ) -> Result<(), String> {
        for (from, to) in pairs {
            table.rename(from, to).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    apply(&mut doc.layers, &layers)?;
    apply(&mut doc.line_types, &lines)?;
    apply(&mut doc.text_styles, &texts)?;
    apply(&mut doc.dim_styles, &dims)?;

    for layer in doc.layers.iter_mut() {
        rename.rewrite(SymbolKind::Linetype, &mut layer.line_type);
    }
    for style in doc.dim_styles.iter_mut() {
        rename.rewrite(SymbolKind::TextStyle, &mut style.dimtxsty);
        rename.rewrite(SymbolKind::Block, &mut style.dimblk_name);
        rename.rewrite(SymbolKind::Block, &mut style.dimblk1_name);
        rename.rewrite(SymbolKind::Block, &mut style.dimblk2_name);
    }
    let header = &mut doc.header;
    rename.rewrite(SymbolKind::Layer, &mut header.current_layer_name);
    rename.rewrite(SymbolKind::Linetype, &mut header.current_linetype_name);
    rename.rewrite(SymbolKind::TextStyle, &mut header.current_text_style_name);
    rename.rewrite(SymbolKind::DimStyle, &mut header.current_dimstyle_name);

    let affected: Vec<_> = doc
        .entities()
        .filter(|e| rename.affects(e))
        .map(|e| e.common().handle)
        .collect();
    for h in affected {
        if let Some(entity) = doc.get_entity_mut(h) {
            remap_xref_names(entity, |kind, name| rename.rewrite(kind, name));
        }
    }
    // Keep the old spelling too: undo restores the old layer names.
    if let Ok(mut styles) = xref_layer_plot_styles().lock() {
        for (from, to) in layers {
            if let Some(style) = styles.get(&(handle, from.to_uppercase())).cloned() {
                styles.insert((handle, to.to_uppercase()), style);
            }
        }
    }
    Ok(())
}
