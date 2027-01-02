//! What each table record, block and scale reaches: the dependency index, the
//! block membership maps and the invalidations that read them.

use super::*;

/// Objects one view does not show.
type HiddenHandles = Arc<rustc_hash::FxHashSet<Handle>>;

/// The entities a style, layer or category reaches: the handles to redraw
/// (render) and the handles whose own definition changes (source).
///
/// An entity drawn by itself is both, which is nearly every entity of a large
/// drawing, so it is held once in `own` instead of in two sets: on 100k
/// POINT this halves the per-entity cost of the layer and point targets
/// (#4429). The three sets never share a handle.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(PartialEq))]
pub(super) struct DependencyTargets {
    pub(super) own: slot_table::SlotSet<Handle>,
    pub(super) render_only: slot_table::SlotSet<Handle>,
    pub(super) source_only: slot_table::SlotSet<Handle>,
    /// Render handles reached through a block definition (INSERTs and other
    /// block users), as opposed to entities that carry the name themselves.
    block_users: HashSet<Handle>,
    pub(super) touches_block_definition: bool,
}

impl DependencyTargets {
    /// `handle` renders itself: a render and a source handle at once.
    pub(super) fn insert_own(&mut self, handle: Handle) {
        self.render_only.remove(&handle);
        self.source_only.remove(&handle);
        self.own.insert(handle);
    }

    pub(super) fn insert_render(&mut self, handle: Handle) {
        if self.own.contains(&handle) {
            return;
        }
        if self.source_only.remove(&handle) {
            self.own.insert(handle);
        } else {
            self.render_only.insert(handle);
        }
    }

    pub(super) fn insert_source(&mut self, handle: Handle) {
        if self.own.contains(&handle) {
            return;
        }
        if self.render_only.remove(&handle) {
            self.own.insert(handle);
        } else {
            self.source_only.insert(handle);
        }
    }

    pub(super) fn extend_renders(&mut self, handles: impl IntoIterator<Item = Handle>) {
        for handle in handles {
            self.insert_render(handle);
        }
    }

    pub(super) fn renders(&self) -> impl Iterator<Item = Handle> + '_ {
        self.own.iter().chain(self.render_only.iter())
    }

    pub(super) fn sources(&self) -> impl Iterator<Item = Handle> + '_ {
        self.own.iter().chain(self.source_only.iter())
    }

    pub(super) fn is_empty(&self) -> bool {
        !self.has_renders() && self.source_only.is_empty()
    }

    fn has_renders(&self) -> bool {
        !self.own.is_empty() || !self.render_only.is_empty()
    }

    pub(super) fn render_count(&self) -> usize {
        self.own.len() + self.render_only.len()
    }

    pub(super) fn renders_contain(&self, handle: &Handle) -> bool {
        self.own.contains(handle) || self.render_only.contains(handle)
    }

    #[cfg(test)]
    pub(super) fn sources_contain(&self, handle: &Handle) -> bool {
        self.own.contains(handle) || self.source_only.contains(handle)
    }

    pub(super) fn extend_from(&mut self, other: &DependencyTargets) {
        for handle in other.own.iter() {
            self.insert_own(handle);
        }
        for handle in other.render_only.iter() {
            self.insert_render(handle);
        }
        for handle in other.source_only.iter() {
            self.insert_source(handle);
        }
        self.block_users.extend(other.block_users.iter().copied());
        self.touches_block_definition |= other.touches_block_definition;
    }
}

#[derive(Clone, Copy)]
pub(super) enum DependencyKind {
    Layer,
    Linetype,
    TextStyle,
    DimStyle,
}

impl DependencyKind {
    /// Whether `entity` can carry one of the `wanted` (normalized) names: never
    /// false for an object the dependency index lists under one. `known`
    /// remembers the answer per name, which repeat across a drawing.
    fn may_name<'a>(
        self,
        entity: &'a EntityType,
        wanted: &HashSet<String>,
        known: &mut HashMap<&'a str, bool>,
    ) -> bool {
        let mut is_wanted = |name: &'a str| {
            *known.entry(name).or_insert_with(|| wanted.contains(&normalize_name(name)))
        };
        let attributes = match entity {
            EntityType::Insert(insert) => insert.attributes.as_slice(),
            _ => &[],
        };
        match self {
            DependencyKind::Layer => {
                is_wanted(&entity.common().layer)
                    || attributes.iter().any(|attribute| is_wanted(&attribute.common.layer))
            }
            // The styles and cells of the last four name linetypes as well.
            DependencyKind::Linetype => {
                is_wanted(&entity.common().linetype)
                    || attributes.iter().any(|attribute| is_wanted(&attribute.common.linetype))
                    || matches!(
                        entity,
                        EntityType::Dimension(_)
                            | EntityType::MLine(_)
                            | EntityType::MultiLeader(_)
                            | EntityType::Table(_)
                    )
            }
            DependencyKind::TextStyle | DependencyKind::DimStyle => true,
        }
    }
}

/// The render roots an entity contributes to a dependency target. Kept as a
/// borrow rather than a collected set so the common direct-render case adds
/// its single handle without allocating.
#[derive(Clone, Copy)]
enum RenderHandles<'a> {
    SelfOnly(Handle),
    /// The entity lives inside a block definition; it renders through the
    /// outer references that draw that block. `None` when the definition has
    /// no root users yet.
    Block(Option<&'a HashSet<Handle>>),
    /// The entity lives in the block open in the block editor: the editor
    /// draws it by itself, and the references to that block draw it too.
    EditedBlock(Handle, Option<&'a HashSet<Handle>>),
}

impl RenderHandles<'_> {
    fn extend_into(&self, target: &mut DependencyTargets, source: Handle) {
        match self {
            RenderHandles::SelfOnly(handle) if *handle == source => target.insert_own(source),
            RenderHandles::SelfOnly(handle) => {
                target.insert_render(*handle);
                target.insert_source(source);
            }
            RenderHandles::Block(roots) => {
                target.insert_source(source);
                target.touches_block_definition = true;
                if let Some(roots) = roots {
                    target.extend_renders(roots.iter().copied());
                    target.block_users.extend(roots.iter().copied());
                }
            }
            RenderHandles::EditedBlock(handle, roots) => {
                RenderHandles::SelfOnly(*handle).extend_into(target, source);
                RenderHandles::Block(*roots).extend_into(target, source);
            }
        }
    }
}

#[derive(Default)]
#[cfg_attr(test, derive(PartialEq))]
pub(super) struct SceneDependencyIndex {
    pub(super) layers: HashMap<String, DependencyTargets>,
    pub(super) linetypes: HashMap<String, DependencyTargets>,
    pub(super) text_styles: HashMap<String, DependencyTargets>,
    pub(super) dim_styles: HashMap<String, DependencyTargets>,
    object_styles: HashMap<Handle, DependencyTargets>,
    pub(super) points: DependencyTargets,
    text_geometry: DependencyTargets,
    annotation_geometry: DependencyTargets,
    /// The part of `annotation_geometry` whose wires follow the scale: a
    /// hatch draws no wire (its fill has its own cache), so a new viewport
    /// scale re-tessellating every hatch and every reference holding one
    /// was most of a 1.5 s MVIEW on a hatch-heavy sheet.
    pub(super) annotation_wires: DependencyTargets,
    /// The part of `annotation_wires` whose every wire follows the scale.
    /// Left out: a reference reached only through members whose complex
    /// linetype is walked at expand time. Those walks are wires of their own
    /// ([`WireStyle::follows_scale`]), and the rest of the reference holds
    /// still at every scale.
    ///
    /// [`WireStyle::follows_scale`]: crate::display::wire_model::WireStyle::follows_scale
    pub(super) annotation_whole_wires: DependencyTargets,
    /// The part of `annotation_wires` a linetype scale can reach while the
    /// annotation scale stays: all but what annotative text and references
    /// alone bring in (#5862).
    pub(super) linetype_wires: DependencyTargets,
    pub(super) signatures: slot_table::SlotTable<Handle, u64>,
    /// Block name (normalised) → the layout entities that draw it, nested
    /// references included.
    pub(super) block_roots: HashMap<String, HashSet<Handle>>,
    pub(super) wipeout_hosts: HashSet<Handle>,
}

/// The record names and block membership the dependency index looks up.
struct RecordNames {
    layout_blocks: HashSet<Handle>,
    blocks: HashMap<Handle, String>,
    /// Entity to the block that lists it.
    membership: HashMap<Handle, Handle>,
    text_styles: HashMap<Handle, String>,
    linetypes: HashMap<Handle, String>,
}

impl RecordNames {
    fn read(document: &Document) -> Self {
        let mut layout_blocks: HashSet<Handle> = document
            .objects
            .values()
            .filter_map(|object| match object {
                document::objects::ObjectType::Layout(layout) if !layout.block_record.is_null() => {
                    Some(layout.block_record)
                }
                _ => None,
            })
            .collect();
        // DWG imports may have model/paper block records without matching
        // Layout objects. They still own directly rendered entities, so their
        // layer dependencies must resolve to those entity handles.
        layout_blocks.extend(document.block_records.iter().filter_map(|record| {
            let name = normalize_name(&record.name);
            (name.starts_with("*MODEL_SPACE") || name.starts_with("*PAPER_SPACE"))
                .then_some(record.handle)
        }));
        Self {
            layout_blocks,
            blocks: document
                .block_records
                .iter()
                .map(|record| (record.handle, normalize_name(&record.name)))
                .collect(),
            membership: document
                .block_records
                .iter()
                .flat_map(|record| {
                    record
                        .entity_handles
                        .iter()
                        .copied()
                        .map(move |handle| (handle, record.handle))
                })
                .collect(),
            text_styles: document
                .text_styles
                .iter()
                .map(|style| (style.handle, style.name.clone()))
                .collect(),
            linetypes: document
                .line_types
                .iter()
                .map(|lt| (lt.handle, lt.name.clone()))
                .collect(),
        }
    }

    /// The block `entity` belongs to; null when nothing names one.
    fn owner(&self, entity: &EntityType) -> Handle {
        let common = entity.common();
        if common.owner_handle.is_null() {
            self.membership.get(&common.handle).copied().unwrap_or(Handle::NULL)
        } else {
            common.owner_handle
        }
    }
}

/// The directly drawn objects that reach each block (by normalized name) at
/// any depth, and the blocks each object uses.
fn block_root_users(
    document: &Document,
    names: &RecordNames,
    edited_block: Option<Handle>,
) -> (HashMap<String, HashSet<Handle>>, HashMap<Handle, Vec<render_graph::BlockUse>>) {
    let mut roots: HashMap<String, HashSet<Handle>> = HashMap::default();
    let mut parents: HashMap<String, HashSet<String>> = HashMap::default();
    let mut block_uses_of: HashMap<Handle, Vec<render_graph::BlockUse>> = HashMap::default();
    for entity in document.entities() {
        let common = entity.common();
        let owner = names.owner(entity);
        let block_uses = render_graph::entity_block_uses(document, entity, 1.0);
        for block_use in &block_uses {
            let target = normalize_name(&block_use.insert.block_name);
            if target.is_empty() {
                continue;
            }
            if owner.is_null() || names.layout_blocks.contains(&owner) {
                roots.entry(target).or_default().insert(common.handle);
                continue;
            }
            if edited_block == Some(owner) {
                roots.entry(target.clone()).or_default().insert(common.handle);
            }
            if let Some(parent) = names.blocks.get(&owner) {
                parents.entry(target).or_default().insert(parent.clone());
            }
        }
        if !block_uses.is_empty() {
            block_uses_of.insert(common.handle, block_uses);
        }
    }
    // Propagate root users through nested block references.
    // Fixed-point form is cycle-safe and block graphs are normally shallow.
    let mut changed = true;
    while changed {
        changed = false;
        for (child, parent_names) in &parents {
            let inherited: Vec<Handle> = parent_names
                .iter()
                .flat_map(|parent| roots.get(parent).into_iter().flatten().copied())
                .collect();
            let entry = roots.entry(child.clone()).or_default();
            let before = entry.len();
            entry.extend(inherited);
            changed |= entry.len() != before;
        }
    }
    (roots, block_uses_of)
}

fn is_direct_linetype(name: &str) -> bool {
    !name.is_empty() && !name.eq_ignore_ascii_case("bylayer") && !name.eq_ignore_ascii_case("byblock")
}

/// One object listed in the dependency index under every name it carries.
struct NameUser<'a> {
    document: &'a Document,
    names: &'a RecordNames,
    entity: &'a EntityType,
    handles: RenderHandles<'a>,
}

impl NameUser<'_> {
    /// The raw-name probe avoids a normalized-name allocation per
    /// entity; a miss still inserts under the normalized key, so
    /// case-variant names keep resolving to the same entry.
    fn add(&self, map: &mut HashMap<String, DependencyTargets>, name: &str) {
        let target = match map.get_mut(name) {
            Some(target) => target,
            None => map.entry(normalize_name(name)).or_default(),
        };
        self.handles.extend_into(target, self.entity.common().handle);
    }

    fn add_handle(&self, map: &mut HashMap<Handle, DependencyTargets>, handle: Option<Handle>) {
        let Some(handle) = handle.filter(|handle| !handle.is_null()) else {
            return;
        };
        let target = map.entry(handle).or_default();
        self.handles.extend_into(target, self.entity.common().handle);
    }

    fn add_text_style(&self, index: &mut SceneDependencyIndex, style: Option<Handle>) {
        if let Some(name) = style.and_then(|handle| self.names.text_styles.get(&handle)) {
            self.add(&mut index.text_styles, name);
        }
    }

    /// Lists the object under its layer, linetype and styles.
    fn index_names(&self, index: &mut SceneDependencyIndex) {
        let entity = self.entity;
        let common = entity.common();
        self.add(&mut index.layers, &common.layer);
        // A reference or dimension on a layer turned off stays drawn
        // through its block, minus its layer-0 members: an off toggle
        // must re-expand it, not reuse its memo (#5351).
        if matches!(entity, EntityType::Insert(_) | EntityType::Dimension(_)) {
            if let RenderHandles::SelfOnly(handle) | RenderHandles::EditedBlock(handle, _) =
                self.handles
            {
                if let Some(target) = index.layers.get_mut(&normalize_name(&common.layer)) {
                    target.block_users.insert(handle);
                }
            }
        }
        if is_direct_linetype(&common.linetype) {
            self.add(&mut index.linetypes, &common.linetype);
        }
        match entity {
            EntityType::Text(text) => self.add(&mut index.text_styles, &text.style),
            EntityType::MText(text) => self.add(&mut index.text_styles, &text.style),
            EntityType::AttributeDefinition(attribute) => {
                self.add(&mut index.text_styles, &attribute.text_style)
            }
            EntityType::AttributeEntity(attribute) => {
                self.add(&mut index.text_styles, &attribute.text_style)
            }
            EntityType::Insert(insert) => {
                for attribute in &insert.attributes {
                    let target = index.layers.entry(normalize_name(&attribute.common.layer)).or_default();
                    self.handles.extend_into(target, common.handle);
                    if !attribute.common.layer.eq_ignore_ascii_case(&common.layer) {
                        // Turning off the attribute layer can leave the
                        // INSERT itself visible with new wire geometry.
                        if let RenderHandles::SelfOnly(handle)
                        | RenderHandles::EditedBlock(handle, _) = self.handles
                        {
                            target.block_users.insert(handle);
                        }
                    }
                    if is_direct_linetype(&attribute.common.linetype) {
                        self.add(&mut index.linetypes, &attribute.common.linetype);
                    }
                    self.add(&mut index.text_styles, &attribute.text_style);
                }
            }
            EntityType::Dimension(dimension) => {
                self.add(&mut index.dim_styles, &dimension.base().style_name);
                if let Some(style) = self.document.dim_styles.get(&dimension.base().style_name) {
                    self.add(&mut index.text_styles, &style.dimtxsty);
                    for lt_handle in [
                        style.dimltex_handle,
                        style.dimltex1_handle,
                        style.dimltex2_handle,
                    ] {
                        if let Some(name) = self.names.linetypes.get(&lt_handle) {
                            self.add(&mut index.linetypes, name);
                        }
                    }
                }
            }
            EntityType::Leader(leader) => {
                self.add(&mut index.dim_styles, &leader.dimension_style);
                if let Some(style) = self.document.dim_styles.get(&leader.dimension_style) {
                    self.add(&mut index.text_styles, &style.dimtxsty);
                }
            }
            EntityType::Tolerance(tolerance) => {
                self.add(&mut index.dim_styles, &tolerance.dimension_style_name);
                if let Some(style) =
                    self.document.dim_styles.get(&tolerance.dimension_style_name)
                {
                    self.add(&mut index.text_styles, &style.dimtxsty);
                }
            }
            EntityType::Table(table) => self.index_table_styles(table, index),
            EntityType::MultiLeader(leader) => self.index_multileader_styles(leader, index),
            EntityType::MLine(line) => {
                self.add_handle(&mut index.object_styles, line.style_handle);
                if let Some(style) =
                    crate::entities::mline::resolved_mline_style(line, self.document)
                {
                    for element in &style.elements {
                        if is_direct_linetype(&element.linetype) {
                            self.add(&mut index.linetypes, &element.linetype);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn index_table_styles(
        &self,
        table: &document::entities::Table,
        index: &mut SceneDependencyIndex,
    ) {
        self.add_handle(&mut index.object_styles, table.table_style_handle);
        if let Some(ObjectType::TableStyle(style)) = table
            .table_style_handle
            .and_then(|handle| self.document.objects.get(&handle))
        {
            for row in [&style.data_row_style, &style.header_row_style, &style.title_row_style] {
                self.add(&mut index.text_styles, &row.text_style_name);
            }
        }
        for row in &table.rows {
            if let Some(style) = &row.style {
                self.index_cell_style(style, index);
            }
            for cell in &row.cells {
                if let Some(style) = &cell.style {
                    self.index_cell_style(style, index);
                }
                for content in &cell.contents {
                    self.add_text_style(index, content.text_style_handle);
                }
            }
        }
    }

    fn index_cell_style(
        &self,
        style: &document::entities::table::CellStyle,
        index: &mut SceneDependencyIndex,
    ) {
        self.add_text_style(index, style.text_style_handle);
        for border in [
            &style.top_border,
            &style.right_border,
            &style.bottom_border,
            &style.left_border,
        ]
        .into_iter()
        .chain(style.additional_borders.iter().map(|(_, border)| border))
        {
            if let Some(name) = border
                .line_type_handle
                .and_then(|handle| self.names.linetypes.get(&handle))
            {
                self.add(&mut index.linetypes, name);
            }
        }
    }

    fn index_multileader_styles(
        &self,
        leader: &document::entities::MultiLeader,
        index: &mut SceneDependencyIndex,
    ) {
        self.add_handle(&mut index.object_styles, leader.style_handle);
        for handle in [leader.text_style_handle, leader.context.text_style_handle] {
            if let Some(name) = handle.and_then(|handle| self.names.text_styles.get(&handle))
            {
                self.add(&mut index.text_styles, name);
            }
        }
        for handle in
            [leader.line_type_handle].into_iter().chain(
                leader.context.leader_roots.iter().flat_map(|root| {
                    root.lines.iter().map(|line| line.line_type_handle)
                }),
            )
        {
            if let Some(name) = handle.and_then(|handle| self.names.linetypes.get(&handle)) {
                self.add(&mut index.linetypes, name);
            }
        }
        if let Some(ObjectType::MultiLeaderStyle(style)) = leader
            .style_handle
            .and_then(|handle| self.document.objects.get(&handle))
        {
            if let Some(name) = style
                .text_style_handle
                .and_then(|handle| self.names.text_styles.get(&handle))
            {
                self.add(&mut index.text_styles, name);
            }
            if let Some(name) = style
                .line_type_handle
                .and_then(|handle| self.names.linetypes.get(&handle))
            {
                self.add(&mut index.linetypes, name);
            }
        }
    }
}

impl Scene {
    /// Unindexable entity handles in document order, cached per geometry epoch.
    pub(super) fn unindexable_handles(&self) -> std::cell::Ref<'_, (u64, Vec<Handle>)> {
        let epoch = self.epochs.geometry_epoch;
        // The second pass reads what the first one stored.
        loop {
            let cache = self.caches.unindexable_cache.borrow();
            if let Ok(hit) = std::cell::Ref::filter_map(cache, |c| {
                c.as_ref().filter(|(cached, _)| *cached == epoch)
            }) {
                return hit;
            }
            let handles: Vec<Handle> = self
                .session.document
                .entities()
                .filter(|entity| is_unindexable_entity(entity))
                .map(|entity| entity.common().handle)
                .collect();
            *self.caches.unindexable_cache.borrow_mut() = Some((epoch, handles));
        }
    }

    /// Resolve block membership once per geometry epoch. A single addition is
    /// appended safely; any other delta rebuilds the document-ordered index.
    pub(super) fn block_members(&self) -> std::cell::Ref<'_, BlockMembers> {
        let epoch = self.epochs.geometry_epoch;
        // The second pass reads what the first one stored.
        loop {
            let cache = self.caches.block_members_cache.borrow();
            if let Ok(hit) = std::cell::Ref::filter_map(cache, |c| {
                c.as_ref().filter(|(cached, _)| *cached == epoch)
            }) {
                return hit;
            }
            if !self.patch_block_members() {
                self.rebuild_block_members();
            }
        }
    }

    /// Bring the cached block members up to date from the journal; false when
    /// only a walk over every object can.
    fn patch_block_members(&self) -> bool {
        let cached_epoch = self.caches.block_members_cache.borrow().as_ref().map(|c| c.0);
        if let Some(since) = cached_epoch {
            // A few objects added, edited or removed: an addition goes at the
            // end of its block's list (the order a new object draws in), an
            // edit that kept its block changes nothing, and a removal leaves
            // the lists. Anything else walks every object again.
            let deltas = self
                .replay_since(since)
                .filter(|deltas| deltas.len() <= ENTITY_BLOCK_MAP_PATCH_LIMIT);
            if let Some(deltas) = deltas {
                // Resolve owners before touching the cache: both lookups
                // borrow, and `entity_block_map` is its own `RefCell`.
                let owner_of = |handle: Handle| {
                    self.session.document.get_entity(handle).and_then(|entity| {
                        let owner = entity.common().owner_handle;
                        if !owner.is_null() {
                            Some(owner)
                        } else {
                            self.entity_block_map().get(&handle).copied()
                        }
                    })
                };
                let owners: Vec<(Handle, ChangeKind, Option<Handle>)> = deltas
                    .iter()
                    .map(|&(handle, kind)| (handle, kind, owner_of(handle)))
                    .collect();
                let mut cache = self.caches.block_members_cache.borrow_mut();
                if let Some((epoch, members)) = cache.as_mut() {
                    let removed: HashSet<Handle> = owners
                        .iter()
                        .filter(|(_, kind, owner)| *kind == ChangeKind::Removed && owner.is_none())
                        .map(|(handle, _, _)| *handle)
                        .collect();
                    let kept_block = owners.iter().all(|(handle, kind, owner)| match (kind, owner) {
                        (ChangeKind::Modified, Some(owner)) => {
                            members.get(owner).is_some_and(|list| list.contains(handle))
                        }
                        (ChangeKind::Modified, None) => false,
                        // Only a new object goes last: one brought back (an
                        // undone erase) keeps its old place in the drawing,
                        // which the full walk gives it.
                        (ChangeKind::Added, Some(owner)) => members
                            .get(owner)
                            .is_none_or(|list| list.iter().all(|other| other.value() < handle.value())),
                        _ => true,
                    });
                    if kept_block {
                        if !removed.is_empty() {
                            for list in members.values_mut() {
                                list.retain(|handle| !removed.contains(handle));
                            }
                        }
                        for (handle, kind, owner) in &owners {
                            if let (ChangeKind::Added, Some(owner)) = (kind, owner) {
                                let list = members.entry(*owner).or_default();
                                if !list.contains(handle) {
                                    list.push(*handle);
                                }
                            }
                        }
                        *epoch = self.epochs.geometry_epoch;
                        return true;
                    }
                }
            }
        }
        false
    }

    fn rebuild_block_members(&self) {
        let mut members: HashMap<Handle, Vec<Handle>> = HashMap::default();
        {
            let map = self.entity_block_map();
            for entity in self.session.document.entities() {
                let common = entity.common();
                let owner = common.owner_handle;
                if !owner.is_null() {
                    members.entry(owner).or_default().push(common.handle);
                } else if let Some(&block) = map.get(&common.handle) {
                    members.entry(block).or_default().push(common.handle);
                }
            }
        }
        *self.caches.block_members_cache.borrow_mut() = Some((self.epochs.geometry_epoch, members));
    }

    /// Whether the entity is direct content of this block.
    pub(super) fn belongs_to_visible_block(
        &self,
        entity_handle: Handle,
        owner_handle: Handle,
        block_handle: Handle,
    ) -> bool {
        if block_handle.is_null() {
            return true;
        }
        if owner_handle == block_handle {
            return true;
        }
        if !owner_handle.is_null() {
            return false;
        }

        // owner_handle is null (common in DXF files that omit group code 330).
        // Use the current layout's entity_handles as the authoritative list when
        // available — this prevents block-definition geometry from leaking into
        // the viewport even when owner handles are missing.
        if let Some(br) = self
            .session.document
            .block_records
            .iter()
            .find(|br| br.handle == block_handle)
        {
            if !br.entity_handles.is_empty() {
                return br.entity_handles.contains(&entity_handle);
            }
        }

        // P: epoch-cached reverse map replaces O(B) block_records scan.
        let map = self.entity_block_map();
        if let Some(&owner) = map.get(&entity_handle) {
            return owner == block_handle;
        }
        // Map miss. Permissive only when NO BlockRecord enumerated its
        // entity_handles — that's a legacy DXF that omits 330 group codes
        // everywhere, where dropping unknown-owner entities would empty
        // model space. When at least one block did enumerate, the file is
        // capable of declaring ownership, so an unknown-owner entity is
        // an orphan (typically a block-defn entity whose owner was lost on
        // round-trip) and must not leak into the queried block.
        if map.is_empty() {
            return true;
        }
        false
    }

    /// Build (and epoch-cache) a reverse map: entity_handle → block_record_handle,
    /// covering every entity explicitly listed in a block_record's entity_handles.
    pub(super) fn entity_block_map(&self) -> std::cell::Ref<'_, HashMap<Handle, Handle>> {
        let epoch = self.epochs.geometry_epoch;
        // The second pass reads what the first one stored.
        loop {
            let cache = self.caches.entity_block_map_cache.borrow();
            if let Ok(hit) = std::cell::Ref::filter_map(cache, |c| {
                c.as_ref().filter(|(cached, _)| *cached == epoch).map(|(_, map)| map)
            }) {
                return hit;
            }
            if !self.patch_entity_block_map() {
                self.rebuild_entity_block_map();
            }
        }
    }

    /// Bring the cached reverse map up to date from the journal; false when
    /// only a walk over every definition can.
    fn patch_entity_block_map(&self) -> bool {
        let cached_epoch = self.caches.entity_block_map_cache.borrow().as_ref().map(|c| c.0);
        // A few objects changed: look each up in the definition that owns it
        // instead of walking every definition's list again (~25 ms on a large
        // drawing for each edit made on a sheet).
        if let Some(changes) = cached_epoch
            .and_then(|epoch| self.replay_since(epoch))
            .filter(|changes| changes.len() <= ENTITY_BLOCK_MAP_PATCH_LIMIT)
        {
            let document = &self.session.document;
            let mut entries: Vec<(Handle, Option<Handle>)> = Vec::with_capacity(changes.len());
            let patched = changes.iter().all(|&(handle, _)| {
                let Some(entity) = document.get_entity(handle) else {
                    entries.push((handle, None));
                    return true;
                };
                let owner = entity.common().owner_handle;
                if owner.is_null() {
                    return false;
                }
                match document.block_records.iter().find(|record| record.handle == owner) {
                    Some(record) if record.entity_handles.contains(&handle) => {
                        entries.push((handle, Some(owner)));
                        true
                    }
                    // Listed by no definition, or by another than its owner:
                    // only the full walk answers that as before.
                    _ => false,
                }
            });
            if patched {
                let mut cache = self.caches.entity_block_map_cache.borrow_mut();
                if let Some((epoch, map)) = cache.as_mut() {
                    for (handle, owner) in entries {
                        match owner {
                            Some(owner) => map.insert(handle, owner),
                            None => map.remove(&handle),
                        };
                    }
                    *epoch = self.epochs.geometry_epoch;
                    return true;
                }
            }
        }
        false
    }

    fn rebuild_entity_block_map(&self) {
        let mut map: HashMap<Handle, Handle> = HashMap::default();
        for br in self.session.document.block_records.iter() {
            for &eh in &br.entity_handles {
                map.insert(eh, br.handle);
            }
        }
        *self.caches.entity_block_map_cache.borrow_mut() = Some((self.epochs.geometry_epoch, map));
    }

    /// Whether the annotation scale changes how an object that is not
    /// annotative is drawn: a civil object, or one shown with graphics of a
    /// plugin that follow the scale.
    pub(super) fn scale_reaches_plain_object(&self, entity: &EntityType) -> bool {
        civil_follows_annotation_scale(entity)
            || self
                .session
                .visibility
                .attached_graphics
                .follows_scale_with(entity.common().handle)
    }

    fn entity_dependency_signature(&self, entity: &EntityType) -> u64 {
        self.entity_dependency_signature_with(
            entity,
            &render_graph::entity_block_uses(&self.session.document, entity, 1.0),
            &normalize_name(&entity.common().layer),
        )
    }

    /// `block_uses` must be exactly what `entity_block_uses` returns for this
    /// entity, and `normalized_layer` the uppercased common layer. The rebuild
    /// passes what its roots loop already collected instead of recomputing
    /// them for every entity a second time. The hash feeds only in-memory
    /// cache-invalidation comparisons, so the hasher choice is free.
    fn entity_dependency_signature_with(
        &self,
        entity: &EntityType,
        block_uses: &[render_graph::BlockUse],
        normalized_layer: &str,
    ) -> u64 {
        // Streaming twin of `normalize_name(name).hash(hasher)`: same
        // upper-case rule as the document crate's `normalize_name`, written
        // char-by-char so no String is allocated per name (linetypes,
        // styles and block names were allocated per entity per rebuild).
        // Signature values differ from the allocating form; signatures are
        // only equality-compared in-session and every producer switches
        // together, so the partition is unchanged.
        fn hash_normalized(hasher: &mut rustc_hash::FxHasher, name: &str) {
            use std::hash::Hasher as _;
            fn upper_case(c: char) -> char {
                let mut upper = c.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(u), None) if c.is_ascii() || !u.is_ascii() => u,
                    _ => c,
                }
            }
            let mut buf = [0u8; 4];
            for ch in name.chars() {
                hasher.write(upper_case(ch).encode_utf8(&mut buf).as_bytes());
            }
            hasher.write_u8(0xff);
        }
        let mut hasher = rustc_hash::FxHasher::default();
        let common = entity.common();
        common.handle.hash(&mut hasher);
        common.owner_handle.hash(&mut hasher);
        normalized_layer.hash(&mut hasher);
        hash_normalized(&mut hasher, &common.linetype);

        let category = match entity {
            EntityType::Point(_) => 1_u8,
            EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::AttributeEntity(_)
            | EntityType::Dimension(_)
            | EntityType::Leader(_)
            | EntityType::Tolerance(_)
            | EntityType::MultiLeader(_)
            | EntityType::Table(_)
            | EntityType::Shape(_) => 2,
            EntityType::Hatch(_) => 3,
            EntityType::Insert(insert) if !insert.attributes.is_empty() => 4,
            EntityType::Wipeout(_) => 5,
            _ => 0,
        };
        category.hash(&mut hasher);
        crate::scene::annotative::is_annotative(&self.session.document, entity).hash(&mut hasher);
        self.scale_reaches_plain_object(entity).hash(&mut hasher);

        for block_use in block_uses {
            block_use.block.hash(&mut hasher);
            hash_normalized(&mut hasher, &block_use.insert.block_name);
            block_use.role.hash(&mut hasher);
            block_use.scale_policy.hash(&mut hasher);
            block_use.active.hash(&mut hasher);
        }

        match entity {
            EntityType::Text(text) => hash_normalized(&mut hasher, &text.style),
            EntityType::MText(text) => hash_normalized(&mut hasher, &text.style),
            EntityType::AttributeDefinition(attribute) => {
                hash_normalized(&mut hasher, &attribute.text_style)
            }
            EntityType::AttributeEntity(attribute) => {
                hash_normalized(&mut hasher, &attribute.text_style)
            }
            EntityType::Insert(insert) => {
                for attribute in &insert.attributes {
                    hash_normalized(&mut hasher, &attribute.common.layer);
                    hash_normalized(&mut hasher, &attribute.text_style);
                }
            }
            EntityType::Dimension(dimension) => {
                hash_normalized(&mut hasher, &dimension.base().style_name)
            }
            EntityType::Leader(leader) => hash_normalized(&mut hasher, &leader.dimension_style),
            EntityType::Tolerance(tolerance) => {
                hash_normalized(&mut hasher, &tolerance.dimension_style_name)
            }
            EntityType::Table(table) => {
                table.table_style_handle.hash(&mut hasher);
                for row in &table.rows {
                    row.style
                        .as_ref()
                        .and_then(|style| style.text_style_handle)
                        .hash(&mut hasher);
                    for cell in &row.cells {
                        cell.style
                            .as_ref()
                            .and_then(|style| style.text_style_handle)
                            .hash(&mut hasher);
                        for content in &cell.contents {
                            content.text_style_handle.hash(&mut hasher);
                        }
                    }
                }
            }
            EntityType::MultiLeader(leader) => {
                leader.style_handle.hash(&mut hasher);
                leader.text_style_handle.hash(&mut hasher);
                leader.context.text_style_handle.hash(&mut hasher);
            }
            EntityType::MLine(line) => line.style_handle.hash(&mut hasher),
            _ => {}
        }
        hasher.finish()
    }

    pub(super) fn refresh_dependency_index_for_changes(&self, changes: &[(Handle, ChangeKind)]) {
        self.note_dependency_changes(changes);
    }

    /// Keep the dependency index through an edit of ordinary drawn objects:
    /// those changed are noted as dirty and answer every dependency query
    /// until the next rebuild (re-tessellating a recently edited object more
    /// than needed, never fewer). Dropping the index on each edit made the
    /// next layer or style change rebuild it, 600 ms on 500k objects.
    /// Anything that can move the block graph or a wipeout host (a block
    /// member, a reference, a wipeout) still drops it.
    pub(crate) fn note_dependency_changes(&self, changes: &[(Handle, ChangeKind)]) {
        let mut cache = self.caches.dependency_index_cache.borrow_mut();
        let Some(index) = cache.as_ref() else {
            return;
        };
        let document = &self.session.document;
        let layout_blocks = self.session.layout_block_handles();
        let mut dirty = Vec::new();
        for &(handle, kind) in changes {
            if matches!(kind, ChangeKind::Removed) {
                // Stale entries of a removed object only name a handle
                // that is gone.
                continue;
            }
            let Some(entity) = document.get_entity(handle) else {
                continue;
            };
            if matches!(kind, ChangeKind::Modified)
                && index.signatures.get(&handle).copied() == Some(self.entity_dependency_signature(entity))
            {
                continue;
            }
            let owner = entity.common().owner_handle;
            let top_level = owner.is_null() || layout_blocks.contains(&owner);
            let plain = !matches!(entity, EntityType::Wipeout(_))
                && render_graph::entity_block_uses(document, entity, 1.0).is_empty();
            if !(top_level && plain) {
                cache.take();
                drop(cache);
                self.caches.dependency_dirty.borrow_mut().clear();
                return;
            }
            dirty.push(handle);
        }
        self.caches.dependency_dirty.borrow_mut().extend(dirty);
    }

    /// `targets` with the objects edited since the index was built, which
    /// it may not list under their current names, as far as `reached` holds
    /// for them now.
    fn with_dirty_dependencies<'a>(
        &'a self,
        mut targets: DependencyTargets,
        mut reached: impl FnMut(&'a EntityType) -> bool,
    ) -> DependencyTargets {
        let dirty = self.caches.dependency_dirty.borrow();
        for &handle in dirty.iter() {
            if self.session.document.get_entity(handle).is_some_and(&mut reached) {
                targets.insert_own(handle);
            }
        }
        targets
    }

    /// doc(hidden) public only so `benches/dependency_index_rebuild.rs` can
    /// time the real production rebuild that follows an edit-dropped cache.
    #[doc(hidden)]
    pub fn dependency_index_rebuild_for_bench(&self) -> (usize, usize, usize) {
        let index = self.rebuild_dependency_index();
        (
            index.layers.len(),
            index.text_styles.len(),
            index.block_roots.values().map(|roots| roots.len()).sum(),
        )
    }

    /// The full dependency index and a REFEDIT tile must partition
    /// annotative content identically, including symbols in nested blocks.
    fn annotation_wire_dependency<'a>(
        &'a self,
        entity: &'a EntityType,
        block_member: bool,
        defines_complex: bool,
        complex_linetypes: &mut HashMap<&'a str, bool>,
    ) -> (AnnotationWires, bool) {
        // A complex linetype bakes the annotation scale into its wires, so
        // changing the scale has to re-tessellate it like annotative content.
        let mut is_complex = |name| {
            *complex_linetypes.entry(name).or_insert_with(|| {
                crate::catalog::linetypes::resolve_complex_lt(&self.session.document, name).is_some()
            })
        };
        let lt_name = view::render::linetype_name_for_viewport(&self.session.document, entity, None);
        let complex_linetype = is_complex(lt_name);
        // An MLINE draws its elements' linetypes, read off its style; a style
        // without elements draws two ByLayer lines.
        let complex_mline = defines_complex
            && match entity {
                EntityType::MLine(mline) => {
                    let layer = mline.common.layer.as_str();
                    match crate::entities::mline::resolved_mline_style(mline, &self.session.document)
                        .filter(|style| !style.elements.is_empty())
                    {
                        Some(style) => style.elements.iter().any(|element| {
                            is_complex(crate::entities::mline::element_linetype_name(
                                &self.session.document,
                                layer,
                                &element.linetype,
                                None,
                            ))
                        }),
                        None => is_complex(crate::entities::mline::element_linetype_name(
                            &self.session.document,
                            layer,
                            "ByLayer",
                            None,
                        )),
                    }
                }
                _ => false,
            };
        // A hatch has wires only while object snaps reach its strokes.
        let hatch = matches!(entity, EntityType::Hatch(_)) && !self.display_settings.display_options.hatch_osnap;
        let annotative = (!hatch && crate::scene::annotative::is_annotative(&self.session.document, entity))
            || matches!(entity, EntityType::Insert(insert)
                if crate::scene::annotative::block_is_annotative(&self.session.document, &insert.block_name));
        // A civil object rebuilt from its record sizes its markers and
        // labels by the current annotation scale (#5112).
        // So does an object whose attached graphics follow the scale (#6054).
        let civil = self.scale_reaches_plain_object(entity);
        let scale = if complex_mline || annotative || civil {
            AnnotationWires::Whole
        } else if !complex_linetype {
            AnnotationWires::None
        } else if block_member && cache::block_cache::linetype_follows_path(entity) {
            // Only the walks need to be drawn again at the view's scale.
            AnnotationWires::WalksOnly
        } else {
            AnnotationWires::Whole
        };
        (scale, complex_linetype)
    }

    /// Resolve just the roots in the assembled Model tile. The faded XREFs
    /// already belong to the overlay, so their definitions (usually almost
    /// the entire drawing) need neither a walk nor a new dependency index.
    pub(super) fn refedit_overlay_roots(&self, roots: HashSet<Handle>) -> HashSet<Handle> {
        let doc = &self.session.document;
        let defines_complex = crate::catalog::linetypes::defines_complex_lt(doc);
        let mut complex = HashMap::default();
        let locked = |layer: &str| doc.layers.get(layer).is_some_and(|layer| layer.is_locked());
        let mut plain_blocks = HashSet::default();
        let mut seen = HashSet::default();
        let mut pending = Vec::new();
        let mut overlay = HashSet::default();
        'root: for root in roots {
            pending.clear();
            seen.clear();
            pending.push(root);
            while let Some(handle) = pending.pop() {
                let Some(entity) = doc.get_entity(handle) else { continue };
                if locked(&entity.common().layer)
                    || matches!(entity, EntityType::Insert(i) if i.attributes.iter().any(|a| locked(&a.common.layer)))
                    || self.annotation_wire_dependency(entity, handle != root, defines_complex, &mut complex).0
                        == AnnotationWires::Whole
                {
                    overlay.insert(root);
                    continue 'root;
                }
                for usage in render_graph::entity_block_uses(doc, entity, 1.0) {
                    let Some(record) = doc.block_records.get(&usage.insert.block_name) else { continue };
                    if record.flags.is_xref || record.flags.is_xref_overlay {
                        overlay.insert(root);
                        continue 'root;
                    }
                    if !plain_blocks.contains(&record.handle) && seen.insert(record.handle) {
                        pending.extend(record.entity_handles.iter().copied());
                    }
                }
            }
            // A complete walk also proves every visited definition plain.
            // A partial walk, including one through a cycle, proves no such thing.
            plain_blocks.extend(seen.drain());
        }
        overlay
    }

    pub(super) fn rebuild_dependency_index(&self) -> SceneDependencyIndex {
        self.caches.dependency_dirty.borrow_mut().clear();
        let document = &self.session.document;
        let names = RecordNames::read(document);
        // The block editor draws the objects of the block it has open by
        // themselves, as a layout draws its own. They are drawn through the
        // references to that block as well, which keep its definition.
        let edited_block = self.block_edit.block_edit_block;
        let (roots, block_uses_of) = block_root_users(document, &names, edited_block);

        let mut index = SceneDependencyIndex::default();
        index.signatures.reserve(document.entity_count());
        let mut normalized_layers: HashMap<&str, String> = HashMap::default();
        let mut complex_linetypes: HashMap<&str, bool> = HashMap::default();
        let defines_complex = crate::catalog::linetypes::defines_complex_lt(document);
        for entity in document.entities() {
            let common = entity.common();
            let owner = names.owner(entity);
            let inside_block = !owner.is_null() && !names.layout_blocks.contains(&owner);
            let render_handles = if inside_block {
                let block_roots = names.blocks.get(&owner).and_then(|name| roots.get(name));
                if edited_block == Some(owner) {
                    RenderHandles::EditedBlock(common.handle, block_roots)
                } else {
                    RenderHandles::Block(block_roots)
                }
            } else {
                RenderHandles::SelfOnly(common.handle)
            };
            if matches!(entity, EntityType::Wipeout(_)) {
                match &render_handles {
                    RenderHandles::SelfOnly(handle) => {
                        index.wipeout_hosts.insert(*handle);
                    }
                    RenderHandles::Block(Some(roots)) => {
                        index.wipeout_hosts.extend(roots.iter().copied());
                    }
                    RenderHandles::Block(None) => {}
                    RenderHandles::EditedBlock(handle, roots) => {
                        index.wipeout_hosts.insert(*handle);
                        index
                            .wipeout_hosts
                            .extend(roots.iter().flat_map(|roots| roots.iter().copied()));
                    }
                }
            }
            let block_uses = block_uses_of
                .get(&common.handle)
                .map(|uses| uses.as_slice())
                .unwrap_or(&[]);
            // Layers repeat across the document; memoize the uppercased key
            // instead of allocating it once per entity.
            let normalized_layer = normalized_layers
                .entry(common.layer.as_str())
                .or_insert_with(|| normalize_name(&common.layer));
            index.signatures.insert(
                common.handle,
                self.entity_dependency_signature_with(entity, block_uses, normalized_layer),
            );
            if matches!(entity, EntityType::Point(_)) {
                render_handles.extend_into(&mut index.points, common.handle);
            }
            if matches!(
                entity,
                EntityType::Text(_)
                    | EntityType::MText(_)
                    | EntityType::AttributeDefinition(_)
                    | EntityType::AttributeEntity(_)
                    | EntityType::Dimension(_)
                    | EntityType::Leader(_)
                    | EntityType::Tolerance(_)
                    | EntityType::MultiLeader(_)
                    | EntityType::Table(_)
                    | EntityType::Shape(_)
            ) || matches!(entity, EntityType::Insert(insert) if !insert.attributes.is_empty())
            {
                render_handles.extend_into(&mut index.text_geometry, common.handle);
            }
            let (scale, complex_linetype) = self.annotation_wire_dependency(
                entity,
                matches!(render_handles, RenderHandles::Block(_)),
                defines_complex,
                &mut complex_linetypes,
            );
            if scale != AnnotationWires::None || matches!(entity, EntityType::Hatch(_)) {
                render_handles.extend_into(&mut index.annotation_geometry, common.handle);
            }
            if scale != AnnotationWires::None {
                render_handles.extend_into(&mut index.annotation_wires, common.handle);
                // What a multileader draws through a block is not indexed by
                // the block's members, so one with a block may hold a walk.
                let annotation_only = !complex_linetype
                    && match entity {
                        EntityType::Text(_)
                        | EntityType::MText(_)
                        | EntityType::AttributeDefinition(_)
                        | EntityType::AttributeEntity(_)
                        | EntityType::Insert(_)
                        | EntityType::Dimension(_)
                        | EntityType::Leader(_)
                        | EntityType::Tolerance(_) => true,
                        EntityType::MultiLeader(leader) => leader.context.block_content_handle.is_none(),
                        _ => false,
                    };
                if !annotation_only {
                    render_handles.extend_into(&mut index.linetype_wires, common.handle);
                }
                if scale == AnnotationWires::Whole {
                    render_handles.extend_into(&mut index.annotation_whole_wires, common.handle);
                }
            }
            NameUser { document, names: &names, entity, handles: render_handles }
                .index_names(&mut index);
        }
        index.block_roots = roots;
        index
    }

    /// What a viewport freezing `frozen` hides of the shared base set: the
    /// objects on its frozen layers (and frozen objects), and among them the
    /// references whose blocks hold members on those layers, which the view
    /// draws filtered from its own set. `None` while there is no dependency
    /// index to say (it is not rebuilt for this).
    ///
    /// `restyled` are layers the viewport overrides (colour, linetype, ...):
    /// everything they reach is hidden from the base too, and redrawn from
    /// the view's own set with its overrides.
    pub(crate) fn frozen_view_hidden(
        &self,
        frozen: &HashSet<Handle>,
        restyled: &[Handle],
    ) -> Option<(HiddenHandles, HiddenHandles, u64)> {
        let index = self.caches.dependency_index_cache.borrow().clone()?;
        let restyled_sig = restyled
            .iter()
            .fold(0u64, |sig, handle| sig ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let sig = (Self::frozen_layers_sig(frozen) ^ restyled_sig.rotate_left(31)) | 1;
        {
            let cache = self.caches.frozen_view_hidden.borrow();
            if let Some((of, hidden, changed)) = cache.get(&sig) {
                if of.ptr_eq(&Arc::downgrade(&index)) {
                    return Some((Arc::clone(hidden), Arc::clone(changed), sig));
                }
            }
        }
        let document = &self.session.document;
        let mut hidden: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
        let mut changed: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
        for &handle in frozen {
            match document.layers.iter().find(|layer| layer.handle == handle) {
                Some(layer) => {
                    if let Some(target) = index.layers.get(&normalize_name(&layer.name)) {
                        hidden.extend(target.renders());
                        changed.extend(target.block_users.iter().copied());
                    }
                }
                None => {
                    hidden.insert(handle);
                }
            }
        }
        for &handle in restyled {
            if let Some(layer) = document.layers.iter().find(|layer| layer.handle == handle) {
                if let Some(target) = index.layers.get(&normalize_name(&layer.name)) {
                    hidden.extend(target.renders());
                    changed.extend(target.renders());
                }
            }
        }
        let (hidden, changed) = (Arc::new(hidden), Arc::new(changed));
        let mut cache = self.caches.frozen_view_hidden.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(sig, (Arc::downgrade(&index), Arc::clone(&hidden), Arc::clone(&changed)));
        Some((hidden, changed, sig))
    }

    /// A name nothing in the drawing carries (a layer or linetype just made)
    /// is answered without the index: building it for every new layer cost an
    /// import of 65,000 objects 80 ms each time.
    pub(super) fn dependency_targets(&self, kind: DependencyKind, names: &[String]) -> DependencyTargets {
        let document = &self.session.document;
        let wanted: HashSet<String> = names.iter().map(|name| normalize_name(name)).collect();
        let mut known: HashMap<&str, bool> = HashMap::default();
        let carried = document.entities().any(|entity| kind.may_name(entity, &wanted, &mut known));
        let cached = self.caches.dependency_index_cache.borrow().clone();
        let index = match cached {
            Some(index) => index,
            None if !carried => return DependencyTargets::default(),
            None => {
                let index = Arc::new(self.rebuild_dependency_index());
                *self.caches.dependency_index_cache.borrow_mut() = Some(Arc::clone(&index));
                index
            }
        };
        let map = match kind {
            DependencyKind::Layer => &index.layers,
            DependencyKind::Linetype => &index.linetypes,
            DependencyKind::TextStyle => &index.text_styles,
            DependencyKind::DimStyle => &index.dim_styles,
        };
        let mut combined = DependencyTargets::default();
        for name in &wanted {
            let Some(target) = map.get(name) else {
                continue;
            };
            combined.extend_from(target);
        }
        drop(index);
        if !carried {
            return combined;
        }
        // What an object places can carry the name as well.
        self.with_dirty_dependencies(combined, |entity| {
            kind.may_name(entity, &wanted, &mut known)
                || !render_graph::entity_block_uses(document, entity, 1.0).is_empty()
        })
    }

    pub(super) fn invalidate_dependency_targets(&mut self, targets: DependencyTargets) {
        if !targets.has_renders() {
            return;
        }
        // Rebuild only the definitions holding a changed member (and their
        // ancestors), as a lock change does. Moving the block epoch rebuilt
        // all of them — 5,600 definitions, ~200 ms per viewport — for a
        // colour change on one layer.
        self.mark_layer_block_dependencies_dirty(&targets);
        let sources: Vec<Handle> = targets.sources().collect();
        self.recolor_meshes_for_handles(&sources);
        let changes: Vec<(Handle, ChangeKind)> = targets
            .renders()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.bump_entities_restyled(&changes);
    }

    /// Off/freeze toggle on `names`, nothing else changed. Visibility gates an
    /// entity before it is tessellated, so entities carrying these layers keep
    /// their tessellation memo and only leave or re-enter the resident set;
    /// block users re-expand, since their definitions bake the children's
    /// visibility. Nothing is recoloured.
    pub fn invalidate_layer_visibility(&mut self, names: &[String]) {
        // Turning a layer off or freezing it removes its entities from the
        // interactive scene as well as from rendering. Drop any entities that
        // were already selected before the visibility change, otherwise a
        // subsequent MOVE/ERASE/etc. could still modify invisible geometry.
        let block = self.interaction_block_handle();
        let frozen: Option<HashSet<Handle>> = self
            .interaction_viewport_frozen_layers()
            .map(|layers| layers.iter().copied().collect());
        let annotation_scale_handle = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();

        let visible_selection: Vec<Handle> = self
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| {
                self.session.document.get_entity(*handle).is_some_and(|entity| {
                    self.resident_entity_visible(
                        entity,
                        block,
                        frozen.as_ref(),
                        annotation_scale_handle,
                        all_visible,
                    ) && !self.on_layer_turned_off(entity)
                })
            })
            .collect();
        self.replace_selection_exact(&visible_selection);

        let targets = self.dependency_targets(DependencyKind::Layer, names);
        if !targets.has_renders() {
            return;
        }
        let previous_block = self.epochs.block_epoch;
        self.mark_layer_block_dependencies_dirty(&targets);
        // The visibility baked into wires changed, but which definitions
        // contain annotative objects and which reference them did not.
        let block_epoch = self.epochs.block_epoch;
        for (epoch, _) in self
            .memos
            .blocks_hold_annotative
            .get_mut()
            .iter_mut()
            .chain(self.memos.scale_reaching_blocks.get_mut().iter_mut())
        {
            if *epoch == previous_block {
                *epoch = block_epoch;
            }
        }
        if let Some((epoch, _)) = self.memos.solids_follow_scale.get_mut() {
            if *epoch == previous_block {
                *epoch = block_epoch;
            }
        }
        // A visibility edit has no changed geometry, object dependencies or
        // raster settings. Keep direct runs for a later LAYON and invalidate
        // only the runs that baked the changed layer into a block placement.
        {
            let mut culled = self.tessellation.tess_memo.borrow_mut();
            let mut resident = self.tessellation.resident_tess_memo.borrow_mut();
            for handle in &targets.block_users {
                culled.remove(handle);
                resident.remove(handle);
            }
            drop(resident);
            self.forget_parked_memo_runs(&targets.block_users);
        }
        let previous = self.epochs.geometry_epoch;
        let wires_only = self.layer_changes_only_wires(&targets);
        let hide_pick_replacements = names.iter().all(|name| {
            self.session.document.layers.get(name)
                .is_some_and(|layer| layer.flags.off || layer.flags.frozen)
        }).then(|| targets.block_users.iter().copied().collect());
        let changes = targets
            .renders()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.publish_visibility_delta(changes, hide_pick_replacements);
        if wires_only {
            self.keep_unchanged_placements(previous);
        }
    }

    /// A point in a dimension picture can share its drawing root with thousands
    /// of unrelated fills. Check the changed members and the pictures they can
    /// place, including currently hidden members that could reappear on LAYON.
    pub(super) fn layer_changes_only_wires(&self, targets: &DependencyTargets) -> bool {
        if targets.block_users.is_empty()
            || (targets.own.is_empty() && targets.source_only.is_empty())
            || self.caches.dependency_index_cache.borrow().is_none()
            || self.block_edit.block_edit_block.is_some()
            // A mask a plugin shows with a line goes with the line's layer.
            || self.session.visibility.attached_graphics.masked().next().is_some()
        {
            return false;
        }
        let doc = &self.session.document;
        let mut visited = HashSet::default();
        let mut pending = Vec::new();
        // Bound the extra work for a layer holding an entire external drawing.
        let mut remaining = 32_768usize;
        let mut sources = targets.sources();
        loop {
            let nested = !pending.is_empty();
            let Some(handle) = pending.pop().or_else(|| sources.next()) else {
                return true;
            };
            let name = match doc.get_entity(handle) {
                Some(EntityType::Insert(insert)) => insert.block_name.as_str(),
                Some(EntityType::Dimension(dim)) => dim.base().block_name.trim(),
                Some(
                    EntityType::Point(_)
                    | EntityType::Line(_)
                    | EntityType::Arc(_)
                    | EntityType::Circle(_)
                    | EntityType::Ellipse(_)
                    | EntityType::LwPolyline(_)
                    | EntityType::Text(_)
                    | EntityType::MText(_)
                    | EntityType::AttributeDefinition(_)
                    | EntityType::AttributeEntity(_),
                ) => continue,
                // A dimension's 2D SOLID arrowhead is expanded as block wires.
                // Direct SOLIDs have a separate fill model.
                Some(EntityType::Solid(_)) if nested => continue,
                _ => return false,
            };
            let Some(record) = render_graph::block_record_by_name(doc, name) else {
                continue;
            };
            if visited.insert(record.name.as_str()) {
                let Some(left) = remaining.checked_sub(record.entity_handles.len()) else {
                    return false;
                };
                remaining = left;
                pending.extend(record.entity_handles.iter().copied());
            }
        }
    }

    fn keep_unchanged_placements(&mut self, previous: u64) {
        self.keep_unchanged_2d_placements(previous);
        let caches = &mut self.caches;
        for (epoch, _) in caches
            .mesh_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_mesh_cache.get_mut().values_mut())
        {
            if *epoch == previous {
                *epoch = self.epochs.geometry_epoch;
            }
        }
    }

    pub(super) fn keep_unchanged_2d_placements(&mut self, previous: u64) {
        let caches = &mut self.caches;
        // Only advance current entries. Keep the viewport, walk, scale and
        // selection keys intact so their usual checks still apply.
        let hatches = caches
            .hatch_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_hatch_cache.get_mut().values_mut())
            .map(|entry| &mut entry.0);
        let masks = caches
            .wipeout_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_wipeout_cache.get_mut().values_mut())
            .map(|entry| &mut entry.0);
        // A wire or solid can share an INSERT with a raster. Keep the image
        // lists that the viewport's detail crops refer to.
        let images = caches
            .image_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_image_cache.get_mut().values_mut())
            .map(|entry| &mut entry.0);
        for epoch in hatches.chain(masks).chain(images) {
            if *epoch == previous {
                *epoch = self.epochs.geometry_epoch;
            }
        }
    }

    /// A viewport mask gets its own render/pick key. Advance visibility caches
    /// while leaving other keys' geometry, dependencies and wire sets intact.
    pub fn invalidate_view_visibility(&mut self) {
        self.bump_constraints_epoch();
        self.publish_visibility_delta(Vec::new(), None);
    }

    pub fn set_active_layer_walk(&mut self, visible: Option<HashSet<Handle>>) {
        let space = self.interaction_space_base_key();
        let walks = &self.session.visibility.layer_walk.visible;
        if walks.get(&space) == visible.as_ref() && walks.len() == usize::from(visible.is_some()) {
            return;
        }
        self.session.clear_other_space_layer_walks(space);
        self.session.set_space_layer_walk(space, visible);
        self.refresh_model_shown();
        self.layer_walk_changed();
    }

    /// The walk is another one now. The lists made for earlier walks go, or
    /// stepping through the layers would keep one for each; those without a
    /// walk stay for when it ends.
    fn layer_walk_changed(&mut self) {
        let caches = &mut self.caches;
        caches.hatch_cache.get_mut().retain(|key, _| key.2 == 0);
        caches
            .wipeout_cache
            .get_mut()
            .retain(|(key, _), _| key.2 == 0);
        caches.mesh_cache.get_mut().retain(|key, _| key.2 == 0);
        caches.image_cache.get_mut().retain(|key, _| key.1 == 0);
        self.memos.hatch_hosts.get_mut().retain(|key, _| key.2 == 0);
        self.invalidate_view_visibility();
    }

    pub fn clear_layer_walk(&mut self) {
        if self.session.layer_walk_active() {
            self.session.clear_all_layer_walks();
            self.refresh_model_shown();
            self.layer_walk_changed();
        }
    }

    /// Works out again what the Model tab shows while plugins hide layers there
    /// (API v121): after their list, a layer walk or the layer table changed.
    pub fn refresh_model_shown(&mut self) {
        let hidden = Arc::clone(self.session.visibility.model_hidden.layers());
        let layers = &self.session.document.layers;
        let shown = (!hidden.is_empty() && layers.iter().any(|layer| hidden.has(&layer.name))).then(|| {
            let walk = self.session.space_layer_walk(self.model_space_block_handle().value());
            layers
                .iter()
                .filter(|layer| !hidden.has(&layer.name))
                .map(|layer| layer.handle)
                .filter(|layer| walk.is_none_or(|walk| walk.contains(layer)))
                .collect::<HashSet<Handle>>()
        });
        if shown == self.session.visibility.model_shown {
            return;
        }
        self.session.visibility.model_shown = shown;
        self.layer_walk_changed();
        // Without names it only lets go of selected objects that are not shown
        // any more, which the next command would change unseen.
        self.invalidate_layer_visibility(&[]);
    }

    pub(super) fn publish_visibility_delta(
        &mut self,
        changes: Vec<(Handle, ChangeKind)>,
        hide_pick_replacements: Option<Vec<Handle>>,
    ) {
        let previous = self.epochs.geometry_epoch;
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        // These indexes describe ownership and order, which do not change with
        // visibility. Restamp only a cache that was current before this edit.
        for cached_epoch in [
            self.caches.sort_cache.get_mut().as_mut().map(|entry| &mut entry.0),
            self.caches.block_members_cache.get_mut().as_mut().map(|entry| &mut entry.0),
            self.caches.entity_block_map_cache.get_mut().as_mut().map(|entry| &mut entry.0),
            self.caches.unindexable_cache.get_mut().as_mut().map(|entry| &mut entry.0),
        ].into_iter().flatten() {
            if *cached_epoch == previous {
                *cached_epoch = epoch;
            }
        }
        for cache in self.caches.paper_viewport_cache.get_mut().values_mut() {
            if cache.epoch == previous {
                cache.epoch = epoch;
            }
        }
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        self.push_geometry_delta(epoch, changes, false);
        if let Some(delta) = self.tessellation.geometry_deltas.get_mut().back_mut() {
            delta.visibility_only = true;
            delta.hide_pick_replacements = hide_pick_replacements;
        }
    }

    fn mark_layer_block_dependencies_dirty(&mut self, targets: &DependencyTargets) {
        if targets.touches_block_definition {
            let layout_blocks: HashSet<Handle> = self.session.document.objects.values()
                .filter_map(|object| match object {
                    ObjectType::Layout(layout) => Some(layout.block_record),
                    _ => None,
                })
                .collect();
            let records: HashMap<Handle, &document::tables::BlockRecord> = self.session
                .document
                .block_records
                .iter()
                .filter(|record| {
                    !layout_blocks.contains(&record.handle)
                        && !block_service::is_layout_record(&self.session.document, record)
                })
                .map(|record| (record.handle, record))
                .collect();
            let mut touched = HashSet::default();
            let mut ownerless = HashSet::default();
            for handle in targets.sources() {
                let Some(entity) = self.session.document.get_entity(handle) else {
                    continue;
                };
                let owner = entity.common().owner_handle;
                if let Some(record) = records.get(&owner) {
                    touched.insert(record.name.clone());
                } else if owner.is_null() && !targets.renders_contain(&handle) {
                    ownerless.insert(handle);
                }
            }
            if !ownerless.is_empty() {
                // Imported entities may be listed by a definition even when
                // their owner handle is absent, as in the dependency index.
                for record in records.values() {
                    if record.entity_handles.iter().any(|handle| ownerless.contains(handle)) {
                        touched.insert(record.name.clone());
                    }
                }
            }
            self.mark_block_definitions_dirty(touched);
        }
    }

    /// Lock and Fade changes appearance and editability. Rebuild just the
    /// definitions that contain a changed layer and restyle their references.
    pub fn invalidate_layer_locking(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::Layer, names);
        if !targets.has_renders() {
            return;
        }
        self.mark_layer_block_dependencies_dirty(&targets);
        let sources: Vec<_> = targets.sources().collect();
        self.recolor_meshes_for_handles(&sources);
        let changes: Vec<_> = targets.renders()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.bump_entities_restyled(&changes);
    }

    pub fn invalidate_layer_dependencies(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::Layer, names);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_linetype_dependencies(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        let wanted: HashSet<String> = names.iter().map(|name| normalize_name(name)).collect();
        let wanted_handles: HashSet<Handle> = self
            .session.document
            .line_types
            .iter()
            .filter(|lt| wanted.contains(&normalize_name(&lt.name)))
            .map(|lt| lt.handle)
            .collect();
        let affected_layers: Vec<String> = self
            .session.document
            .layers
            .iter()
            .filter(|layer| {
                wanted.contains(&normalize_name(&layer.line_type))
                    || (!wanted_handles.is_empty()
                        && self
                            .session.document
                            .layer_viewport_overrides(
                                layer.handle,
                                document::objects::KnownXRecordKind::LayerViewportLinetypeOverride,
                            )
                            .into_iter()
                            .any(|(_, value)| {
                                value
                                    .as_handle()
                                    .is_some_and(|handle| wanted_handles.contains(&handle))
                            }))
            })
            .map(|layer| layer.name.clone())
            .collect();
        let mut targets = self.dependency_targets(DependencyKind::Linetype, names);
        if !affected_layers.is_empty() {
            let layer_targets = self.dependency_targets(DependencyKind::Layer, &affected_layers);
            targets.extend_from(&layer_targets);
        }
        if targets.is_empty() {
            return;
        }
        self.invalidate_dependency_targets(targets);
        self.invalidate_dependency_index();
    }

    pub fn invalidate_text_style_dependencies(&mut self, name: &str) {
        self.invalidate_text_style_dependencies_many(&[name.to_string()]);
    }

    pub fn invalidate_text_style_dependencies_many(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::TextStyle, names);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_dim_style_dependencies(&mut self, name: &str) {
        self.invalidate_dim_style_dependencies_many(&[name.to_string()]);
    }

    pub fn invalidate_dim_style_dependencies_many(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::DimStyle, names);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_object_style_dependencies(&mut self, handles: &[Handle]) {
        if self.caches.dependency_index_cache.borrow().is_none() {
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        let mut combined = DependencyTargets::default();
        if let Some(index) = self.caches.dependency_index_cache.borrow().as_ref() {
            for handle in handles {
                let Some(target) = index.object_styles.get(handle) else {
                    continue;
                };
                combined.extend_from(target);
            }
        }
        let combined = self.with_dirty_dependencies(combined, |_| true);
        self.invalidate_dependency_targets(combined);
    }

    fn invalidate_dependency_category(
        &mut self,
        select: impl FnOnce(&SceneDependencyIndex) -> &DependencyTargets,
    ) {
        if self.caches.dependency_index_cache.borrow().is_none() {
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        let targets = self
            .caches.dependency_index_cache
            .borrow()
            .as_deref()
            .map(select)
            .cloned()
            .unwrap_or_default();
        let targets = self.with_dirty_dependencies(targets, |_| true);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_point_dependencies(&mut self) {
        self.invalidate_dependency_category(|index| &index.points);
    }

    pub fn invalidate_text_geometry_dependencies(&mut self) {
        self.invalidate_dependency_category(|index| &index.text_geometry);
    }

    pub fn invalidate_annotation_dependencies(&mut self) {
        self.invalidate_dependency_category(|index| &index.annotation_geometry);
    }

    pub fn invalidate_dependency_index(&self) {
        self.caches.dependency_index_cache.borrow_mut().take();
        self.caches.dependency_dirty.borrow_mut().clear();
        self.invalidate_association_hints();
    }

    /// What an added, erased or replaced object can change besides the
    /// dependency index: the associations known to exist.
    pub(crate) fn invalidate_association_hints(&self) {
        // Objects (and so DIMASSOC associations) may have appeared or gone;
        // the direction that matters is undo/redo and plugin edits that
        // bypass `store_dimension_association_full`.
        self.content_hints.has_dimension_associations.set(None);
        // Entity additions, erasures, in-place restores (undo/redo replays
        // entity images) and plugin edits can add, drop or re-point a centre
        // association without naming a line as modified.
        self.memos.associative_centerline_source_cache.borrow_mut().take();
        self.caches.associative_centermark_source_cache.borrow_mut().take();
    }

    /// Reuse an up-to-date index or catch it up from the journal.
    /// Callers doing a single lookup can decline a full rebuild.
    pub(super) fn cached_entity_index(&self) -> Option<std::cell::Ref<'_, EntityIndex>> {
        let scale = f64::from(self.display_settings.annotation_scale);
        if let Some(index) = self.current_entity_index() {
            return Some(index);
        }

        // Incremental path: if the cache is only a few edits behind, patch just
        // the changed handles into the existing quadtree (which supports
        // insert/remove/update, out-of-root items falling into overflow) instead
        // of re-walking every entity. Resolve each change against the document
        // first, then apply under one borrow.
        enum IdxOp {
            Remove(Handle),
            SetBounded(Handle, [f64; 4]),
            SetUnbounded(Handle),
        }
        let cached_epoch = self.caches.entity_index_cache.borrow().as_ref().map(|c| c.0);
        if let Some(ce) = cached_epoch {
            if let Some(deltas) = self.replay_spatial_changes_since(ce) {
                let mut extras = Vec::new();
                let mut ops: Vec<IdxOp> = Vec::with_capacity(deltas.len());
                for (h, kind) in &deltas {
                    match kind {
                        ChangeKind::Record => {}
                        ChangeKind::Removed => ops.push(IdxOp::Remove(*h)),
                        ChangeKind::Added | ChangeKind::Modified => {
                            match self.session.document.get_entity(*h) {
                                None => ops.push(IdxOp::Remove(*h)),
                                Some(e) if is_unindexable_entity(e) => ops.push(IdxOp::Remove(*h)),
                                Some(e) => match indexed_aabb(
                                    &self.session.document,
                                    &self.session.visibility.attached_graphics,
                                    scale,
                                    e,
                                ) {
                                    Some(ab) => {
                                        if dimension_assoc::source_outside_bounds(e) {
                                            extras.push(*h);
                                        }
                                        ops.push(IdxOp::SetBounded(*h, ab));
                                    }
                                    None => ops.push(IdxOp::SetUnbounded(*h)),
                                },
                            }
                        }
                    }
                }
                let mut cache = self.caches.entity_index_cache.borrow_mut();
                if let Some((epoch, idx)) = cache.as_mut() {
                    // replay_since coalesces to one entry per handle, so each
                    // touched handle appears in exactly one op: sweep the
                    // unbounded list once for the whole batch instead of one
                    // retain per op (O(ops x handles) on point-heavy drawings).
                    let mut touched: HashSet<Handle> = HashSet::default();
                    let mut unbounded_pushes: Vec<Handle> = Vec::new();
                    for op in &ops {
                        match *op {
                            IdxOp::Remove(h) => {
                                idx.tree.remove(h);
                                touched.insert(h);
                            }
                            IdxOp::SetBounded(h, ab) => {
                                idx.tree.update(h, ab);
                                touched.insert(h);
                            }
                            IdxOp::SetUnbounded(h) => {
                                idx.tree.remove(h);
                                touched.insert(h);
                                unbounded_pushes.push(h);
                            }
                        }
                    }
                    idx.unbounded_handles.retain(|x| !touched.contains(x));
                    idx.unbounded_handles.extend(unbounded_pushes);
                    idx.dimension_extras.retain(|h| !touched.contains(h));
                    idx.dimension_extras.extend(extras);
                    *epoch = self.epochs.geometry_epoch;
                    drop(cache);
                    return self.current_entity_index();
                }
            }
        }
        None
    }

    /// The cached index when it was built for the current geometry.
    fn current_entity_index(&self) -> Option<std::cell::Ref<'_, EntityIndex>> {
        std::cell::Ref::filter_map(self.caches.entity_index_cache.borrow(), |c| {
            c.as_ref()
                .filter(|(epoch, _)| *epoch == self.epochs.geometry_epoch)
                .map(|(_, index)| index)
        })
        .ok()
    }

    /// Spatial index + always-emit list for top-level entities. Lazily
    /// rebuilt on `geometry_epoch` change.
    ///
    /// `tree` holds entities whose `bounding_box()` is finite and
    /// non-degenerate. `unbounded_handles` holds entities whose bbox
    /// is degenerate or non-finite — the legacy `entity_aabb` treated
    /// those as `UNBOUNDED_AABB` (never culled), so the wire path must
    /// always emit them regardless of view. Inserts/Viewports/Blocks
    /// /BlockEnds are filtered out at build time and re-added by the
    /// wire path via a separate scan (their WCS bbox depends on
    /// transforms handled elsewhere).
    pub fn entity_index(&self) -> std::cell::Ref<'_, EntityIndex> {
        // The second pass reads what the first one stored.
        loop {
            if let Some(index) = self.cached_entity_index() {
                return index;
            }
            self.rebuild_entity_index();
        }
    }

    fn rebuild_entity_index(&self) {
        let scale = f64::from(self.display_settings.annotation_scale);
        let perf = crate::perf::enabled();
        let t_aabbs_start = perf.then(iced::time::Instant::now);
        let mut items: Vec<(Handle, [f64; 4])> = Vec::new();
        let mut unbounded: Vec<Handle> = Vec::new();
        let mut dimension_extras = Vec::new();
        let mut union: Option<[f64; 4]> = None;
        // Measured side by side: one serial pass over half a million objects
        // was most of the index build at open.
        let measured: Vec<(Handle, Option<[f64; 4]>)> = {
            use crate::par::prelude::*;
            let entities: Vec<&EntityType> = self
                .session
                .document
                .entities()
                .filter(|e| !is_unindexable_entity(e))
                .inspect(|e| {
                    if dimension_assoc::source_outside_bounds(e) {
                        dimension_extras.push(e.common().handle);
                    }
                })
                .collect();
            let session = &self.session;
            let document = &session.document;
            let attached = &session.visibility.attached_graphics;
            entities
                .par_iter()
                .map(|e| (e.common().handle, indexed_aabb(document, attached, scale, e)))
                .collect()
        };
        for (handle, aabb) in measured {
            match aabb {
                Some(ab) => {
                    union = Some(match union {
                        None => ab,
                        Some(u) => [
                            u[0].min(ab[0]),
                            u[1].min(ab[1]),
                            u[2].max(ab[2]),
                            u[3].max(ab[3]),
                        ],
                    });
                    items.push((handle, ab));
                }
                None => unbounded.push(handle),
            }
        }
        let aabbs_ms = crate::perf::elapsed_ms(t_aabbs_start);
        let root = match union {
            Some(u) => {
                let w = (u[2] - u[0]).max(1.0);
                let h = (u[3] - u[1]).max(1.0);
                let mx = w * 0.01;
                let my = h * 0.01;
                [u[0] - mx, u[1] - my, u[2] + mx, u[3] + my]
            }
            None => [-1.0, -1.0, 1.0, 1.0],
        };
        let t_tree_start = perf.then(iced::time::Instant::now);
        let tree = pick::quadtree::QuadTree::from_items(root, items);
        let tree_ms = crate::perf::elapsed_ms(t_tree_start);

        if perf {
            crate::perf_record!(
                "[perf] entity_index-rebuild aabbs={:.1}ms tree={:.1}ms entities={} root={:?}",
                aabbs_ms,
                tree_ms,
                tree.len(),
                root,
            );
        }

        *self.caches.entity_index_cache.borrow_mut() = Some((
            self.epochs.geometry_epoch,
            EntityIndex {
                tree,
                unbounded_handles: unbounded,
                dimension_extras,
            },
        ));
    }
}
