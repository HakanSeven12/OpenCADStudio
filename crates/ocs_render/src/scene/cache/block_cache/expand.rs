//! Placing a definition: an insert and the inserts nested in it.

use super::*;
use crate::scene::convert::tess::BlockObjectStyle;

/// The style an INSERT is drawn in, and the view it is drawn for.
#[derive(Clone, Copy)]
pub struct InsertDraw {
    pub style: BlockObjectStyle,
    pub selected: bool,
    pub pslt_factor: f32,
    /// World-space XY view AABB (with world_offset already subtracted, so the
    /// comparison is in the same f32 space as emitted wires). `None` disables
    /// frustum culling — every cached sub is emitted.
    pub view_aabb: Option<[f32; 4]>,
    /// World units per screen pixel. When `Some`, wires whose AABB projects
    /// smaller than `MIN_PIXEL_SIZE` get skipped entirely (LOD).
    pub world_per_pixel: Option<f32>,
    /// True when `ins.block_name` resolves to an xref BlockRecord. All emitted
    /// colors are faded toward `bg_color` so xrefs are visually distinguishable
    /// from native content.
    pub is_xref: bool,
    pub bg_color: [f32; 4],
    /// Current annotation scale. An annotative block scales as one uniform unit
    /// about its insertion point; a non-annotative block is unaffected.
    pub anno_scale: f32,
    pub scale_policy: crate::scene::BlockScalePolicy,
    /// Dimension picture blocks store definition POINTs at their root. They are
    /// metadata, not visible geometry; nested POINTs remain regular block data.
    pub suppress_root_points: bool,
    /// The annotation ratio a child's complex linetype bakes in
    /// (`tess::complex_linetype_anno`).
    pub complex_lt_anno: f32,
    pub display_options: DisplayOptions,
}

impl InsertDraw {
    /// The whole insert, not selected, at annotation scale 1.
    pub fn new(style: BlockObjectStyle, bg_color: [f32; 4]) -> Self {
        Self {
            style,
            selected: false,
            pslt_factor: 1.0,
            view_aabb: None,
            world_per_pixel: None,
            is_xref: false,
            bg_color,
            anno_scale: 1.0,
            scale_policy: crate::scene::BlockScalePolicy::FromInsert,
            suppress_root_points: false,
            complex_lt_anno: 1.0,
            display_options: Default::default(),
        }
    }
}

/// Expand one top-level INSERT into world-space WireModels via the cache.
///
/// Returns `None` if no defn is cached for `ins.block_name`. Returns
/// `Some(empty)` if the defn exists but is empty.
pub fn expand_insert(
    doc: &Document,
    cache: &BlockCache,
    ins: &document::entities::Insert,
    ins_handle: Handle,
    draw: &InsertDraw,
) -> Option<Vec<WireModel>> {
    let defn = cache.defn(&ins.block_name)?;
    let style = draw.style;
    expand_insert_with_defn(
        doc,
        cache,
        defn,
        ins,
        ins_handle,
        style.color,
        style.aci,
        style.pattern_length,
        style.pattern,
        style.line_weight_px,
        style.layer,
        style.layer_aci,
        style.layer_plottable,
        draw.selected,
        draw.pslt_factor,
        draw.view_aabb,
        draw.world_per_pixel,
        draw.is_xref,
        draw.bg_color,
        draw.anno_scale,
        draw.scale_policy,
        draw.suppress_root_points,
        draw.complex_lt_anno,
        draw.display_options,
    )
}

/// The complex linetypes `ins` hands its children for ByBlock and for ByLayer
/// on layer 0.
#[allow(clippy::type_complexity)]
fn inherited_linetypes(
    doc: &Document,
    cache: &BlockCache,
    ins: &document::entities::Insert,
) -> (Option<Arc<NamedComplexLinetype>>, Option<Arc<NamedComplexLinetype>>) {
    if cache.complex_possible {
        (
            named_complex_linetype(
                doc,
                crate::scene::view::render::linetype_name_for_common_viewport(
                    doc,
                    &ins.common,
                    cache.viewport,
                ),
            ),
            named_complex_linetype(
                doc,
                crate::scene::view::render::layer_linetype_name_for_viewport(
                    doc,
                    &ins.common.layer,
                    cache.viewport,
                ),
            ),
        )
    } else {
        (None, None)
    }
}

/// Draws the walked complex linetypes of one reference, on any thread.
pub type InsertWalks = Box<dyn FnOnce() -> Vec<WireModel> + Send>;

/// The part of [`expand_insert_with_defn`] that follows the linetype scale
/// ([`WireStyle::follows_scale`]) and nothing else, as work that holds all it
/// needs: a viewport at rest at a new scale has it done on a worker. `None`
/// for an array, and for a reference whose copies share a prototype.
///
/// [`WireStyle::follows_scale`]: crate::display::wire_model::WireStyle::follows_scale
#[allow(clippy::too_many_arguments)]
pub fn insert_walks(
    doc: &Document,
    cache: &Arc<BlockCache>,
    ins: &document::entities::Insert,
    ins_handle: Handle,
    ins_color: [f32; 4],
    ins_aci: u8,
    ins_pat_len: f32,
    ins_pat: [f32; 8],
    ins_lw_px: f32,
    ins_layer: crate::scene::view::render::InheritStyle,
    ins_layer_aci: u8,
    ins_layer_plottable: bool,
    bg_color: [f32; 4],
    anno_scale: f32,
    complex_lt_anno: f32,
    display_options: DisplayOptions,
) -> Option<InsertWalks> {
    let defn = Arc::clone(cache.defn(&ins.block_name)?);
    let shares_prototype = cache.prototypes_enabled
        && defn.is_prototype
        && !defn.has_masks
        && !crate::scene::block_construction::is_construction(&ins.common);
    if shares_prototype || crate::scene::render_graph::array_offsets(ins).len() != 1 {
        return None;
    }
    let (ins_complex, l0_complex) = inherited_linetypes(doc, cache, ins);
    let xform = crate::scene::render_graph::insert_transform_with_policy(
        doc,
        ins,
        anno_scale,
        crate::scene::BlockScalePolicy::default(),
    );
    let name = crate::display::wire_model::WireName::from_handle(ins_handle);
    let insert_layer_locked =
        crate::scene::view::render::layer_locked_by_name(doc, &ins.common.layer);
    let inherited_layer = (!crate::scene::view::render::is_effective_layer_zero(&ins.common.layer))
        .then(|| Arc::from(ins.common.layer.as_str()));
    let block_name = ins.block_name.clone();
    let cache = Arc::clone(cache);
    Some(Box::new(move || {
        let ctx = ExpandCtx {
            cache: &cache,
            ins_color,
            ins_aci,
            ins_pat_len,
            ins_pat,
            ins_lw_px,
            l0: ins_layer,
            l0_aci: ins_layer_aci,
            l0_plottable: ins_layer_plottable,
            inherited_layer,
            container_layers: None,
            plot_visible: ins_layer_plottable,
            selected: false,
            pslt_factor: 1.0,
            view_aabb: None,
            world_per_pixel: None,
            is_xref: defn.is_xref,
            bg_color,
            display_options,
            insert_layer_locked,
            ins_complex,
            l0_complex,
            complex_lt_anno,
            walks_only: true,
        };
        let mut batches = Batches::default();
        let mut visited = vec![block_name];
        expand_defn(
            &defn,
            &xform,
            &ctx,
            &mut batches,
            &mut visited,
            0,
            false,
            (0.0, 1.0),
            None,
        );
        batches.finalize(&name, false, bg_color)
    }))
}

/// Expand one top-level INSERT using an already-resolved [`BlockDefn`].
#[allow(clippy::too_many_arguments)]
pub fn expand_insert_with_defn(
    doc: &Document,
    cache: &BlockCache,
    defn: &Arc<BlockDefn>,
    ins: &document::entities::Insert,
    ins_handle: Handle,
    ins_resolved_color: [f32; 4],
    ins_aci: u8,
    ins_pat_len: f32,
    ins_pat: [f32; 8],
    ins_lw_px: f32,
    ins_layer: crate::scene::view::render::InheritStyle,
    ins_layer_aci: u8,
    ins_layer_plottable: bool,
    selected: bool,
    pslt_factor: f32,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    is_xref: bool,
    bg_color: [f32; 4],
    anno_scale: f32,
    scale_policy: crate::scene::BlockScalePolicy,
    suppress_root_points: bool,
    complex_lt_anno: f32,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Option<Vec<WireModel>> {
    expand_insert_with_clip(
        doc,
        cache,
        defn,
        ins,
        ins_handle,
        ins_resolved_color,
        ins_aci,
        ins_pat_len,
        ins_pat,
        ins_lw_px,
        ins_layer,
        ins_layer_aci,
        ins_layer_plottable,
        selected,
        pslt_factor,
        view_aabb,
        world_per_pixel,
        is_xref,
        bg_color,
        anno_scale,
        scale_policy,
        suppress_root_points,
        complex_lt_anno,
        display_options,
        None,
    )
}

/// One top-level insert at its place: where its cells are, and how its wires
/// are named and cut.
struct PlacedInsert<'a> {
    doc: &'a Document,
    ins: &'a document::entities::Insert,
    defn: &'a BlockDefn,
    anno_scale: f32,
    scale_policy: crate::scene::BlockScalePolicy,
    xform: Transform,
    /// The nested reference a block edit opened, drawn in the place of the
    /// insert: its parent already has the array cells.
    in_refedit: bool,
    offsets: Vec<[f64; 3]>,
    name: crate::display::wire_model::WireName,
    inherited_layer: Option<&'a str>,
    suppress_root_points: bool,
    clip: Option<&'a crate::scene::pick::xclip::Clip>,
}

impl PlacedInsert<'_> {
    fn cell_xform(&self, offset: &[f64; 3]) -> Transform {
        crate::scene::render_graph::insert_instance_transform(
            self.doc,
            self.ins,
            *offset,
            self.anno_scale,
            self.scale_policy,
        )
    }

    /// Whether the whole insert is outside the view, or too small to see in it.
    fn is_culled(&self, view_aabb: Option<[f32; 4]>, world_per_pixel: Option<f32>) -> bool {
        if self.in_refedit || (view_aabb.is_none() && world_per_pixel.is_none()) {
            return false;
        }
        let defn = self.defn;
        let bounds = self.offsets.iter().fold([0.0_f32; 4], |bounds, offset| {
            aabb_union(
                bounds,
                transform_aabb_xy(defn.metrics.aabb_local, &self.cell_xform(offset)),
            )
        });
        view_aabb.is_some_and(|view| aabb_disjoint_xy(bounds, view))
            || world_per_pixel.is_some_and(|wpp| {
                !defn.metrics.has_point_marker && aabb_pixel_size(bounds, wpp) < MIN_PIXEL_SIZE
            })
    }

    fn finish(&self, mut wires: Vec<WireModel>) -> Vec<WireModel> {
        if let Some(clip) = self.clip {
            clip.clip_wires(&mut wires);
        }
        wires
    }

    /// Every cell but the first as a copy of `cached`.
    fn append_other_cells(
        &self,
        cached: &CachedExpansion,
        selected: bool,
        wires: &mut Vec<WireModel>,
    ) {
        for offset in self.offsets.iter().skip(1) {
            cached.append_instance(
                transform_translation(&self.cell_xform(offset)),
                &self.name,
                selected,
                wires,
            );
        }
    }

    fn instantiate(&self, cached: &CachedExpansion, selected: bool) -> Vec<WireModel> {
        let mut wires = Vec::new();
        cached.append_instance(transform_translation(&self.xform), &self.name, selected, &mut wires);
        self.append_other_cells(cached, selected, &mut wires);
        wires
    }

    fn proto_key<'k>(&'k self, numeric: ProtoNumericKey, ctx: &'k ExpandCtx<'_>) -> ProtoKeyRef<'k> {
        ProtoKeyRef {
            numeric,
            inherited_layer: self.inherited_layer,
            ins_complex: ctx.ins_complex.as_ref().map(|lt| lt.name.as_str()),
            l0_complex: ctx.l0_complex.as_ref().map(|lt| lt.name.as_str()),
        }
    }

    /// The groups a clipped root sorts its nested prototypes into, when it is
    /// large enough to be worth it.
    fn clip_groups<'g>(&self, ctx: &ExpandCtx<'g>, can_prototype: bool) -> Option<ClipGroups<'g>> {
        let Self { defn, .. } = *self;
        // A cached prototype or an array must remain whole for the other
        // placements. Only the single-use root can clip during expansion.
        self.clip
            .is_some_and(|clip| {
                !cfg!(target_arch = "wasm32")
                    && clip.is_area()
                    && ctx.is_xref
                    && defn.has_nested
                    && defn.subs.len() >= 8192
                    && !can_prototype
                    && self.offsets.len() == 1
                    && !crate::scene::Scene::low_memory_viewing()
            })
            .then(ClipGroups::default)
    }

    /// The insert's wires. `ctx` comes without its inherited layer, which only
    /// an insert no prototype already holds needs.
    fn expand(&self, mut ctx: ExpandCtx<'_>) -> Vec<WireModel> {
        let Self { ins, defn, inherited_layer, suppress_root_points, clip, .. } = *self;
        let selected = ctx.selected;
        // Mask-bearing blocks must not reuse translated GPU prototypes: ordinary
        // strokes and wipeout fills have different upload paths. Their shared
        // source_id plus per-copy translated geometry can make a moved INSERT
        // display stale wipeout geometry or disappear as the view changes.
        // Expand these from their definition until both GPU paths share a
        // verified identical instancing convention.
        let can_prototype = ctx.cache.prototypes_enabled
            && defn.is_prototype
            && !defn.has_masks
            && !crate::scene::block_construction::is_construction(&ins.common);
        let proto_slot: Arc<std::sync::Mutex<Option<Arc<CachedExpansion>>>>;
        let mut proto_guard: Option<std::sync::MutexGuard<'_, Option<Arc<CachedExpansion>>>> = None;
        let mut proto_lookup: Option<(u64, ProtoNumericKey)> = None;
        if can_prototype {
            let numeric =
                proto_numeric_key(&self.xform, &ctx, self.anno_scale, suppress_root_points);
            let key = self.proto_key(numeric, &ctx);
            let hash = key.hash_u64();
            if let Some(cached) = defn.prototypes.get_ready(hash, key) {
                return self.finish(self.instantiate(&cached, selected));
            }
            match defn.prototypes.acquire_or_get(hash, key) {
                ProtoAcquire::Ready(cached) => {
                    return self.finish(self.instantiate(&cached, selected));
                }
                ProtoAcquire::InFlight(slot) => {
                    proto_slot = slot;
                    let guard = proto_slot
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if let Some(cached) = guard.as_ref().cloned() {
                        drop(guard);
                        return self.finish(self.instantiate(&cached, selected));
                    }
                    proto_guard = Some(guard);
                    proto_lookup = Some((hash, numeric));
                }
            }
        }
        let mut batches = Batches::default();
        let mut visited = if self.in_refedit {
            Vec::new()
        } else {
            vec![ins.block_name.clone()]
        };
        ctx.inherited_layer = inherited_layer.map(Arc::from);
        let mut groups = self.clip_groups(&ctx, can_prototype);
        expand_defn(
            defn,
            &self.xform,
            &ctx,
            &mut batches,
            &mut visited,
            0,
            suppress_root_points,
            (0.0, 1.0),
            groups.as_mut(),
        );
        if let Some((clip, groups)) = clip.zip(groups) {
            let extra = std::mem::take(&mut batches.extra_wires);
            let mut wires = batches.finalize(&self.name, selected, ctx.bg_color);
            clip.clip_wires(&mut wires);
            let clipped = groups.finish(&ins.block_name, clip, extra);
            append_extra_wires(&mut wires, clipped, &self.name, selected);
            return wires;
        }
        let mut wires = batches.finalize(&self.name, selected, ctx.bg_color);
        if proto_guard.is_some() || self.offsets.len() > 1 {
            let translation = transform_translation(&self.xform);
            tag_instances(&mut wires, translation);
            let cached = Arc::new(CachedExpansion::new(translation, &wires));
            if let Some(mut guard) = proto_guard {
                *guard = Some(Arc::clone(&cached));
                drop(guard);
                if let Some((hash, numeric)) = proto_lookup {
                    let key = self.proto_key(numeric, &ctx);
                    defn.prototypes.mark_ready(hash, key, Arc::clone(&cached));
                }
            }
            self.append_other_cells(&cached, selected, &mut wires);
        }
        self.finish(wires)
    }
}

/// Make each wire a source its copies are drawn from.
fn tag_instances(wires: &mut [WireModel], translation: [f64; 3]) {
    for wire in wires {
        if !is_standalone_analytical_curve(wire) && wire.render_instance.is_none() {
            wire.render_instance = Some(Box::new(crate::display::instance_model::RenderInstance {
                source_id: crate::display::instance_model::next_source_id(),
                translation,
            }));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::scene) fn expand_insert_with_clip(
    doc: &Document,
    cache: &BlockCache,
    defn: &Arc<BlockDefn>,
    ins: &document::entities::Insert,
    ins_handle: Handle,
    ins_resolved_color: [f32; 4],
    ins_aci: u8,
    ins_pat_len: f32,
    ins_pat: [f32; 8],
    ins_lw_px: f32,
    ins_layer: crate::scene::view::render::InheritStyle,
    ins_layer_aci: u8,
    ins_layer_plottable: bool,
    selected: bool,
    pslt_factor: f32,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    is_xref: bool,
    bg_color: [f32; 4],
    anno_scale: f32,
    scale_policy: crate::scene::BlockScalePolicy,
    suppress_root_points: bool,
    complex_lt_anno: f32,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
    clip: Option<&crate::scene::pick::xclip::Clip>,
) -> Option<Vec<WireModel>> {
    let (ins_complex, l0_complex) = inherited_linetypes(doc, cache, ins);
    let xform = crate::scene::render_graph::insert_transform_with_policy(
        doc,
        ins,
        anno_scale,
        scale_policy,
    );
    let name = crate::display::wire_model::WireName::from_handle(ins_handle);
    let insert_layer_locked =
        crate::scene::view::render::layer_locked_by_name(doc, &ins.common.layer);
    let inherited_layer = (!crate::scene::view::render::is_effective_layer_zero(&ins.common.layer))
        .then_some(ins.common.layer.as_str());
    let placed = cache.refedit_parent(doc, ins_handle, ins, bg_color, display_options);
    let (xform, defn) = match &placed {
        Some((parent, root)) => (*parent, root),
        None => (xform, defn.as_ref()),
    };
    let offsets = if placed.is_some() {
        // The nested reference already has the array cells.
        vec![[0.0; 3]]
    } else {
        crate::scene::render_graph::array_offsets(ins)
    };
    let placed_insert = PlacedInsert {
        doc,
        ins,
        defn,
        anno_scale,
        scale_policy,
        xform,
        in_refedit: placed.is_some(),
        offsets,
        name,
        inherited_layer,
        suppress_root_points,
        clip,
    };
    if placed_insert.is_culled(view_aabb, world_per_pixel) {
        return Some(Vec::new());
    }
    Some(placed_insert.expand(ExpandCtx {
        cache,
        ins_color: ins_resolved_color,
        ins_aci,
        ins_pat_len,
        ins_pat,
        ins_lw_px,
        l0: ins_layer,
        l0_aci: ins_layer_aci,
        l0_plottable: ins_layer_plottable,
        inherited_layer: None,
        container_layers: None,
        plot_visible: ins_layer_plottable,
        selected,
        pslt_factor,
        view_aabb: None,
        world_per_pixel: None,
        is_xref,
        bg_color,
        display_options,
        insert_layer_locked,
        ins_complex,
        l0_complex,
        complex_lt_anno,
        walks_only: false,
    }))
}

fn transform_translation(transform: &Transform) -> [f64; 3] {
    [
        transform.matrix.m[0][3],
        transform.matrix.m[1][3],
        transform.matrix.m[2][3],
    ]
}

fn proto_numeric_key(
    transform: &Transform,
    ctx: &ExpandCtx<'_>,
    anno_scale: f32,
    suppress_root_points: bool,
) -> ProtoNumericKey {
    let ExpandCtx { ins_pat_len, ins_lw_px, l0: ins_layer, pslt_factor, display_options, .. } = *ctx;
    let matrix = &transform.matrix.m;
    let flags = (ctx.l0_plottable as u8)
        | ((ctx.insert_layer_locked as u8) << 1)
        | ((ctx.selected as u8) << 2)
        | ((ctx.is_xref as u8) << 3)
        | ((suppress_root_points as u8) << 4)
        | ((ins_layer.off as u8) << 5);
    ProtoNumericKey {
        linear: [
            matrix[0][0].to_bits(),
            matrix[0][1].to_bits(),
            matrix[0][2].to_bits(),
            matrix[1][0].to_bits(),
            matrix[1][1].to_bits(),
            matrix[1][2].to_bits(),
            matrix[2][0].to_bits(),
            matrix[2][1].to_bits(),
            matrix[2][2].to_bits(),
        ],
        ins_color: ctx.ins_color.map(f32::to_bits),
        ins_pat_len: ins_pat_len.to_bits(),
        ins_pat: ctx.ins_pat.map(f32::to_bits),
        ins_lw_px: ins_lw_px.to_bits(),
        layer_color: ins_layer.color.map(f32::to_bits),
        layer_pat_len: ins_layer.pat_len.to_bits(),
        layer_pat: ins_layer.pat.map(f32::to_bits),
        layer_lw_px: ins_layer.lw_px.to_bits(),
        pslt_factor: pslt_factor.to_bits(),
        bg_color: ctx.bg_color.map(f32::to_bits),
        anno_scale: anno_scale.to_bits(),
        complex_lt_anno: ctx.complex_lt_anno.to_bits(),
        fades: [display_options.xref, display_options.layer_lock, display_options.refedit],
        ins_aci: ctx.ins_aci,
        layer_aci: ctx.l0_aci,
        flags,
    }
}

pub use crate::display::instance_model::translated_prototype_wire;

fn aabb_pixel_size(local_aabb: [f32; 4], world_per_pixel: f32) -> f32 {
    let w = (local_aabb[2] - local_aabb[0]).abs();
    let h = (local_aabb[3] - local_aabb[1]).abs();
    w.max(h) / world_per_pixel
}

pub(super) fn stubbable(wire: &WireModel) -> bool {
    // A shared prototype is one wire to whoever filters by wire: a walked
    // complex linetype stays a wire of its own, so a view can draw it alone.
    if wire.follows_scale() {
        return false;
    }
    let analytical = wire.render_instance.is_none()
        && wire.pick_tris.is_empty()
        && (crate::scene::pipeline::circle_gpu::can_extract_circle_instances(wire)
            || crate::scene::pipeline::ellipse_gpu::can_extract_ellipse_instances(wire));
    crate::display::instance_model::stubbable(wire, analytical)
}

fn is_standalone_analytical_curve(wire: &WireModel) -> bool {
    wire.tangent_geoms.len() == 1
        && wire.fill_tris.is_empty()
        && wire.pick_tris.is_empty()
        && wire.text_verts.is_empty()
        && matches!(
            wire.tangent_geoms[0],
            TangentGeom::Circle { .. }
                | TangentGeom::PlanarCircle { .. }
                | TangentGeom::Arc { .. }
                | TangentGeom::PlanarEllipse { .. }
        )
}

#[derive(Clone)]
pub(super) struct ExpandCtx<'a> {
    pub(super) cache: &'a BlockCache,
    pub(super) ins_color: [f32; 4],
    pub(super) ins_aci: u8,
    pub(super) ins_pat_len: f32,
    pub(super) ins_pat: [f32; 8],
    pub(super) ins_lw_px: f32,
    /// Layer-0 inheritance target — the current INSERT's *layer* style, used
    /// for child wires on layer "0" whose properties are ByLayer.
    pub(super) l0: crate::scene::view::render::InheritStyle,
    pub(super) l0_aci: u8,
    pub(super) l0_plottable: bool,
    /// Nearest nonzero INSERT layer inherited by Layer-0 descendants.
    pub(super) inherited_layer: Option<Arc<str>>,
    /// The nonzero layers of the nested references (block references and
    /// dimension pictures) between the expanded INSERT and this level,
    /// outermost first. See `WireStyle::container_layers`.
    pub(super) container_layers: Option<Arc<[Arc<str>]>>,
    pub(super) plot_visible: bool,
    pub(super) selected: bool,
    pub(super) pslt_factor: f32,
    // World-space XY view AABB (post world_offset). `None` = no culling.
    pub(super) view_aabb: Option<[f32; 4]>,
    // World units per screen pixel. `None` = no pixel-size LOD.
    pub(super) world_per_pixel: Option<f32>,
    // True when this expansion descends from an xref INSERT. Causes emitted
    // colors to be faded toward `bg_color` so the user can tell at a glance
    // which geometry comes from an external reference.
    pub(super) is_xref: bool,
    pub(super) bg_color: [f32; 4],
    /// The profile's fade ratios (XDWGFADECTL for `is_xref`).
    pub(super) display_options: DisplayOptions,
    /// True when the current INSERT is on a locked layer.
    pub(super) insert_layer_locked: bool,
    /// The linetypes this INSERT's children inherit when they are complex:
    /// ByBlock takes `ins_complex`, a layer-0 ByLayer child takes `l0_complex`.
    pub(super) ins_complex: Option<Arc<NamedComplexLinetype>>,
    pub(super) l0_complex: Option<Arc<NamedComplexLinetype>>,
    pub(super) complex_lt_anno: f32,
    /// Only the walked complex linetypes ([`insert_walks`]).
    pub(super) walks_only: bool,
}

impl<'a> ExpandCtx<'a> {
    /// The context of a reference nested in this one.
    fn nested(&self, nref: &NestedRef) -> ExpandCtx<'a> {
        let ctx = self;
        let parent_style = crate::scene::render_graph::BlockStyle {
            insert: (
                ctx.ins_color,
                ctx.ins_pat_len,
                ctx.ins_pat,
                ctx.ins_lw_px,
                ctx.ins_aci,
            ),
            layer0: ctx.l0,
            layer0_aci: ctx.l0_aci,
        };
        let mut nested_style = nref.style.resolve(parent_style);
        // A reference on a locked layer, or inside one, fades the
        // colours its members inherit (ByBlock, layer 0), as the outer
        // reference's are faded: once, so not what it takes from a
        // holder already faded.
        if !ctx.selected && (ctx.insert_layer_locked || nref.layer_locked) {
            let fade = |color: [f32; 4]| {
                layer_lock_fade(
                    crate::scene::view::render::adapt_to_bg(color, ctx.bg_color),
                    ctx.bg_color,
                    ctx.display_options,
                )
            };
            if !(ctx.insert_layer_locked && nref.style.inherits_color()) {
                nested_style.insert.0 = fade(nested_style.insert.0);
            }
            if !(ctx.insert_layer_locked && nref.style.inherits_layer0()) {
                nested_style.layer0.color = fade(nested_style.layer0.color);
            }
        }
        let (ins_complex, l0_complex) = nref
            .complex_style
            .resolve(&ctx.ins_complex, &ctx.l0_complex);
        let nested_layer_plottable = if nref.plot_l0 {
            ctx.l0_plottable
        } else {
            nref.plot_visible
        };
        ExpandCtx {
            cache: ctx.cache,
            ins_color: nested_style.insert.0,
            ins_aci: nested_style.insert.4,
            ins_pat_len: nested_style.insert.1,
            ins_pat: nested_style.insert.2,
            ins_lw_px: nested_style.insert.3,
            l0: nested_style.layer0,
            l0_aci: nested_style.layer0_aci,
            l0_plottable: nested_layer_plottable,
            inherited_layer: if nref.plot_l0 {
                ctx.inherited_layer.clone()
            } else {
                Some(Arc::clone(&nref.source_layer))
            },
            // A reference on layer 0 shows on the layer it inherits,
            // which is already the outer reference's.
            container_layers: if nref.plot_l0 {
                ctx.container_layers.clone()
            } else {
                Some(with_container_layer(
                    ctx.container_layers.as_deref(),
                    &nref.source_layer,
                ))
            },
            plot_visible: ctx.plot_visible && nested_layer_plottable,
            selected: ctx.selected,
            pslt_factor: ctx.pslt_factor,
            view_aabb: ctx.view_aabb,
            world_per_pixel: ctx.world_per_pixel,
            is_xref: ctx.is_xref,
            bg_color: ctx.bg_color,
            display_options: ctx.display_options,
            insert_layer_locked: ctx.insert_layer_locked || nref.layer_locked,
            ins_complex,
            l0_complex,
            complex_lt_anno: ctx.complex_lt_anno,
            walks_only: ctx.walks_only,
        }
    }

    /// Whether geometry in the box is outside the view, or too small to see.
    fn culls(&self, bounds: [f32; 4]) -> bool {
        self.view_aabb.is_some_and(|view| aabb_disjoint_xy(bounds, view))
            || self
                .world_per_pixel
                .is_some_and(|wpp| aabb_pixel_size(bounds, wpp) < MIN_PIXEL_SIZE)
    }
}

fn push_complex_key(
    key: &mut Vec<u32>,
    ins_complex: &Option<Arc<NamedComplexLinetype>>,
    l0_complex: &Option<Arc<NamedComplexLinetype>>,
    complex_lt_anno: f32,
) {
    key.push(complex_lt_anno.to_bits());
    for linetype in [ins_complex, l0_complex] {
        key.push(u32::MAX);
        if let Some(linetype) = linetype {
            key.extend(linetype.name.chars().map(u32::from));
        }
    }
}

/// `outer` followed by `layer`: the layers a nested reference's members are
/// drawn through.
fn with_container_layer(outer: Option<&[Arc<str>]>, layer: &Arc<str>) -> Arc<[Arc<str>]> {
    outer
        .into_iter()
        .flatten()
        .cloned()
        .chain(std::iter::once(Arc::clone(layer)))
        .collect()
}

fn nested_prototype_key(
    block_name: &str,
    transform: &Transform,
    ctx: &ExpandCtx<'_>,
    depth_scale: f32,
    suppress_root_points: bool,
) -> NestedPrototypeKey {
    let matrix = &transform.matrix.m;
    let linear = [
        matrix[0][0].to_bits(),
        matrix[0][1].to_bits(),
        matrix[0][2].to_bits(),
        matrix[1][0].to_bits(),
        matrix[1][1].to_bits(),
        matrix[1][2].to_bits(),
        matrix[2][0].to_bits(),
        matrix[2][1].to_bits(),
        matrix[2][2].to_bits(),
    ];
    let mut style = Vec::with_capacity(32);
    style.extend(ctx.ins_color.map(f32::to_bits));
    style.push(ctx.ins_pat_len.to_bits());
    style.extend(ctx.ins_pat.map(f32::to_bits));
    style.push(ctx.ins_lw_px.to_bits());
    style.extend(ctx.l0.color.map(f32::to_bits));
    style.push(ctx.l0.pat_len.to_bits());
    style.extend(ctx.l0.pat.map(f32::to_bits));
    style.push(ctx.l0.lw_px.to_bits());
    style.push(ctx.l0_plottable as u32);
    style.push(ctx.l0.off as u32);
    style.push(ctx.plot_visible as u32);
    style.push(ctx.insert_layer_locked as u32);
    style.push(ctx.pslt_factor.to_bits());
    style.extend(ctx.bg_color.map(f32::to_bits));
    push_complex_key(
        &mut style,
        &ctx.ins_complex,
        &ctx.l0_complex,
        ctx.complex_lt_anno,
    );
    NestedPrototypeKey {
        block_name: block_name.to_string(),
        linear,
        style,
        inherited_layer: ctx.inherited_layer.clone(),
        container_layers: ctx.container_layers.clone(),
        selected: ctx.selected,
        is_xref: ctx.is_xref,
        depth_scale: depth_scale.to_bits(),
        suppress_root_points,
    }
}

fn nested_wires(
    defn: &BlockDefn,
    transform: &Transform,
    ctx: &ExpandCtx<'_>,
    visited: &mut Vec<String>,
    depth: usize,
    suppress_root_points: bool,
    range: (f32, f32),
) -> Vec<WireModel> {
    let mut sub = Batches::default();
    expand_defn(
        defn,
        transform,
        ctx,
        &mut sub,
        visited,
        depth,
        suppress_root_points,
        range,
        None,
    );
    let mut wires = sub.finalize("", ctx.selected, ctx.bg_color);
    let translation = transform_translation(transform);
    tag_instances(&mut wires, translation);
    wires
}

/// At the root of a large clipped reference, group just the independent
/// nested prototypes. The parent's style batches and inline children still
/// follow the ordinary walk. Positions in `extra_wires` include any text,
/// analytical curves and nested clips interleaved with these instances.
#[derive(Default)]
struct ClipGroups<'a> {
    pub(super) keys: HashMap<NestedPrototypeKey, usize>,
    groups: Vec<ClipGroup<'a>>,
    pub(super) order: Vec<(usize, usize)>,
}

struct ClipGroup<'a> {
    pub(super) defn: &'a BlockDefn,
    pub(super) name: String,
    pub(super) transform: Transform,
    pub(super) ctx: ExpandCtx<'a>,
    pub(super) suppress_root_points: bool,
    pub(super) range: (f32, f32),
    pub(super) copies: Vec<([f64; 3], f32)>,
}

impl ClipGroup<'_> {
    fn clipped(
        self,
        root: &str,
        clip: &crate::scene::pick::xclip::Clip,
    ) -> std::vec::IntoIter<Box<[WireModel]>> {
        let mut path = vec![root.to_owned(), self.name];
        let mut first = nested_wires(
            self.defn,
            &self.transform,
            &self.ctx,
            &mut path,
            1,
            self.suppress_root_points,
            self.range,
        );
        let mut results = Vec::with_capacity(1 + self.copies.len());
        // Each instance has its own intersection with the world boundary.
        // Derive every translation from the original, never from a cut copy.
        let source = (!self.copies.is_empty()).then(|| {
            NestedPrototype::new(
                first.clone(),
                transform_translation(&self.transform),
                self.range.0,
            )
        });
        clip.clip_wires(&mut first);
        // A retain can leave a mostly empty vector with the capacity of
        // the entire reference. Only hold the survivors until the merge.
        results.push(first.into_boxed_slice());
        if let Some(source) = source {
            use crate::par::prelude::*;
            let place = |&(translation, depth): &([f64; 3], f32)| {
                let mut copy = Vec::new();
                source.append(&mut copy, translation, depth);
                clip.clip_wires(&mut copy);
                copy.into_boxed_slice()
            };
            // One symbol can account for most of a site's placements. Let
            // idle workers take ordered runs of that symbol as well.
            const RUN: usize = 64;
            if self.copies.len() > RUN {
                let copies: Vec<_> = self
                    .copies
                    .par_chunks(RUN)
                    .flat_map_iter(|run| run.iter().map(&place))
                    .collect();
                results.extend(copies);
            } else {
                results.extend(self.copies.iter().map(place));
            }
        }
        results.into_iter()
    }
}

impl ClipGroups<'_> {
    pub(super) fn finish(
        self,
        root: &str,
        clip: &crate::scene::pick::xclip::Clip,
        extra: Vec<WireModel>,
    ) -> Vec<WireModel> {
        use crate::par::prelude::*;
        drop(self.keys);
        let mut groups: Vec<_> = self
            .groups
            .into_par_iter()
            .map(|group| group.clipped(root, clip))
            .collect();
        let mut out = Vec::new();
        let mut plain = extra.into_iter();
        let mut at = 0;
        for (position, group) in self.order {
            if position > at {
                let mut run: Vec<_> = plain.by_ref().take(position - at).collect();
                clip.clip_wires(&mut run);
                out.extend(run);
                at = position;
            }
            // `clipped` gives one result for each placement in the order.
            if let Some(placed) = groups[group].next() {
                out.extend(placed.into_vec());
            }
        }
        let mut tail: Vec<_> = plain.collect();
        clip.clip_wires(&mut tail);
        out.extend(tail);
        out
    }
}

/// A nested reference about to be drawn.
struct NestedInsert<'b, 'a> {
    nref: &'b NestedRef,
    defn: &'a BlockDefn,
    ctx: ExpandCtx<'a>,
    /// Where the block that holds the reference is.
    outer: &'b Transform,
    depth: usize,
    range: (f32, f32),
}

impl<'a> NestedInsert<'_, 'a> {
    fn composed_for(&self, offset: &[f64; 3]) -> Transform {
        nested_instance_transform(self.nref, *offset).then(self.outer)
    }

    fn is_culled(&self) -> bool {
        let world = self
            .nref
            .instance_offsets
            .iter()
            .fold([0.0_f32; 4], |aabb, offset| {
                aabb_union(
                    aabb,
                    transform_aabb_xy(self.defn.metrics.aabb_local, &self.composed_for(offset)),
                )
            });
        self.ctx.culls(world)
    }

    fn expand(
        &self,
        out: &mut Batches,
        visited: &mut Vec<String>,
        groups: Option<&mut ClipGroups<'a>>,
    ) {
        if let Some(clip) = &self.nref.clip {
            self.expand_clipped(clip, out, visited);
        } else if self.defn.inline_point_cost.is_some() {
            for offset in &self.nref.instance_offsets {
                self.expand_into(&self.composed_for(offset), out, visited);
            }
        } else {
            self.expand_shared(out, visited, groups);
        }
    }

    fn expand_into(&self, composed: &Transform, out: &mut Batches, visited: &mut Vec<String>) {
        expand_defn(
            self.defn,
            composed,
            &self.ctx,
            out,
            visited,
            self.depth,
            self.nref.suppress_root_points,
            self.range,
            None,
        );
    }

    fn expand_clipped(
        &self,
        clip: &crate::scene::pick::xclip::Clip,
        out: &mut Batches,
        visited: &mut Vec<String>,
    ) {
        let Self { nref, ctx, outer: accum_xform, .. } = self;
        let base_composed = nref.xform.then(accum_xform);
        let base_translation = transform_translation(&base_composed);
        let base_clip = clip.transformed(accum_xform);
        let mut first: Option<(Vec<WireModel>, [f64; 3])> = None;
        for offset in &nref.instance_offsets {
            let composed = self.composed_for(offset);
            let translation = transform_translation(&composed);
            if let Some((source, source_translation)) = &first {
                let delta = [
                    translation[0] - source_translation[0],
                    translation[1] - source_translation[1],
                    translation[2] - source_translation[2],
                ];
                out.extra_wires.extend(
                    source
                        .iter()
                        .map(|wire| translated_prototype_wire(wire, "", delta)),
                );
                continue;
            }
            let mut sub = Batches::default();
            self.expand_into(&composed, &mut sub, visited);
            let mut wires = sub.finalize("", ctx.selected, ctx.bg_color);
            let further =
                glam::DVec3::from(translation) - glam::DVec3::from(base_translation);
            base_clip.moved(further).clip_wires(&mut wires);
            for wire in &mut wires {
                if !is_standalone_analytical_curve(wire) {
                    wire.render_instance =
                        Some(Box::new(crate::display::instance_model::RenderInstance {
                            source_id:
                                crate::display::instance_model::next_source_id(),
                            translation,
                        }));
                }
            }
            out.extra_wires.extend(wires.iter().cloned());
            first = Some((wires, translation));
        }
    }

    /// Each cell from one prototype, which every like reference shares.
    fn expand_shared(
        &self,
        out: &mut Batches,
        visited: &mut Vec<String>,
        mut groups: Option<&mut ClipGroups<'a>>,
    ) {
        let Self { nref, defn: nested_defn, depth, range: nested_range, .. } = *self;
        let inner_ctx = &self.ctx;
        for offset in &nref.instance_offsets {
            let composed = self.composed_for(offset);
            let translation = transform_translation(&composed);
            let key = nested_prototype_key(
                &nref.block_name,
                &composed,
                inner_ctx,
                nested_range.1,
                nref.suppress_root_points,
            );
            if let Some(plan) = groups.as_deref_mut() {
                let index = *plan
                    .keys
                    .entry(key)
                    .and_modify(|&mut i| {
                        plan.groups[i].copies.push((translation, nested_range.0));
                    })
                    .or_insert_with(|| {
                        let i = plan.groups.len();
                        plan.groups.push(ClipGroup {
                            defn: nested_defn,
                            name: nref.block_name.clone(),
                            transform: composed,
                            ctx: inner_ctx.clone(),
                            suppress_root_points: nref.suppress_root_points,
                            range: nested_range,
                            copies: Vec::new(),
                        });
                        i
                    });
                plan.order.push((out.extra_wires.len(), index));
            } else if let Some(cached) = out.nested_prototypes.get(&key) {
                cached.append(&mut out.extra_wires, translation, nested_range.0);
            } else {
                let wires = nested_wires(
                    nested_defn,
                    &composed,
                    inner_ctx,
                    visited,
                    depth,
                    nref.suppress_root_points,
                    nested_range,
                );
                out.extra_wires.extend(wires.iter().cloned());
                out.nested_prototypes.insert(
                    key,
                    NestedPrototype::new(wires, translation, nested_range.0),
                );
            }
        }
    }
}

/// Whether the walk is inside the block already: the reference is cut there.
fn cuts_cycle(cache: &BlockCache, visited: &[String], nref: &NestedRef) -> bool {
    let circular = visited
        .iter()
        .any(|n| n.eq_ignore_ascii_case(&nref.block_name));
    if circular && cache.record_cycle_warning(&nref.block_name) {
        eprintln!(
            "Warning: circular block reference detected for block \"{}\"; cutting cycle",
            nref.block_name
        );
    }
    circular
}

/// The attributes of a nested reference, at every cell of it.
fn emit_attachments(
    nref: &NestedRef,
    inner_ctx: &ExpandCtx<'_>,
    accum_xform: &Transform,
    d_range: (f32, f32),
    out: &mut Batches,
) {
    // The attributes sit in the nested insert's own slot, at their
    // rank over its members: in the outer block's range at rank 0
    // a solid mask of the nested block covered them (#4793).
    let attachment_range = (
        d_range.0 + nref.local_rank * d_range.1,
        d_range.1
            / (inner_ctx.cache.defn(&nref.block_name).map_or(1, |defn| defn.child_count.max(1))
                as f32
                + 1.0),
    );
    for offset in &nref.instance_offsets {
        let attachment_transform =
            nested_attachment_transform(nref, *offset).then(accum_xform);
        for attachment in &nref.attachments {
            emit_wire(
                attachment,
                &attachment_transform,
                inner_ctx,
                out,
                attachment_range,
                None,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_defn<'a>(
    defn: &BlockDefn,
    accum_xform: &Transform,
    ctx: &ExpandCtx<'a>,
    out: &mut Batches,
    visited: &mut Vec<String>,
    depth: usize,
    suppress_root_points: bool,
    // Block-local depth sub-range `(base, scale)` accumulated through nested
    // inserts: a child at rank r lands at `base + r * scale`, all within
    // (-1,1) of the top-level insert. Seeded `(0.0, 1.0)` by `expand_insert`.
    d_range: (f32, f32),
    mut groups: Option<&mut ClipGroups<'a>>,
) {
    if depth > MAX_NESTING_DEPTH {
        eprintln!("block_cache: nested-block depth > {MAX_NESTING_DEPTH}, truncating");
        return;
    }
    // A run of strokes belongs to one walk of one definition.
    out.stroke_run = None;
    for (index, sub) in defn.subs.iter().enumerate() {
        match sub {
            LocalSub::Wire(lw) => {
                if suppress_root_points && lw.is_point {
                    continue;
                }
                // SDF text wires carry glyph quads but no points; they
                // render at every zoom (no text LOD), so exempt them from
                // the sub-pixel cull that drops tiny stroke / fill geometry.
                let bounds = transform_aabb_xy(lw.aabb_local, accum_xform);
                let is_text = !lw.details().text_verts.is_empty();
                let culled = if is_text {
                    ctx.view_aabb.is_some_and(|view| aabb_disjoint_xy(bounds, view))
                } else {
                    ctx.culls(bounds)
                };
                if culled {
                    continue;
                }
                let previous = match index.checked_sub(1).map(|before| &defn.subs[before]) {
                    Some(LocalSub::Wire(previous)) if lw.follows_previous_stroke => Some(previous),
                    _ => None,
                };
                emit_wire(lw, accum_xform, ctx, out, d_range, previous);
            }
            LocalSub::Nested(nref) => {
                out.stroke_run = None;
                let inner_ctx = ctx.nested(nref);
                emit_attachments(nref, &inner_ctx, accum_xform, d_range, out);
                if cuts_cycle(ctx.cache, visited, nref) {
                    continue;
                }
                let Some(nested_defn) = ctx.cache.defn(&nref.block_name) else {
                    continue;
                };
                let nested = NestedInsert {
                    nref,
                    defn: nested_defn,
                    // A reference attached inside a block fades as a reference,
                    // under the block as at the top (#4793).
                    ctx: ExpandCtx {
                        is_xref: inner_ctx.is_xref || nested_defn.is_xref,
                        ..inner_ctx
                    },
                    outer: accum_xform,
                    depth: depth + 1,
                    // Children of this nested insert stack inside the slot its own
                    // rank owns — same composition the scene graph applies.
                    range: (
                        d_range.0 + nref.local_rank * d_range.1,
                        d_range.1 / (nested_defn.child_count.max(1) as f32 + 1.0),
                    ),
                };
                if nested.is_culled() {
                    continue;
                }
                visited.push(nref.block_name.clone());
                nested.expand(out, visited, groups.as_deref_mut());
                visited.pop();
            }
        }
    }
}
