//! The wires of one block: which entities it draws, their tessellation and the
//! memo runs kept per entity.

use super::*;

mod build;
use build::{BlockFilter, WireBuild, WiresReport};
/// Solids and surfaces may also contain block references in visible history.
pub(super) fn entity_uses_block_cache(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Insert(_)
            | EntityType::Dimension(_)
            | EntityType::MultiLeader(_)
            | EntityType::Table(_)
            | EntityType::Solid3D(_)
            | EntityType::Surface(_)
    ) || crate::entities::arch::places_blocks(entity)
}

/// Keep construction-history curves in the same per-entity tessellation memo
/// as their parent, so navigation never rebuilds them on every frame.
///
/// `reference_only` is the scene's designation set: its membership decides
/// whether the produced wires carry the `WireModel::reference_only` click-
/// through stamp (see `scene::reference_only`).
#[allow(clippy::too_many_arguments)]
pub fn tessellate_entity(
    document: &Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    entity: &EntityType,
    block_cache: Option<&cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    viewport_lt: Option<f32>,
    reference_only: &HashSet<Handle>,
    display_options: cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    tessellate_entity_in(
        document,
        selected,
        active_viewport,
        bg_color,
        anno_scale,
        annotation_scale_handle,
        entity,
        block_cache,
        view_aabb,
        world_per_pixel,
        viewport_lt.map(viewport_walk::ViewportLt::plain).as_ref(),
        ocs_session::EntityMarks { reference_only, attached: None, text_halos: None },
        display_options,
    )
}

/// The boundaries of a region in the visible history of the loft `handle`.
/// Regions normally render through the mesh layer, so the raw wire converter
/// emits nothing. Decode every exact boundary, including holes, then sample
/// only for this cached display.
fn history_region_wires(
    document: &Document,
    handle: Handle,
    source: &EntityType,
    region: &document::entities::Region,
    active_viewport: Option<Handle>,
    selected: bool,
) -> Vec<WireModel> {
    let mut boundaries = Vec::new();
    if let Ok(ocs_solid::LoftSection::Profile { plane, wires, .. }) =
        ocs_solid::loft_section_geometry(&[document::entities::EmbeddedEntity::Region(
            region.clone(),
        )])
    {
        let (color, _, _, line_weight_px, _) =
            view::render::render_style_for_viewport(document, source, active_viewport);
        for boundary in wires {
            for curve in boundary {
                let points = curve
                    .tessellate(64.0 / std::f64::consts::TAU)
                    .into_iter()
                    .map(|point| plane.point_at(point));
                let (points, points_low) = convert::tessellate::points_to_ds(points);
                let mut wire = WireModel::solid(
                    handle.value().to_string(),
                    points,
                    color,
                    selected,
                );
                wire.points_low = points_low.into();
                wire.line_weight_px = line_weight_px;
                boundaries.push(wire);
            }
        }
    }
    boundaries
}

/// [`tessellate_entity`] for content shown in a paper viewport, with how its
/// complex linetypes are walked there.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_entity_in(
    document: &Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    entity: &EntityType,
    block_cache: Option<&cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    viewport_lt: Option<&viewport_walk::ViewportLt>,
    marks: ocs_session::EntityMarks<'_>,
    display_options: cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    // A plugin's parts can stand in for the object's own lines: only those are
    // drawn, plotted, highlighted and picked then.
    let replaced = marks
        .attached
        .is_some_and(|store| store.replaced_by(entity.common().handle).is_some());
    let mut wires = if replaced {
        Vec::new()
    } else {
        convert::tess::tessellate_entity(
            document,
            selected,
            active_viewport,
            bg_color,
            anno_scale,
            annotation_scale_handle,
            entity,
            block_cache,
            view_aabb,
            world_per_pixel,
            viewport_lt,
            marks.reference_only,
            display_options,
        )
    };
    if matches!(entity, EntityType::Solid3D(_) | EntityType::Surface(_)) {
        let handle = entity.common().handle;
        for source in model::solid_history::loft_visible_history_entities(document, handle) {
            // Call the raw converter, not this wrapper: sources must not expand
            // the parent's history again through their shared selection handle.
            let mut construction = if let EntityType::Region(region) = &source {
                history_region_wires(
                    document,
                    handle,
                    &source,
                    region,
                    active_viewport,
                    selected.contains(&handle),
                )
            } else {
                convert::tess::tessellate_entity(
                    document,
                    selected,
                    active_viewport,
                    bg_color,
                    anno_scale,
                    annotation_scale_handle,
                    &source,
                    block_cache,
                    view_aabb,
                    world_per_pixel,
                    viewport_lt,
                    marks.reference_only,
                    Default::default(),
                )
            };
            for wire in &mut construction {
                wire.name = crate::display::wire_model::WireName::from_handle(handle);
                if !wire.selected {
                    wire.color = [1.0, 0.25, 0.25, wire.color[3]];
                }
                if !wire.fill_tris.is_empty() || !wire.fill_tris_low.is_empty() {
                    wire.fill_tris.clear();
                    wire.fill_tris_low.clear();
                }
            }
            wires.extend(construction);
        }
        for points in model::solid_history::composite_history_edges(document, handle) {
            let selected = selected.contains(&handle);
            let color = [1.0, 0.25, 0.25, 1.0];
            wires.push(WireModel::solid_f64(
                handle.value().to_string(),
                points,
                color,
                selected,
            ));
        }
    }
    // What plugins show with the object draws, plots and is picked as part of
    // it: each part takes the object's handle, layer and properties.
    if let Some(attached) = marks.attached.filter(|store| store.has(entity.common().handle)) {
        // The scale of the view, by its record as for annotative objects: a
        // pick or highlight in a viewport is not told the factor. A sheet's own
        // objects are in paper units already.
        let in_model = entity.common().owner_handle == document.header.model_space_block_handle;
        let attached_scale = match annotation_scale_handle
            .filter(|_| in_model)
            .and_then(|handle| document.objects.get(&handle))
        {
            Some(ObjectType::Scale(scale)) => scale.inverse_factor(),
            _ => f64::from(anno_scale),
        };
        for part in attached.entities(entity.common(), attached_scale) {
            // A mask has no frame; the fill comes with the other masks
            // (`Scene::attached_masks`).
            if matches!(part, EntityType::Wipeout(_)) {
                continue;
            }
            wires.extend(convert::tess::tessellate_entity(
                document,
                selected,
                active_viewport,
                bg_color,
                anno_scale,
                annotation_scale_handle,
                &part,
                None,
                view_aabb,
                world_per_pixel,
                viewport_lt,
                marks.reference_only,
                display_options,
            ));
        }
    }
    // The text of a block knows it already (`BlockCache::text_halos`).
    if let Some(layers) = marks.text_halos {
        let own = layers.has(&entity.common().layer);
        for wire in wires.iter_mut().filter(|wire| !wire.text_verts.is_empty()) {
            let halo = wire.effective_layer_str().map_or(own, |layer| layers.has(layer));
            wire.set_text_halo(halo);
        }
    }
    wires
}

/// Hash of every baked display input a memoized tessellation depends on; a
/// memo entry is reusable only under the guard it was built with.
pub(super) fn tess_memo_guard(
    view_aabb: Option<[f32; 4]>,
    anno: f32,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    bg: [f32; 4],
    avp: Option<Handle>,
) -> u64 {
    let mut g: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |x: u64| g = g.rotate_left(13) ^ x;
    // wpp removed from guard: GPU analytical rendering handles
    // circles/arcs/ellipses, Point ignores wpp, and Light (the
    // only remaining wpp consumer) is rare enough that its stale
    // glyphs don't justify clearing every memoized entity on zoom.
    if let Some(v) = view_aabb {
        for c in v {
            mix(c.to_bits() as u64);
        }
    }
    mix(anno.to_bits() as u64);
    mix(annotation_scale_handle
        .map(|handle| handle.value())
        .unwrap_or(0));
    mix(all_visible as u64);
    // Direct entities and inherited/faded block colours still bake
    // the background before Batches::finalize records its inputs.
    for channel in bg {
        mix(channel.to_bits() as u64);
    }
    mix(avp.map(|h| h.value()).unwrap_or(0));
    // The SDF atlas generation is not here: a growth or re-bake stales only
    // the memoized text (see `drop_stale_text`), not every entity.
    g
}

/// [`tess_memo_guard`] split by what each input reaches: `.0` the view box,
/// a viewport's style overrides and constraint shading (every entity), `.1`
/// the annotation scale and ANNOALLVISIBLE (annotation geometry only), `.2`
/// the background (block colours and lock fades, which bake it).
pub(super) fn tess_memo_guard_parts(
    view_aabb: Option<[f32; 4]>,
    anno: f32,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    bg: [f32; 4],
    avp: Option<Handle>,
    constraint_shading: bool,
) -> (u64, u64, u64) {
    let hash = |values: &[u64]| {
        values
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |g, &x| g.rotate_left(13) ^ x)
    };
    let mut hard: Vec<u64> = view_aabb
        .into_iter()
        .flatten()
        .map(|c| c.to_bits() as u64)
        .collect();
    hard.push(avp.map_or(0, |h| h.value()));
    hard.push(u64::from(constraint_shading));
    let anno = hash(&[
        anno.to_bits() as u64,
        annotation_scale_handle.map_or(0, |handle| handle.value()),
        u64::from(all_visible),
    ]);
    let bg = hash(&bg.map(|channel| channel.to_bits() as u64));
    (hash(&hard), anno, bg)
}

/// Whether a memoized entity's colours bake the background, past what
/// `resolve_colors_for_bg` redoes from each wire's raw colour: a fade toward
/// it on a locked layer, and anything drawn through the block cache, whose
/// raw colours already carry the inherited, faded result.
fn bakes_background(document: &Document, entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Insert(_)
            | EntityType::Dimension(_)
            | EntityType::MultiLeader(_)
            | EntityType::Table(_)
            | EntityType::Solid3D(_)
            | EntityType::Surface(_)
    ) || crate::entities::arch::places_blocks(entity)
        || crate::scene::view::render::layer_locked(document, entity)
}

/// Whether a wire's colours were adapted to the background with nothing kept
/// to redo it: no recorded raw colour, and a colour (or glyph colour)
/// `adapt_to_bg` swaps — pure black or white.
fn wire_bakes_background(wire: &WireModel) -> bool {
    let adaptable = |color: &[f32; 4]| color[..3] == [1.0; 3] || color[..3] == [0.0; 3];
    wire.bg_adapt.is_none()
        && (adaptable(&wire.color) || wire.text_verts.iter().any(|vertex| adaptable(&vertex.color)))
}

/// SDF glyph quads bake the atlas UV of each tile, so an atlas growth or
/// re-bake (which rescale / rewind every UV) makes memoized text address the
/// wrong tile: garbage on screen, and a silent miss in the PDF export's glyph
/// lookup (#385 under #347's conditions). When the generation `cell` was
/// built under moved, the runs carrying glyphs are dropped; the rest stay,
/// so a first open's atlas growth no longer re-tessellates the whole
/// drawing (#2164).
fn drop_stale_text(
    scene: &Scene,
    memo: &mut slot_table::MemoRuns,
    cell: &std::cell::Cell<u64>,
) {
    let now = crate::scene::text::sdf_atlas::generation();
    if cell.get() != now {
        memo.retain(|_, run| {
            scene
                .resolve_memo_run(run)
                .is_some_and(|hit| !hit.wires().iter().any(WireModel::has_text_geometry))
        });
        cell.set(now);
    }
}

/// A complex linetype bakes the viewport's PSLTSCALE factor into its wires, so
/// a new factor stales the memoized runs the dependency index files under
/// annotation geometry (complex-linetype users among them), not every entity.
fn drop_stale_complex_lt(
    scene: &Scene,
    memo: &mut slot_table::MemoRuns,
    cell: &std::cell::Cell<u64>,
) {
    let now = scene.viewport_complex_lt_guard();
    if cell.get() == now {
        return;
    }
    cell.set(now);
    if memo.is_empty() {
        return;
    }
    if scene.caches.dependency_index_cache.borrow().is_none() {
        let index = scene.rebuild_dependency_index();
        *scene.caches.dependency_index_cache.borrow_mut() = Some(Arc::new(index));
    }
    let before = memo.len();
    for handle in scene.caches.dependency_dirty.borrow().iter() {
        memo.remove(handle);
    }
    if let Some(index) = scene.caches.dependency_index_cache.borrow().as_ref() {
        for handle in index.annotation_wires.renders() {
            memo.remove(&handle);
        }
    }
    crate::perf_record!("[perf] memo-complex-lt-drop dropped={} of {before}", before - memo.len());
}

/// What [`Scene::tessellation_context`] resolves: the background colour, the
/// annotation scale and its handle, the block cache, and whether the layout
/// is a paper layout.
pub(super) type TessellationContext = (
    [f32; 4],
    f32,
    Option<Handle>,
    std::cell::OnceCell<Arc<cache::block_cache::BlockCache>>,
    bool,
);

impl Scene {
    /// Whether entity `e` renders as direct content of `block_handle` right now:
    /// visible (not invisible / hidden / on an off-or-frozen layer / frozen
    /// through the viewport) and owned by the block. Shared by the full resident
    /// build and the incremental patch so a changed entity is classified
    /// identically either way.
    pub(super) fn resident_entity_visible(
        &self,
        e: &EntityType,
        block_handle: Handle,
        frozen_layers: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> bool {
        self.resident_entity_visible_for_walk(
            e, block_handle, frozen_layers, annotation_scale_handle, all_visible, self.interaction_layer_walk(),
        )
    }

    pub(super) fn resident_entity_visible_for_walk(
        &self,
        e: &EntityType,
        block_handle: Handle,
        frozen_layers: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        layer_walk: Option<&HashSet<Handle>>,
    ) -> bool {
        let c = e.common();
        if self
            .tessellation
            .base_exclude
            .borrow()
            .as_ref()
            .is_some_and(|excluded| excluded.contains(&c.handle))
        {
            return false;
        }
        let layer = self.session.document.layers.get(&c.layer);
        if self.display_entity_invisible(c) {
            return false;
        }
        // Session-only Isolate / Hide and interactive replacement previews.
        if self.entity_temporarily_hidden(c.handle) {
            return false;
        }
        // Block/BlockEnd are block-defn sentinels, not drawable geometry.
        if matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            return false;
        }
        if (layer
            .map(|l| crate::scene::render_graph::layer_hides_entity(&self.session.document, e, l))
            .unwrap_or(false)
            // Session LAYWALK: in a walked space, layers outside the visible
            // set hide exactly like frozen ones — in memory, for this space only.
            || layer_walk.is_some_and(|walk| layer.is_some_and(|layer| !walk.contains(&layer.handle))))
            && !self.session.is_revealed(c.handle)
        {
            return false;
        }
        if let Some(frozen) = frozen_layers {
            if !frozen.is_empty() {
                if frozen.contains(&c.handle) {
                    return false;
                }
                if let Some(lh) = layer.map(|l| l.handle) {
                    if frozen.contains(&lh) {
                        return false;
                    }
                }
            }
        }
        if crate::scene::annotative::annotative_offscale_for(
            &self.session.document,
            c,
            annotation_scale_handle,
            all_visible,
        ) {
            return false;
        }
        self.belongs_to_visible_block(c.handle, c.owner_handle, block_handle)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn wires_for_block_culled(
        &self,
        block_handle: Handle,
        view_aabb: Option<[f32; 4]>,
        wpp: Option<f32>,
        frozen_layers: Option<&HashSet<Handle>>,
        anno_scale_override: Option<f32>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        style_viewport: Option<Handle>,
        only: Option<&HashSet<Handle>>,
    ) -> Vec<WireModel> {
        self.block_wires_and_points(
            block_handle,
            view_aabb,
            wpp,
            frozen_layers,
            anno_scale_override,
            annotation_scale_handle,
            all_visible,
            style_viewport,
            only,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn block_wires_and_points(
        &self,
        block_handle: Handle,
        view_aabb: Option<[f32; 4]>,
        wpp: Option<f32>,
        // Layers frozen specifically through the requesting viewport.
        // Hidden in addition to the document-level off / frozen flags.
        // `None` skips the per-viewport check (Model-space callers).
        frozen_layers: Option<&HashSet<Handle>>,
        // Paper-space content viewports compute their own annotation
        // scale from `vp_effective_scale`; the Model-space and paper-
        // sheet paths use `self.display_settings.annotation_scale` / 1.0 respectively.
        // `None` selects the default branch on `current_layout`.
        anno_scale_override: Option<f32>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        style_viewport: Option<Handle>,
        // Build only these entities — the same wires a full build would give
        // them, though not in document order — instead of the whole block.
        // View culling is not applied.
        only: Option<&HashSet<Handle>>,
        // Takes the block's plain points as a table; the wires then leave
        // them out.
        points: Option<&mut point_table::PointTable>,
    ) -> Vec<WireModel> {
        // Each INSERT tessellated below resolves its block's base point.
        let _owners = block_authoring::DictionaryOwners::publish(&self.session.document);
        // Skip diagnostic clock reads when PERF is disabled.
        let perf = crate::perf::enabled();
        let t_fn = perf.then(iced::time::Instant::now);

        self.ensure_sort_cache();
        let mut report = WiresReport {
            annotation_scale_handle,
            all_visible,
            ..Default::default()
        };

        let filter = BlockFilter::new(
            self,
            block_handle,
            frozen_layers,
            annotation_scale_handle,
            all_visible,
            style_viewport,
        );

        report.sort_cache_ms = crate::perf::elapsed_ms(t_fn);
        let t_visible = perf.then(iced::time::Instant::now);
        let (mut visible, path, candidates) = filter.visible(view_aabb, only, &mut report);
        report.visible_path = path;
        report.visible_candidates = candidates;
        report.visible_ms = crate::perf::elapsed_ms(t_visible);
        report.visible_count = visible.len();

        // Tessellate in parallel across all available CPU cores.
        let doc = &self.session.document;
        // Selection / hover highlight is NOT baked into tessellation. It is
        // applied per frame in the GPU xray overlay pass from the live
        // selection set (`Scene::selected` ∪ hover). Keeping `sel` empty here
        // makes the wire cache selection-independent, so picking an entity
        // bumps only `selection_generation` (cheap overlay refresh) instead of
        // `geometry_epoch` (a full model re-tessellation).
        let empty_sel: HashSet<Handle> = HashSet::default();
        let sel: &HashSet<Handle> = &empty_sel;
        // A paper-space content viewport renders MODEL block entities while
        // the user is sitting in a paper layout — that path expects
        // `world_offset` subtraction even though `current_layout != "Model"`.
        // Decide based on the block being tessellated, not the layout.
        let is_model_block = block_handle == self.model_space_block_handle();
        // The sheet's own viewports are drawn by which one is active.
        let avp = if is_model_block {
            self.model_style_viewport(style_viewport)
        } else {
            style_viewport.or(self.session.active_viewport)
        };
        // The reference-only designation set drives the wire stamp; captured
        // as a shared ref like `doc`/`sel` so the rayon workers can read it.
        let marks = self.session.visibility.marks();
        let fades = self.display_options();
        let bg = self.current_bg();
        let anno = self.effective_anno(anno_scale_override);
        // Content shown inside a paper-space viewport carries a scale override
        // or the PSLTSCALE factor; only there do complex linetypes ignore the
        // annotation scale.
        let paper = self.viewport_lt_for(anno_scale_override);
        let paper = paper.as_ref();
        let t_blk = perf.then(iced::time::Instant::now);
        // A first paper-space grip can be the first query at this sheet's
        // scale. Match the patch path: a sheet with only linework and
        // viewport borders does not need the model's block definitions.
        let needs_blocks =
            is_model_block || visible.iter().any(|e| self.tessellation_needs_cache(e));
        let blk_cache = needs_blocks.then(|| {
            self.block_cache_arc_for(annotation_scale_handle, all_visible, style_viewport)
        });
        report.blk_ms = crate::perf::elapsed_ms(t_blk);
        let blk_ref = blk_cache.as_deref();
        let build = WireBuild {
            doc,
            sel,
            avp,
            bg,
            anno,
            annotation_scale_handle,
            blk_ref,
            view_aabb,
            wpp,
            paper,
            marks,
            fades,
        };
        if let Some(points) = points {
            self.take_points(&build, &mut visible, points);
        }
        let memo = self.memo_for_build(is_model_block, frozen_layers, view_aabb);
        let t_build = perf.then(iced::time::Instant::now);
        let mut wires: Vec<WireModel> = if let Some(resident) = memo {
            let walked = filter.layer_walk.is_some();
            self.memoized_wires(&build, &visible, (resident, walked), all_visible, &mut report)
        } else {
            build.wires_of_all(&visible, &mut report)
        };

        self.section_displayed_wires(&filter, &build, only, &mut wires);
        if let Some(walk) = filter.layer_walk {
            wires = self.without_walked_out_members(wires, walk);
        }
        report.build_ms = crate::perf::elapsed_ms(t_build);

        // Resolve display colours for the live background. Memo hits were
        // built under whatever background was current then, misses under this
        // one; the pass recomputes both from their recorded raw colour, so a
        // mixed set lands in the same place either way.
        let t_colors = perf.then(iced::time::Instant::now);
        crate::scene::view::render::resolve_colors_for_bg(&mut wires, bg);
        self.shade_constraint_wires(block_handle, &mut wires);
        report.colors_ms = crate::perf::elapsed_ms(t_colors);

        let t_sort = perf.then(iced::time::Instant::now);
        report.sorted = self.sort_by_draw_order(block_handle, &mut wires);
        if perf {
            report.sort_ms = crate::perf::elapsed_ms(t_sort);
            report.wires = wires.len();
            report.memo_active = memo.is_some();
            report.avp = avp;
            report.anno = anno;
            report.record(crate::perf::elapsed_ms(t_fn));
        }
        wires
    }

    /// Resolve the active layout and annotation context for tessellation.
    ///
    /// This scans the drawing's objects for the annotation scale and for the
    /// current layout. A pass over many entities takes it one time, at its
    /// first entity, and gives it to [`Self::tessellate_one_in`].
    fn tessellation_context(&self) -> TessellationContext {
        #[cfg(any(test, feature = "test-hooks"))]
        TESSELLATION_CONTEXTS.with(|count| count.set(count.get() + 1));
        let (bg, anno, annotation_scale_handle, paper) = self.tessellation_style();
        (bg, anno, annotation_scale_handle, std::cell::OnceCell::new(), paper)
    }

    pub(super) fn tessellation_style(&self) -> ([f32; 4], f32, Option<Handle>, bool) {
        let is_model = self.session.current_layout == "Model";
        let bg = if is_model {
            self.view_state.bg_color
        } else {
            self.view_state.paper_bg_color
        };
        let anno = if is_model {
            self.display_settings.annotation_scale
        } else if let Some(viewport) = self.session.active_viewport {
            self.viewport_annotation_multiplier(viewport)
        } else {
            1.0
        };
        let annotation_scale_handle = if is_model {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        } else if let Some(viewport) = self.session.active_viewport {
            self.viewport_scale_handle(viewport)
        } else {
            self.session.paper_annotation_scale_handle()
        };
        (bg, anno, annotation_scale_handle, !is_model)
    }

    pub(super) fn tessellate_one(&self, e: &EntityType) -> Vec<WireModel> {
        self.tessellate_one_in(&std::cell::OnceCell::new(), e)
    }

    /// [`Self::tessellate_one`] for a pass over many entities: the first call
    /// resolves the context into `context` and the later calls use it. The
    /// scene cannot change during the pass, so the context stays correct. A
    /// pass that tessellates nothing resolves nothing, as before.
    pub(super) fn tessellate_one_in(
        &self,
        context: &std::cell::OnceCell<TessellationContext>,
        e: &EntityType,
    ) -> Vec<WireModel> {
        let (bg, anno, annotation_scale_handle, blk_cache, paper) =
            context.get_or_init(|| self.tessellation_context());
        let (bg, anno, annotation_scale_handle, paper) =
            (*bg, *anno, *annotation_scale_handle, *paper);
        let blk_cache = self.tessellation_needs_cache(e).then(|| {
            blk_cache.get_or_init(|| {
                self.block_cache_arc_for(
                    annotation_scale_handle,
                    self.annotation_all_visible(),
                    self.session.active_viewport,
                )
            }).as_ref()
        });
        // tessellate_one is used for one-off lookups (hit test, properties).
        // Skip culling here so the caller always gets the full geometry.
        let viewport_lt = paper.then_some(1.0).map(viewport_walk::ViewportLt::plain);
        let mut wires = tessellate_entity_in(
            &self.session.document,
            &self.session.selection_set.selected,
            self.session.active_viewport,
            bg,
            anno,
            annotation_scale_handle,
            e,
            blk_cache,
            None,
            None,
            viewport_lt.as_ref(),
            self.session.visibility.marks(),
            self.display_options(),
        );
        // Same solid-corner snaps as the resident paths, so one-off consumers
        // (overlay changed-wires, edit previews) agree with hit-test/snap.
        self.attach_solid_snaps(e.common().handle, &mut wires);
        self.shade_constraint_wires(e.common().owner_handle, &mut wires);
        wires
    }

    /// The wires of many objects, in order, as [`Self::tessellate_one_in`]
    /// gives them one by one. A long list is worked out on all cores: a block
    /// holding tens of thousands of objects takes seconds on one.
    pub(super) fn tessellate_all(&self, entities: &[&EntityType]) -> Vec<WireModel> {
        self.tessellate_all_with_block(entities, None)
    }

    pub(super) fn tessellate_all_with_block(&self, entities: &[&EntityType], isolated: Option<&str>) -> Vec<WireModel> {
        const MIN_PARALLEL: usize = 256;
        if entities.is_empty() {
            return Vec::new();
        }
        let context = self.tessellation_context();
        let (bg, anno, annotation_scale_handle, blk_cache, paper) = &context;
        if entities.iter().any(|e| self.tessellation_needs_cache(e)) {
            let cache = if let Some(name) = isolated {
                // A thumbnail has no depth test. Its references need only
                // the definitions reachable from this block.
                Arc::new(cache::block_cache::BlockCache::build_for_block(
                    &self.session.document,
                    name,
                    cache::block_cache::BlockBuild {
                        anno_scale: 1.0,
                        annotation_scale_handle: *annotation_scale_handle,
                        all_visible: self.annotation_all_visible(),
                        bg_color: *bg,
                        viewport: self.session.active_viewport,
                        depth_map: &Default::default(),
                        display_options: self.display_options(),
                    },
                ))
            } else {
                self.block_cache_arc_for(
                    *annotation_scale_handle,
                    self.annotation_all_visible(),
                    self.session.active_viewport,
                )
            };
            let _ = blk_cache.set(cache);
        }
        if entities.len() < MIN_PARALLEL {
            let context = std::cell::OnceCell::from(context);
            return entities.iter().flat_map(|e| self.tessellate_one_in(&context, e)).collect();
        }
        use crate::par::prelude::*;
        let (bg, anno, annotation_scale_handle, paper) = (*bg, *anno, *annotation_scale_handle, *paper);
        let blk_cache = blk_cache.get().map(Arc::as_ref);
        let document = &self.session.document;
        let selected = &self.session.selection_set.selected;
        let active_viewport = self.session.active_viewport;
        let marks = self.session.visibility.marks();
        let viewport_lt = paper.then_some(1.0).map(viewport_walk::ViewportLt::plain);
        let display_options = self.display_options();
        let mut tessellated: Vec<Vec<WireModel>> = entities
            .par_iter()
            .map(|e| {
                tessellate_entity_in(
                    document,
                    selected,
                    active_viewport,
                    bg,
                    anno,
                    annotation_scale_handle,
                    e,
                    blk_cache.filter(|cache| {
                        entity_uses_block_cache(e) || cache.refedit_placements.is_some()
                    }),
                    None,
                    None,
                    viewport_lt.as_ref(),
                    marks,
                    display_options,
                )
            })
            .collect();
        for (e, wires) in entities.iter().zip(&mut tessellated) {
            self.attach_solid_snaps(e.common().handle, wires);
            self.shade_constraint_wires(e.common().owner_handle, wires);
        }
        tessellated.into_iter().flatten().collect()
    }
}
