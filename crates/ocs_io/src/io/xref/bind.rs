//! Bind: a reference, or some of its symbols, becomes part of the drawing.

use super::*;

// ── BIND (Task 9) ─────────────────────────────────────────────────────────

/// Outcome of binding one reference.
#[derive(Debug)]
pub struct BindOutcome {
    /// Bound block / definition name.
    pub name: String,
    /// Foreign style handles that could not be remapped (see
    /// `bind_limitations` on the shared remap helper).
    pub unremapped: usize,
}

/// Bind one direct reference: fold the external file into the host drawing.
///
/// - DWG xrefs become plain local blocks (same name, so existing INSERTs keep
///   resolving). Dependent symbols `name|sym` become `name$0$sym` (N bumped
///   past collisions); nested children bind first so chains compose
///   transitively (`PLAN$0$DETAIL$0$WALLS`); the whole bind-closure is
///   merged — nested geometry is never dropped.
/// - Images are COLLECTed: the file is copied next to the host drawing and
///   the definition retargeted to the relative filename. A copy failure
///   errors before the host doc is touched (no partial state).
/// - PDFs error explicitly — vector import is unavailable, and silently
///   dropping them would lose data.
/// - Nested keys have no host definition and never reach here (callers map
///   them to the "bind it in its host drawing" message, mirroring Detach).
pub fn bind_reference(
    doc: &mut Document,
    key: u64,
    base_dir: &Path,
    host_dir: &Path,
) -> Result<BindOutcome, String> {
    bind_reference_as(doc, key, base_dir, host_dir, false)
}

/// [`bind_reference`], with `insert` (BINDTYPE 1) binding as Insert: the
/// reference's layers, styles and blocks keep their own names, and a name
/// the host drawing has already takes the host's.
pub fn bind_reference_as(
    doc: &mut Document,
    key: u64,
    base_dir: &Path,
    host_dir: &Path,
    insert: bool,
) -> Result<BindOutcome, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { handle, name } => {
            bind_dwg(doc, handle, &name, base_dir, host_dir, insert)
        }
        RefTarget::Image { handle, name } => {
            collect_bind_images(doc, &name, base_dir, host_dir, Some(handle))?;
            Ok(BindOutcome {
                name,
                unremapped: 0,
            })
        }
        RefTarget::Pdf { .. } => Err(crate::t!(
            "XREF: PDF bind (vector import) is not available in this version."
        )
        .to_string()),
        RefTarget::PointCloud { .. } => {
            Err(crate::t!("XREF: bind applies to drawing references only.").to_string())
        }
    }
}

fn bind_failed(name: &str, reason: impl std::fmt::Display) -> String {
    crate::tf!("XREF: cannot bind \"{}\": {}.", name, reason.to_string()).to_string()
}

// ── XBIND — copy named symbols out of one reference ────────────────────

/// The symbol kinds XBIND can copy out of a referenced drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum XbindKind {
    Layer,
    Block,
    Linetype,
    TextStyle,
    DimStyle,
}

impl XbindKind {
    /// The word reports and prompts use.
    pub fn label(self) -> &'static str {
        match self {
            XbindKind::Layer => "layer",
            XbindKind::Block => "block",
            XbindKind::Linetype => "linetype",
            XbindKind::TextStyle => "text style",
            XbindKind::DimStyle => "dim style",
        }
    }

    /// Every bindable name of this kind in `doc`, using the drawing's own
    /// spelling. Anonymous blocks, layout records and nested references are
    /// not bindable named objects, so they are not listed.
    pub(super) fn names(self, doc: &Document) -> Vec<String> {
        match self {
            XbindKind::Layer => doc.layers.names().map(str::to_string).collect(),
            XbindKind::Linetype => doc.line_types.names().map(str::to_string).collect(),
            XbindKind::TextStyle => doc.text_styles.names().map(str::to_string).collect(),
            XbindKind::DimStyle => doc.dim_styles.names().map(str::to_string).collect(),
            XbindKind::Block => doc
                .block_records
                .iter()
                .filter(|br| {
                    !br.name.starts_with('*')
                        && !br.is_layout()
                        && !br.flags.is_xref
                        && !br.flags.is_xref_overlay
                })
                .map(|br| br.name.clone())
                .collect(),
        }
    }
}

/// What one XBIND call copied.
#[derive(Debug, Default)]
pub struct XbindOutcome {
    /// The reference the symbols came from.
    pub reference: String,
    /// `(kind, source name, host name)` for every symbol written.
    pub imported: Vec<(XbindKind, String, String)>,
    /// `(kind, requested pattern)` that matched nothing bindable.
    pub missing: Vec<(XbindKind, String)>,
}

/// Everything a selective import must carry, as upper-case names.
#[derive(Debug, Default)]
struct XbindSelection {
    pub(super) layers: HashSet<String>,
    pub(super) blocks: HashSet<String>,
    pub(super) linetypes: HashSet<String>,
    pub(super) text_styles: HashSet<String>,
    pub(super) dim_styles: HashSet<String>,
    pub(super) image_defs: HashSet<Handle>,
    pub(super) underlay_defs: HashSet<Handle>,
}

/// Import `requests` of `(kind, name-or-wildcard)` from the drawing reference
/// `key` into `doc`, under BIND names (`PLAN$0$WALLS`), leaving the reference
/// itself attached. Only the selected symbols and the symbols they actually
/// draw with (a block's layers, styles and nested blocks) are copied.
pub fn xbind_symbols(
    doc: &mut Document,
    key: u64,
    base_dir: &Path,
    requests: &[(XbindKind, String)],
) -> Result<XbindOutcome, String> {
    let Some(RefTarget::DwgXref { handle, name }) = find_target(doc, key) else {
        return Err(crate::t!("XBIND: applies to drawing references only.").to_string());
    };
    let saved = doc
        .block_records
        .iter()
        .find(|b| b.handle == handle)
        .map(|b| b.xref_path.clone())
        .unwrap_or_default();
    let Some(found) = resolve_path(&saved, base_dir) else {
        return Err(crate::t!("XBIND: the reference file was not found.").to_string());
    };
    let source = load_bind_source(&name, &found)?;

    let mut selection = XbindSelection::default();
    let mut outcome = XbindOutcome {
        reference: name.clone(),
        ..Default::default()
    };
    let mut requested: Vec<(XbindKind, String)> = Vec::new();
    for (kind, pattern) in requests {
        let hits: Vec<String> = kind
            .names(&source)
            .into_iter()
            .filter(|candidate| crate::io::xref_model::wildcard_match(candidate, pattern))
            .collect();
        if hits.is_empty() {
            outcome.missing.push((*kind, pattern.clone()));
            continue;
        }
        for hit in hits {
            let upper = hit.to_uppercase();
            let set = match kind {
                XbindKind::Layer => &mut selection.layers,
                XbindKind::Block => &mut selection.blocks,
                XbindKind::Linetype => &mut selection.linetypes,
                XbindKind::TextStyle => &mut selection.text_styles,
                XbindKind::DimStyle => &mut selection.dim_styles,
            };
            set.insert(upper);
            if !requested
                .iter()
                .any(|(k, n)| k == kind && n.eq_ignore_ascii_case(&hit))
            {
                requested.push((*kind, hit));
            }
        }
    }
    if requested.is_empty() {
        return Ok(outcome);
    }

    collect_xbind_dependencies(&source, &mut selection);
    let filtered = prune_source_for_xbind(&source, &selection);

    let taken = BindTaken::capture(doc);
    let mut naming = SymbolNaming::BindDollar {
        parent: name.clone(),
        taken,
    };
    let maps = import_xref_symbols(doc, &filtered, &mut naming);

    if !selection.blocks.is_empty() {
        copy_xbind_block_entities(doc, &filtered, &maps);
        for host_block in maps.blocks.values() {
            ensure_block_entities(doc, host_block);
        }
    }

    for (kind, source_name) in requested {
        let upper = source_name.to_uppercase();
        let host = match kind {
            XbindKind::Layer => maps.layers.get(&upper),
            XbindKind::Block => maps.blocks.get(&upper),
            XbindKind::Linetype => maps.linetypes.get(&upper),
            XbindKind::TextStyle => maps.text_styles.get(&upper),
            XbindKind::DimStyle => maps.dim_styles.get(&upper),
        };
        match host {
            Some(host) => outcome.imported.push((kind, source_name, host.clone())),
            None => outcome.missing.push((kind, source_name)),
        }
    }
    Ok(outcome)
}

/// Every bindable named object in one drawing reference, grouped by kind.
/// Backs the bare `XBIND <reference>` listing.
pub fn xbind_list(
    doc: &Document,
    key: u64,
    base_dir: &Path,
) -> Result<Vec<(XbindKind, String)>, String> {
    let Some(RefTarget::DwgXref { handle, name }) = find_target(doc, key) else {
        return Err(crate::t!("XBIND: applies to drawing references only.").to_string());
    };
    let saved = doc
        .block_records
        .iter()
        .find(|b| b.handle == handle)
        .map(|b| b.xref_path.clone())
        .unwrap_or_default();
    let Some(found) = resolve_path(&saved, base_dir) else {
        return Err(crate::t!("XBIND: the reference file was not found.").to_string());
    };
    let source = load_bind_source(&name, &found)?;
    let mut symbols = Vec::new();
    for kind in [
        XbindKind::Layer,
        XbindKind::Block,
        XbindKind::Linetype,
        XbindKind::TextStyle,
        XbindKind::DimStyle,
    ] {
        for symbol in kind.names(&source) {
            if kind == XbindKind::Layer
                && (symbol == "0" || symbol.eq_ignore_ascii_case("Defpoints"))
            {
                continue;
            }
            if kind == XbindKind::Linetype && is_sentinel_linetype(&symbol) {
                continue;
            }
            symbols.push((kind, symbol));
        }
    }
    Ok(symbols)
}

/// Follow the selected blocks through their geometry, collecting every layer,
/// linetype, text style, dimension style, image/underlay definition and nested
/// block an INSERT of those blocks would need.
fn collect_xbind_dependencies(source: &Document, selection: &mut XbindSelection) {
    let mut queue: Vec<String> = selection.blocks.iter().cloned().collect();
    let mut visited: HashSet<String> = HashSet::default();
    while let Some(upper) = queue.pop() {
        if !visited.insert(upper.clone()) {
            continue;
        }
        let Some(record) = source.block_records.get(&upper) else {
            continue;
        };
        let mut handles: HashSet<Handle> = record.entity_handles.iter().copied().collect();
        for entity in source.entities() {
            if entity.common().owner_handle == record.handle {
                handles.insert(entity.common().handle);
            }
        }
        for handle in handles {
            let Some(entity) = source.get_entity(handle) else {
                continue;
            };
            let common = entity.common();
            if !common.layer.is_empty() {
                selection.layers.insert(common.layer.to_uppercase());
            }
            if !common.linetype.is_empty() && !is_sentinel_linetype(&common.linetype) {
                selection.linetypes.insert(common.linetype.to_uppercase());
            }
            match entity {
                EntityType::Text(text) => {
                    selection.text_styles.insert(text.style.to_uppercase());
                }
                EntityType::MText(mtext) => {
                    selection.text_styles.insert(mtext.style.to_uppercase());
                }
                EntityType::AttributeDefinition(attribute) => {
                    selection
                        .text_styles
                        .insert(attribute.text_style.to_uppercase());
                }
                EntityType::AttributeEntity(attribute) => {
                    selection
                        .text_styles
                        .insert(attribute.text_style.to_uppercase());
                }
                EntityType::Dimension(dimension) => {
                    let base = dimension.base();
                    if !base.style_name.is_empty() {
                        selection.dim_styles.insert(base.style_name.to_uppercase());
                    }
                    queue_bindable_block(source, &base.block_name, selection, &mut queue);
                }
                EntityType::Leader(leader) => {
                    if !leader.dimension_style.is_empty() {
                        selection
                            .dim_styles
                            .insert(leader.dimension_style.to_uppercase());
                    }
                }
                EntityType::Tolerance(tolerance) => {
                    if !tolerance.dimension_style_name.is_empty() {
                        selection
                            .dim_styles
                            .insert(tolerance.dimension_style_name.to_uppercase());
                    }
                }
                EntityType::Insert(insert) => {
                    queue_bindable_block(source, &insert.block_name, selection, &mut queue);
                }
                EntityType::Table(table) => {
                    queue_bindable_block(source, &table.block_name, selection, &mut queue);
                }
                EntityType::RasterImage(image) => {
                    if let Some(definition) = image.definition_handle {
                        selection.image_defs.insert(definition);
                    }
                }
                EntityType::Underlay(underlay) => {
                    selection.underlay_defs.insert(underlay.definition_handle);
                }
                _ => {}
            }
        }
    }

    // A layer's linetype and a linetype's compound text style are part of
    // what the layer or linetype draws with.
    for name in selection.layers.clone() {
        if let Some(layer) = source.layers.get(&name) {
            if !layer.line_type.is_empty() && !is_sentinel_linetype(&layer.line_type) {
                selection.linetypes.insert(layer.line_type.to_uppercase());
            }
        }
    }
    for name in selection.linetypes.clone() {
        let Some(linetype) = source.line_types.get(&name) else {
            continue;
        };
        for element in &linetype.elements {
            let Some(complex) = element.complex.as_ref() else {
                continue;
            };
            if let Some(style) = source
                .text_styles
                .iter()
                .find(|style| style.handle == complex.style_handle)
            {
                selection.text_styles.insert(style.name.to_uppercase());
            }
        }
    }
}

fn queue_bindable_block(
    source: &Document,
    name: &str,
    selection: &mut XbindSelection,
    queue: &mut Vec<String>,
) {
    let upper = name.to_uppercase();
    let Some(record) = source.block_records.get(name) else {
        return;
    };
    if record.name.starts_with('*')
        || record.is_layout()
        || record.flags.is_xref
        || record.flags.is_xref_overlay
    {
        return;
    }
    if selection.blocks.insert(upper.clone()) {
        queue.push(upper);
    }
}

/// A copy of `source` reduced to what the selection needs, so the shared
/// `import_xref_symbols` copies the chosen symbols and nothing else.
fn prune_source_for_xbind(source: &Document, selection: &XbindSelection) -> Document {
    let mut filtered = source.clone();
    let model_space = filtered.header.model_space_block_handle;

    let block_names: Vec<String> = filtered
        .block_records
        .iter()
        .map(|record| record.name.clone())
        .collect();
    for name in block_names {
        let keep = filtered
            .block_records
            .get(&name)
            .map(|record| {
                record.handle == model_space || selection.blocks.contains(&name.to_uppercase())
            })
            .unwrap_or(false);
        if !keep {
            filtered.block_records.remove(&name);
        }
    }

    let kept_blocks: HashSet<Handle> = filtered
        .block_records
        .iter()
        .map(|record| record.handle)
        .collect();
    let mut keep_entities: HashSet<Handle> = HashSet::default();
    for record in filtered.block_records.iter() {
        keep_entities.extend(record.entity_handles.iter().copied());
    }
    for entity in source.entities() {
        if kept_blocks.contains(&entity.common().owner_handle) {
            keep_entities.insert(entity.common().handle);
        }
    }
    let entity_handles: Vec<Handle> = filtered
        .entities()
        .map(|entity| entity.common().handle)
        .collect();
    for handle in entity_handles {
        if !keep_entities.contains(&handle) {
            filtered.remove_entity(handle);
        }
    }

    let keep_table = |table_names: Vec<String>, keep: &HashSet<String>| {
        table_names
            .into_iter()
            .filter(|name| !keep.contains(&name.to_uppercase()))
            .collect::<Vec<_>>()
    };
    for name in keep_table(
        filtered.layers.names().map(str::to_string).collect(),
        &selection.layers,
    ) {
        // Layer 0 and Defpoints are shared, never dependent copies.
        if name != "0" && !name.eq_ignore_ascii_case("Defpoints") {
            filtered.layers.remove(&name);
        }
    }
    for name in keep_table(
        filtered.line_types.names().map(str::to_string).collect(),
        &selection.linetypes,
    ) {
        filtered.line_types.remove(&name);
    }
    for name in keep_table(
        filtered.text_styles.names().map(str::to_string).collect(),
        &selection.text_styles,
    ) {
        filtered.text_styles.remove(&name);
    }
    for name in keep_table(
        filtered.dim_styles.names().map(str::to_string).collect(),
        &selection.dim_styles,
    ) {
        filtered.dim_styles.remove(&name);
    }

    let dead_objects: Vec<Handle> = filtered
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            document::objects::ObjectType::ImageDefinition(_)
                if !selection.image_defs.contains(handle) =>
            {
                Some(*handle)
            }
            document::objects::ObjectType::UnderlayDefinition(_)
                if !selection.underlay_defs.contains(handle) =>
            {
                Some(*handle)
            }
            _ => None,
        })
        .collect();
    for handle in dead_objects {
        filtered.objects.remove(&handle);
    }

    filtered
}

/// Copy the selected blocks' geometry into the host. The imported block
/// records arrive with cleared membership, so `add_entity` re-chains each
/// entity under its new owner and `import_xref_symbols` has already renamed
/// every symbol its geometry references.
fn copy_xbind_block_entities(target: &mut Document, source: &Document, maps: &XrefSymbolMaps) {
    for (_, mut entity) in ordered_source_entities(source) {
        let old_owner = entity.common().owner_handle;
        let Some(&new_owner) = maps.br_handles.get(&old_owner) else {
            continue;
        };
        remap_xref_entity(target, &mut entity, maps);
        entity.common_mut().owner_handle = new_owner;
        set_handle(&mut entity, Handle::NULL);
        let _ = target.add_entity(entity);
    }
}

fn bind_dwg(
    doc: &mut Document,
    br_handle: Handle,
    name: &str,
    base_dir: &Path,
    host_dir: &Path,
    insert: bool,
) -> Result<BindOutcome, String> {
    let saved = doc
        .block_records
        .iter()
        .find(|b| b.handle == br_handle)
        .map(|b| b.xref_path.clone())
        .unwrap_or_default();
    // Native-only path: `resolve_path` reads the real filesystem, so DWG
    // bind stays desktop-only (the web has no fs to load a bind source from).
    let Some(found) = resolve_path(&saved, base_dir) else {
        return Err(bind_failed(name, "file not found"));
    };
    let source_dir = found
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    // Load the closure (this file + every nested xref, children first). All
    // file copies happen below, before the host doc is touched — a copy or
    // parse failure leaves no partial document state.
    let mut source = load_bind_source(name, &found)?;
    check_no_pdf_underlays(&source)?;
    let mut stack = vec![crate::io::xref_model::normalize_lexical(
        &found.to_string_lossy(),
    )];
    let mut unremapped =
        bind_nested_closure(&mut source, &source_dir, host_dir, &mut stack, insert)?;
    collect_bind_images(&mut source, name, &source_dir, host_dir, None)?;
    // What the host changed on `name|*` layers (off, frozen, linetype...)
    // carries over to the bound layers (#5644).
    let kept = snapshot_dependent_layers(doc, name);
    // Drop the previous merge + `name|*` symbols. INSERTs of the xref stay —
    // they now reference the bound block.
    unload_reference(doc, br_handle.value())?;
    remove_pipe_symbols(doc, name);
    let taken = BindTaken::capture(doc);
    let (u, _, maps) = merge_bound_doc(doc, name, br_handle, &source, taken, insert);
    unremapped += u;
    carry_host_overrides(doc, name, &kept, &source, &maps);
    // Convert the xref BlockRecord into a plain local block (same name, so
    // existing INSERTs keep resolving).
    if let Some(br) = doc.block_records.iter_mut().find(|b| b.handle == br_handle) {
        br.flags.is_xref = false;
        br.flags.is_xref_overlay = false;
        br.xref_path.clear();
    }
    Ok(BindOutcome {
        name: name.to_string(),
        unremapped,
    })
}

fn load_bind_source(ref_name: &str, found: &Path) -> Result<Document, String> {
    match crate::io::load_file(found) {
        Ok(doc) => Ok(doc),
        Err(e) => Err(bind_failed(ref_name, e)),
    }
}

/// Reject PDF underlays anywhere in a bind closure: vector import is
/// unavailable, and silently dropping them would lose data.
fn check_no_pdf_underlays(source: &Document) -> Result<(), String> {
    use document::entities::UnderlayType;
    use document::objects::ObjectType;
    let has_pdf = source.objects.values().any(
        |o| matches!(o, ObjectType::UnderlayDefinition(d) if d.underlay_type == UnderlayType::Pdf),
    );
    if has_pdf {
        return Err(
            crate::t!("XREF: PDF bind (vector import) is not available in this version.")
                .to_string(),
        );
    }
    Ok(())
}

/// Recursively bind every nested xref inside `source`, children first, so the
/// parent merge composes transitive chains (`PLAN$0$DETAIL$0$WALLS`).
/// Unresolvable nested files error the whole bind; cyclic closures enumerate
/// once (mirroring `collect_entries`). Returns the nested unremapped count.
fn bind_nested_closure(
    source: &mut Document,
    source_dir: &Path,
    host_dir: &Path,
    stack: &mut Vec<String>,
    insert: bool,
) -> Result<usize, String> {
    let children: Vec<(String, Handle, String)> = source
        .block_records
        .iter()
        // An overlay never re-exports through the host: it has no business
        // being bound when the host is bound. Only drawing attachments join
        // the closure.
        .filter(|br| br.flags.is_xref && !br.flags.is_xref_overlay && !br.xref_path.is_empty())
        .map(|br| (br.name.clone(), br.handle, br.xref_path.clone()))
        .collect();
    let mut taken = BindTaken::capture(source);
    let mut unremapped = 0usize;
    for (child_name, child_br, child_saved) in children {
        let Some(child_found) = resolve_path(&child_saved, source_dir) else {
            return Err(bind_failed(&child_name, "file not found"));
        };
        let norm = crate::io::xref_model::normalize_lexical(&child_found.to_string_lossy());
        if stack.contains(&norm) {
            continue;
        }
        stack.push(norm);
        let mut child_doc = load_bind_source(&child_name, &child_found)?;
        let child_dir = child_found
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        unremapped += bind_nested_closure(&mut child_doc, &child_dir, host_dir, stack, insert)?;
        stack.pop();
        check_no_pdf_underlays(&child_doc)?;
        collect_bind_images(&mut child_doc, &child_name, &child_dir, host_dir, None)?;
        let (u, taken_back, _) =
            merge_bound_doc(source, &child_name, child_br, &child_doc, taken, insert);
        unremapped += u;
        taken = taken_back;
        if let Some(br) = source
            .block_records
            .iter_mut()
            .find(|b| b.handle == child_br)
        {
            br.flags.is_xref = false;
            br.flags.is_xref_overlay = false;
            br.xref_path.clear();
        }
    }
    Ok(unremapped)
}

/// Merge one fully child-bound source doc into `target` under BIND names
/// (`{parent}$N${sym}`), threading `taken` through for collision dedup.
/// Returns the merge's unremapped count, the updated taken sets and the
/// symbol maps.
fn merge_bound_doc(
    target: &mut Document,
    parent: &str,
    target_br: Handle,
    source: &Document,
    taken: BindTaken,
    insert: bool,
) -> (usize, BindTaken, XrefSymbolMaps) {
    ensure_block_entities(target, parent);
    let mut naming = if insert {
        SymbolNaming::BindInsert { taken }
    } else {
        SymbolNaming::BindDollar {
            parent: parent.to_string(),
            taken,
        }
    };
    let maps = import_xref_symbols(target, source, &mut naming);
    let (unremapped, entity_handle_map) = merge_source_entities(target, source, target_br, &maps);
    let inserts = xref_inserts(target, target_br);
    crate::entities::follow_line::relink(target, |h| inserts.contains(&h), true, |source| {
        entity_handle_map.get(&source).copied()
    });
    copy_xref_sortents(
        target,
        source,
        target_br,
        &maps.br_handles,
        &entity_handle_map,
    );
    (unremapped, naming.into_taken(), maps)
}

/// Re-apply the host's overrides of `name|L` layers (a
/// [`snapshot_dependent_layers`] taken before the bind) onto the bound copies.
/// A linetype override names `name|LT` (→ the bound copy of LT) or a host
/// linetype; a dependent layer still naming the file's own linetype has no
/// override and keeps the bound copy `import_xref_symbols` chose.
fn carry_host_overrides(
    doc: &mut Document,
    name: &str,
    kept: &HashMap<String, document::tables::Layer>,
    source: &Document,
    maps: &XrefSymbolMaps,
) {
    let prefix = format!("{}|", name.to_uppercase());
    for (source_name, new) in &maps.cloned_layers {
        let Some(old) = kept.get(&format!("{prefix}{source_name}")) else {
            continue;
        };
        let own = source
            .layers
            .get(source_name)
            .map(|l| l.line_type.clone())
            .unwrap_or_default();
        let upper = old.line_type.to_uppercase();
        let line_type = if let Some(dependent) = upper.strip_prefix(&prefix) {
            maps.linetypes.get(dependent).cloned()
        } else if old.line_type.eq_ignore_ascii_case(&own) {
            None
        } else {
            doc.line_types.get(&old.line_type).map(|lt| lt.name.clone())
        };
        let Some(layer) = doc.layers.get_mut(new) else {
            continue;
        };
        // Viewports name the layer by its handle, in their frozen layers and
        // their overrides.
        if !old.handle.is_null() {
            layer.handle = old.handle;
        }
        layer.flags.off = old.flags.off;
        layer.flags.frozen = old.flags.frozen;
        layer.flags.locked = old.flags.locked;
        layer.flags.frozen_in_new_viewport = old.flags.frozen_in_new_viewport;
        layer.color = old.color;
        layer.color_name = old.color_name.clone();
        layer.book_name = old.book_name.clone();
        layer.line_weight = old.line_weight;
        layer.is_plottable = old.is_plottable;
        layer.transparency = old.transparency;
        if let Some(line_type) = line_type {
            layer.line_type = line_type;
        }
    }
}

/// COLLECT every raster image in `source`: copy the file next to the host
/// drawing (first claimant keeps the filename, later same-name collisions get
/// `stem$N.ext`) and retarget definitions + entity paths to the relative
/// filename. Copies run before any host mutation — a failure errors with no
/// partial document state. `only` restricts the pass to one definition
/// (direct image bind); `None` collects the whole closure. An unsaved host has
/// no folder (`host_dir` is empty): the images stay where they are and are
/// named by their full path.
pub(super) fn collect_bind_images(
    source: &mut Document,
    ref_name: &str,
    source_dir: &Path,
    host_dir: &Path,
    only: Option<Handle>,
) -> Result<(), String> {
    use document::objects::ObjectType;
    let defs: Vec<(Handle, String)> = source
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            ObjectType::ImageDefinition(d) if only.is_none_or(|want| want == *h) => {
                Some((*h, d.file_name.clone()))
            }
            _ => None,
        })
        .collect();
    if defs.is_empty() {
        return Ok(());
    }
    // Plan every copy first (dedupe repeat references to one source file, and
    // reserve chosen destination names so two distinct folders' same-named
    // images never collide during the copy pass).
    let mut planned: HashMap<String, String> = HashMap::default();
    let mut reserved: std::collections::HashSet<String> = std::collections::HashSet::default();
    let mut ops: Vec<(Handle, PathBuf, String)> = Vec::new();
    for (handle, saved) in &defs {
        // Native-only path: `resolve_path` stats the real filesystem (and
        // the copy below reads it), so image COLLECT stays desktop-only.
        let Some(resolved) = resolve_path(saved, source_dir) else {
            return Err(bind_failed(ref_name, format!("image not found: {saved}")));
        };
        let norm = crate::io::xref_model::normalize_lexical(&resolved.to_string_lossy());
        let dest_name = if host_dir.as_os_str().is_empty() {
            std::path::absolute(&resolved).unwrap_or_else(|_| resolved.clone()).to_string_lossy().into_owned()
        } else if let Some(prior) = planned.get(&norm) {
            prior.clone()
        } else {
            let Some(base) = safe_bind_file_name(saved) else {
                return Err(bind_failed(
                    ref_name,
                    format!("invalid image filename: {saved}"),
                ));
            };
            let mut candidate = base.clone();
            let mut n = 0u32;
            loop {
                let dest_path = host_dir.join(&candidate);
                let key = candidate.to_ascii_lowercase();
                let disk_collision = std::fs::symlink_metadata(&dest_path).is_ok()
                    && !same_file(&resolved, &dest_path);
                if !reserved.contains(&key) && !disk_collision {
                    reserved.insert(key);
                    break;
                }
                n += 1;
                candidate = unique_file_name(&base, n);
            }
            planned.insert(norm, candidate.clone());
            candidate
        };
        ops.push((*handle, resolved, dest_name));
    }
    for (_, src, dest_name) in &ops {
        let dest = host_dir.join(dest_name);
        if same_file(src, &dest) {
            continue;
        }
        if let Err(e) = std::fs::copy(src, &dest) {
            return Err(bind_failed(ref_name, format!("cannot collect image: {e}")));
        }
    }
    // Retarget definitions + entity paths to the collected relative names.
    for (handle, _, dest_name) in ops {
        if let Some(ObjectType::ImageDefinition(def)) = source.objects.get_mut(&handle) {
            def.file_name = dest_name.clone();
        }
        let owned: Vec<Handle> = source
            .entities()
            .filter_map(|e| match e {
                EntityType::RasterImage(img) if img.definition_handle == Some(handle) => {
                    Some(e.common().handle)
                }
                _ => None,
            })
            .collect();
        for eh in owned {
            if let Some(EntityType::RasterImage(img)) = source.get_entity_mut(eh) {
                img.file_path = dest_name.clone();
            }
        }
    }
    Ok(())
}

fn safe_bind_file_name(raw: &str) -> Option<String> {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return None;
    }
    Some(name.to_string())
}

fn unique_file_name(base: &str, n: u32) -> String {
    match base.rfind('.') {
        Some(i) if i > 0 => format!("{}${n}.{}", &base[..i], &base[i + 1..]),
        _ => format!("{base}${n}"),
    }
}

pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
