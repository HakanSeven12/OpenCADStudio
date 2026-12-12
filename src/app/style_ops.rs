//! Shared CRUD layer for every style manager (text / dimension / table /
//! multileader / multiline).
//!
//! The five managers all expose the same list operations — New, Copy, Delete,
//! Rename, Set-Current — over a named collection of styles. Only the *property
//! editor* and the *storage backend* differ, so those are the only parts kept
//! per-manager:
//!
//! * **Table-backed** (text, dim): live in `Table<T>`, keyed by upper-cased
//!   name. Renaming must re-key the entry and rewrite name-based entity
//!   references (TEXT/MTEXT `style`, DIMENSION `style_name`).
//! * **Object-backed** (table, multileader, multiline): live in
//!   `document.objects`, keyed by handle. Renaming only mutates the `name`
//!   field; entities reference these by handle, so nothing else moves.
//!
//! Centralising the flow here is what fixes the bug class that kept recurring
//! when each manager was hand-copied: a dead New, a missing ribbon refresh, a
//! style added without a handle (dropped on DWG save, issue #67).

use super::OpenCADStudio;
use document::objects::{MLineStyle, MultiLeaderStyle, ObjectType, TableStyle};
use document::tables::{DimStyle, TextStyle};
use document::types::Handle;
use rustc_hash::FxHashMap;
use std::sync::Arc;
pub(crate) use crate::scene::clipboard::kernel::sync_mleaderstyle_dictionary;
pub(crate) use crate::scene::clipboard::kernel::MLEADERSTYLE_DICT_NAME;
pub use crate::ui::messages::StyleKind;

/// Lists a table or multiline style under `name` in its named-object
/// dictionary and returns that dictionary, the style's owner. The file keeps
/// only the styles a dictionary lists, and the reader names them by their key.
fn add_to_style_dictionary(
    doc: &mut document::Document,
    kind: StyleKind,
    name: &str,
    handle: Handle,
) -> Handle {
    let key = match kind {
        StyleKind::Table => "ACAD_TABLESTYLE",
        StyleKind::MLine => "ACAD_MLINESTYLE",
        _ => return Handle::NULL,
    };
    let dict_h = match doc.objects.get(&doc.header.named_objects_dict_handle) {
        Some(ObjectType::Dictionary(root)) => root
            .entries
            .iter()
            .find(|(entry, _)| entry.eq_ignore_ascii_case(key))
            .map(|(_, handle)| *handle),
        _ => None,
    };
    let Some(dict_h) = dict_h else {
        return Handle::NULL;
    };
    let Some(ObjectType::Dictionary(dict)) = doc.objects.get_mut(&dict_h) else {
        return Handle::NULL;
    };
    dict.entries.retain(|(_, entry)| *entry != handle);
    dict.add_entry(name, handle);
    dict_h
}

fn mleaderstyle_dict_handle(doc: &document::Document) -> Option<Handle> {
    let root_h = doc.header.named_objects_dict_handle;

    let root = match doc.objects.get(&root_h) {
        Some(ObjectType::Dictionary(root)) => root,
        _ => return None,
    };

    root.entries
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(MLEADERSTYLE_DICT_NAME))
        .map(|(_, handle)| *handle)
        .filter(|handle| matches!(doc.objects.get(handle), Some(ObjectType::Dictionary(_))))
}

fn import_mleaderstyle_names_from_dictionary(doc: &mut document::Document) {
    let Some(dict_h) = mleaderstyle_dict_handle(doc) else {
        return;
    };

    let entries = match doc.objects.get(&dict_h) {
        Some(ObjectType::Dictionary(dict)) => dict.entries.clone(),
        _ => return,
    };

    for (name, handle) in entries {
        if let Some(ObjectType::MultiLeaderStyle(style)) = doc.objects.get_mut(&handle) {
            style.name = name;
            style.owner_handle = dict_h;
        }
    }
}

/// Guarantee the built-in "Standard" style of every kind exists in `doc` —
/// a foreign or damaged file saved without them leaves the style dropdowns
/// broken with no way to recover, and new text/dimensions have nothing to
/// reference (#366). Missing entries are re-seeded with the app defaults.
/// Called on every file open; a no-op for healthy documents.
pub(crate) fn ensure_standard_styles(doc: &mut document::Document) {
    import_mleaderstyle_names_from_dictionary(doc);
    if !doc
        .text_styles
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case("Standard"))
    {
        let mut s = TextStyle::new("Standard");
        s.handle = doc.allocate_handle();
        let _ = doc.text_styles.add(s);
    }
    if !doc
        .dim_styles
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case("Standard"))
    {
        let mut s = DimStyle::new("Standard");
        s.handle = doc.allocate_handle();
        let _ = doc.dim_styles.add(s);
    }
    let has = |doc: &document::Document, pred: fn(&ObjectType) -> Option<&str>| {
        doc.objects
            .values()
            .filter_map(pred)
            .any(|n| n.eq_ignore_ascii_case("Standard"))
    };
    if !has(doc, |o| match o {
        ObjectType::TableStyle(s) => Some(&s.name),
        _ => None,
    }) {
        let mut s = TableStyle::standard();
        s.handle = doc.allocate_handle();
        doc.objects.insert(s.handle, ObjectType::TableStyle(Box::new(s)));
    }
    if !has(doc, |o| match o {
        ObjectType::MultiLeaderStyle(s) => Some(&s.name),
        _ => None,
    }) {
        let mut s = MultiLeaderStyle::standard();
        s.handle = doc.allocate_handle();
        doc.objects
            .insert(s.handle, ObjectType::MultiLeaderStyle(Box::new(s)));
    }
    sync_mleaderstyle_dictionary(doc);

    if !has(doc, |o| match o {
        ObjectType::MLineStyle(s) => Some(&s.name),
        _ => None,
    }) {
        let mut s = MLineStyle::standard();
        s.handle = doc.allocate_handle();
        doc.objects.insert(s.handle, ObjectType::MLineStyle(s));
    }
}

impl OpenCADStudio {
    // ── Queries ────────────────────────────────────────────────────────────

    /// All style names for `kind`, in display order (object-backed styles are
    /// sorted by name so the `HashMap` backing them renders stably).
    pub(super) fn style_names(&self, kind: StyleKind) -> Vec<String> {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let from_objects = |pick: fn(&ObjectType) -> Option<&str>| -> Vec<String> {
            let mut v: Vec<String> = doc
                .objects
                .values()
                .filter_map(pick)
                .map(str::to_string)
                .collect();
            v.sort_by_key(|a| a.to_lowercase());
            v
        };
        match kind {
            // Shape-file entries (complex linetype glyphs) are not text styles to
            // pick or edit; they have no name (#1634).
            StyleKind::Text => doc
                .text_styles
                .iter()
                .filter(|s| !s.is_shape_file)
                .map(|s| s.name.clone())
                .collect(),
            StyleKind::Dim => doc.dim_styles.iter().map(|s| s.name.clone()).collect(),
            StyleKind::Table => from_objects(|o| match o {
                ObjectType::TableStyle(s) => Some(s.name.as_str()),
                _ => None,
            }),
            StyleKind::MLeader => from_objects(|o| match o {
                ObjectType::MultiLeaderStyle(s) => Some(s.name.as_str()),
                _ => None,
            }),
            StyleKind::MLine => from_objects(|o| match o {
                ObjectType::MLineStyle(s) => Some(s.name.as_str()),
                _ => None,
            }),
            // The built-ins first, then by name.
            StyleKind::Linetype => {
                let mut names: Vec<String> =
                    doc.line_types.iter().map(|l| l.name.clone()).collect();
                let builtin_rank = |name: &str| match name.to_ascii_uppercase().as_str() {
                    "BYLAYER" => 0,
                    "BYBLOCK" => 1,
                    "CONTINUOUS" => 2,
                    _ => 3,
                };
                names.sort_by_key(|name| (builtin_rank(name), name.to_lowercase()));
                names
            }
        }
    }

    pub(super) fn style_selected(&self, kind: StyleKind) -> String {
        match kind {
            StyleKind::Text => self.text_style_manager.textstyle_selected.clone(),
            StyleKind::Dim => self.style_dialogs.dimstyle_selected.clone(),
            StyleKind::Table => self.table_style_manager.tablestyle_selected.clone(),
            StyleKind::MLeader => self.style_dialogs.mleaderstyle_selected.clone(),
            StyleKind::MLine => self.style_dialogs.mlstyle_selected.clone(),
            StyleKind::Linetype => self.linetype_manager.linetype_selected.clone(),
        }
    }

    fn set_style_selected(&mut self, kind: StyleKind, name: String) {
        match kind {
            StyleKind::Text => self.text_style_manager.textstyle_selected = name,
            StyleKind::Dim => self.style_dialogs.dimstyle_selected = name,
            StyleKind::Table => self.table_style_manager.tablestyle_selected = name,
            StyleKind::MLeader => self.style_dialogs.mleaderstyle_selected = name,
            StyleKind::MLine => self.style_dialogs.mlstyle_selected = name,
            StyleKind::Linetype => self.linetype_manager.linetype_selected = name,
        }
    }

    pub(super) fn style_exists(&self, kind: StyleKind, name: &str) -> bool {
        self.style_names(kind)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
    }

    /// First free `Style{n}` name for a fresh style.
    fn unique_new_name(&self, kind: StyleKind) -> String {
        let stem = if kind == StyleKind::Linetype {
            "Linetype"
        } else {
            "Style"
        };
        (1u32..)
            .map(|n| format!("{stem}{n}"))
            .find(|c| !self.style_exists(kind, c))
            .unwrap()
    }

    /// First free `{base} ({n})` name for a copy / disambiguated entry.
    pub(super) fn unique_suffixed_name(&self, kind: StyleKind, base: &str) -> String {
        (1u32..)
            .map(|n| format!("{base} ({n})"))
            .find(|c| !self.style_exists(kind, c))
            .unwrap()
    }

    // ── Per-manager glue (the only kind-specific list code) ────────────────

    /// Reload the property-editor buffers for the kinds that have them.
    fn load_style_bufs(&mut self, kind: StyleKind) {
        let i = self.active_tab;
        match kind {
            StyleKind::Text => self.load_textstyle_draft(i),
            StyleKind::Dim => {}
            StyleKind::MLeader => self.load_mleaderstyle_bufs(i),
            StyleKind::Table => self.load_tablestyle_bufs(i),
            StyleKind::MLine => self.load_mlstyle_bufs(i),
            StyleKind::Linetype => self.load_linetype_bufs(i),
        }
    }

    /// Refresh anything that mirrors the style list / current style after a
    /// mutation (ribbon dropdowns, geometry that depends on the style).
    pub(super) fn after_style_change(&mut self, kind: StyleKind) {
        // A new, renamed or deleted multileader style keeps its dictionary
        // entry and owner, whether or not the change is applied before a save.
        if kind == StyleKind::MLeader {
            sync_mleaderstyle_dictionary(&mut self.tabs[self.active_tab].scene.session.document);
        }
        if kind.in_ribbon() {
            self.sync_ribbon_styles();
        }
    }

    pub(crate) fn insert_default_style(&mut self, kind: StyleKind, name: &str, handle: Handle) {
        let doc = &mut self.tabs[self.active_tab].scene.session.document;
        match kind {
            StyleKind::Text => {
                let mut s = TextStyle::new(name);
                s.handle = handle;
                let _ = doc.text_styles.add(s);
            }
            StyleKind::Dim => {
                let mut s = DimStyle::new(name);
                s.handle = handle;
                let _ = doc.dim_styles.add(s);
            }
            StyleKind::Table => {
                let mut s = TableStyle::standard();
                s.name = name.to_string();
                s.handle = handle;
                s.owner_handle = add_to_style_dictionary(doc, kind, name, handle);
                doc.objects.insert(handle, ObjectType::TableStyle(Box::new(s)));
            }
            StyleKind::MLeader => {
                let mut s = MultiLeaderStyle::new(name);
                s.description = name.to_string();
                s.align_space = s.text_height;
                s.handle = handle;
                doc.objects.insert(handle, ObjectType::MultiLeaderStyle(Box::new(s)));
            }
            StyleKind::MLine => {
                let mut s = MLineStyle::standard();
                s.name = name.to_string();
                s.handle = handle;
                s.owner = add_to_style_dictionary(doc, kind, name, handle);
                doc.objects.insert(handle, ObjectType::MLineStyle(s));
            }
            StyleKind::Linetype => {
                let plan = crate::scene::linetype_service::plan_create(
                    doc,
                    name,
                    "",
                    &crate::app::update::linetype_manager::NEW_PATTERN,
                );
                if let Ok(mut s) = plan {
                    s.handle = handle;
                    let _ = doc.line_types.add(s);
                }
            }
        }
    }

    /// Clone the style named `src` under `name` with a fresh `handle`.
    /// Returns false if `src` no longer exists.
    pub(super) fn clone_style_as(
        &mut self,
        kind: StyleKind,
        src: &str,
        name: &str,
        handle: Handle,
    ) -> bool {
        let doc = &mut self.tabs[self.active_tab].scene.session.document;
        match kind {
            StyleKind::Text => {
                if let Some(mut s) = doc.text_styles.get(src).cloned() {
                    s.name = name.to_string();
                    s.handle = handle;
                    // A copy of a referenced style is the drawing's own.
                    s.xref_dependent = false;
                    s.xref_block_record_handle = Handle::NULL;
                    let _ = doc.text_styles.add(s);
                    return true;
                }
            }
            StyleKind::Dim => {
                if let Some(mut s) = doc.dim_styles.get(src).cloned() {
                    s.name = name.to_string();
                    s.handle = handle;
                    let _ = doc.dim_styles.add(s);
                    return true;
                }
            }
            StyleKind::Table => {
                if let Some(mut s) = find_object_style(doc, src, |o| match o {
                    ObjectType::TableStyle(s) => Some((s.name.as_str(), s.clone())),
                    _ => None,
                }) {
                    s.name = name.to_string();
                    s.handle = handle;
                    s.raw_dxf_codes = None;
                    // The copy gets its own starting table.
                    let template =
                        s.template()
                            .and_then(|template| match doc.objects.get(&template) {
                                Some(ObjectType::TableTemplate(table)) => Some(table.clone()),
                                _ => None,
                            });
                    s.modern_cell_style_handle = document::Handle::NULL;
                    if let Some(mut table) = template {
                        let copy = doc.allocate_handle();
                        table.common.handle = copy;
                        table.common.owner_handle = handle;
                        table.common.reactors = vec![handle];
                        table.table_style_handle = Some(handle);
                        doc.objects.insert(copy, ObjectType::TableTemplate(table));
                        s.modern_cell_style_handle = copy;
                    }
                    s.owner_handle = add_to_style_dictionary(doc, kind, name, handle);
                    doc.objects.insert(handle, ObjectType::TableStyle(s));
                    return true;
                }
            }
            StyleKind::MLeader => {
                if let Some(mut s) = find_object_style(doc, src, |o| match o {
                    ObjectType::MultiLeaderStyle(s) => Some((s.name.as_str(), s.clone())),
                    _ => None,
                }) {
                    // The copy keeps the description of the style it
                    // starts from.
                    s.name = name.to_string();
                    s.handle = handle;
                    doc.objects.insert(handle, ObjectType::MultiLeaderStyle(s));
                    return true;
                }
            }
            StyleKind::MLine => {
                if let Some(mut s) = find_object_style(doc, src, |o| match o {
                    ObjectType::MLineStyle(s) => Some((s.name.as_str(), s.clone())),
                    _ => None,
                }) {
                    s.name = name.to_string();
                    s.handle = handle;
                    s.owner = add_to_style_dictionary(doc, kind, name, handle);
                    doc.objects.insert(handle, ObjectType::MLineStyle(s));
                    return true;
                }
            }
            StyleKind::Linetype => {
                if let Some(mut s) = doc.line_types.get(src).cloned() {
                    s.name = name.to_string();
                    s.handle = handle;
                    // A copy of a referenced linetype is the drawing's own.
                    s.xref_dependent = false;
                    s.xref_block_record_handle = Handle::NULL;
                    // A copy of Continuous needs a pattern to edit.
                    if s.elements.is_empty() {
                        for length in crate::app::update::linetype_manager::NEW_PATTERN {
                            s.add_element(document::tables::linetype::LineTypeElement {
                                length,
                                complex: None,
                            });
                        }
                        s.pattern_length = crate::app::update::linetype_manager::NEW_PATTERN
                            .iter()
                            .map(|v| v.abs())
                            .sum();
                    }
                    let _ = doc.line_types.add(s);
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn remove_style_storage(&mut self, kind: StyleKind, name: &str) -> bool {
        remove_style(&mut self.tabs[self.active_tab].scene.session.document, kind, name)
    }

    pub(super) fn style_in_use(&self, kind: StyleKind, name: &str) -> bool {
        let tab = &self.tabs[self.active_tab];
        style_in_use(&tab.scene.session.document, kind, name, &tab.active_mleader_style)
    }

    /// Rename `old`→`new` in the backing store, re-keying table entries and
    /// rewriting name-based references + current-style pointers.
    pub(super) fn rename_style_storage(&mut self, kind: StyleKind, old: &str, new: &str) {
        let i = self.active_tab;
        match kind {
            StyleKind::Text => {
                let doc = &mut self.tabs[i].scene.session.document;
                if let Some(mut s) = doc.text_styles.get(old).cloned() {
                    s.name = new.to_string();
                    if !s.handle.is_valid() {
                        s.handle = doc.allocate_handle();
                    }
                    let _ = doc.text_styles.add(s);
                }
                doc.text_styles.remove(old);
                if doc.header.current_text_style_name.eq_ignore_ascii_case(old) {
                    doc.header.current_text_style_name = new.to_string();
                }
                // Only the texts naming the style change, each through
                // `get_entity_mut`: a bulk `entities_mut` pass would drop the
                // stored record of every entity in the drawing.
                let handles: Vec<Handle> = doc
                    .entities()
                    .filter(|entity| names_text_style(entity, old))
                    .map(|entity| entity.common().handle)
                    .collect();
                for handle in handles {
                    // The open manager restores these on Close and puts them
                    // in the Apply undo step.
                    if let (Some(stage), Some(before)) =
                        (self.style_manager.style_stage.as_mut(), doc.get_entity_arc(handle))
                    {
                        stage.entities.entry(handle).or_insert(before);
                    }
                    match doc.get_entity_mut(handle) {
                        Some(document::entities::EntityType::Text(t)) => t.style = new.to_string(),
                        Some(document::entities::EntityType::MText(t)) => t.style = new.to_string(),
                        Some(document::entities::EntityType::AttributeEntity(a)) => {
                            a.text_style = new.to_string()
                        }
                        Some(document::entities::EntityType::AttributeDefinition(a)) => {
                            a.text_style = new.to_string()
                        }
                        Some(document::entities::EntityType::Insert(insert)) => {
                            for attribute in &mut insert.attributes {
                                if attribute.text_style.eq_ignore_ascii_case(old) {
                                    attribute.text_style = new.to_string();
                                }
                            }
                        }
                        _ => {}
                    }
                }
                for object in doc.objects.values_mut() {
                    let ObjectType::TableStyle(style) = object else {
                        continue;
                    };
                    for row in [
                        &mut style.data_row_style,
                        &mut style.header_row_style,
                        &mut style.title_row_style,
                    ] {
                        if row.text_style_name.eq_ignore_ascii_case(old) {
                            row.text_style_name = new.to_string();
                        }
                    }
                }
                // Dimension styles name their text style; follow the rename so
                // Apply keeps resolving the handle instead of collapsing to NULL.
                for ds in doc.dim_styles.iter_mut() {
                    if ds.dimtxsty.eq_ignore_ascii_case(old) {
                        ds.dimtxsty = new.to_string();
                    }
                }
            }
            StyleKind::Dim => {
                let doc = &mut self.tabs[i].scene.session.document;
                // The family members (`NAME$0` linear, `$2` angular, ...)
                // follow their parent's name.
                let renames: Vec<(String, String)> = doc
                    .dim_styles
                    .iter()
                    .filter_map(|style| {
                        if style.name.eq_ignore_ascii_case(old) {
                            return Some((style.name.clone(), new.to_string()));
                        }
                        let (parent, member) = style.name.rsplit_once('$')?;
                        (parent.eq_ignore_ascii_case(old)
                            && !member.is_empty()
                            && member.chars().all(|c| c.is_ascii_digit()))
                        .then(|| (style.name.clone(), format!("{new}${member}")))
                    })
                    .collect();
                for (from, to) in &renames {
                    if let Some(mut s) = doc.dim_styles.get(from).cloned() {
                        s.name = to.clone();
                        if !s.handle.is_valid() {
                            s.handle = doc.allocate_handle();
                        }
                        if doc.dim_styles.add(s).is_ok() {
                            doc.dim_styles.remove(from);
                        }
                    }
                }
                if doc.header.current_dimstyle_name.eq_ignore_ascii_case(old) {
                    doc.header.current_dimstyle_name = new.to_string();
                }
                // Only the objects naming the style change, each through
                // `get_entity_mut`: a bulk `entities_mut` pass would drop the
                // stored record of every entity in the drawing.
                let handles: Vec<Handle> = doc
                    .entities()
                    .filter(|entity| match entity {
                        document::entities::EntityType::Dimension(d) => {
                            d.base().style_name.eq_ignore_ascii_case(old)
                        }
                        document::entities::EntityType::Leader(l) => {
                            l.dimension_style.eq_ignore_ascii_case(old)
                        }
                        document::entities::EntityType::Tolerance(t) => {
                            t.dimension_style_name.eq_ignore_ascii_case(old)
                        }
                        _ => false,
                    })
                    .map(|entity| entity.common().handle)
                    .collect();
                for handle in handles {
                    if let (Some(stage), Some(before)) =
                        (self.style_manager.style_stage.as_mut(), doc.get_entity_arc(handle))
                    {
                        stage.entities.entry(handle).or_insert(before);
                    }
                    match doc.get_entity_mut(handle) {
                        Some(document::entities::EntityType::Dimension(d)) => {
                            d.base_mut().style_name = new.to_string()
                        }
                        Some(document::entities::EntityType::Leader(l)) => {
                            l.dimension_style = new.to_string()
                        }
                        Some(document::entities::EntityType::Tolerance(t)) => {
                            t.dimension_style_name = new.to_string()
                        }
                        _ => {}
                    }
                }
            }
            StyleKind::Table => {
                let doc = &mut self.tabs[i].scene.session.document;
                if let Some(h) = object_handle(doc, old, kind) {
                    let owner = add_to_style_dictionary(doc, kind, new, h);
                    if let Some(ObjectType::TableStyle(s)) = doc.objects.get_mut(&h) {
                        s.name = new.to_string();
                        s.owner_handle = owner;
                    }
                }
                if self.ribbon.active_table_style.eq_ignore_ascii_case(old) {
                    self.ribbon.active_table_style = new.to_string();
                }
                if doc
                    .header
                    .current_table_style_name
                    .eq_ignore_ascii_case(old)
                {
                    doc.header.current_table_style_name = new.to_string();
                }
            }
            StyleKind::MLeader => {
                {
                    let doc = &mut self.tabs[i].scene.session.document;
                    if let Some(h) = object_handle(doc, old, kind) {
                        if let Some(ObjectType::MultiLeaderStyle(s)) = doc.objects.get_mut(&h) {
                            // The description written with the style is its name.
                            if s.description.is_empty() || s.description == s.name {
                                s.description = new.to_string();
                            }
                            s.name = new.to_string();
                        }
                    }
                    if doc
                        .header
                        .current_mleader_style_name
                        .eq_ignore_ascii_case(old)
                    {
                        doc.header.current_mleader_style_name = new.to_string();
                    }
                }
                if self.tabs[i].active_mleader_style.eq_ignore_ascii_case(old) {
                    self.tabs[i].active_mleader_style = new.to_string();
                }
                if self.ribbon.active_mleader_style.eq_ignore_ascii_case(old) {
                    self.ribbon.active_mleader_style = new.to_string();
                }
            }
            StyleKind::MLine => {
                let doc = &mut self.tabs[i].scene.session.document;
                if let Some(h) = object_handle(doc, old, kind) {
                    let owner = add_to_style_dictionary(doc, kind, new, h);
                    if let Some(ObjectType::MLineStyle(s)) = doc.objects.get_mut(&h) {
                        s.name = new.to_string();
                        s.owner = owner;
                    }
                }
                if doc.header.multiline_style.eq_ignore_ascii_case(old) {
                    doc.header.multiline_style = new.to_string();
                }
                for entity in doc.entities_mut() {
                    if let document::entities::EntityType::MLine(line) = entity {
                        if line.style_name.eq_ignore_ascii_case(old) {
                            line.style_name = new.to_string();
                        }
                    }
                }
            }
            StyleKind::Linetype => {
                use crate::scene::linetype_service as service;
                let doc = &mut self.tabs[i].scene.session.document;
                if doc.line_types.rename(old, new.to_string()).is_err() {
                    return;
                }
                for handle in service::entities_naming(doc, old) {
                    // The open manager restores these on Close and puts them
                    // in the Apply undo step.
                    if let (Some(stage), Some(before)) =
                        (self.style_manager.style_stage.as_mut(), doc.get_entity_arc(handle))
                    {
                        stage.entities.entry(handle).or_insert(before);
                    }
                    if let Some(entity) = doc.get_entity_mut(handle) {
                        service::retarget_entity(entity, old, new);
                    }
                }
                service::rename_table_references(doc, old, new);
            }
        }
    }

    // ── Public operations (called by the message handlers) ─────────────────

    // Note: the structural ops below mutate the document live (so the dialog
    // shows a preview) but do NOT mark the tab dirty, push undo, or rebuild the
    // drawing. Those side effects are deferred to `style_stage_commit` (Apply);
    // closing the window without Apply calls `style_stage_discard`, which
    // restores the snapshot taken when the manager opened.

    /// Write the open property editor into its style before a list operation,
    /// so a value typed but not yet applied is neither lost nor copied stale.
    fn flush_style_editor(&mut self, kind: StyleKind) {
        if kind == StyleKind::Text {
            self.flush_textstyle_draft();
        }
        if kind == StyleKind::Linetype {
            self.flush_linetype_draft();
        }
    }

    /// The text style editor holds a value it cannot apply: leaving the style
    /// would drop it, so New, Copy, Delete, Rename and switching wait until it
    /// is fixed (the window says why beside Apply).
    pub(super) fn style_editor_blocked(&self, kind: StyleKind) -> bool {
        match kind {
            StyleKind::Text => self.text_style_manager.textstyle_draft.invalid_fields() > 0,
            StyleKind::Linetype => self.linetype_draft_error().is_some(),
            _ => false,
        }
    }

    /// An external-reference style: flagged, or merged in as `XREF|Name`.
    fn style_is_read_only(&self, kind: StyleKind, name: &str) -> bool {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        match kind {
            StyleKind::Text => {
                name.contains('|') || doc.text_styles.get(name).is_some_and(|s| s.xref_dependent)
            }
            StyleKind::Linetype => self.linetype_is_locked(name),
            _ => false,
        }
    }

    pub(super) fn style_new(&mut self, kind: StyleKind) -> iced::Task<crate::app::Message> {
        if self.style_editor_blocked(kind) {
            return iced::Task::none();
        }
        self.flush_style_editor(kind);
        let i = self.active_tab;
        let name = self.unique_new_name(kind);
        let h = self.tabs[i].scene.session.document.allocate_handle();
        // A new dimension or text style starts from the selected one: the
        // bare defaults are inch-sized, so in a metric drawing its arrows,
        // gaps and text would come out too small to see.
        let src = self.style_selected(kind);
        let from_selected = matches!(kind, StyleKind::Dim | StyleKind::Text);
        if !from_selected || !self.clone_style_as(kind, &src, &name, h) {
            self.insert_default_style(kind, &name, h);
        }
        self.set_style_selected(kind, name.clone());
        self.load_style_bufs(kind);
        self.after_style_change(kind);
        self.command_line
            .push_output(crate::tf!("Style '{name}' created.").as_ref());
        self.rename_new_style(kind, name)
    }

    pub(super) fn style_copy(&mut self, kind: StyleKind) -> iced::Task<crate::app::Message> {
        if self.style_editor_blocked(kind) {
            return iced::Task::none();
        }
        self.flush_style_editor(kind);
        let i = self.active_tab;
        let src = self.style_selected(kind);
        // `XREF|Notes` is copied as `Notes (1)`: a name with `|` stays read only.
        let base = src.rsplit('|').next().unwrap_or(&src);
        let name = self.unique_suffixed_name(kind, base);
        let h = self.tabs[i].scene.session.document.allocate_handle();
        if !self.clone_style_as(kind, &src, &name, h) {
            return iced::Task::none();
        }
        self.set_style_selected(kind, name.clone());
        self.load_style_bufs(kind);
        self.after_style_change(kind);
        self.command_line
            .push_output(crate::tf!("Style '{name}' created.").as_ref());
        self.rename_new_style(kind, name)
    }

    /// A new style opens with its generated name ready to be typed over.
    fn rename_new_style(
        &mut self,
        kind: StyleKind,
        name: String,
    ) -> iced::Task<crate::app::Message> {
        self.style_rename_start(kind, name);
        let id = crate::ui::style::style_list::rename_input_id();
        iced::Task::batch([
            iced::widget::operation::focus(id.clone()),
            iced::widget::operation::select_all(id),
        ])
    }

    pub(super) fn style_delete(&mut self, kind: StyleKind) {
        if self.style_editor_blocked(kind) {
            return;
        }
        self.flush_style_editor(kind);
        let name = self.style_selected(kind);
        if name.eq_ignore_ascii_case("Standard") {
            self.command_line
                .push_error(crate::t!("Cannot delete the Standard style.").as_ref());
            return;
        }
        if self.style_is_read_only(kind, &name) {
            self.command_line
                .push_error(crate::t!("Referenced style · Read only").as_ref());
            return;
        }
        if self.style_in_use(kind, &name) {
            self.command_line
                .push_error(crate::t!("Cannot delete a style that is current or in use.").as_ref());
            return;
        }
        if !self.remove_style_storage(kind, &name) {
            return;
        }
        let first = self
            .style_names(kind)
            .into_iter()
            .next()
            .unwrap_or_else(|| "Standard".to_string());
        self.set_style_selected(kind, first);
        self.load_style_bufs(kind);
        self.after_style_change(kind);
        self.command_line
            .push_output(crate::tf!("Style '{name}' deleted.").as_ref());
    }

    /// Begin inline rename of the double-clicked style.
    pub(super) fn style_rename_start(&mut self, kind: StyleKind, name: String) {
        if self.style_editor_blocked(kind) {
            return;
        }
        self.flush_style_editor(kind);
        self.set_style_selected(kind, name.clone());
        self.load_style_bufs(kind);
        self.style_manager.style_rename_buf = name.clone();
        self.style_manager.style_rename = Some(name);
        self.style_manager.style_rename_kind = Some(kind);
    }

    /// Commit the inline rename. No-op (with feedback) on empty / unchanged /
    /// colliding names, and the Standard style cannot be renamed.
    pub(super) fn style_rename_commit(&mut self, kind: StyleKind) {
        let Some(old) = self.style_manager.style_rename.take() else {
            return;
        };
        let typed = std::mem::take(&mut self.style_manager.style_rename_buf);
        let new = typed.trim().to_string();
        // A text style name follows the window's naming rules; a refusal is
        // shown on a card and the style keeps its name.
        if kind == StyleKind::Text && !new.eq_ignore_ascii_case(&old) {
            let notice = crate::ui::style::textstyle::name_notice(&typed, |trimmed| {
                self.style_exists(kind, trimmed)
            });
            if let Some(notice) = notice {
                self.text_style_manager.textstyle_card = Some(crate::ui::style::textstyle::Card::Name(notice));
                return;
            }
        }
        if new.is_empty() || new.eq_ignore_ascii_case(&old) {
            return;
        }

        if old.eq_ignore_ascii_case("Standard") {
            self.command_line
                .push_error(crate::t!("Cannot rename the Standard style.").as_ref());
            return;
        }
        if self.style_is_read_only(kind, &old) || new.contains('|') {
            self.command_line
                .push_error(crate::t!("Referenced style · Read only").as_ref());
            return;
        }
        if kind == StyleKind::Linetype {
            let doc = &self.tabs[self.active_tab].scene.session.document;
            if let Err(error) = crate::scene::linetype_service::plan_rename(doc, &old, &new) {
                self.command_line.push_error(&error.to_string());
                return;
            }
        }
        if self.style_exists(kind, &new) {
            self.command_line
                .push_error(crate::tf!("Style '{new}' already exists.").as_ref());
            return;
        }
        self.rename_style_storage(kind, &old, &new);
        if self.style_selected(kind).eq_ignore_ascii_case(&old) {
            self.set_style_selected(kind, new.clone());
        }
        self.load_style_bufs(kind);
        self.after_style_change(kind);
        // The text style window renames without a line, as it creates and
        // deletes.
        if kind != StyleKind::Text {
            self.command_line
                .push_output(crate::tf!("Renamed '{old}' → '{new}'.").as_ref());
        }
    }

    pub(super) fn style_rename_cancel(&mut self) {
        self.style_manager.style_rename = None;
        self.style_manager.style_rename_buf.clear();
    }

    // ── Staging: nothing persists until Apply ──────────────────────────────
    //
    // A style manager is a transaction. When it opens we snapshot the style
    // tables / objects / current pointers; every New / Copy / Delete / Rename /
    // Set Current / property edit mutates the live document for an in-dialog
    // preview, but the tab stays clean and the drawing is not rebuilt. Apply
    // commits (marks dirty, pushes one undo entry, rebuilds); closing the
    // window without Apply discards by restoring the snapshot.

    /// Snapshot the style-related document state into a transferable record.
    pub(super) fn capture_style_state(&self, linetypes: bool) -> StyleStateSnapshot {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let style_objects = doc
            .objects
            .iter()
            .filter(|(_, o)| {
                matches!(
                    o,
                    ObjectType::TableStyle(_)
                        | ObjectType::TableTemplate(_)
                        | ObjectType::MLineStyle(_)
                        | ObjectType::MultiLeaderStyle(_)
                )
            })
            .map(|(&h, o)| (h, o.clone()))
            .collect();
        StyleStateSnapshot {
            text_styles: doc.text_styles.clone(),
            dim_styles: doc.dim_styles.clone(),
            style_objects,
            current_text: doc.header.current_text_style_name.clone(),
            current_dim: doc.header.current_dimstyle_name.clone(),
            multiline_style: doc.header.multiline_style.clone(),
            current_table: doc.header.current_table_style_name.clone(),
            current_mleader: doc.header.current_mleader_style_name.clone(),
            active_table: self.ribbon.active_table_style.clone(),
            active_mleader: self.ribbon.active_mleader_style.clone(),
            tab_active_mleader: self.tabs[i].active_mleader_style.clone(),
            dim_overrides: self.tabs[i].scene.annotation_edits.dim_overrides.clone(),
            dim_style_xdata: doc
                .dim_styles
                .iter()
                .filter_map(|style| {
                    doc.object_xdata(style.handle)
                        .map(|data| (style.handle, data.clone()))
                })
                .collect(),
            text_orientation: doc
                .text_styles
                .iter()
                .filter(|style| crate::scene::annotative::text_style_orientation(doc, style.handle))
                .map(|style| style.handle)
                .collect(),
            linetypes: linetypes.then(|| LinetypeState {
                table: doc.line_types.clone(),
                layer_linetypes: doc
                    .layers
                    .iter()
                    .map(|layer| (layer.handle, layer.line_type.clone()))
                    .collect(),
                layer_states: doc.layer_states(),
                current_name: doc.header.current_linetype_name.clone(),
                current_handle: doc.header.current_linetype_handle,
                ltscale: doc.header.linetype_scale,
                celtscale: doc.header.current_entity_linetype_scale,
                psltscale: doc.header.paper_space_linetype_scaling,
                msltscale: self.tabs[i].scene.model_linetype_scaling(),
            }),
        }
    }

    /// Overwrite the live style state with a snapshot (used by commit's undo
    /// dance and by discard).
    pub(super) fn restore_style_state(&mut self, i: usize, snap: &StyleStateSnapshot) {
        let doc = &mut self.tabs[i].scene.session.document;
        doc.text_styles = snap.text_styles.clone();
        doc.dim_styles = snap.dim_styles.clone();
        doc.objects.retain(|_, o| {
            !matches!(
                o,
                ObjectType::TableStyle(_)
                    | ObjectType::TableTemplate(_)
                    | ObjectType::MLineStyle(_)
                    | ObjectType::MultiLeaderStyle(_)
            )
        });
        for (h, o) in &snap.style_objects {
            doc.objects.insert(*h, o.clone());
        }
        sync_mleaderstyle_dictionary(doc);
        doc.header.current_text_style_name = snap.current_text.clone();
        doc.header.current_dimstyle_name = snap.current_dim.clone();
        doc.header.multiline_style = snap.multiline_style.clone();
        doc.header.current_table_style_name = snap.current_table.clone();
        doc.header.current_mleader_style_name = snap.current_mleader.clone();
        if i == self.active_tab {
            self.ribbon.active_table_style = snap.active_table.clone();
            self.ribbon.active_mleader_style = snap.active_mleader.clone();
        }
        self.tabs[i].active_mleader_style = snap.tab_active_mleader.clone();
        self.tabs[i].scene.annotation_edits.dim_overrides = snap.dim_overrides.clone();
        // The extended data of the dimension styles (break size, jog
        // height, DIMTALN) goes back with them.
        let doc = &mut self.tabs[i].scene.session.document;
        for (handle, data) in &snap.dim_style_xdata {
            for record in data.records() {
                doc.set_object_xdata_record(*handle, record.clone());
            }
        }
        let handles: Vec<Handle> = doc.text_styles.iter().map(|style| style.handle).collect();
        for handle in handles {
            crate::scene::annotative::set_text_style_orientation(
                doc,
                handle,
                snap.text_orientation.contains(&handle),
            );
        }
        if let Some(state) = &snap.linetypes {
            let scene = &mut self.tabs[i].scene;
            let doc = &mut scene.session.document;
            doc.line_types = state.table.clone();
            for layer in doc.layers.iter_mut() {
                if let Some((_, linetype)) = state
                    .layer_linetypes
                    .iter()
                    .find(|(handle, _)| *handle == layer.handle)
                {
                    layer.line_type.clone_from(linetype);
                }
            }
            let live = doc.layer_states();
            for saved in &state.layer_states {
                if live.iter().find(|s| s.name == saved.name) != Some(saved) {
                    doc.store_layer_state(saved.clone());
                }
            }
            doc.header.current_linetype_name = state.current_name.clone();
            doc.header.current_linetype_handle = state.current_handle;
            doc.header.linetype_scale = state.ltscale;
            doc.header.current_entity_linetype_scale = state.celtscale;
            doc.header.paper_space_linetype_scaling = state.psltscale;
            if scene.model_linetype_scaling() != state.msltscale {
                scene.set_model_linetype_scaling(state.msltscale);
            }
            scene.bump_geometry();
            if i == self.active_tab {
                self.sync_ribbon_layers();
                self.sync_ribbon_from_selection();
            }
        }
    }

    /// The text style with this handle as it was before the open manager's
    /// changes, or as last applied.
    pub(super) fn text_style_baseline(&self, handle: Handle) -> Option<&TextStyle> {
        let stage = self.style_manager.style_stage.as_ref()?;
        stage
            .baseline
            .text_styles
            .iter()
            .find(|style| style.handle == handle)
    }

    /// The open manager's transaction keeps `handle` as it is now: Close
    /// restores it and Apply puts it in the undo step.
    pub(super) fn style_stage_keep_entity(&mut self, tab: usize, handle: Handle) {
        if let (Some(stage), Some(before)) = (
            self.style_manager.style_stage.as_mut(),
            self.tabs[tab].scene.session.document.get_entity_arc(handle),
        ) {
            stage.entities.entry(handle).or_insert(before);
        }
    }

    /// Begin a staging transaction for a freshly-opened style manager.
    pub(super) fn style_stage_begin(&mut self) {
        self.begin_style_stage(false);
    }

    /// As [`Self::style_stage_begin`], for the Linetype Manager. Only it
    /// snapshots the linetype table, layers' linetypes and layer states:
    /// dialogs do not block the drawing, so another manager's Close must not
    /// undo an unrelated edit made while it was open.
    pub(super) fn style_stage_begin_linetypes(&mut self) {
        self.begin_style_stage(true);
    }

    fn begin_style_stage(&mut self, linetypes: bool) {
        let dirty_at_open = self.tabs[self.active_tab].dirty;
        let baseline = self.capture_style_state(linetypes);
        self.style_manager.style_stage = Some(StyleStage {
            dirty_at_open,
            baseline,
            entities: FxHashMap::default(),
            linetypes,
            one_step: false,
            merge_at: None,
        });
    }

    /// Whether the open transaction covers linetypes.
    pub(super) fn linetypes_are_staged(&self) -> bool {
        self.style_manager.style_stage
            .as_ref()
            .is_some_and(|stage| stage.linetypes)
    }

    /// Commit the staged changes (Apply): make them permanent with a single
    /// undo entry, mark the tab dirty, and rebuild the drawing.
    pub(super) fn style_stage_commit(&mut self) {
        let i = self.active_tab;
        let Some(mut stage) = self.style_manager.style_stage.take() else {
            // No staged edits: a bare Apply has no geometry work to publish.
            self.sync_ribbon_styles();
            return;
        };
        sync_mleaderstyle_dictionary(&mut self.tabs[i].scene.session.document);

        let linetypes = stage.linetypes;
        let edited = self.capture_style_state(linetypes);
        let doc = &self.tabs[i].scene.session.document;
        let entities: Vec<_> = stage
            .entities
            .into_iter()
            .filter_map(|(handle, before)| {
                let after = doc.get_entity_arc(handle);
                let same = after
                    .as_ref()
                    .is_some_and(|after| Arc::ptr_eq(after, &before));
                (!same).then_some((handle, Some(before), after))
            })
            .collect();
        let changed = edited != stage.baseline || !entities.is_empty();
        if changed {
            self.tabs[i].dirty = true;
            let (text_names, dim_names, object_handles) = edited.changed_keys(&stage.baseline);
            let changed_mleader_styles: Vec<document::objects::MultiLeaderStyle> = object_handles
                .iter()
                .filter_map(
                    |handle| match self.tabs[i].scene.session.document.objects.get(handle) {
                        Some(document::objects::ObjectType::MultiLeaderStyle(style)) => {
                            Some(style.clone())
                        }
                        _ => None,
                    },
                )
                .map(|b| *b).collect();

            let mut changed_mleaders = Vec::new();

            for style in changed_mleader_styles {
                let entity_handles: Vec<document::Handle> = {
                    let doc = &self.tabs[i].scene.session.document;

                    doc.entities()
                        .filter_map(|entity| match entity {
                            document::EntityType::MultiLeader(ml)
                                if ml.style_handle == Some(style.handle) =>
                            {
                                Some(ml.common.handle)
                            }
                            _ => None,
                        })
                        .collect()
                };

                for handle in entity_handles {
                    if crate::scene::annotative::apply_mleader_style_to_object(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        &style,
                    ) {
                        changed_mleaders.push((handle, crate::scene::ChangeKind::Modified));
                    }
                }
            }

            if !changed_mleaders.is_empty() {
                self.tabs[i].scene.bump_entities(&changed_mleaders);
            }
            self.tabs[i]
                .scene
                .invalidate_text_style_dependencies_many(&text_names);
            self.tabs[i]
                .scene
                .invalidate_dim_style_dependencies_many(&dim_names);
            self.tabs[i]
                .scene
                .invalidate_object_style_dependencies(&object_handles);
            let renamed: Vec<_> = entities
                .iter()
                .map(|(handle, _, _)| (*handle, crate::scene::ChangeKind::Modified))
                .collect();
            self.tabs[i].scene.bump_entities(&renamed);
            if linetypes {
                if let (Some(new_lt), Some(old_lt)) =
                    (edited.linetypes.as_ref(), stage.baseline.linetypes.as_ref())
                {
                    new_lt.invalidate_diff(old_lt, &mut self.tabs[i].scene);
                }
            }
            let merge_at = stage.merge_at.filter(|_| stage.one_step);
            self.commit_style_undo(
                i,
                stage.baseline,
                edited,
                entities,
                stage.dirty_at_open,
                merge_at,
            );
            stage.merge_at = Some(self.tabs[i].history.undo_stack.len());
        } else {
            self.tabs[i].dirty = stage.dirty_at_open;
        }
        self.sync_ribbon_styles();
        if linetypes {
            self.sync_ribbon_layers();
            self.sync_ribbon_from_selection();
        }
        // An open MTEXT editor shows its style's new values.
        self.mtext_follow_style_table();
        // Re-baseline so further edits in the still-open window stage afresh.
        // Captured after the ribbon sync, which can move the ribbon's active
        // styles: a second untouched Apply must find nothing changed.
        self.style_manager.style_stage = Some(StyleStage {
            dirty_at_open: self.tabs[i].dirty,
            baseline: self.capture_style_state(linetypes),
            entities: FxHashMap::default(),
            linetypes,
            one_step: stage.one_step,
            merge_at: stage.merge_at,
        });
    }

    /// A child manager's Apply: its changes stay staged in the parent's
    /// transaction (one undo step when the parent closes) and become what
    /// the child's Close keeps. `false` when there is no parent.
    pub(super) fn style_stage_child_apply(&mut self) -> bool {
        let Some(parent) = self.style_manager.style_parent_stage.as_mut() else {
            return false;
        };
        if let Some(child) = self.style_manager.style_stage.take() {
            // The parent keeps each entity as it was before either opened.
            for (handle, before) in child.entities {
                parent.entities.entry(handle).or_insert(before);
            }
            self.style_manager.style_stage = Some(StyleStage {
                dirty_at_open: child.dirty_at_open,
                baseline: self.capture_style_state(child.linetypes),
                entities: FxHashMap::default(),
                linetypes: child.linetypes,
                one_step: child.one_step,
                merge_at: child.merge_at,
            });
        }
        self.sync_ribbon_styles();
        true
    }

    /// A child manager closes: what it did not apply is taken back and the
    /// parent's transaction goes on.
    pub(super) fn style_stage_child_close(&mut self) {
        self.style_stage_discard();
        self.style_manager.style_stage = self.style_manager.style_parent_stage.take();
    }

    /// Discard staged changes (window closed without Apply): restore the
    /// snapshot taken when the manager opened.
    pub(super) fn style_stage_discard(&mut self) {
        let Some(stage) = self.style_manager.style_stage.take() else {
            return;
        };
        let i = self.active_tab;
        self.restore_style_state(i, &stage.baseline);
        let doc = &mut self.tabs[i].scene.session.document;
        let restored: Vec<_> = stage
            .entities
            .into_iter()
            .filter_map(|(handle, before)| {
                doc.replace_entity_arc(handle, before)
                    .map(|_| (handle, crate::scene::ChangeKind::Modified))
            })
            .collect();
        if !restored.is_empty() {
            self.tabs[i].scene.bump_entities(&restored);
        }
        self.tabs[i].dirty = stage.dirty_at_open;
        self.sync_ribbon_styles();
    }
}

/// Snapshot of every document field a style manager can touch.
#[derive(Clone, PartialEq)]
pub(super) struct StyleStateSnapshot {
    text_styles: document::tables::Table<TextStyle>,
    dim_styles: document::tables::Table<DimStyle>,
    style_objects: Vec<(Handle, ObjectType)>,
    current_text: String,
    current_dim: String,
    multiline_style: String,
    current_table: String,
    current_mleader: String,
    active_table: String,
    active_mleader: String,
    tab_active_mleader: String,
    /// The current style's overrides for new dimensions.
    dim_overrides: Option<(String, Vec<(i16, document::xdata::XDataValue)>)>,
    dim_style_xdata: Vec<(Handle, document::xdata::ExtendedData)>,
    /// The text styles that match their text orientation to the layout.
    text_orientation: Vec<Handle>,
    linetypes: Option<LinetypeState>,
}

/// What the Linetype Manager can touch beyond the style tables.
#[derive(Clone, PartialEq)]
pub(super) struct LinetypeState {
    table: document::tables::Table<document::tables::LineType>,
    layer_linetypes: Vec<(Handle, String)>,
    layer_states: Vec<document::LayerState>,
    current_name: String,
    current_handle: Handle,
    ltscale: f64,
    celtscale: f64,
    psltscale: bool,
    msltscale: bool,
}

fn diff_table_names<T: document::tables::TableEntry + PartialEq>(
    a: &document::tables::Table<T>,
    b: &document::tables::Table<T>,
) -> Vec<String> {
    a.iter()
        .filter(|entry| b.get(entry.name()) != Some(*entry))
        .map(|entry| entry.name().to_string())
        .chain(
            b.iter()
                .filter(|entry| a.get(entry.name()) != Some(*entry))
                .map(|entry| entry.name().to_string()),
        )
        .collect::<rustc_hash::FxHashSet<_>>()
        .into_iter()
        .collect()
}

impl LinetypeState {
    fn invalidate_diff(&self, other: &Self, scene: &mut crate::scene::Scene) {
        if (self.ltscale - other.ltscale).abs() > f64::EPSILON
            || self.psltscale != other.psltscale
            || self.msltscale != other.msltscale
        {
            scene.bump_geometry();
            return;
        }
        let linetype_names = diff_table_names(&self.table, &other.table);
        if !linetype_names.is_empty() {
            scene.invalidate_linetype_dependencies(&linetype_names);
        }
        let self_layers: rustc_hash::FxHashMap<_, _> = self
            .layer_linetypes
            .iter()
            .map(|(h, lt)| (*h, lt.as_str()))
            .collect();
        let other_layers: rustc_hash::FxHashMap<_, _> = other
            .layer_linetypes
            .iter()
            .map(|(h, lt)| (*h, lt.as_str()))
            .collect();
        let layer_names: Vec<String> = self_layers
            .iter()
            .chain(other_layers.iter())
            .filter(|(handle, _)| self_layers.get(*handle) != other_layers.get(*handle))
            .filter_map(|(handle, _)| {
                scene
                    .session.document
                    .layers
                    .iter()
                    .find(|layer| layer.handle == *handle)
                    .map(|layer| layer.name.clone())
            })
            .collect::<rustc_hash::FxHashSet<_>>()
            .into_iter()
            .collect();
        if !layer_names.is_empty() {
            scene.invalidate_layer_dependencies(&layer_names);
        }
    }
}

impl StyleStateSnapshot {
    pub(super) fn estimated_bytes(&self) -> usize {
        self.text_styles
            .iter()
            .count()
            .saturating_mul(320)
            .saturating_add(self.dim_styles.iter().count().saturating_mul(1024))
            .saturating_add(self.style_objects.len().saturating_mul(512))
            .saturating_add(
                self.linetypes
                    .as_ref()
                    .map_or(0, |state| state.table.iter().count().saturating_mul(256)),
            )
    }

    pub(super) fn changed_keys(&self, other: &Self) -> (Vec<String>, Vec<String>, Vec<Handle>) {
        let text_names = diff_table_names(&self.text_styles, &other.text_styles);
        let dim_names = diff_table_names(&self.dim_styles, &other.dim_styles);
        let self_objects: rustc_hash::FxHashMap<_, _> =
            self.style_objects.iter().map(|(h, o)| (*h, o)).collect();
        let other_objects: rustc_hash::FxHashMap<_, _> =
            other.style_objects.iter().map(|(h, o)| (*h, o)).collect();
        let object_handles = self
            .style_objects
            .iter()
            .chain(other.style_objects.iter())
            .map(|(handle, _)| *handle)
            .collect::<rustc_hash::FxHashSet<_>>()
            .into_iter()
            .filter(|handle| self_objects.get(handle) != other_objects.get(handle))
            .collect();
        (text_names, dim_names, object_handles)
    }
}

/// An in-progress style-manager transaction.
pub(super) struct StyleStage {
    dirty_at_open: bool,
    baseline: StyleStateSnapshot,
    /// Entities the transaction changed (a rename rewrites their style name,
    /// Apply their by-style values), as they were when the manager opened.
    entities: FxHashMap<Handle, Arc<document::EntityType>>,
    /// Whether this is the Linetype Manager's transaction.
    linetypes: bool,
    /// The window's whole session is one undo step: a later Apply folds into
    /// the step an earlier one made.
    pub(super) one_step: bool,
    /// The undo stack's height right after this session's last step.
    merge_at: Option<usize>,
}

/// True when the entity, or one of an insert's attributes, names the text style.
fn names_text_style(entity: &document::EntityType, name: &str) -> bool {
    use document::EntityType;
    match entity {
        EntityType::Text(text) => text.style.eq_ignore_ascii_case(name),
        EntityType::MText(text) => text.style.eq_ignore_ascii_case(name),
        EntityType::AttributeEntity(attribute) => attribute.text_style.eq_ignore_ascii_case(name),
        EntityType::AttributeDefinition(attribute) => {
            attribute.text_style.eq_ignore_ascii_case(name)
        }
        EntityType::Insert(insert) => insert
            .attributes
            .iter()
            .any(|attribute| attribute.text_style.eq_ignore_ascii_case(name)),
        _ => false,
    }
}

// ── Object-store helpers ───────────────────────────────────────────────────

/// Find the object-backed style named `name` and return a clone. `pick` maps a
/// matching variant to `(its name, a clone of the inner style)`.
fn find_object_style<T>(
    doc: &document::Document,
    name: &str,
    pick: impl Fn(&ObjectType) -> Option<(&str, T)>,
) -> Option<T> {
    doc.objects.values().find_map(|o| {
        let (n, val) = pick(o)?;
        n.eq_ignore_ascii_case(name).then_some(val)
    })
}

/// Whether anything in `doc` uses the style: the current one, an object
/// that names it, or a style that refers to it. `active_mleader` is the
/// session's current multileader style. Shared by the style managers'
/// delete and by PURGE.
pub(crate) fn style_in_use(
    doc: &document::Document,
    kind: StyleKind,
    name: &str,
    active_mleader: &str,
) -> bool {
    use document::entities::EntityType;

    match kind {
        StyleKind::Text => {
            if doc
                .header
                .current_text_style_name
                .eq_ignore_ascii_case(name)
            {
                return true;
            }
            let style_handle = doc.text_styles.get(name).map(|style| style.handle);
            let referenced_by_entity = doc.entities().any(|entity| match entity {
                EntityType::Text(text) => text.style.eq_ignore_ascii_case(name),
                EntityType::MText(text) => text.style.eq_ignore_ascii_case(name),
                EntityType::AttributeEntity(attribute) => {
                    attribute.text_style.eq_ignore_ascii_case(name)
                }
                EntityType::AttributeDefinition(attribute) => {
                    attribute.text_style.eq_ignore_ascii_case(name)
                }
                EntityType::Insert(insert) => insert
                    .attributes
                    .iter()
                    .any(|attribute| attribute.text_style.eq_ignore_ascii_case(name)),
                EntityType::MultiLeader(leader) => {
                    [leader.text_style_handle, leader.context.text_style_handle]
                        .into_iter()
                        .flatten()
                        .any(|handle| Some(handle) == style_handle)
                }
                EntityType::Table(table) => table.rows.iter().any(|row| {
                    row.style
                        .as_ref()
                        .and_then(|style| style.text_style_handle)
                        .is_some_and(|handle| Some(handle) == style_handle)
                        || row.cells.iter().any(|cell| {
                            cell.style
                                .as_ref()
                                .and_then(|style| style.text_style_handle)
                                .is_some_and(|handle| Some(handle) == style_handle)
                                || cell.contents.iter().any(|content| {
                                    content
                                        .text_style_handle
                                        .is_some_and(|handle| Some(handle) == style_handle)
                                })
                        })
                }),
                _ => false,
            });
            referenced_by_entity
                || doc
                    .dim_styles
                    .iter()
                    .any(|style| style.dimtxsty.eq_ignore_ascii_case(name))
                || doc.objects.values().any(|object| match object {
                    ObjectType::TableStyle(style) => [
                        &style.data_row_style,
                        &style.header_row_style,
                        &style.title_row_style,
                    ]
                    .into_iter()
                    .any(|row| row.text_style_name.eq_ignore_ascii_case(name)),
                    ObjectType::MultiLeaderStyle(style) => style.text_style_handle == style_handle,
                    _ => false,
                })
        }
        StyleKind::Dim => {
            doc.header.current_dimstyle_name.eq_ignore_ascii_case(name)
                || doc.entities().any(|entity| match entity {
                    EntityType::Dimension(dimension) => {
                        dimension.base().style_name.eq_ignore_ascii_case(name)
                    }
                    EntityType::Leader(leader) => leader.dimension_style.eq_ignore_ascii_case(name),
                    EntityType::Tolerance(tolerance) => {
                        tolerance.dimension_style_name.eq_ignore_ascii_case(name)
                    }
                    _ => false,
                })
        }
        StyleKind::Linetype => doc.line_types.get(name).is_some_and(|linetype| {
            crate::scene::linetype_service::LinetypeUsage::of(doc).contains(linetype)
        }),
        StyleKind::Table | StyleKind::MLeader | StyleKind::MLine => {
            let Some(handle) = object_handle(doc, name, kind) else {
                return false;
            };
            let is_current = match kind {
                StyleKind::Table => doc
                    .header
                    .current_table_style_name
                    .eq_ignore_ascii_case(name),
                StyleKind::MLeader => {
                    doc.header
                        .current_mleader_style_name
                        .eq_ignore_ascii_case(name)
                        || active_mleader.eq_ignore_ascii_case(name)
                }
                StyleKind::MLine => doc.header.multiline_style.eq_ignore_ascii_case(name),
                StyleKind::Text | StyleKind::Dim | StyleKind::Linetype => false,
            };
            is_current
                || doc.entities().any(|entity| match (kind, entity) {
                    (StyleKind::Table, EntityType::Table(table)) => {
                        table.table_style_handle == Some(handle)
                    }
                    (StyleKind::MLeader, EntityType::MultiLeader(leader)) => {
                        leader.style_handle == Some(handle)
                    }
                    (StyleKind::MLine, EntityType::MLine(line)) => {
                        line.style_handle == Some(handle)
                            || line.style_name.eq_ignore_ascii_case(name)
                    }
                    _ => false,
                })
        }
    }
}

/// Removes the style named `name` from `doc`. Shared by the style
/// managers' delete and by PURGE.
pub(crate) fn remove_style(doc: &mut document::Document, kind: StyleKind, name: &str) -> bool {
    match kind {
        StyleKind::Text => doc.text_styles.remove(name).is_some(),
        StyleKind::Dim => {
            // Its family members (`NAME$0`, `$2`, ...) go with it.
            let members: Vec<String> = doc
                .dim_styles
                .iter()
                .filter(|style| {
                    style.name.rsplit_once('$').is_some_and(|(parent, member)| {
                        parent.eq_ignore_ascii_case(name)
                            && !member.is_empty()
                            && member.chars().all(|c| c.is_ascii_digit())
                    })
                })
                .map(|style| style.name.clone())
                .collect();
            let removed = doc.dim_styles.remove(name).is_some();
            if removed {
                for member in members {
                    doc.dim_styles.remove(&member);
                }
            }
            removed
        }
        StyleKind::Linetype => {
            use crate::scene::linetype_service as service;
            match service::plan_delete(doc, name) {
                Ok(linetype) => {
                    service::apply_delete(doc, &linetype);
                    true
                }
                Err(_) => false,
            }
        }
        StyleKind::Table | StyleKind::MLeader | StyleKind::MLine => {
            let Some(h) = object_handle(doc, name, kind) else {
                return false;
            };
            // A table style takes its starting table with it.
            if let Some(ObjectType::TableStyle(style)) = doc.objects.get(&h) {
                if let Some(template) = style.template() {
                    remove_object(doc, template);
                }
            }
            remove_object(doc, h)
        }
    }
}

/// Removes a non-graphical object and every dictionary entry naming it, so
/// no dictionary is written with a pointer to an object that is gone.
pub(crate) fn remove_object(doc: &mut document::Document, handle: Handle) -> bool {
    for object in doc.objects.values_mut() {
        if let ObjectType::Dictionary(dict) = object {
            dict.entries.retain(|(_, h)| *h != handle);
        }
    }
    doc.objects.remove(&handle).is_some()
}

fn object_handle(doc: &document::Document, name: &str, kind: StyleKind) -> Option<Handle> {
    doc.objects.iter().find_map(|(&h, o)| {
        let matches = match (kind, o) {
            (StyleKind::Table, ObjectType::TableStyle(s)) => s.name.eq_ignore_ascii_case(name),
            (StyleKind::MLeader, ObjectType::MultiLeaderStyle(s)) => {
                s.name.eq_ignore_ascii_case(name)
            }
            (StyleKind::MLine, ObjectType::MLineStyle(s)) => s.name.eq_ignore_ascii_case(name),
            _ => false,
        };
        matches.then_some(h)
    })
}

// ── Annotation-scale manager staging (mirrors the style-manager stage) ──────

/// Snapshot of the drawing's annotation-scale *list* a scale manager can stage:
/// the `Scale` objects and the `ACAD_SCALELIST` dictionary. Set Current takes
/// effect immediately (like the pill) and is *not* reverted; `current` is kept
/// only to repair the header pointer if a staged rename/delete of the current
/// scale is rolled back, leaving it dangling.
pub(super) struct ScaleSnapshot {
    scales: Vec<(Handle, ObjectType)>,
    scalelist: Option<(Handle, ObjectType)>,
    current: String,
    /// The scale each viewport keeps: deleting a scale moves the viewports
    /// that kept it, a sheet's among them, and that scale decides what the
    /// sheet shows.
    viewport_scales: Vec<(Handle, Option<Handle>)>,
}

/// An in-progress scale-manager transaction (baseline restored on discard).
/// `changed` guards against a no-op Apply dirtying the drawing / pushing undo.
pub(super) struct ScaleStage {
    dirty_at_open: bool,
    baseline: ScaleSnapshot,
    changed: bool,
    /// The manager materialised the fallback scale set into real objects on
    /// open. Even with no user edit these must be reverted on close, so the
    /// discard restores the baseline when this is set (not only on `changed`).
    materialized: bool,
}

impl OpenCADStudio {
    fn capture_scale_state(&self) -> ScaleSnapshot {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let scales: Vec<(Handle, ObjectType)> = doc
            .objects
            .iter()
            .filter(|(_, o)| matches!(o, ObjectType::Scale(_)))
            .map(|(h, o)| (*h, o.clone()))
            .collect();
        let scalelist_h = self.tabs[i].scene.scalelist_dict_handle();
        let scalelist = scalelist_h.and_then(|h| doc.objects.get(&h).map(|o| (h, o.clone())));
        let current = doc.header.current_annotation_scale.clone();
        let viewport_scales = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Viewport(viewport) => Some((
                    viewport.common.handle,
                    doc.viewport_annotation_scale(viewport.common.handle),
                )),
                _ => None,
            })
            .collect();
        ScaleSnapshot {
            scales,
            scalelist,
            current,
            viewport_scales,
        }
    }

    fn restore_scale_state(&mut self, snap: &ScaleSnapshot) {
        let i = self.active_tab;
        let root_h = self.tabs[i].scene.session.document.header.named_objects_dict_handle;
        let cur_scalelist_h = self.tabs[i].scene.scalelist_dict_handle();
        let doc = &mut self.tabs[i].scene.session.document;
        doc.objects
            .retain(|_, o| !matches!(o, ObjectType::Scale(_)));
        if let Some(h) = cur_scalelist_h {
            doc.objects.remove(&h);
        }
        for (h, o) in &snap.scales {
            doc.objects.insert(*h, o.clone());
        }
        if let Some((h, o)) = &snap.scalelist {
            doc.objects.insert(*h, o.clone());
        }
        // Restore ONLY the ACAD_SCALELIST root entry — leave every other root
        // entry alone (a modal blocks concurrent edits, but be surgical anyway).
        let baseline_scalelist_h = snap.scalelist.as_ref().map(|(h, _)| *h);
        if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root_h) {
            root.entries.retain(|(k, _)| k != "ACAD_SCALELIST");
            if let Some(h) = baseline_scalelist_h {
                root.entries.push(("ACAD_SCALELIST".to_string(), h));
            }
        }
        for &(viewport, scale) in &snap.viewport_scales {
            if doc.viewport_annotation_scale(viewport) == scale {
                continue;
            }
            match scale {
                Some(scale) => doc.set_viewport_annotation_scale(viewport, scale),
                None => {
                    if let Some(record) =
                        doc.xrecord_mut(viewport, "ASDK_XREC_ANNOTATION_SCALE_INFO")
                    {
                        // Also drops the record's DWG reference to the scale.
                        record.remove_by_code(340);
                    }
                }
            }
        }
        // Repair a dangling current-scale pointer. A staged rename/delete of the
        // current scale rewrote the header outside this snapshot; if the live
        // name no longer resolves against the restored list, fall back to the
        // snapshot's name. A Set Current to a still-valid scale is preserved.
        let cur = self.tabs[i]
            .scene
            .session.document
            .header
            .current_annotation_scale
            .clone();
        let resolves = self.tabs[i]
            .scene
            .scale_list()
            .iter()
            .any(|(n, _, _)| n.eq_ignore_ascii_case(&cur));
        if !resolves {
            self.tabs[i].scene.session.document.header.current_annotation_scale = snap.current.clone();
        }
        self.tabs[i].scene.invalidate_annotation_dependencies();
    }

    /// Begin a staging transaction for a freshly-opened scale manager.
    pub(super) fn scale_stage_begin(&mut self) {
        let dirty_at_open = self.tabs[self.active_tab].dirty;
        let baseline = self.capture_scale_state();
        self.scale_list.scale_stage = Some(ScaleStage {
            dirty_at_open,
            baseline,
            changed: false,
            materialized: false,
        });
    }

    /// Flag that the staged scale list has actually been mutated, so a later
    /// Apply commits (and a no-op Apply doesn't dirty the drawing).
    pub(super) fn scale_stage_mark(&mut self) {
        if let Some(s) = self.scale_list.scale_stage.as_mut() {
            s.changed = true;
        }
    }

    /// Flag that the manager materialised the fallback scale set on open, so
    /// the discard reverts it even when the user made no edit.
    pub(super) fn scale_stage_materialized(&mut self) {
        if let Some(s) = self.scale_list.scale_stage.as_mut() {
            s.materialized = true;
        }
    }

    /// Commit staged scale changes (Apply): one undo entry, mark dirty, and
    /// re-baseline so the still-open window keeps staging afresh. A no-op Apply
    /// (nothing staged) does nothing.
    pub(super) fn scale_stage_commit(&mut self) {
        let i = self.active_tab;
        let Some(stage) = self.scale_list.scale_stage.take() else {
            return;
        };
        if !stage.changed {
            self.scale_list.scale_stage = Some(stage);
            return;
        }
        let edited = self.capture_scale_state();
        self.restore_scale_state(&stage.baseline);
        self.push_undo_snapshot(i, "SCALELISTEDIT");
        self.restore_scale_state(&edited);
        self.tabs[i].dirty = true;
        self.scale_list.scale_stage = Some(ScaleStage {
            dirty_at_open: true,
            baseline: edited,
            changed: false,
            // The materialised set is now committed as the new baseline, so it
            // no longer needs reverting on close.
            materialized: false,
        });
    }

    /// Discard staged scale changes (window closed without Apply): restore the
    /// snapshot taken when the manager opened. No-op when nothing was staged.
    pub(super) fn scale_stage_discard(&mut self) {
        let Some(stage) = self.scale_list.scale_stage.take() else {
            return;
        };
        // Revert on a real edit *or* when only the fallback set was materialised
        // (opened but not applied) — otherwise those 12 scales would leak in.
        if stage.changed || stage.materialized {
            self.restore_scale_state(&stage.baseline);
            self.tabs[self.active_tab].dirty = stage.dirty_at_open;
        }
    }
}

#[cfg(test)]
mod rename_follow_tests {
    // #42: renaming a text style must follow into dimstyle dimtxsty.
    use super::{OpenCADStudio, StyleKind};
    use document::tables::{DimStyle, TextStyle};

    #[test]
    fn text_rename_follows_dimtxsty() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut ts = TextStyle::new("OLD");
        ts.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.text_styles.add(ts).unwrap();
        let mut ds = DimStyle::new("D");
        ds.dimtxsty = "OLD".to_string();
        app.tabs[i].scene.session.document.dim_styles.add(ds).unwrap();
        app.style_manager.style_rename = Some("OLD".to_string());
        app.style_manager.style_rename_buf = "NEW".to_string();
        app.style_rename_commit(StyleKind::Text);
        let dim = app.tabs[i].scene.session.document.dim_styles.get("D").unwrap();
        assert_eq!(
            dim.dimtxsty, "NEW",
            "dimstyle must follow the text-style rename"
        );
    }
}
