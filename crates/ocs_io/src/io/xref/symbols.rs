//! The symbol tables that a reference brings along: their names in this
//! drawing, and the entities pointed at them.

use super::*;

/// Shared symbol-remap core for XREF load-merge and BIND (SPIKE3 REFACTOR
/// verdict: extract, don't duplicate).
///
/// Both paths import the source doc's symbol tables into the host and rewrite
/// every entity reference to the imported copies. They differ only in naming:
/// the load path prefixes `{xref}|{sym}` (collisions overwrite), BIND renames
/// `{parent}$N${sym}` (N bumped past collisions).
///
/// `bind_limitations` — symbol references this helper can NOT remap (counted
/// as unremapped; BIND reports the count per bind, the load path ignores it):
/// - MLINE `style_name`/`style_handle`: no host MLineStyle-table import —
///   the handle is nulled, the name kept verbatim.
/// - Material / plotstyle / full-face-edge visual-style / color-book handles
///   (`EntityCommon` + ACIS `material_handle` bindings on `Solid3D`): the
///   target objects are never imported — handles nulled.
/// - Tolerance `dimension_style_handle`, Shape `style_handle`, MultiLeader
///   `style_handle` and missing text styles, Table `table_style_handle` and an
///   unmapped `block_record_handle`: nulled.
/// - Kept verbatim (audited, benign): linetype handles (the name carries the
///   lookup), Leader `annotation_handle` (hatch links remap after allocation),
///   `attdef_handle`, reactors, xdata, extension dictionaries, graphic data,
///   Dimension anonymous-block names on BIND (`*D…` — geometry regenerates
///   from the style), Hatch pattern names (no pattern table exists), Shape style
///   names, MultiLeader line-type/arrowhead handles, Table cell internals
///   (rows/cells keep xref text-style names), Viewport visual-style handles,
///   SectionSymbol style handles, `Extended` entities.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum SymbolKind {
    Layer,
    Linetype,
    TextStyle,
    DimStyle,
    Block,
}

/// Per-kind collision sets for BIND naming, preloaded from the host doc
/// (uppercased — table lookup is case-insensitive).
#[derive(Debug, Default)]
pub(super) struct BindTaken {
    pub(super) layers: HashSet<String>,
    pub(super) linetypes: HashSet<String>,
    pub(super) text_styles: HashSet<String>,
    pub(super) dim_styles: HashSet<String>,
    pub(super) blocks: HashSet<String>,
}

impl BindTaken {
    pub(super) fn capture(doc: &Document) -> Self {
        let upper_names =
            |names: Vec<String>| names.into_iter().map(|n| n.to_uppercase()).collect();
        Self {
            layers: upper_names(doc.layers.names().map(|s| s.to_string()).collect()),
            linetypes: upper_names(doc.line_types.names().map(|s| s.to_string()).collect()),
            text_styles: upper_names(doc.text_styles.names().map(|s| s.to_string()).collect()),
            dim_styles: upper_names(doc.dim_styles.names().map(|s| s.to_string()).collect()),
            blocks: upper_names(doc.block_records.iter().map(|b| b.name.clone()).collect()),
        }
    }

    fn set(&mut self, kind: SymbolKind) -> &mut HashSet<String> {
        match kind {
            SymbolKind::Layer => &mut self.layers,
            SymbolKind::Linetype => &mut self.linetypes,
            SymbolKind::TextStyle => &mut self.text_styles,
            SymbolKind::DimStyle => &mut self.dim_styles,
            SymbolKind::Block => &mut self.blocks,
        }
    }

    /// Claim `{parent}$N${sym}`, bumping N past every taken name, and record
    /// the winner so sequential imports compose transitive chains like
    /// `PLAN$0$DETAIL$0$WALLS`.
    fn claim(&mut self, kind: SymbolKind, parent: &str, sym: &str) -> String {
        let mut n = 0u32;
        loop {
            let candidate = format!("{parent}${n}${sym}");
            if self.set(kind).insert(candidate.to_uppercase()) {
                return candidate;
            }
            n += 1;
        }
    }
}

/// How imported symbol names are formed.
pub(super) enum SymbolNaming {
    /// Load path: `{prefix}|{sym}` (collisions overwrite via add_or_replace).
    MergePipe { prefix: String },
    /// BIND path: `{parent}$N${sym}` with per-kind collision dedup.
    BindDollar { parent: String, taken: BindTaken },
    /// BIND as Insert (BINDTYPE 1): `{sym}` as it is; a name the host had
    /// already keeps the host's symbol.
    BindInsert { taken: BindTaken },
}

impl SymbolNaming {
    fn name_for(&mut self, kind: SymbolKind, sym: &str) -> String {
        match self {
            SymbolNaming::MergePipe { prefix } => format!("{prefix}|{sym}"),
            SymbolNaming::BindDollar { parent, taken } => taken.claim(kind, parent, sym),
            SymbolNaming::BindInsert { .. } => sym.to_string(),
        }
    }

    /// Whether the host's own symbol of this name stands in for the source's.
    fn host_keeps(&mut self, kind: SymbolKind, sym: &str) -> bool {
        match self {
            SymbolNaming::BindInsert { taken } => taken.set(kind).contains(&sym.to_uppercase()),
            _ => false,
        }
    }

    pub(super) fn into_taken(self) -> BindTaken {
        match self {
            SymbolNaming::BindDollar { taken, .. } | SymbolNaming::BindInsert { taken } => taken,
            SymbolNaming::MergePipe { .. } => unreachable!("bind merge never uses MergePipe"),
        }
    }
}

/// Imported-name maps for one source document (old UPPER name → new name,
/// old handle → new handle).
#[derive(Default)]
pub(super) struct XrefSymbolMaps {
    pub(super) layers: HashMap<String, String>,
    pub(super) linetypes: HashMap<String, String>,
    pub(super) text_styles: HashMap<String, String>,
    pub(super) text_style_handles: HashMap<Handle, Handle>,
    pub(super) dim_styles: HashMap<String, String>,
    pub(super) blocks: HashMap<String, String>,
    pub(super) br_handles: HashMap<Handle, Handle>,
    /// Source blocks an insert-bind left to the host's block of the same
    /// name: their members are not merged in.
    pub(super) kept_blocks: HashSet<Handle>,
    pub(super) image_defs: HashMap<Handle, Handle>,
    /// A display copy keeps the path resolved relative to its source DWG.
    keep_image_paths: bool,
    pub(super) underlay_defs: HashMap<Handle, Handle>,
    /// New layer name → the plot style it has in the source drawing.
    pub(super) layer_plot_styles: HashMap<String, String>,
    /// Layers cloned under a new name: (source name upper-case, new name).
    pub(super) cloned_layers: Vec<(String, String)>,
}

/// Entries (name, placeholder handle) of a drawing's ACAD_PLOTSTYLENAME
/// dictionary: the root dictionary's entry first, the header pointer otherwise.
fn plot_style_names(doc: &Document) -> Vec<(String, Handle)> {
    use document::objects::ObjectType;
    let entries = |handle: Handle| match doc.objects.get(&handle)? {
        ObjectType::DictionaryWithDefault(d) => Some(d.entries.clone()),
        ObjectType::Dictionary(d) => Some(d.entries.clone()),
        _ => None,
    };
    let from_root = match doc.objects.get(&doc.header.named_objects_dict_handle) {
        Some(ObjectType::Dictionary(root)) => root
            .entries
            .iter()
            .find(|(name, _)| name == "ACAD_PLOTSTYLENAME")
            .and_then(|(_, h)| entries(*h)),
        _ => None,
    };
    from_root
        .or_else(|| entries(doc.header.acad_plotstylename_dict_handle))
        .unwrap_or_default()
}

/// Import a source doc's symbol tables + IMAGE/UNDERLAY definitions into the
/// host doc under `naming`, returning the old→new maps for entity remap.
///
/// Covers layers (incl. "0"), linetypes (minus sentinels), text styles,
/// dim styles, nested block records (layout `*` records and nested xrefs
/// skipped — BIND resolves those before merging), and every image/underlay
/// definition (fresh handle, detached owner, verbatim path — BIND retargets
/// image paths via COLLECT before merging).
pub(super) fn import_xref_symbols(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
) -> XrefSymbolMaps {
    let mut maps = XrefSymbolMaps {
        keep_image_paths: matches!(naming, SymbolNaming::MergePipe { .. }),
        ..Default::default()
    };

    import_layers(doc, xref_doc, naming, &mut maps);
    import_text_styles(doc, xref_doc, naming, &mut maps);
    import_linetypes(doc, xref_doc, naming, &mut maps);
    import_dim_styles(doc, xref_doc, naming, &mut maps);
    import_blocks(doc, xref_doc, naming, &mut maps);
    import_definitions(doc, xref_doc, &mut maps);
    maps
}

/// Import the layers. [`import_linetypes`] later points them at their linetypes.
fn import_layers(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
    maps: &mut XrefSymbolMaps,
) {
    // A layer's plot style and material point at objects of the file it came
    // from; carried over verbatim they point at whatever the host keeps under
    // those handles. A dependent layer the host already records keeps the host's
    // values (the host saved them, overrides included); otherwise the plot style
    // is found by name in the host's ACAD_PLOTSTYLENAME, else the host's
    // defaults (its layer 0) are taken.
    // ponytail: materials are not mapped by name; a new dependent layer gets
    // the host's layer 0 material.
    let host_styles = plot_style_names(doc);
    let xref_styles = plot_style_names(xref_doc);
    let (host_plotstyle, host_material) = doc
        .layers
        .get("0")
        .map(|layer| (layer.plotstyle_handle, layer.material))
        .unwrap_or((Handle::NULL, Handle::NULL));

    for layer in xref_doc.layers.iter() {
        let old = layer.name.clone();
        // Layer 0 and Defpoints are never dependent symbols: the reference's
        // objects on them use the host's layer of the same name (made from
        // the reference's when the host has none), on load and on bind.
        if old == "0" || old.eq_ignore_ascii_case("Defpoints") {
            if !doc.layers.contains(&old) {
                let mut cloned = layer.clone();
                cloned.plotstyle_handle = host_plotstyle;
                cloned.material = host_material;
                cloned.flags.xref_dependent = false;
                cloned.xref_block_record_handle = Handle::NULL;
                cloned.set_handle(doc.allocate_handle());
                let _ = doc.layers.add(cloned);
            }
            let host = doc.layers.get(&old).map_or(old.clone(), |l| l.name.clone());
            maps.layers.insert(old.to_uppercase(), host);
            continue;
        }
        if naming.host_keeps(SymbolKind::Layer, &old) {
            let host = doc.layers.get(&old).map_or(old.clone(), |l| l.name.clone());
            maps.layers.insert(old.to_uppercase(), host);
            continue;
        }
        let new = naming.name_for(SymbolKind::Layer, &old);
        let mut cloned = layer.clone();
        cloned.name = new.clone();
        let source_style = xref_styles.iter().find(|(_, h)| *h == layer.plotstyle_handle);
        if let Some((name, _)) = source_style {
            maps.layer_plot_styles.insert(new.clone(), name.clone());
        }
        let by_name = source_style
            .and_then(|(name, _)| host_styles.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)))
            .map(|(_, h)| *h);
        match doc.layers.get(&new) {
            Some(saved) if host_styles.iter().any(|(_, h)| *h == saved.plotstyle_handle) => {
                cloned.plotstyle_handle = saved.plotstyle_handle;
                cloned.material = saved.material;
            }
            _ => {
                cloned.plotstyle_handle = by_name.unwrap_or(host_plotstyle);
                cloned.material = host_material;
            }
        }
        cloned.set_handle(doc.allocate_handle());
        doc.layers.add_or_replace(cloned);
        maps.cloned_layers.push((old.to_uppercase(), new.clone()));
        maps.layers.insert(old.to_uppercase(), new);
    }
}

/// Import the text styles. Comes before what names them: linetypes and
/// dimension styles.
fn import_text_styles(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
    maps: &mut XrefSymbolMaps,
) {
    for ts in xref_doc.text_styles.iter() {
        // A shape-file style has no name of its own; the host's style for the
        // same shape file serves the imported linetypes.
        if ts.is_shape_file {
            let same_file = doc
                .text_styles
                .iter()
                .find(|host| {
                    host.is_shape_file && host.font_file.eq_ignore_ascii_case(&ts.font_file)
                })
                .map(|host| host.handle);
            if let Some(host_handle) = same_file {
                maps.text_style_handles.insert(ts.handle, host_handle);
                continue;
            }
        }
        let old = ts.name.clone();
        if naming.host_keeps(SymbolKind::TextStyle, &old) {
            if let Some(host) = doc.text_styles.get(&old) {
                maps.text_style_handles.insert(ts.handle, host.handle);
                maps.text_styles.insert(old.to_uppercase(), host.name.clone());
                continue;
            }
        }
        let new = naming.name_for(SymbolKind::TextStyle, &old);
        let mut cloned = ts.clone();
        cloned.name = new.clone();
        let new_handle = doc.allocate_handle();
        cloned.set_handle(new_handle);
        cloned.xref_dependent = false;
        doc.text_styles.add_or_replace(cloned);
        maps.text_style_handles.insert(ts.handle, new_handle);
        maps.text_styles.insert(old.to_uppercase(), new);
    }
}

/// Import the linetypes and point the imported layers at them.
fn import_linetypes(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
    maps: &mut XrefSymbolMaps,
) {
    for lt in xref_doc.line_types.iter() {
        let old = lt.name.clone();
        if is_sentinel_linetype(&old) {
            continue;
        }
        if naming.host_keeps(SymbolKind::Linetype, &old) {
            let host = doc.line_types.get(&old).map_or(old.clone(), |l| l.name.clone());
            maps.linetypes.insert(old.to_uppercase(), host);
            continue;
        }
        let new = naming.name_for(SymbolKind::Linetype, &old);
        let mut cloned = lt.clone();
        cloned.name = new.clone();
        // Shape and text segments name their style by handle: point them at
        // the imported copy, not at the source file's record.
        for element in &mut cloned.elements {
            if let Some(complex) = element.complex.as_mut() {
                if let Some(new_style) = maps.text_style_handles.get(&complex.style_handle) {
                    complex.style_handle = *new_style;
                }
            }
        }
        cloned.set_handle(doc.allocate_handle());
        doc.line_types.add_or_replace(cloned);
        maps.linetypes.insert(old.to_uppercase(), new);
    }

    // A cloned layer keeps naming its linetype: point it at the imported copy
    // (`X|DASHED`, `X$0$DASHED`), not at the file's own name, which in the
    // host is another linetype or none at all (#5644).
    for (source_name, new) in &maps.cloned_layers {
        let Some(source_layer) = xref_doc.layers.get(source_name) else {
            continue;
        };
        let Some(linetype) = maps.linetypes.get(&source_layer.line_type.to_uppercase()) else {
            continue;
        };
        if let Some(layer) = doc.layers.get_mut(new) {
            layer.line_type = linetype.clone();
        }
    }
}

/// Import the dimension styles.
fn import_dim_styles(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
    maps: &mut XrefSymbolMaps,
) {
    for ds in xref_doc.dim_styles.iter() {
        let old = ds.name.clone();
        if naming.host_keeps(SymbolKind::DimStyle, &old) {
            let host = doc.dim_styles.get(&old).map_or(old.clone(), |d| d.name.clone());
            maps.dim_styles.insert(old.to_uppercase(), host);
            continue;
        }
        let new = naming.name_for(SymbolKind::DimStyle, &old);
        let mut cloned = ds.clone();
        cloned.name = new.clone();
        cloned.set_handle(doc.allocate_handle());
        cloned.xref_reference = false;
        cloned.xref_resolved = false;
        cloned.xref_dependent = false;
        cloned.xref_handle = Handle::NULL;
        // The dimension text style came in prefixed too (#5338).
        if let Some(style) = maps.text_styles.get(&cloned.dimtxsty.to_uppercase()) {
            cloned.dimtxsty = style.clone();
        }
        if let Some(&style) = maps.text_style_handles.get(&cloned.dimtxsty_handle) {
            cloned.dimtxsty_handle = style;
        }
        doc.dim_styles.add_or_replace(cloned);
        maps.dim_styles.insert(old.to_uppercase(), new);
    }
}

/// Import the nested block records, without their content.
fn import_blocks(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
    maps: &mut XrefSymbolMaps,
) {
    // Nested block records: prefixed clones with cleared membership, detached
    // layout pointer, fresh handles (same shape as the load path always made).
    // The load path also takes the anonymous pictures (`*D` dimensions, `*U`
    // block representations): a dimension draws from its block by name, and
    // without the copy it falls back to a host block of the same name or a
    // regeneration that misses the file's own overrides. BIND keeps skipping
    // them, as a `$N$` prefix would make an invalid anonymous name.
    let take_anonymous = matches!(naming, SymbolNaming::MergePipe { .. });
    for br in xref_doc.block_records.iter() {
        let anonymous = br.name.starts_with('*');
        let layout_block = br.is_layout()
            || br.name.eq_ignore_ascii_case("*Model_Space")
            || br.name.to_ascii_lowercase().starts_with("*paper_space");
        if (anonymous && (!take_anonymous || layout_block))
            || br.flags.is_xref
            || br.flags.is_xref_overlay
        {
            continue;
        }
        let old = br.name.clone();
        if naming.host_keeps(SymbolKind::Block, &old) {
            if let Some(host) = doc.block_records.get(&old) {
                maps.br_handles.insert(br.handle, host.handle);
                maps.kept_blocks.insert(br.handle);
                maps.blocks.insert(old.to_uppercase(), host.name.clone());
                continue;
            }
        }
        let new = naming.name_for(SymbolKind::Block, &old);
        let mut cloned = br.clone();
        cloned.name = new.clone();
        cloned.flags.is_external = matches!(naming, SymbolNaming::MergePipe { .. });
        cloned.entity_handles.clear();
        cloned.insert_handles.clear();
        cloned.layout = Handle::NULL;
        let new_h = doc.allocate_handle();
        cloned.set_handle(new_h);
        cloned.block_entity_handle = doc.allocate_handle();
        cloned.block_end_handle = doc.allocate_handle();
        maps.br_handles.insert(br.handle, new_h);
        maps.blocks.insert(old.to_uppercase(), new);
        doc.block_records.add_or_replace(cloned);
    }
}

/// Import the image and underlay definitions.
fn import_definitions(doc: &mut Document, xref_doc: &Document, maps: &mut XrefSymbolMaps) {
    // IMAGE / UNDERLAY definitions: the entities reference these by handle,
    // so without an import every bound image loses its file link. Fresh
    // handle, detached owner; the path stays verbatim here.
    use document::objects::ObjectType;
    for (handle, obj) in xref_doc.objects.iter() {
        match obj {
            ObjectType::ImageDefinition(def) => {
                let mut cloned = def.clone();
                let new_h = doc.allocate_handle();
                cloned.handle = new_h;
                cloned.owner = Handle::NULL;
                // The source drawing's reactors; the bound images
                // drop their reactor links too.
                cloned.reactors.clear();
                doc.objects
                    .insert(new_h, ObjectType::ImageDefinition(cloned));
                maps.image_defs.insert(*handle, new_h);
            }
            ObjectType::UnderlayDefinition(def) => {
                let mut cloned = def.clone();
                let new_h = doc.allocate_handle();
                cloned.handle = new_h;
                cloned.owner_handle = Handle::NULL;
                cloned.reactors.clear();
                doc.objects
                    .insert(new_h, ObjectType::UnderlayDefinition(cloned));
                maps.underlay_defs.insert(*handle, new_h);
            }
            _ => {}
        }
    }
}

/// Null one optional foreign handle, counting it as unremapped when set.
/// Returns 1 when a handle was cleared, 0 otherwise.
fn null_handle(handle: &mut Option<Handle>) -> usize {
    if handle.is_some() {
        *handle = None;
        1
    } else {
        0
    }
}

/// Symbol names shared by load, bind and rename. Only import crosses
/// drawings and therefore has to replace or drop foreign handles.
pub(super) fn remap_xref_names(entity: &mut EntityType, rename: impl Fn(SymbolKind, &mut String)) {
    let c = entity.common_mut();
    rename(SymbolKind::Layer, &mut c.layer);
    if !is_sentinel_linetype(&c.linetype) {
        rename(SymbolKind::Linetype, &mut c.linetype);
    }
    let remap_mtext_style = |mtext: &mut document::entities::MText| {
        rename(SymbolKind::TextStyle, &mut mtext.style);
    };
    match entity {
        EntityType::Text(t) => rename(SymbolKind::TextStyle, &mut t.style),
        EntityType::MText(m) => remap_mtext_style(m),
        EntityType::AttributeDefinition(a) => {
            rename(SymbolKind::TextStyle, &mut a.text_style);
            if let Some(m) = a.embedded_mtext.as_mut() {
                remap_mtext_style(m);
            }
        }
        EntityType::AttributeEntity(a) => {
            rename(SymbolKind::TextStyle, &mut a.text_style);
            if let Some(m) = a.embedded_mtext.as_mut() {
                remap_mtext_style(m);
            }
        }
        // ── Dim-style names + the dimension's picture block ──
        EntityType::Dimension(d) => {
            rename(SymbolKind::DimStyle, &mut d.base_mut().style_name);
            rename(SymbolKind::Block, &mut d.base_mut().block_name);
        }
        EntityType::Leader(l) => rename(SymbolKind::DimStyle, &mut l.dimension_style),
        EntityType::Tolerance(t) => {
            rename(SymbolKind::DimStyle, &mut t.dimension_style_name);
        }
        // ── Block refs by name ──
        EntityType::Insert(ins) => {
            rename(SymbolKind::Block, &mut ins.block_name);
            // The reference's own attributes take the prefixed symbols as
            // the block's members do (#5338).
            for a in &mut ins.attributes {
                rename(SymbolKind::TextStyle, &mut a.text_style);
                if let Some(m) = a.embedded_mtext.as_mut() {
                    remap_mtext_style(m);
                }
                rename(SymbolKind::Layer, &mut a.common.layer);
                if !is_sentinel_linetype(&a.common.linetype) {
                    rename(SymbolKind::Linetype, &mut a.common.linetype);
                }
            }
        }
        EntityType::Table(t) => rename(SymbolKind::Block, &mut t.block_name),
        _ => {}
    }
}

/// Rewrite one entity's symbol references to the imported copies in place.
/// Returns the count of unremappable foreign handles (see
/// `bind_limitations` above) — ignored on the load path, reported per BIND.
pub(super) fn remap_xref_entity(host: &Document, entity: &mut EntityType, maps: &XrefSymbolMaps) -> usize {
    let mut unremapped = 0usize;
    remap_xref_names(entity, |kind, name| {
        let map = match kind {
            SymbolKind::Layer => &maps.layers,
            SymbolKind::Linetype => &maps.linetypes,
            SymbolKind::TextStyle => &maps.text_styles,
            SymbolKind::DimStyle => &maps.dim_styles,
            SymbolKind::Block => &maps.blocks,
        };
        if let Some(new) = map.get(&name.to_uppercase()) {
            *name = new.clone();
        }
    });
    {
        let c = entity.common_mut();
        unremapped += null_handle(&mut c.material_handle);
        unremapped += null_handle(&mut c.plotstyle_handle);
        unremapped += null_handle(&mut c.full_visual_style_handle);
        unremapped += null_handle(&mut c.face_visual_style_handle);
        unremapped += null_handle(&mut c.edge_visual_style_handle);
        unremapped += null_handle(&mut c.color_book_handle);
    }
    // Materials stay behind, so those of single faces go like the object's.
    crate::entities::acis_import::repoint_materials(entity, |_| None);

    match entity {
        EntityType::Tolerance(t) => {
            unremapped += null_handle(&mut t.dimension_style_handle);
        }
        EntityType::Table(t) => {
            unremapped += null_handle(&mut t.table_style_handle);
            if let Some(br) = t.block_record_handle {
                match maps.br_handles.get(&br) {
                    Some(&new_br) => t.block_record_handle = Some(new_br),
                    None => {
                        t.block_record_handle = None;
                        unremapped += 1;
                    }
                }
            }
        }
        // ── MultiLeader / MLine / Shape style handles (names verbatim) ──
        EntityType::MultiLeader(m) => {
            unremapped += null_handle(&mut m.style_handle);
            // The context supplies the font for existing labels. A source
            // handle can name an unrelated style in the host drawing.
            for field in [&mut m.text_style_handle, &mut m.context.text_style_handle] {
                if let Some(handle) = *field {
                    *field = maps.text_style_handles.get(&handle).copied();
                    unremapped += usize::from(field.is_none());
                }
            }
        }
        EntityType::MLine(m) => {
            unremapped += null_handle(&mut m.style_handle);
        }
        EntityType::Shape(s) => {
            unremapped += null_handle(&mut s.style_handle);
        }
        EntityType::Solid3D(s) => {
            for m in &mut s.acis_data.materials {
                unremapped += null_handle(&mut m.material_handle);
            }
        }
        // ── IMAGE / UNDERLAY definition links ──
        EntityType::RasterImage(img) => {
            if let Some(old) = img.definition_handle {
                if let Some(&new) = maps.image_defs.get(&old) {
                    img.definition_handle = Some(new);
                    // The saved definition can be relative to a nested DWG.
                    // Only binding (including COLLECT) retargets its images.
                    if !maps.keep_image_paths || img.file_path.is_empty() {
                        if let Some(document::objects::ObjectType::ImageDefinition(def)) =
                            host.objects.get(&new)
                        {
                            img.file_path = def.file_name.clone();
                        }
                    }
                }
            }
            img.definition_reactor_handle = None;
        }
        EntityType::Underlay(ul) => {
            if let Some(&new) = maps.underlay_defs.get(&ul.definition_handle) {
                ul.definition_handle = new;
            }
        }
        _ => {}
    }
    unremapped
}

/// Hatches can precede their outlines in a DWG. Once both are allocated,
/// move their links together, including the outline's return reactor.
/// A partial in-place edit may leave an outline in the same definition.
pub fn remap_hatch_links(
    doc: &mut Document,
    hatches: &[Handle],
    copies: &HashMap<Handle, Handle>,
    cross_drawing: bool,
) {
    for &handle in hatches {
        let Some(EntityType::Hatch(hatch)) = doc.get_entity_mut(handle) else {
            continue;
        };
        let mut outlines = Vec::new();
        for path in &mut hatch.paths {
            if cross_drawing
                && path
                    .boundary_handles
                    .iter()
                    .any(|h| !copies.contains_key(h))
            {
                path.boundary_handles.clear();
                path.flags.set_external(false);
                continue;
            }
            for h in &mut path.boundary_handles {
                if let Some(&next) = copies.get(h) {
                    *h = next;
                    outlines.push(next);
                }
            }
        }
        if cross_drawing {
            hatch.is_associative = !outlines.is_empty();
        }
        for outline in outlines {
            if let Some(entity) = doc.get_entity_mut(outline) {
                for reactor in &mut entity.common_mut().reactors {
                    if copies.get(reactor) == Some(&handle) {
                        *reactor = handle;
                    }
                }
            }
        }
    }
}

pub(super) fn is_sentinel_linetype(name: &str) -> bool {
    name.eq_ignore_ascii_case("ByLayer")
        || name.eq_ignore_ascii_case("ByBlock")
        || name.eq_ignore_ascii_case("Continuous")
}
