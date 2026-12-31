//! Shared render-scene traversal.
//!
//! The drawing database stays authoritative. This layer only resolves the
//! hierarchy and per-instance context needed by render backends: space roots,
//! nested block references, transforms, arrays, visibility, style inheritance,
//! draw order, and clip boundaries. Leaf entities remain responsible for
//! producing their normal wire, hatch, image, wipeout, or mesh model.

use super::cache::block_cache::refedit;
use document::entities::Insert;
use document::types::{Color, Transform, Vector3};
use document::{Document, EntityType, Handle};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::scene::view::render::{
    has_resolved_book_color, has_resolved_book_color_common, is_effective_layer_zero,
    layer_render_style_viewport, render_style_for_block_sub_viewport,
    render_style_for_common_viewport, render_style_for_viewport, InheritStyle,
};
use crate::scene::BlockScalePolicy;
pub use crate::entities::block_ref::{block_contains_kind, block_record_by_name, block_use, entity_owned_block_uses, layer_aci};
pub use crate::entities::block_ref::{
    array_offsets, block_base_point, block_contains_hatch, entity_render_block_uses,
    insert_instance_transform, insert_matrix, insert_transform, insert_transform_with_base,
    insert_transform_with_policy, transform_matrix, BlockRole, BlockUse,
};
pub use crate::entities::dimension::{clear_dim_picture_placement, dimension_picture_placement};
pub use ocs_session::copy_fixups::dim_picture_placement;

pub type ResolvedStyle = ([f32; 4], f32, [f32; 8], f32, u8);

/// A block record used as a render root. Model space, paper space, and an
/// ordinary definition opened for editing share the same ownership mechanism;
/// only their runtime role differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockRoot {
    pub record: Handle,
    pub role: BlockRootRole,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockRootRole {
    ModelSpace,
    PaperSpace,
    DefinitionEdit,
}

/// Semantic root of one render traversal. A viewport is a projection edge from
/// its paper-space owner to model-space content, not another storage container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneRoot {
    Block(BlockRoot),
    Viewport {
        paper_block: Handle,
        viewport: Handle,
        model_block: Handle,
    },
}

impl SceneRoot {
    pub fn content_block(self) -> Handle {
        match self {
            Self::Block(root) => root.record,
            Self::Viewport { model_block, .. } => model_block,
        }
    }
}

/// Resolved style inheritance carried down a block reference chain.
#[derive(Clone, Copy, Debug)]
pub struct BlockStyle {
    pub insert: ResolvedStyle,
    pub layer0: InheritStyle,
    pub layer0_aci: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct InsertStyleSpec {
    own: BlockStyle,
    color_byblock: bool,
    color_bylayer: bool,
    transparency_byblock: bool,
    transparency_bylayer: bool,
    linetype_byblock: bool,
    linetype_bylayer: bool,
    lineweight_byblock: bool,
    lineweight_bylayer: bool,
    layer0: bool,
}

impl InsertStyleSpec {
    pub fn new(document: &Document, insert: &Insert, viewport: Option<Handle>) -> Self {
        let common = &insert.common;
        let has_book_color = has_resolved_book_color_common(document, common);
        let linetype = &common.linetype;
        let mut insert = render_style_for_common_viewport(document, common, viewport);
        (insert.1, insert.2) =
            crate::scene::view::render::insert_pattern_for_children(common, insert.1, insert.2);
        Self {
            own: BlockStyle {
                insert,
                layer0: layer_render_style_viewport(document, &common.layer, viewport),
                layer0_aci: layer_aci(document, &common.layer),
            },
            color_byblock: !has_book_color && common.color == Color::ByBlock,
            color_bylayer: !has_book_color && common.color == Color::ByLayer,
            transparency_byblock: common.transparency.is_by_block(),
            transparency_bylayer: common.transparency.is_by_layer(),
            linetype_byblock: linetype.eq_ignore_ascii_case("byblock"),
            linetype_bylayer: linetype.is_empty() || linetype.eq_ignore_ascii_case("bylayer"),
            lineweight_byblock: matches!(common.line_weight, document::types::LineWeight::ByBlock),
            lineweight_bylayer: matches!(common.line_weight, document::types::LineWeight::ByLayer),
            layer0: is_effective_layer_zero(&common.layer),
        }
    }

    /// Whether the reference takes its colour from the reference holding it
    /// (ByBlock, or ByLayer on layer 0).
    pub fn inherits_color(&self) -> bool {
        self.color_byblock || (self.layer0 && self.color_bylayer)
    }

    /// Whether the reference's layer-0 style is the one of the reference
    /// holding it (the reference itself is on layer 0).
    pub fn inherits_layer0(&self) -> bool {
        self.layer0
    }

    pub fn resolve(self, parent: BlockStyle) -> BlockStyle {
        let mut insert = self.own.insert;
        if self.color_byblock {
            insert.0[0] = parent.insert.0[0];
            insert.0[1] = parent.insert.0[1];
            insert.0[2] = parent.insert.0[2];
            insert.4 = parent.insert.4;
        } else if self.layer0 && self.color_bylayer {
            insert.0[0] = parent.layer0.color[0];
            insert.0[1] = parent.layer0.color[1];
            insert.0[2] = parent.layer0.color[2];
            insert.4 = parent.layer0_aci;
        }
        insert.0[3] = if self.transparency_byblock {
            parent.insert.0[3]
        } else if self.layer0 && self.transparency_bylayer {
            parent.layer0.color[3]
        } else {
            insert.0[3]
        };
        if self.linetype_byblock {
            insert.1 = parent.insert.1;
            insert.2 = parent.insert.2;
        } else if self.layer0 && self.linetype_bylayer {
            insert.1 = parent.layer0.pat_len;
            insert.2 = parent.layer0.pat;
        }
        if self.lineweight_byblock {
            insert.3 = parent.insert.3;
        } else if self.layer0 && self.lineweight_bylayer {
            insert.3 = parent.layer0.lw_px;
        }
        BlockStyle {
            insert,
            layer0: if self.layer0 {
                parent.layer0
            } else {
                self.own.layer0
            },
            layer0_aci: if self.layer0 {
                parent.layer0_aci
            } else {
                self.own.layer0_aci
            },
        }
    }
}

impl BlockStyle {
    pub fn for_entity(document: &Document, entity: &EntityType, viewport: Option<Handle>) -> Self {
        Self {
            insert: render_style_for_viewport(document, entity, viewport),
            layer0: layer_render_style_viewport(document, &entity.common().layer, viewport),
            layer0_aci: layer_aci(document, &entity.common().layer),
        }
    }

    pub fn for_nested(
        document: &Document,
        insert: &Insert,
        parent: Self,
        viewport: Option<Handle>,
    ) -> Self {
        InsertStyleSpec::new(document, insert, viewport).resolve(parent)
    }

    pub fn resolve(
        self,
        document: &Document,
        entity: &EntityType,
        viewport: Option<Handle>,
    ) -> ResolvedStyle {
        let mut resolved = render_style_for_block_sub_viewport(
            document,
            entity,
            self.insert.0,
            self.insert.1,
            self.insert.2,
            self.insert.3,
            self.layer0,
            viewport,
        );
        let common = entity.common();
        let has_book_color = has_resolved_book_color(document, entity);
        resolved.4 = if !has_book_color && common.color == Color::ByBlock {
            self.insert.4
        } else if !has_book_color
            && is_effective_layer_zero(&common.layer)
            && common.color == Color::ByLayer
        {
            self.layer0_aci
        } else {
            resolved.4
        };
        resolved
    }
}

#[derive(Clone, Debug)]
pub struct InstanceContext {
    pub transform: Transform,
    pub root_handle: Handle,
    pub parent_insert: Handle,
    pub insert_path: Vec<Insert>,
    /// The boundaries of the clipped blocks it is in that look straight down: they are
    /// their outlines in x and y.
    pub clips: Vec<crate::scene::pick::xclip::Clip>,
    /// The boundaries of the others: of blocks that stand upright or on a slope, or that
    /// are clipped in depth.
    pub turned_clips: Vec<crate::scene::pick::xclip::Clip>,
    pub block_style: Option<BlockStyle>,
    pub depth_base: f32,
    pub depth_scale: f32,
    pub nesting_depth: usize,
    pub viewport: Option<Handle>,
    pub scale_policy: BlockScalePolicy,
    /// The walk began at a placement another object makes (an arrowhead), on
    /// layer 0 when it shows on that object's layer: see `walk_block_use`.
    pub placed_for_owner: bool,
}

impl InstanceContext {
    fn direct(depth_base: f32, viewport: Option<Handle>) -> Self {
        Self {
            transform: Transform::identity(),
            root_handle: Handle::NULL,
            parent_insert: Handle::NULL,
            insert_path: Vec::new(),
            clips: Vec::new(),
            turned_clips: Vec::new(),
            block_style: None,
            depth_base,
            depth_scale: 1.0,
            nesting_depth: 0,
            viewport,
            scale_policy: BlockScalePolicy::FromInsert,
            placed_for_owner: false,
        }
    }

    pub fn is_instanced(&self) -> bool {
        !self.root_handle.is_null()
    }

    /// The handles of [`Self::insert_path`].
    pub fn insert_handles(&self) -> std::sync::Arc<[Handle]> {
        self.insert_path.iter().map(|insert| insert.common.handle).collect()
    }

    /// Display/export layer for one occurrence without changing the source
    /// entity. Layer 0 defers to the nearest nonzero INSERT ancestor; every
    /// other layer, including a dependent xref layer, remains its own.
    pub fn effective_layer(&self, raw_layer: &str) -> String {
        if !is_effective_layer_zero(raw_layer) {
            return raw_layer.to_string();
        }
        self.insert_path
            .iter()
            .rev()
            .find(|insert| !is_effective_layer_zero(&insert.common.layer))
            .map_or(raw_layer, |insert| insert.common.layer.as_str())
            .to_string()
    }

    pub fn style_for(&self, document: &Document, entity: &EntityType) -> ResolvedStyle {
        if self
            .insert_path
            .iter()
            .any(|insert| crate::scene::block_construction::is_construction(&insert.common))
        {
            return crate::scene::block_construction::display_style();
        }
        self.block_style
            .map(|style| style.resolve(document, entity, self.viewport))
            .unwrap_or_else(|| render_style_for_viewport(document, entity, self.viewport))
    }

    pub fn draw_depth(&self, handle: Handle, depths: &crate::scene::slot_table::DrawDepthMap) -> f32 {
        if self.is_instanced() {
            self.depth_base
                + depths.get(&handle.value()).map_or(0.0, |depth| depth[0]) * self.depth_scale
        } else {
            depths
                .get(&handle.value())
                .map_or(self.depth_base, |depth| depth[0])
        }
    }
}

/// A broad phase for picking fills in large referenced drawings. Keep only
/// source handles, in document and block order. The walker still resolves
/// each instance, its annotation context, visibility, layer and clips.
#[derive(Default)]
pub(super) struct HatchSources {
    hosts: Vec<(Handle, Handle)>,
    members: FxHashMap<Handle, Box<[Handle]>>,
}

impl HatchSources {
    const LARGE_BLOCK: usize = 256;

    // Resolve only ordinary INSERT edges. A primitive cannot turn into a
    // fill at another scale. Keep other block owners (dimensions, leaders,
    // tables, etc.) for the contextual walker, just like unknown entities.
    fn may_place<'a>(
        doc: &'a Document,
        entity: &'a EntityType,
        memo: &mut FxHashMap<&'a str, bool>,
        depth: usize,
    ) -> bool {
        match entity {
            EntityType::Line(_)
            | EntityType::Arc(_)
            | EntityType::Circle(_)
            | EntityType::Ellipse(_)
            | EntityType::Spline(_)
            | EntityType::LwPolyline(_)
            | EntityType::Polyline2D(_)
            | EntityType::Polyline3D(_)
            | EntityType::Point(_)
            | EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::Face3D(_)
            | EntityType::Ray(_)
            | EntityType::XLine(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::Block(_)
            | EntityType::BlockEnd(_) => false,
            EntityType::Insert(insert) if depth < 32 => {
                let name = insert.block_name.as_str();
                if let Some(&answer) = memo.get(name) {
                    return answer;
                }
                // A missing or ambiguous name, a cycle, or a deep chain
                // always falls through to the normal placement checks.
                let Some(record) = doc.block_records.get(name) else {
                    return true;
                };
                if memo.len() >= 65_536 {
                    return true;
                }
                memo.insert(name, true);
                let possible = record.entity_handles.iter().any(|&h| {
                    doc.get_entity(h)
                        .is_some_and(|e| Self::may_place(doc, e, memo, depth + 1))
                });
                memo.insert(name, possible);
                possible
            }
            _ => true,
        }
    }

    pub(super) fn build(document: &Document) -> Option<Self> {
        // Bound both the scratch set and the retained lists. Dense drawings
        // can use the normal walk without duplicating their whole directory.
        const LIMIT: usize = 262_144;
        let mut sources = Self::default();
        if !any_block_definition_holds(document, |e| matches!(e, EntityType::Hatch(_))) {
            return Some(sources);
        }
        let mut memo = FxHashMap::default();
        let mut candidates = FxHashSet::default();
        for entity in document.entities() {
            if !Self::may_place(document, entity, &mut memo, 0) {
                continue;
            }
            let common = entity.common();
            let handle = common.handle;
            if candidates.len() >= LIMIT
                || handle.is_null()
                || !candidates.insert(handle)
                || !document
                    .get_entity(handle)
                    .is_some_and(|e| std::ptr::eq(e, entity))
            {
                return None;
            }
            if !matches!(entity, EntityType::Hatch(_)) {
                sources.hosts.push((common.owner_handle, handle));
            }
        }
        let mut remaining = LIMIT;
        for record in document.block_records.iter() {
            if record.entity_handles.len() < Self::LARGE_BLOCK {
                continue;
            }
            let mut selected = Vec::new();
            for &h in &record.entity_handles {
                if candidates.contains(&h) {
                    remaining = remaining.checked_sub(1)?;
                    selected.push(h);
                }
            }
            if sources.members.len() >= 8192
                || sources
                    .members
                    .insert(record.handle, selected.into_boxed_slice())
                    .is_some()
            {
                return None;
            }
        }
        Some(sources)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    pub(super) fn hosts<'a>(
        &'a self,
        doc: &'a Document,
        block: Handle,
    ) -> impl Iterator<Item = &'a EntityType> {
        self.hosts.iter().filter_map(move |&(owner, handle)| {
            if block.is_null() || owner.is_null() || owner == block {
                doc.get_entity(handle)
            } else {
                None
            }
        })
    }
}

pub struct RenderSceneGraph<'a> {
    refedit_placements: refedit::Placements,
    document: &'a Document,
    hatch_sources: Option<&'a HatchSources>,
    frozen_layers: Option<&'a FxHashSet<Handle>>,
    /// Session LAYWALK visible-layer set of the space this graph renders,
    /// carried like `frozen_layers`. `None` = the space is not walked (or
    /// the graph serves a foreign space / an export pass).
    layer_walk: Option<&'a FxHashSet<Handle>>,
    annotation_scale_handle: Option<Handle>,
    annotation_scale: f32,
    all_visible: bool,
    depths: &'a crate::scene::slot_table::DrawDepthMap,
    viewport: Option<Handle>,
    visibility_reveal: Option<&'a FxHashSet<Handle>>,
    /// The Selection Sets palette's revealed objects: neither their invisible
    /// flag nor their layer hides them.
    revealed: Option<&'a FxHashSet<Handle>>,
    /// Published on the first INSERT: every placement asks for its block's
    /// base point.
    dictionary_owners: std::sync::OnceLock<super::block_authoring::DictionaryOwners<'a>>,
}

impl<'a> RenderSceneGraph<'a> {
    pub fn new(
        document: &'a Document,
        frozen_layers: Option<&'a FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        depths: &'a crate::scene::slot_table::DrawDepthMap,
    ) -> Self {
        Self {
            document,
            hatch_sources: None,
            frozen_layers,
            layer_walk: None,
            annotation_scale_handle,
            annotation_scale: 1.0,
            all_visible,
            depths,
            viewport: None,
            visibility_reveal: None,
            revealed: None,
            refedit_placements: None,
            dictionary_owners: std::sync::OnceLock::new(),
        }
    }

    pub(super) fn with_refedit_placements(mut self, copies: &refedit::Placements) -> Self {
        self.refedit_placements.clone_from(copies);
        self
    }

    pub(super) fn for_hatch_picking(mut self, sources: Option<&'a HatchSources>) -> Self {
        self.hatch_sources = sources;
        self
    }

    pub fn with_visibility_reveal(mut self, handles: &'a FxHashSet<Handle>) -> Self {
        self.visibility_reveal = Some(handles);
        self
    }

    /// `None` for a plot or export pass: the reveal is for the screen only.
    pub fn with_revealed(mut self, handles: Option<&'a FxHashSet<Handle>>) -> Self {
        self.revealed = handles.filter(|handles| !handles.is_empty());
        self
    }

    pub fn with_layer_walk(mut self, visible: Option<&'a FxHashSet<Handle>>) -> Self {
        self.layer_walk = visible;
        self
    }

    pub fn with_viewport(mut self, viewport: Option<Handle>) -> Self {
        self.viewport = viewport.filter(|handle| handle.is_valid());
        self
    }

    pub fn with_annotation_scale(mut self, annotation_scale: f32) -> Self {
        self.annotation_scale = annotation_scale.max(1.0e-6);
        self
    }

    /// Walk direct root entities and every referenced block subtree. `visible`
    /// can add session-only rules such as isolate/preview hiding; returning
    /// false for an Insert removes its whole subtree.
    pub fn walk_root<V, F>(&self, root: SceneRoot, visible: V, leaf: F)
    where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        self.walk_root_filtered(root, None, visible, leaf);
    }

    /// Limit the walk to named root entities without pruning their children.
    pub fn walk_root_filtered<V, F>(
        &self,
        root: SceneRoot,
        targets: Option<&rustc_hash::FxHashSet<Handle>>,
        mut visible: V,
        mut leaf: F,
    ) where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        let block = root.content_block();
        let viewport = match root {
            SceneRoot::Viewport { viewport, .. } => Some(viewport),
            SceneRoot::Block(_) => self.viewport,
        };
        let Some(record) = self
            .document
            .block_records
            .iter()
            .find(|record| record.handle == block)
        else {
            return;
        };
        for &handle in &record.entity_handles {
            if targets.is_some_and(|targets| !targets.contains(&handle)) {
                continue;
            }
            let Some(source) = self.document.get_entity(handle) else {
                continue;
            };
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                self.document,
                source,
                self.annotation_scale_handle,
            );
            let entity = contextual.as_ref();
            let direct_depth = self
                .depths
                .get(&handle.value())
                .map_or(0.0, |depth| depth[0]);
            let context = InstanceContext::direct(direct_depth, viewport);
            if !self.document_visible(entity, false) || !visible(entity, &context) {
                continue;
            }
            if let EntityType::Insert(insert) = entity {
                self.walk_insert_instances(
                    insert,
                    BlockScalePolicy::FromInsert,
                    &context,
                    &mut visible,
                    &mut leaf,
                );
            } else {
                leaf(entity, &context);
                self.walk_owned_content(entity, &context, &mut visible, &mut leaf, &mut Vec::new());
            }
        }
    }

    /// Walk one synthetic or document-owned Insert. Used by entity renderers
    /// whose content is itself a block reference.
    pub fn walk_block_use<V, F>(
        &self,
        block_use: &BlockUse,
        root_handle: Handle,
        mut visible: V,
        mut leaf: F,
    ) where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        self.walk_insert_with_policy(
            &block_use.insert,
            root_handle,
            block_use.scale_policy,
            &mut visible,
            &mut leaf,
        );
    }

    fn walk_insert_with_policy<V, F>(
        &self,
        insert: &Insert,
        root_handle: Handle,
        scale_policy: BlockScalePolicy,
        visible: &mut V,
        leaf: &mut F,
    ) where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        let mut root_insert = insert.clone();
        root_insert.common.handle = root_handle;
        let entity = EntityType::Insert(Box::new(root_insert.clone()));
        let depth_base = self
            .depths
            .get(&root_handle.value())
            .map_or(0.0, |depth| depth[0]);
        let mut context = InstanceContext::direct(depth_base, self.viewport);
        context.placed_for_owner = true;
        // The caller has already shown the owning object; the placement itself
        // is often synthetic (an arrowhead on layer 0), so layer 0 defers.
        if self.document_visible(&entity, true) && visible(&entity, &context) {
            self.walk_insert_instances(&root_insert, scale_policy, &context, visible, leaf);
        }
    }

    fn walk_insert_instances<V, F>(
        &self,
        insert: &Insert,
        scale_policy: BlockScalePolicy,
        parent: &InstanceContext,
        visible: &mut V,
        leaf: &mut F,
    ) where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        self.dictionary_owners
            .get_or_init(|| super::block_authoring::DictionaryOwners::publish(self.document));
        // Use the same compound placement as the wire cache for fills.
        let placed = if parent.root_handle.is_null() {
            refedit::resolve(&self.refedit_placements, insert.common.handle, insert)
        } else {
            None
        };
        let (outer, insert) = placed
            .as_ref()
            .map_or((&parent.transform, insert), |(outer, local)| (outer, local));
        let insert_entity = EntityType::Insert(Box::new(insert.clone()));
        let block_style = parent
            .block_style
            .map(|style| BlockStyle::for_nested(self.document, insert, style, self.viewport))
            .unwrap_or_else(|| {
                let mut style =
                    BlockStyle::for_entity(self.document, &insert_entity, self.viewport);
                // A placement on layer 0 made for another object shows on that
                // object's layer, which the caller has shown, not on layer 0.
                if parent.placed_for_owner && is_effective_layer_zero(&insert.common.layer) {
                    style.layer0.off = false;
                }
                style
            });
        let root_handle = if parent.root_handle.is_null() {
            insert.common.handle
        } else {
            parent.root_handle
        };
        let [depth_base, depth_scale] = if parent.root_handle.is_null() {
            self.depths
                .get(&insert.common.handle.value())
                .copied()
                .unwrap_or([0.0, 1.0])
        } else {
            let base = parent.draw_depth(insert.common.handle, self.depths);
            let count = self
                .document
                .block_records
                .get(&insert.block_name)
                .map_or(1, |record| record.entity_handles.len().max(1));
            [base, parent.depth_scale / (count as f32 + 1.0)]
        };

        for offset in array_offsets(insert) {
            let local = insert_instance_transform(
                self.document,
                insert,
                offset,
                self.annotation_scale,
                scale_policy,
            );
            let transform = local.then(outer);
            let mut context = parent.clone();
            context.transform = transform;
            context.root_handle = root_handle;
            context.parent_insert = insert.common.handle;
            context.insert_path.push(insert.clone());
            context.block_style = Some(block_style);
            context.depth_base = depth_base;
            context.depth_scale = depth_scale;
            context.nesting_depth += 1;
            context.scale_policy = scale_policy;
            if let Some(clip) =
                crate::scene::pick::xclip::Clip::of_reference(self.document, insert, &transform)
            {
                match clip.plan_outline() {
                    _ if !clip.is_area() => {}
                    Some(_) => context.clips.push(clip),
                    None => context.turned_clips.push(clip),
                }
            }
            let mut stack = context
                .insert_path
                .iter()
                .map(|insert| insert.block_name.clone())
                .collect();
            self.walk_block(&insert.block_name, &context, visible, leaf, &mut stack);
        }
    }

    fn walk_block<V, F>(
        &self,
        block_name: &str,
        context: &InstanceContext,
        visible: &mut V,
        leaf: &mut F,
        stack: &mut Vec<String>,
    ) where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        if context.nesting_depth > 32 {
            return;
        }
        let Some(record) = block_record_by_name(self.document, block_name) else {
            return;
        };
        let members = self
            .hatch_sources
            .filter(|_| record.entity_handles.len() >= HatchSources::LARGE_BLOCK)
            .and_then(|sources| sources.members.get(&record.handle))
            .map_or(record.entity_handles.as_slice(), |handles| handles.as_ref());
        for &handle in members {
            let Some(source) = self.document.get_entity(handle) else {
                continue;
            };
            #[cfg(test)]
            BLOCK_MEMBER_VISITS.with(|visits| visits.set(visits.get() + 1));
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                self.document,
                source,
                self.annotation_scale_handle,
            );
            let entity = contextual.as_ref();
            if !self.document_visible(entity, true) || !visible(entity, context) {
                continue;
            }
            if crate::scene::view::render::is_effective_layer_zero(&entity.common().layer)
                && context.block_style.as_ref().is_some_and(|style| style.layer0.off)
                && !draws_through_its_block(self.document, entity)
            {
                continue;
            }
            match entity {
                EntityType::Block(_)
                | EntityType::BlockEnd(_)
                | EntityType::AttributeDefinition(_) => {}
                EntityType::Insert(nested) => {
                    if stack
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&nested.block_name))
                    {
                        continue;
                    }
                    stack.push(nested.block_name.clone());
                    self.walk_insert_instances(
                        nested,
                        BlockScalePolicy::FromInsert,
                        context,
                        visible,
                        leaf,
                    );
                    stack.pop();
                }
                _ => {
                    leaf(entity, context);
                    self.walk_owned_content(entity, context, visible, leaf, stack);
                }
            }
        }
    }

    fn walk_owned_content<V, F>(
        &self,
        entity: &EntityType,
        context: &InstanceContext,
        visible: &mut V,
        leaf: &mut F,
        stack: &mut Vec<String>,
    ) where
        V: FnMut(&EntityType, &InstanceContext) -> bool,
        F: FnMut(&EntityType, &InstanceContext),
    {
        for block_use in entity_render_block_uses(self.document, entity, self.annotation_scale)
            .into_iter()
            .filter(|block_use| block_use.active)
        {
            if stack
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&block_use.insert.block_name))
            {
                continue;
            }
            stack.push(block_use.insert.block_name.clone());
            self.walk_insert_instances(
                &block_use.insert,
                block_use.scale_policy,
                context,
                visible,
                leaf,
            );
            stack.pop();
        }
    }

    /// `member`: the entity sits inside a block, where layer 0 defers to the
    /// layer of the reference that places it.
    fn document_visible(&self, entity: &EntityType, member: bool) -> bool {
        let common = entity.common();
        if crate::scene::block_construction::is_construction(common)
            && (member
                || !self
                    .visibility_reveal
                    .is_some_and(|handles| handles.contains(&common.handle)))
        {
            return false;
        }
        let revealed = |handle: &Handle| {
            self.revealed
                .is_some_and(|handles| handles.contains(handle))
        };
        if common.invisible
            && !self
                .visibility_reveal
                .is_some_and(|handles| handles.contains(&common.handle))
            && !revealed(&common.handle)
        {
            return false;
        }
        let layer = self.document.layers.get(&common.layer);
        if ((member && block_member_layer_hidden(self.document, entity, self.layer_walk))
            || (!member
                && layer.is_some_and(|layer| {
                    layer_hides_entity(self.document, entity, layer)
                        || self
                            .layer_walk
                            .is_some_and(|walk| !walk.contains(&layer.handle))
                })))
            && !revealed(&common.handle)
        {
            return false;
        }
        // A viewport's frozen layer 0 hides what its space draws on layer 0.
        // A block member on layer 0 shows on the layer of the reference that
        // places it, which the walk has already checked against the viewport.
        let defers_to_reference =
            member && crate::scene::view::render::is_effective_layer_zero(&common.layer);
        if self.frozen_layers.is_some_and(|frozen| {
            frozen.contains(&common.handle)
                || (!defers_to_reference
                    && layer.is_some_and(|layer| frozen.contains(&layer.handle)))
        }) {
            return false;
        }
        !crate::scene::annotative::annotative_offscale_for(
            self.document,
            common,
            self.annotation_scale_handle,
            self.all_visible,
        )
    }
}

/// Whether a block member `entity` is hidden by its layer. An off or frozen
/// layer hides it, as [`layer_hides_entity`] says, except layer 0: a member
/// on layer 0 shows on the layer of the reference that places it, which the
/// caller has checked (#1916), so layer 0 being off or frozen leaves it to
/// that layer; when that layer is off, the reference's layer-0 style says so
/// (`InheritStyle::off`). `walk` is the session LAYWALK visible set of the
/// space being rendered; outside layers hide like frozen ones, and layer 0
/// defers there too — the reference's layer was already checked against
/// the walk by the caller.
pub fn block_member_layer_hidden(
    document: &Document,
    entity: &EntityType,
    walk: Option<&FxHashSet<Handle>>,
) -> bool {
    let layer = entity.common().layer.as_str();
    if crate::scene::view::render::is_effective_layer_zero(layer) {
        return false;
    }
    document.layers.get(layer).is_some_and(|record| {
        layer_hides_entity(document, entity, record)
            || walk.is_some_and(|walk| !walk.contains(&record.handle))
    })
}

/// Whether `layer`, the layer of `entity`, hides it. A frozen layer hides
/// it whole. A layer turned off hides what the object draws itself, but
/// not what its block draws: a block reference's members, or a dimension's
/// picture, on layers that are on still show. Their members on layer 0
/// show on the off layer and are hidden with it (`InheritStyle::off`).
pub fn layer_hides_entity(
    document: &Document,
    entity: &EntityType,
    layer: &document::tables::Layer,
) -> bool {
    layer.flags.frozen || (layer.flags.off && !draws_through_its_block(document, entity))
}

/// Whether `entity` is drawn by a block of its own: a block reference, or a
/// dimension drawn from its picture block.
fn draws_through_its_block(document: &Document, entity: &EntityType) -> bool {
    match entity {
        EntityType::Insert(_) => true,
        EntityType::Dimension(_) => entity_render_block_uses(document, entity, 1.0)
            .iter()
            .any(|block_use| block_use.active && block_use.replaces_host_wire),
        _ => false,
    }
}

pub fn insert_transform_at_scale(
    document: &Document,
    insert: &Insert,
    annotation_scale: f32,
) -> Transform {
    insert_transform_with_policy(
        document,
        insert,
        annotation_scale,
        BlockScalePolicy::FromInsert,
    )
}

pub fn block_use_from_handle(
    document: &Document,
    block: Handle,
    role: BlockRole,
    insertion: Vector3,
) -> Option<BlockUse> {
    let record = document
        .block_records
        .iter()
        .find(|record| record.handle == block)?;
    Some(block_use(
        document,
        Insert::new(record.name.clone(), insertion),
        role,
        BlockScalePolicy::Applied,
        true,
        false,
        false,
    ))
}

fn push_dependency_use(
    uses: &mut Vec<BlockUse>,
    document: &Document,
    block: Handle,
    role: BlockRole,
) {
    if block.is_null()
        || uses
            .iter()
            .any(|block_use| block_use.block == block && block_use.role == role)
    {
        return;
    }
    if let Some(mut block_use) = block_use_from_handle(document, block, role, Vector3::ZERO) {
        block_use.active = false;
        uses.push(block_use);
    }
}

pub fn entity_block_uses(
    document: &Document,
    entity: &EntityType,
    annotation_scale: f32,
) -> Vec<BlockUse> {
    let mut uses = entity_owned_block_uses(document, entity, annotation_scale);

    // Resolving a ByLayer linetype for every entity in a reference scan is
    // unnecessary when no DGN line style can contribute a block.
    if !document.dgn_ls_definitions.is_empty() {
        let line_type = crate::scene::view::render::linetype_name_for(document, entity);
        for symbol in crate::scene::convert::dgn_linestyle::symbol_blocks(document, line_type) {
            push_dependency_use(
                &mut uses,
                document,
                symbol.block,
                BlockRole::LineStyleSymbol,
            );
        }
    }

    match entity {
        EntityType::Dimension(dimension) => {
            let style_name = dimension.base().style_name.trim();
            if let Some(style) = document.dim_styles.iter().find(|style| {
                style.name.eq_ignore_ascii_case(style_name)
                    || (style_name.is_empty() && style.name.eq_ignore_ascii_case("Standard"))
            }) {
                let style = crate::entities::dimension::resolved_dimension_style(
                    style, dimension, document,
                );
                for handle in [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk] {
                    push_dependency_use(&mut uses, document, handle, BlockRole::ArrowHead);
                }
                for name in [style.dimblk_name, style.dimblk1_name, style.dimblk2_name] {
                    if name.is_empty() {
                        continue;
                    }
                    if let Some(record) = block_record_by_name(document, &name) {
                        push_dependency_use(
                            &mut uses,
                            document,
                            record.handle,
                            BlockRole::ArrowHead,
                        );
                    }
                }
            }
        }
        EntityType::Leader(leader) => {
            let style = document.dim_styles.iter().find(|style| {
                style.name.eq_ignore_ascii_case(&leader.dimension_style)
                    || (leader.dimension_style.trim().is_empty()
                        && style.name.eq_ignore_ascii_case("Standard"))
            });
            let handle = crate::entities::dim_override::handle(
                &leader.common.extended_data,
                crate::entities::dim_override::DIMLDRBLK,
            )
            .or_else(|| style.map(|style| style.dimldrblk));
            if let Some(handle) = handle {
                push_dependency_use(&mut uses, document, handle, BlockRole::ArrowHead);
            }
        }
        EntityType::MultiLeader(multileader) => {
            if let Some(handle) = multileader.arrowhead_handle {
                push_dependency_use(&mut uses, document, handle, BlockRole::ArrowHead);
            }
            for line in multileader
                .context
                .leader_roots
                .iter()
                .flat_map(|root| &root.lines)
            {
                if let Some(handle) = line.arrowhead_handle {
                    push_dependency_use(&mut uses, document, handle, BlockRole::ArrowHead);
                }
            }
        }
        _ => {}
    }
    uses
}

/// Whether any block definition (a block record that is not a layout)
/// directly holds an entity of the kind. Nesting only places what some
/// definition holds, so when none does no reference in the drawing can
/// place such an entity: walks that look only for those leaves inside
/// blocks can be skipped.
pub fn any_block_definition_holds(
    document: &Document,
    is_kind: impl Fn(&EntityType) -> bool,
) -> bool {
    document
        .block_records
        .iter()
        // `is_layout()` alone is not enough: an orphaned block can carry a
        // dangling layout handle and still be inserted somewhere.
        .filter(|record| {
            !matches!(
                document.objects.get(&record.layout),
                Some(document::objects::ObjectType::Layout(_))
            )
        })
        .any(|record| {
            record
                .entity_handles
                .iter()
                .any(|&handle| document.get_entity(handle).is_some_and(&is_kind))
        })
}

#[cfg(test)]
thread_local! {
    /// How many block members this thread's walks looked at.
    pub(crate) static BLOCK_MEMBER_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether the block, or a block it nests, holds a WIPEOUT mask.
pub fn block_contains_wipeout(
    document: &Document,
    block_name: &str,
    memo: &mut std::collections::HashMap<String, bool>,
) -> bool {
    block_contains_kind(document, block_name, memo, &|entity| {
        matches!(entity, EntityType::Wipeout(_))
    })
}

/// Whether the block, or a block it nests, holds a solid, surface or mesh
/// entity, the kinds that draw through the mesh cache.
pub fn block_contains_mesh(
    document: &Document,
    block_name: &str,
    memo: &mut std::collections::HashMap<String, bool>,
) -> bool {
    block_contains_kind(document, block_name, memo, &draws_through_mesh_cache)
}

/// The solid, surface and mesh entities, which draw through the mesh cache.
pub fn draws_through_mesh_cache(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Solid3D(_)
            | EntityType::Region(_)
            | EntityType::Body(_)
            | EntityType::Surface(_)
            | EntityType::Mesh(_)
            | EntityType::PolygonMesh(_)
            | EntityType::PolyfaceMesh(_)
    )
}

/// Whether a block member leads a walk looking for `is_kind` anywhere: it is
/// of that kind, or places a block holding one. A walk that looks only for
/// one kind skips the other members of a block, and with them the blocks
/// they nest, which in a large drawing hold most of its objects.
pub fn member_leads_to_kind(
    document: &Document,
    entity: &EntityType,
    memo: &mut std::collections::HashMap<String, bool>,
    is_kind: &dyn Fn(&EntityType) -> bool,
) -> bool {
    is_kind(entity)
        || entity_render_block_uses(document, entity, 1.0)
            .into_iter()
            .filter(|block_use| block_use.active)
            .any(|block_use| block_contains_kind(document, &block_use.insert.block_name, memo, is_kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;
    use document::xdata::ExtendedDataRecord;

    fn fill_site() -> (Scene, Handle, Handle) {
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Line, PolylineEdge};
        use document::types::Vector2;
        let mut scene = Scene::new();
        let mut layer = document::tables::Layer::new("Detail");
        layer.handle = scene.session.document.allocate_handle();
        let detail = layer.handle;
        scene.session.document.layers.add(layer).unwrap();
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![
                Vector2::new(0., 0.),
                Vector2::new(4., 0.),
                Vector2::new(0., 3.),
            ],
            true,
        )));
        let mut fill = Hatch::new();
        fill.is_solid = true;
        fill.paths.push(path);
        fill.common.layer = "Detail".into();
        scene.define_block_raw(
            "PART",
            Vector3::ZERO,
            vec![EntityType::Hatch(Box::new(fill.clone()))],
        );
        scene.define_block_raw(
            "LINES",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_coords(0., 0., 0., 1., 1., 0.))],
        );
        scene.define_block_raw(
            "NESTED",
            Vector3::ZERO,
            vec![EntityType::Insert(Box::new(Insert::new(
                "LINES",
                Vector3::ZERO,
            )))],
        );
        let mut mixed: Vec<_> = (0..HatchSources::LARGE_BLOCK)
            .map(|n| EntityType::Line(Line::from_coords(0., n as f64, 0., 2., n as f64, 0.)))
            .collect();
        mixed.push(EntityType::Insert(Box::new(Insert::new(
            "NESTED",
            Vector3::ZERO,
        ))));
        let mut array = Insert::new("PART", Vector3::new(10., 0., 0.));
        array.column_count = 2;
        array.column_spacing = 6.;
        mixed.push(EntityType::Insert(Box::new(array)));
        fill.common.layer = "0".into();
        mixed.push(EntityType::Hatch(Box::new(fill)));
        scene
            .define_block_from_owned_entities(mixed, "SITE", glam::DVec3::ZERO)
            .unwrap();
        let host = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "SITE",
            Vector3::new(100., 0., 0.),
        ))));
        (scene, host, detail)
    }

    fn compare_fill_walks(scene: &Scene, host: Handle, sources: &HatchSources) -> Vec<[f64; 4]> {
        let doc = &scene.session.document;
        let block = scene.interaction_block_handle();
        let full = scene.collect_insert_hatches(block, None, doc.entities());
        let sparse = scene.collect_insert_hatches(block, Some(sources), sources.hosts(doc, block));
        assert_eq!(full.len(), sparse.len());
        let boxes = |fills: &[crate::scene::model::hatch_model::HatchModel]| {
            fills
                .iter()
                .map(|h| crate::scene::hatch_interaction_aabb(h).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(boxes(&full[&host]), boxes(&sparse[&host]));
        boxes(&sparse[&host])
    }

    #[test]
    fn sparse_fill_walk_keeps_nested_arrays_and_block_order() {
        let (scene, host, _) = fill_site();
        let doc = &scene.session.document;
        let sources = HatchSources::build(doc).unwrap();
        let site = block_record_by_name(doc, "SITE").unwrap();
        assert_eq!(sources.members[&site.handle].len(), 2);
        let hits = compare_fill_walks(&scene, host, &sources);
        assert_eq!(hits.len(), 3);
        assert_eq!(
            hits.iter().map(|b| b[0]).collect::<Vec<_>>(),
            vec![110., 116., 100.]
        );
    }

    #[test]
    fn sparse_fill_walk_checks_the_current_viewport_on_every_placement() {
        let (mut scene, host, detail) = fill_site();
        scene.session.document.add_layout("Sheet").unwrap();
        scene.set_current_layout("Sheet".to_string());
        let vp = scene.add_entity(EntityType::Viewport(Box::new(
            document::entities::Viewport::new(),
        )));
        scene.session.active_viewport = Some(vp);
        let sources = HatchSources::build(&scene.session.document).unwrap();
        assert_eq!(compare_fill_walks(&scene, host, &sources).len(), 3);
        let Some(EntityType::Viewport(view)) = scene.session.document.get_entity_mut(vp) else {
            unreachable!()
        };
        view.frozen_layers = vec![detail];
        assert_eq!(compare_fill_walks(&scene, host, &sources).len(), 1);
        scene.session.active_viewport = None;
        let block = scene.interaction_block_handle();
        let hosts = sources.hosts(&scene.session.document, block);
        assert!(!scene
            .collect_insert_hatches(block, Some(&sources), hosts)
            .contains_key(&host));
    }

    #[test]
    fn sparse_fill_sources_follow_viewport_motion_but_expire_on_geometry_edits() {
        use document::entities::{Line, Viewport};
        use std::sync::Arc;
        if Scene::low_memory_viewing() {
            return;
        }
        let (mut scene, host, _) = fill_site();
        assert!(scene.hatch_pick_sources().is_none());
        scene.session.document.add_layout("Sheet").unwrap();
        scene.set_current_layout("Sheet".to_string());
        let mut vp = Viewport::new();
        vp.width = 120.;
        vp.height = 80.;
        vp.view_height = 40.;
        let viewport = scene.add_entity(EntityType::Viewport(Box::new(vp)));
        scene.session.active_viewport = Some(viewport);
        let doc = &mut scene.session.document;
        for n in doc.entity_count()..65_536 {
            let y = n as f64;
            doc.add_entity(EntityType::Line(Line::from_coords(0., y, 0., 1., y, 0.)))
                .unwrap();
        }
        scene.bump_geometry();
        let initial = scene.hatch_pick_sources().unwrap();
        assert_eq!(scene.insert_hatches_for_click()[&host].len(), 3);
        let bounds = iced::Rectangle::with_size(iced::Size::new(800., 600.));
        let epoch = scene.epochs.geometry_epoch;
        scene.pan_active_viewport(12., -4., bounds);
        assert!(scene.epochs.geometry_epoch > epoch);
        assert!(Arc::ptr_eq(&initial, &scene.hatch_pick_sources().unwrap()));

        let another = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "SITE",
            Vector3::new(200., 0., 0.),
        ))));
        let fresh = scene.hatch_pick_sources().unwrap();
        assert!(!Arc::ptr_eq(&initial, &fresh));
        assert_eq!(compare_fill_walks(&scene, another, &fresh).len(), 3);
        scene.erase_entities(&[another]);
        let after = scene.hatch_pick_sources().unwrap();
        assert!(!Arc::ptr_eq(&fresh, &after));
        let block = scene.interaction_block_handle();
        assert!(!after
            .hosts(&scene.session.document, block)
            .any(|e| e.common().handle == another));
    }

    #[test]
    fn applied_block_scale_skips_annotative_rescaling() {
        let document = Document::new();
        let mut insert = Insert::new("BLOCK", Vector3::new(10.0, 20.0, 0.0));
        insert
            .common
            .extended_data
            .add_record(ExtendedDataRecord::new("AcAnnotativeData"));
        let point = Vector3::new(1.0, 0.0, 0.0);

        let from_insert =
            insert_transform_with_policy(&document, &insert, 2.0, BlockScalePolicy::FromInsert)
                .apply(point);
        let applied =
            insert_transform_with_policy(&document, &insert, 2.0, BlockScalePolicy::Applied)
                .apply(point);

        assert!((from_insert.x - 12.0).abs() < 1.0e-9);
        assert!((applied.x - 11.0).abs() < 1.0e-9);
    }

    #[test]
    fn effective_layer_skips_zero_inserts_and_keeps_dependent_layers() {
        let mut context = InstanceContext::direct(0.0, None);
        let mut outer = Insert::new("OUTER", Vector3::ZERO);
        outer.common.layer = "OUTER_LAYER".into();
        let mut zero = Insert::new("ZERO", Vector3::ZERO);
        zero.common.layer = "0".into();
        let mut inner = Insert::new("INNER", Vector3::ZERO);
        inner.common.layer = "INNER_LAYER".into();

        context.insert_path = vec![outer, zero];
        assert_eq!(context.effective_layer("0"), "OUTER_LAYER");
        assert_eq!(context.effective_layer("XREF|0"), "OUTER_LAYER");
        assert_eq!(context.effective_layer("XREF|WALLS"), "XREF|WALLS");
        context.insert_path.push(inner);
        assert_eq!(context.effective_layer("0"), "INNER_LAYER");
        context.insert_path.clear();
        assert_eq!(context.effective_layer("XREF|0"), "XREF|0");
    }

    /// Off or frozen, layer 0 leaves a block member on it to the layer of the
    /// reference that places it.
    #[test]
    fn layer_zero_block_members_follow_the_reference_when_off_or_frozen() {
        use document::entities::Line;
        use document::tables::BlockRecord;
        let mut document = Document::new();
        let mut record = BlockRecord::new("ARROW");
        record.handle = document.allocate_handle();
        let block = record.handle;
        document.block_records.add(record).unwrap();
        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        line.common.owner_handle = block;
        document.add_entity(EntityType::Line(line)).unwrap();
        let leaves = |document: &Document| {
            let depths = crate::scene::slot_table::DrawDepthMap::default();
            let graph = RenderSceneGraph::new(document, None, None, true, &depths);
            let arrow = block_use_from_handle(document, block, BlockRole::ArrowHead, Vector3::ZERO)
                .unwrap();
            let mut count = 0;
            graph.walk_block_use(&arrow, block, |_, _| true, |_, _| count += 1);
            count
        };

        document.layers.get_mut("0").unwrap().flags.off = true;
        assert_eq!(leaves(&document), 1);
        document.layers.get_mut("0").unwrap().flags.frozen = true;
        assert_eq!(leaves(&document), 1);
    }

    /// Layer 0 frozen in the whole drawing hides what is drawn on layer 0 in a
    /// space, not a reference placed on layer 0 inside another block, nor what
    /// that reference holds.
    #[test]
    fn a_frozen_layer_zero_keeps_a_nested_reference_on_layer_zero() {
        use document::entities::Line;
        use document::tables::{BlockRecord, Layer};
        let mut document = Document::new();
        document.layers.add(Layer::new("REF")).unwrap();
        let mut add_block = |name: &str| {
            let mut record = BlockRecord::new(name);
            record.handle = document.allocate_handle();
            let handle = record.handle;
            document.block_records.add(record).unwrap();
            handle
        };
        let inner = add_block("INNER");
        let outer = add_block("OUTER");
        let mut member = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        member.common.owner_handle = inner;
        member.common.layer = "0".into();
        document.add_entity(EntityType::Line(member)).unwrap();
        let mut nested = Insert::new("INNER", Vector3::ZERO);
        nested.common.owner_handle = outer;
        nested.common.layer = "0".into();
        document.add_entity(EntityType::Insert(Box::new(nested))).unwrap();
        let mut placed = Insert::new("OUTER", Vector3::ZERO);
        placed.common.layer = "REF".into();
        document.add_entity(EntityType::Insert(Box::new(placed))).unwrap();
        let mut drawn_on_zero = Line::from_points(Vector3::ZERO, Vector3::new(0.0, 1.0, 0.0));
        drawn_on_zero.common.layer = "0".into();
        document
            .add_entity(EntityType::Line(drawn_on_zero))
            .unwrap();
        document.layers.get_mut("0").unwrap().flags.frozen = true;
        let model = document.header.model_space_block_handle;

        let depths = crate::scene::slot_table::DrawDepthMap::default();
        let graph = RenderSceneGraph::new(&document, None, None, true, &depths);
        let mut lines = 0;
        graph.walk_root(
            SceneRoot::Block(BlockRoot {
                record: model,
                role: BlockRootRole::ModelSpace,
            }),
            |_, _| true,
            |entity, _| lines += usize::from(matches!(entity, EntityType::Line(_))),
        );
        assert_eq!(
            lines, 1,
            "only the line drawn on layer 0 in model space hides"
        );
    }

    /// A viewport that freezes layer 0 hides what is drawn on layer 0 in its
    /// space, not the members of a block on layer 0: those show on the layer
    /// of the reference that places them. A fill in a block placed on layer 0
    /// inside another reference kept vanishing from such viewports.
    #[test]
    fn a_viewport_freezing_layer_zero_keeps_a_nested_reference_on_layer_zero() {
        use document::entities::Line;
        use document::tables::{BlockRecord, Layer};
        let mut document = Document::new();
        document.layers.add(Layer::new("REF")).unwrap();
        document.layers.add(Layer::new("GREEN")).unwrap();
        let mut add_block = |name: &str| {
            let mut record = BlockRecord::new(name);
            record.handle = document.allocate_handle();
            let handle = record.handle;
            document.block_records.add(record).unwrap();
            handle
        };
        let inner = add_block("INNER");
        let outer = add_block("OUTER");
        let mut fill_edge = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        fill_edge.common.owner_handle = inner;
        fill_edge.common.layer = "GREEN".into();
        document.add_entity(EntityType::Line(fill_edge)).unwrap();
        let mut nested = Insert::new("INNER", Vector3::ZERO);
        nested.common.owner_handle = outer;
        nested.common.layer = "0".into();
        document.add_entity(EntityType::Insert(Box::new(nested))).unwrap();
        let mut placed = Insert::new("OUTER", Vector3::ZERO);
        placed.common.layer = "REF".into();
        document.add_entity(EntityType::Insert(Box::new(placed))).unwrap();
        let model = document.header.model_space_block_handle;

        let leaves = |frozen_layer: &str| {
            let frozen: FxHashSet<Handle> =
                std::iter::once(document.layers.get(frozen_layer).unwrap().handle).collect();
            let depths = crate::scene::slot_table::DrawDepthMap::default();
            let graph = RenderSceneGraph::new(&document, Some(&frozen), None, true, &depths);
            let mut count = 0;
            graph.walk_root(
                SceneRoot::Block(BlockRoot {
                    record: model,
                    role: BlockRootRole::ModelSpace,
                }),
                |_, _| true,
                |_, _| count += 1,
            );
            count
        };

        assert_eq!(leaves("0"), 1, "the viewport froze layer 0 only");
        assert_eq!(leaves("GREEN"), 0, "the member's own layer is frozen");
        assert_eq!(leaves("REF"), 0, "the reference's layer is frozen");
    }

    /// Only block definitions count: an object of the kind in model space
    /// does not make a reference able to place one.
    #[test]
    fn any_block_definition_holds_ignores_layouts() {
        use document::entities::{Circle, Line};
        use document::tables::BlockRecord;
        let mut document = Document::new();
        document
            .add_entity(EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 1.0)))
            .unwrap();
        let mut record = BlockRecord::new("ARROW");
        record.handle = document.allocate_handle();
        let block = record.handle;
        document.block_records.add(record).unwrap();
        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        line.common.owner_handle = block;
        document.add_entity(EntityType::Line(line)).unwrap();

        assert!(any_block_definition_holds(&document, |entity| matches!(
            entity,
            EntityType::Line(_)
        )));
        assert!(!any_block_definition_holds(&document, |entity| matches!(
            entity,
            EntityType::Circle(_)
        )));
    }

    #[test]
    fn array_offsets_clamps_pathological_minsert_counts() {
        let mut insert = Insert::new("BLOCK", Vector3::ZERO);
        insert.row_count = u16::MAX;
        insert.column_count = u16::MAX;
        insert.row_spacing = 1.0;
        insert.column_spacing = 1.0;
        let offsets = array_offsets(&insert);
        assert_eq!(
            offsets,
            vec![[0.0; 3]],
            "pathological instance count must clamp to a single instance"
        );
    }

    #[test]
    fn array_offsets_is_unaffected_for_a_reasonable_minsert() {
        let mut insert = Insert::new("BLOCK", Vector3::ZERO);
        insert.row_count = 3;
        insert.column_count = 4;
        insert.row_spacing = 5.0;
        insert.column_spacing = 2.0;
        let offsets = array_offsets(&insert);
        assert_eq!(offsets.len(), 12);
        assert_eq!(offsets[0], [0.0, 0.0, 0.0]);
        assert_eq!(offsets[1], [2.0, 0.0, 0.0]);
        assert_eq!(offsets[4], [0.0, 5.0, 0.0]);
    }

    #[test]
    fn insert_instance_transform_does_not_scale_the_row_column_spacing() {
        let document = Document::new();
        let mut insert = Insert::new("BLOCK", Vector3::new(100.0, 0.0, 0.0));
        insert.set_x_scale(2.0);
        insert.row_count = 1;
        insert.column_count = 2;
        insert.column_spacing = 10.0;

        let transform = insert_instance_transform(
            &document,
            &insert,
            [10.0, 0.0, 0.0],
            1.0,
            BlockScalePolicy::Applied,
        );
        // The block's own origin (local point 0,0,0) placed at this instance
        // must land 10 units from the insert point, not 20.
        let world = transform.apply(Vector3::ZERO);
        assert!(
            (world.x - 110.0).abs() < 1.0e-9,
            "expected spacing 10, got offset {}",
            world.x - 100.0
        );

        // Block-local geometry must still pick up the block scale normally.
        let block_point = transform.apply(Vector3::new(1.0, 0.0, 0.0));
        assert!(
            (block_point.x - 112.0).abs() < 1.0e-9,
            "block-local geometry should still be scaled by x_scale 2"
        );
    }

    #[test]
    fn insert_instance_transform_rotates_the_spacing_with_the_insert() {
        // Matches the pinned CAD model's own `Insert::array_points`: spacing
        // is rotated with the insert but never scaled.
        let document = Document::new();
        let mut insert = Insert::new("BLOCK", Vector3::ZERO);
        insert.rotation = std::f64::consts::FRAC_PI_2;
        insert.row_count = 1;
        insert.column_count = 2;
        insert.column_spacing = 10.0;

        let transform = insert_instance_transform(
            &document,
            &insert,
            [10.0, 0.0, 0.0],
            1.0,
            BlockScalePolicy::Applied,
        );
        let world = transform.apply(Vector3::ZERO);
        assert!(
            world.x.abs() < 1.0e-9,
            "a 90deg rotation should turn column spacing into Y, got x={}",
            world.x
        );
        assert!(
            (world.y - 10.0).abs() < 1.0e-9,
            "expected the spacing rotated onto Y, got y={}",
            world.y
        );
    }
}
