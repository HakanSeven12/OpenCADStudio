// Block-definition tessellation cache.
//
// Each block record is tessellated once into block-local coordinates and
// stored as a list of `LocalSub` (either a tessellated primitive wire OR
// an unexpanded reference to a nested INSERT). At Insert use-time we walk
// the defn, transform-copy primitives, and recurse into nested references —
// each nested defn is itself a cache hit, never re-tessellated.
//
// This shape (lazy nested expansion) is essential: a single block like
// `xref-PLANKOTE` can hold ~4700 nested INSERTs, so build-time inlining
// produces a combinatorial blowup. Storing references and expanding on
// demand keeps build work proportional to total entity count.
//
// Cycle detection: at expand-time we maintain a recursion-depth limit and
// a visited set so a self-referential block produces a marker rather than
// recursing forever.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::sync::Arc;

use document::types::{Color as AcadColor, LineWeight, Transform, Vector3};
use document::{Document, EntityType, Handle};
use ocs_geom::space::{Plane as KernelPlane, Vec3 as KernelVec3};

use crate::scene::convert::tessellate;
use crate::display::wire_model::{
    decode_pattern_station_map, encode_pattern_stations, pattern_station_values, PatternStationMap,
    PatternStationPiece, PointMarker, SnapHint, TangentGeom, WireModel,
};

const MAX_NESTING_DEPTH: usize = 32;
/// Small line-only nested definitions cost more as separate instance records
/// than as part of their parent's existing style batches. Folding these tiny
/// subtrees at expansion time keeps exact geometry while avoiding one
/// heavyweight `WireModel` per leaf occurrence.
const INLINE_NESTED_POINT_BUDGET: usize = 128;
/// Skip wires whose world-AABB projects to fewer than this many pixels in
/// the active view. Picks up tiny detail at zoom-out so the tessellator
/// doesn't waste time on geometry that contributes a few sub-pixel marks
/// to the final image. Two pixels is a practical small-element floor:
/// — visibly the same image, dramatically fewer wires.
const MIN_PIXEL_SIZE: f32 = 2.0;

use crate::display::wire_model::DashClosure;

/// A complex linetype and its name: two linetypes can share a dash pattern, so
/// the name is what tells them apart in a prototype key.
#[derive(Debug)]
pub struct NamedComplexLinetype {
    name: String,
    linetype: crate::catalog::linetypes::ComplexLt,
}

fn named_complex_linetype(doc: &Document, name: &str) -> Option<Arc<NamedComplexLinetype>> {
    crate::catalog::linetypes::resolve_complex_lt(doc, name).map(|linetype| {
        Arc::new(NamedComplexLinetype {
            name: name.to_string(),
            linetype,
        })
    })
}

/// Whether a complex linetype is walked along this kind of block child at
/// expand time, into wires of their own ([`WireStyle::follows_scale`]).
///
/// [`WireStyle::follows_scale`]: crate::display::wire_model::WireStyle::follows_scale
pub(crate) fn linetype_follows_path(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Line(_)
            | EntityType::Arc(_)
            | EntityType::Circle(_)
            | EntityType::Ellipse(_)
            | EntityType::LwPolyline(_)
            | EntityType::Polyline(_)
            | EntityType::Polyline2D(_)
            | EntityType::Polyline3D(_)
            | EntityType::Spline(_)
    )
}

/// How a block child walks a complex linetype. The walk runs at expand time on
/// the drawing-space path: it needs the linetype the child inherits there, and
/// a block's scale must not reach the pattern.
#[derive(Clone, Debug, Default)]
pub enum ComplexWalk {
    /// Never walks: a kind of entity the linetype does not follow.
    #[default]
    None,
    /// Walks this wire's own points.
    Points,
    /// Walks the polyline's whole ordered path, kept in block-local coordinates,
    /// and how the pattern closes around it. A polyline with arcs draws its
    /// wires separately, which an inherited dash pattern needs walking as one.
    /// A wide polyline also has its band width at each point of the path.
    Path(Arc<Vec<[f64; 3]>>, DashClosure, Option<Arc<Vec<f32>>>),
    /// A wire of a polyline whose path another wire walks.
    Covered,
}

#[derive(Clone, Debug)]
pub struct LocalWire {
    plot_member: Option<Handle>,
    pub points: Vec<[f32; 3]>,
    /// Low-bit residual paired with `points` so block-instance wires keep
    /// sub-f32 precision once the renderer translates them to world space.
    pub points_low: Vec<[f32; 3]>,
    pub is_point: bool,
    pub point_marker: Option<Box<PointMarker>>,
    details: Option<Box<LocalWireDetails>>,
    pub key_vertices: Vec<[f64; 3]>,
    pub snap_pts: Vec<(glam::DVec3, SnapHint)>,
    pub tangent_geoms: Vec<TangentGeom>,
    pub fill_is_3d: bool,
    /// Preserves the planar SOLID classification through block expansion so
    /// it never gets merged with unrelated annotation fills of the same style.
    pub fill_is_2d_solid: bool,
    /// The direction the SOLID was drawn with in its block; a reference of
    /// the block does not turn it.
    pub solid_normal: Option<[f32; 3]>,
    /// Per-wire colour from the tessellator output. For most entities this
    /// equals the sub-entity's resolved colour. For colour-split MTEXT
    /// (`\C`/`\c` inline overrides) each wire carries its own override colour.
    pub color: [f32; 4],
    /// True when the source entity's own layer is locked. This is applied
    /// after ByBlock and layer-0 inheritance are resolved at expansion time.
    pub layer_locked: bool,
    pub contrast_bg: Option<[f32; 4]>,
    pub preserve_color: bool,
    pub canvas_color: bool,
    pub aci: u8,
    pub pattern_length: f32,
    pub pattern: [f32; 8],
    pub line_weight_px: f32,
    pub pattern_stations: Vec<f32>,
    /// World-space band width for a wide polyline (see `WireModel.world_width`).
    /// Block-local; the expand-time transform scales it by the insert so the
    /// shader band grows with a scaled insert. `0.0` = a normal wire.
    pub world_width: f32,
    /// Per-point band width of a tapered polyline (see
    /// `WireModel.taper_widths`), block-local and aligned with `points`.
    /// Scaled with `world_width` at expand time. Empty = a constant band.
    pub taper_widths: Vec<f32>,
    pub plinegen: bool,
    /// Hidden reference geometry must retain its snap-only role in INSERTs.
    pub snap_only: bool,
    pub region_boundary_click: bool,
    pub plot_visible: bool,
    pub plot_l0: bool,
    /// Raw source layer, retained separately from the outer INSERT handle so
    /// expansion can resolve placement-specific display/export attribution.
    pub source_layer: Arc<str>,
    pub hide_unselected: bool,
    /// Set at construction; used to discriminate fill-only GPU batches from
    /// stroke batches in [`StyleKey`]. Derived from
    /// `points.is_empty() && !fill_tris.is_empty()`.
    pub is_fill_only: bool,
    pub color_is_byblock: bool,
    pub transparency_is_byblock: bool,
    pub lt_is_byblock: bool,
    /// The child's own linetype scale. An inherited pattern is multiplied by it
    /// at expand time, as the pattern baked here already is.
    pub entity_lt_scale: f32,
    pub complex_walk: ComplexWalk,
    /// The child's own complex linetype, when it does not inherit one.
    pub own_complex: Option<Arc<NamedComplexLinetype>>,
    /// LTSCALE times the child's own linetype scale.
    pub complex_lt_scale: f32,
    /// How a pattern closes around this wire.
    pub dash_closure: DashClosure,
    pub lw_is_byblock: bool,
    /// Set when this child sits on layer "0" and the matching property is
    /// ByLayer. At expand time the value is then taken from the INSERT's
    /// *layer* (the layer-0 inheritance rule) instead of the cached layer-0
    /// value baked here.
    pub color_l0: bool,
    pub transparency_l0: bool,
    pub lt_l0: bool,
    pub lw_l0: bool,
    /// XY bounding box of this wire in block-local coordinates.
    /// `[min_x, min_y, max_x, max_y]`. Used for view-frustum culling at
    /// expand-time: transform corners by the Insert transform → world AABB
    /// → test against the camera's world-space view rect.
    pub aabb_local: [f32; 4],
    /// This child's signed draw-order rank in (-1,1) within its owning block
    /// (from the scene draw-depth map, so SortEntitiesTable overrides apply).
    /// Composed at expand time into a `depth_override` for wide-polyline
    /// bands so a band orders against its block siblings.
    pub local_rank: f32,
    /// Set when this stroke may be drawn at the depth of the stroke before it
    /// in the definition without changing the picture: both are plain strokes,
    /// each is all its entity draws, and no other member of the block ranks
    /// between them or level with either. Strokes that then also look alike
    /// at expand time share that depth, and with it a batch (`emit_wire`).
    pub follows_previous_stroke: bool,
    /// Drawn by walking a complex linetype: see [`WireStyle::follows_scale`].
    ///
    /// [`WireStyle::follows_scale`]: crate::display::wire_model::WireStyle::follows_scale
    pub follows_scale: bool,
}

// Most block members only carry strokes. Keep the optional lists out of
// each LocalSub slot, including slots that hold nested INSERT references.
#[derive(Clone, Debug)]
struct LocalWireDetails {
    /// SDF glyph quads for block-internal text, in block-local coordinates.
    /// Non-empty only when SDF text is on and this sub is a TEXT/MTEXT. The
    /// expand-time transform (`emit_wire`) maps each vertex to world exactly
    /// like `points`, so block-instance text lands at the right place/scale.
    pub text_verts: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    /// The ranges of `text_verts` drawn for `\C256;` (ByLayer) runs of a
    /// member on layer 0: like a `color_l0` wire, they take the colour of the
    /// layer the block reference is on. Empty for members on other layers,
    /// whose runs already carry their own layer's colour.
    pub text_by_layer: Vec<std::ops::Range<usize>>,
    pub searchable_text: Vec<crate::display::wire_model::SearchableTextRun>,
    pub fill_tris: Vec<[f32; 3]>,
    pub fill_tris_low: Vec<[f32; 3]>,
    /// Thickness-wall pick geometry, transformed by the insert like `points`
    /// so a block child's extruded wall stays selectable at the instance's
    /// place and scale. Never reaches the GPU.
    pub pick_tris: Vec<[f32; 3]>,
    pub pick_tris_low: Vec<[f32; 3]>,
}

impl LocalWireDetails {
    const EMPTY: Self = Self {
        text_verts: Vec::new(),
        text_by_layer: Vec::new(),
        searchable_text: Vec::new(),
        fill_tris: Vec::new(),
        fill_tris_low: Vec::new(),
        pick_tris: Vec::new(),
        pick_tris_low: Vec::new(),
    };

    fn into_optional(self) -> Option<Box<Self>> {
        if self.text_verts.is_empty()
            && self.text_by_layer.is_empty()
            && self.searchable_text.is_empty()
            && self.fill_tris.is_empty()
            && self.fill_tris_low.is_empty()
            && self.pick_tris.is_empty()
            && self.pick_tris_low.is_empty()
        {
            None
        } else {
            Some(Box::new(self))
        }
    }
}

impl LocalWire {
    fn details(&self) -> &LocalWireDetails {
        static EMPTY: LocalWireDetails = LocalWireDetails::EMPTY;
        self.details.as_deref().unwrap_or(&EMPTY)
    }
}

/// The linetype side of a nested INSERT's style, resolved the way
/// `InsertStyleSpec::resolve` resolves its dash pattern.
#[derive(Clone, Debug, Default)]
pub struct NestedComplexStyle {
    own: Option<Arc<NamedComplexLinetype>>,
    layer: Option<Arc<NamedComplexLinetype>>,
    byblock: bool,
    bylayer: bool,
    layer0: bool,
}

impl NestedComplexStyle {
    fn new(
        doc: &Document,
        insert: &document::entities::Insert,
        viewport: Option<Handle>,
        complex_possible: bool,
    ) -> Self {
        let common = &insert.common;
        let linetype = &common.linetype;
        let mut style = Self {
            byblock: linetype.eq_ignore_ascii_case("byblock"),
            bylayer: linetype.is_empty() || linetype.eq_ignore_ascii_case("bylayer"),
            layer0: crate::scene::view::render::is_effective_layer_zero(&common.layer),
            ..Self::default()
        };
        if complex_possible {
            style.own = named_complex_linetype(
                doc,
                crate::scene::view::render::linetype_name_for_common_viewport(
                    doc, common, viewport,
                ),
            );
            style.layer = named_complex_linetype(
                doc,
                crate::scene::view::render::layer_linetype_name_for_viewport(
                    doc,
                    &common.layer,
                    viewport,
                ),
            );
        }
        style
    }

    /// `(insert, layer 0)` for this INSERT's children.
    fn resolve(
        &self,
        parent_insert: &Option<Arc<NamedComplexLinetype>>,
        parent_layer0: &Option<Arc<NamedComplexLinetype>>,
    ) -> (
        Option<Arc<NamedComplexLinetype>>,
        Option<Arc<NamedComplexLinetype>>,
    ) {
        let insert = if self.byblock {
            parent_insert
        } else if self.layer0 && self.bylayer {
            parent_layer0
        } else {
            &self.own
        };
        let layer0 = if self.layer0 {
            parent_layer0
        } else {
            &self.layer
        };
        (insert.clone(), layer0.clone())
    }
}

#[derive(Clone, Debug)]
pub struct NestedRef {
    pub block_name: String,
    pub xform: Transform,
    pub style: crate::scene::render_graph::InsertStyleSpec,
    pub complex_style: NestedComplexStyle,
    /// ATTRIB geometry is stored in the parent definition's frame, but resolves
    /// ByBlock and layer-0 properties through this nested insert's style.
    pub attachments: Vec<LocalWire>,
    pub instance_offsets: Vec<[f64; 3]>,
    pub plot_visible: bool,
    pub plot_l0: bool,
    pub source_layer: Arc<str>,
    /// True when this nested INSERT is itself on a locked layer.
    pub layer_locked: bool,
    /// XCLIP boundary for this nested insert, in the parent defn's local frame
    /// (`None` = unclipped). Baked at build time because the clip's spatial
    /// filter lives in `doc.objects`, which isn't reachable at expand time; on
    /// expansion it is mapped to world by the accumulated transform and the
    /// nested wires are clipped to it.
    pub clip: Option<crate::scene::pick::xclip::Clip>,
    /// The nested INSERT's own signed draw-order rank in (-1,1) within the
    /// parent block — narrows the depth sub-range its children may occupy.
    pub local_rank: f32,
    pub suppress_root_points: bool,
}

#[derive(Clone, Debug)]
pub enum LocalSub {
    Wire(LocalWire),
    Nested(NestedRef),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BlockMetrics {
    pub aabb_local: [f32; 4],
    pub has_point_marker: bool,
}

#[derive(Clone, Debug)]
pub struct BlockDefn {
    /// Local members are immutable once built. Recomputing a parent's
    /// metrics after a layer toggle must not copy all its wires and inserts.
    pub subs: Arc<Vec<LocalSub>>,
    pub metrics: BlockMetrics,
    /// Point cost when this whole subtree is safe and cheap to fold into its
    /// parent's batches. `None` keeps the regular instanced expansion path.
    inline_point_cost: Option<usize>,
    /// Raw entity count of the source block record (`entity_handles.len()`).
    /// Divisor for nested depth composition: a nested insert's children get a
    /// sub-range of `parent_scale / (child_count + 1)`, shared with the scene
    /// graph so bands and fills stay on one depth scale.
    pub child_count: usize,
    /// Whether `subs` contains at least one [`LocalSub::Nested`]. Flat blocks
    /// resolve metrics and inline cost directly during `build_defn`.
    pub has_nested: bool,
    /// Whether any wire in `subs` carries `canvas_color` (wipeout mask).
    pub has_masks: bool,
    /// Cached `record.flags.is_xref || record.flags.is_xref_overlay` from the
    /// source block record.
    pub is_xref: bool,
    /// True when more than one top-level instance references this block.
    pub is_prototype: bool,
    /// Per-definition expanded prototype cache, isolated across blocks so warm
    /// lookups take a per-block shared read lock with zero heap allocations.
    prototypes: BlockPrototypeCache,
}

impl Default for BlockDefn {
    fn default() -> Self {
        Self {
            subs: Arc::default(),
            metrics: BlockMetrics::default(),
            inline_point_cost: None,
            child_count: 0,
            has_nested: false,
            has_masks: false,
            is_xref: false,
            is_prototype: false,
            prototypes: BlockPrototypeCache::default(),
        }
    }
}

#[derive(Debug)]
pub struct BlockCache {
    defns: HashMap<String, Arc<BlockDefn>>,
    /// Uppercase index matching `defns` for O(1) case-insensitive lookup.
    defns_upper: HashMap<String, Arc<BlockDefn>>,
    prototypes_enabled: bool,
    clip_prototypes: std::sync::Mutex<lru::LruCache<(u64, Vec<i64>), u64>>,
    cycle_warnings: std::sync::Mutex<HashSet<String>>,
    /// [`crate::catalog::linetypes::defines_complex_lt`] at build time. Drawings with
    /// none pay nothing for the walk: no path is kept and no linetype is looked up.
    complex_possible: bool,
    /// The viewport whose layer overrides this cache was built with.
    viewport: Option<Handle>,
    /// The annotation scale its annotative members were built at; the scene
    /// derives another scale's cache from it.
    pub scale_handle: Option<Handle>,
    /// The layers whose texts have a halo.
    pub text_halos: Arc<ocs_session::text_halos::HaloLayers>,
}

impl Default for BlockCache {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockCache {
    /// Estimate the extra storage of keeping this version alongside its
    /// replacement. Unchanged definitions (including their prototypes) are
    /// shared. Stop as soon as the optional cache exceeds its budget.
    pub(in crate::scene) fn retained_bytes_over(&self, next: &Self, budget: usize) -> usize {
        fn heap<T>(items: &Vec<T>) -> usize {
            items.capacity() * std::mem::size_of::<T>()
        }
        fn wire_heap(w: &LocalWire) -> usize {
            let path = match &w.complex_walk {
                ComplexWalk::Path(points, _, widths) => {
                    heap(points) + widths.as_ref().map_or(0, |v| heap(v))
                }
                _ => 0,
            };
            let details = w.details.as_ref().map_or(0, |d| {
                std::mem::size_of::<LocalWireDetails>()
                    + heap(&d.text_verts)
                    + heap(&d.text_by_layer)
                    + heap(&d.searchable_text)
                    + d.searchable_text
                        .iter()
                        .map(|r| r.text.capacity() + r.font.capacity())
                        .sum::<usize>()
                    + heap(&d.fill_tris)
                    + heap(&d.fill_tris_low)
                    + heap(&d.pick_tris)
                    + heap(&d.pick_tris_low)
            });
            path + details
                + w.point_marker.as_deref().map_or(0, std::mem::size_of_val)
                + heap(&w.points)
                + heap(&w.points_low)
                + heap(&w.key_vertices)
                + heap(&w.snap_pts)
                + heap(&w.tangent_geoms)
                + heap(&w.pattern_stations)
                + heap(&w.taper_widths)
                + w.source_layer.len()
        }
        let mut bytes = (self.defns.capacity() + self.defns_upper.capacity())
            * std::mem::size_of::<(String, Arc<BlockDefn>)>();
        for (name, defn) in &self.defns {
            bytes += 2 * name.capacity();
            if bytes > budget {
                break;
            }
            let replacement = next.defns.get(name);
            if replacement.is_some_and(|new| Arc::ptr_eq(new, defn)) {
                continue;
            }
            bytes += std::mem::size_of::<BlockDefn>() + 2 * std::mem::size_of::<usize>();
            // A parent whose child changed has its own bounds and prototypes,
            // but both caches can still use the same local geometry.
            if !replacement.is_some_and(|new| Arc::ptr_eq(&new.subs, &defn.subs)) {
                bytes += std::mem::size_of::<Vec<LocalSub>>()
                    + 2 * std::mem::size_of::<usize>()
                    + heap(&defn.subs);
                for sub in defn.subs.iter() {
                    if bytes > budget {
                        return bytes;
                    }
                    bytes += match sub {
                        LocalSub::Wire(w) => wire_heap(w),
                        LocalSub::Nested(r) => {
                            r.block_name.capacity()
                                + r.source_layer.len()
                                + heap(&r.instance_offsets)
                                + r.clip.as_ref().map_or(0, |clip| 2 * std::mem::size_of_val(clip.ring()))
                                + heap(&r.attachments)
                                + r.attachments.iter().map(wire_heap).sum::<usize>()
                        }
                    };
                }
            }
            if defn.is_prototype {
                let Ok(entries) = defn.prototypes.entries.try_read() else {
                    return usize::MAX;
                };
                for entry in entries.values().flatten() {
                    match &entry.state {
                        PrototypeState::Ready(expansion) => bytes += expansion.estimated_bytes(),
                        PrototypeState::InFlight(_) => return usize::MAX,
                    }
                }
            }
        }
        bytes
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn defn_ptr(&self, name: &str) -> Option<usize> {
        self.defns.get(name).map(|arc| Arc::as_ptr(arc) as usize)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct ProtoNumericKey {
    linear: [u64; 9],
    ins_color: [u32; 4],
    ins_pat_len: u32,
    ins_pat: [u32; 8],
    ins_lw_px: u32,
    layer_color: [u32; 4],
    layer_pat_len: u32,
    layer_pat: [u32; 8],
    layer_lw_px: u32,
    pslt_factor: u32,
    bg_color: [u32; 4],
    anno_scale: u32,
    complex_lt_anno: u32,
    /// XDWGFADECTL, LAYLOCKFADECTL and XFADECTL: an expansion's colours
    /// carry the fade, so a new ratio needs a new expansion.
    fades: [i32; 3],
    ins_aci: u8,
    layer_aci: u8,
    flags: u8,
}

#[derive(Clone, Copy)]
struct ProtoKeyRef<'a> {
    numeric: ProtoNumericKey,
    /// Layer-0 attribution is placement metadata, not geometry or style.
    inherited_layer: Option<&'a str>,
    ins_complex: Option<&'a str>,
    l0_complex: Option<&'a str>,
}

#[derive(Clone, Debug)]
struct ProtoKeyOwned {
    numeric: ProtoNumericKey,
    inherited_layer: Option<Arc<str>>,
    ins_complex: Option<Arc<str>>,
    l0_complex: Option<Arc<str>>,
}

impl PartialEq<ProtoKeyRef<'_>> for ProtoKeyOwned {
    fn eq(&self, other: &ProtoKeyRef<'_>) -> bool {
        self.numeric == other.numeric
            && self.inherited_layer.as_deref() == other.inherited_layer
            && self.ins_complex.as_deref() == other.ins_complex
            && self.l0_complex.as_deref() == other.l0_complex
    }
}

impl<'a> ProtoKeyRef<'a> {
    fn hash_u64(self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        self.numeric.hash(&mut h);
        self.inherited_layer.hash(&mut h);
        self.ins_complex.hash(&mut h);
        self.l0_complex.hash(&mut h);
        h.finish()
    }

    fn to_owned_key(self) -> ProtoKeyOwned {
        ProtoKeyOwned {
            numeric: self.numeric,
            inherited_layer: self.inherited_layer.map(Arc::from),
            ins_complex: self.ins_complex.map(Arc::from),
            l0_complex: self.l0_complex.map(Arc::from),
        }
    }
}

#[derive(Debug)]
enum PrototypeState {
    InFlight(Arc<std::sync::Mutex<Option<Arc<CachedExpansion>>>>),
    Ready(Arc<CachedExpansion>),
}

#[derive(Debug)]
struct ProtoEntry {
    key: ProtoKeyOwned,
    state: PrototypeState,
}

enum ProtoAcquire {
    Ready(Arc<CachedExpansion>),
    InFlight(Arc<std::sync::Mutex<Option<Arc<CachedExpansion>>>>),
}

#[derive(Default, Debug)]
struct BlockPrototypeCache {
    entries: std::sync::RwLock<HashMap<u64, Vec<ProtoEntry>>>,
}

impl Clone for BlockPrototypeCache {
    fn clone(&self) -> Self {
        // Cloning a BlockDefn (e.g. via Arc::make_mut during incremental rebuild)
        // starts with an empty prototype cache rather than sharing stale entries.
        Self::default()
    }
}

impl BlockPrototypeCache {
    fn trim_completed(&self) {
        const MAX_VARIANTS: usize = 64;
        const BYTE_BUDGET: usize = 16 * 1024 * 1024;
        let mut entries = self.entries.write().unwrap_or_else(|error| error.into_inner());
        let mut variants = 0;
        let mut bytes = 0;
        entries.retain(|_, bucket| {
            bucket.retain(|entry| {
                let PrototypeState::Ready(expansion) = &entry.state else {
                    return true;
                };
                let size = expansion.estimated_bytes();
                // Keep one ready expansion even when its definition is huge.
                // Wires already emitted by this build own their geometry.
                if variants != 0 && (variants >= MAX_VARIANTS || size > BYTE_BUDGET.saturating_sub(bytes)) {
                    return false;
                }
                variants += 1;
                bytes = bytes.saturating_add(size);
                true
            });
            !bucket.is_empty()
        });
    }

    fn get_ready(&self, hash: u64, key: ProtoKeyRef<'_>) -> Option<Arc<CachedExpansion>> {
        let store = self
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bucket = store.get(&hash)?;
        for entry in bucket {
            if entry.key == key {
                return match &entry.state {
                    PrototypeState::Ready(cached) => Some(Arc::clone(cached)),
                    PrototypeState::InFlight(_) => None,
                };
            }
        }
        None
    }

    fn acquire_or_get(&self, hash: u64, key: ProtoKeyRef<'_>) -> ProtoAcquire {
        let mut store = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bucket = store.entry(hash).or_default();
        for entry in bucket.iter() {
            if entry.key == key {
                return match &entry.state {
                    PrototypeState::Ready(cached) => ProtoAcquire::Ready(Arc::clone(cached)),
                    PrototypeState::InFlight(slot) => ProtoAcquire::InFlight(Arc::clone(slot)),
                };
            }
        }
        let slot = Arc::new(std::sync::Mutex::new(None));
        bucket.push(ProtoEntry {
            key: key.to_owned_key(),
            state: PrototypeState::InFlight(Arc::clone(&slot)),
        });
        ProtoAcquire::InFlight(slot)
    }

    fn mark_ready(&self, hash: u64, key: ProtoKeyRef<'_>, cached: Arc<CachedExpansion>) {
        let mut store = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(bucket) = store.get_mut(&hash) {
            for entry in bucket {
                if entry.key == key {
                    entry.state = PrototypeState::Ready(cached);
                    return;
                }
            }
        }
    }
}

#[derive(Debug)]
struct CachedExpansion {
    translation: [f64; 3],
    runs: Vec<PrototypeRun>,
}

#[derive(Debug)]
enum PrototypeRun {
    Shared(Arc<Vec<WireModel>>, [f32; 4]),
    Individual(Vec<WireModel>),
}

impl CachedExpansion {
    fn estimated_bytes(&self) -> usize {
        self.runs.capacity() * std::mem::size_of::<PrototypeRun>()
            + self.runs.iter().map(|run| {
                let wires = match run {
                    PrototypeRun::Shared(wires, _) => wires.as_slice(),
                    PrototypeRun::Individual(wires) => wires.as_slice(),
                };
                wires.iter().map(WireModel::estimated_resident_bytes).sum::<usize>()
            }).sum::<usize>()
    }

    fn new(translation: [f64; 3], wires: &[WireModel]) -> Self {
        use crate::display::instance_model::prototype_aabb;

        // Preserve the position of individual surfaces, text and curves
        // in the submission order when replaying a cached cell.
        let runs = wires
            .chunk_by(|a, b| stubbable(a) == stubbable(b))
            .map(|run| {
                if stubbable(&run[0]) {
                    PrototypeRun::Shared(Arc::new(run.to_vec()), prototype_aabb(run))
                } else {
                    PrototypeRun::Individual(run.to_vec())
                }
            })
            .collect();
        Self { translation, runs }
    }

    fn append_instance(
        &self,
        translation: [f64; 3],
        name: &str,
        selected: bool,
        wires: &mut Vec<WireModel>,
    ) {
        let delta = std::array::from_fn(|i| translation[i] - self.translation[i]);
        for run in &self.runs {
            match run {
                PrototypeRun::Shared(prototype, bounds) => {
                    let mut stub = crate::display::instance_model::stub_wire(
                        Arc::clone(prototype),
                        *bounds,
                        delta,
                        0.0,
                    );
                    stub.name = name.to_owned().into();
                    stub.selected = selected;
                    wires.push(stub);
                }
                PrototypeRun::Individual(run) => wires.extend(
                    run.iter()
                        .map(|wire| translated_prototype_wire(wire, name, delta)),
                ),
            }
        }
    }
}

fn lookup_ascii_upper<'a, V>(map: &'a HashMap<String, V>, key: &str) -> Option<&'a V> {
    let mut stack = [0u8; 128];
    if key.len() <= stack.len() {
        for (dst, &src) in stack.iter_mut().zip(key.as_bytes()) {
            *dst = src.to_ascii_uppercase();
        }
        std::str::from_utf8(&stack[..key.len()])
            .ok()
            .and_then(|upper| map.get(upper))
    } else {
        map.get(&key.to_ascii_uppercase())
    }
}

const MAX_CLIP_PROTOTYPES: usize = 4096;

fn quantize_clip_coord(v: f64) -> i64 {
    if !v.is_finite() {
        return 0;
    }
    (v * 1e6).round().clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

impl BlockCache {
    pub(in crate::scene) fn trim_completed_prototypes(&self) {
        for definition in self.defns.values() {
            if definition.is_prototype {
                definition.prototypes.trim_completed();
            }
        }
    }

    pub fn disable_prototypes(&mut self) {
        self.prototypes_enabled = false;
    }
    pub fn clip_source_id(
        &self,
        source_id: u64,
        polygon: &[[f64; 2]],
        translation: [f64; 3],
    ) -> u64 {
        let mut shape = Vec::with_capacity(polygon.len() * 2);
        for point in polygon {
            shape.push(quantize_clip_coord(point[0] - translation[0]));
            shape.push(quantize_clip_coord(point[1] - translation[1]));
        }
        self.source_id_of(source_id, shape)
    }

    /// [`Self::clip_source_id`] for a boundary that may look any way.
    pub fn clipped_source_id(
        &self,
        source_id: u64,
        clip: &crate::scene::pick::xclip::Clip,
        translation: [f64; 3],
    ) -> u64 {
        let translation = glam::DVec3::from(translation);
        match (clip.plan_outline(), clip.turn()) {
            (Some(outline), _) => self.clip_source_id(source_id, outline, translation.to_array()),
            (None, turn) => {
                let from = clip.ring().iter().map(|at| *at - translation);
                let shape = from.chain(turn.into_iter().flatten()).flat_map(|at| at.to_array());
                self.source_id_of(source_id, shape.map(quantize_clip_coord).collect())
            }
        }
    }

    fn source_id_of(&self, source_id: u64, shape: Vec<i64>) -> u64 {
        let mut cache = self
            .clip_prototypes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(&id) = cache.get(&(source_id, shape.clone())) {
            return id;
        }
        let id = crate::display::instance_model::next_source_id();
        cache.put((source_id, shape), id);
        id
    }

    pub fn new() -> Self {
        Self {
            defns: HashMap::default(),
            defns_upper: HashMap::default(),
            prototypes_enabled: true,
            clip_prototypes: std::sync::Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(MAX_CLIP_PROTOTYPES).unwrap_or(std::num::NonZeroUsize::MIN),
            )),
            cycle_warnings: std::sync::Mutex::new(HashSet::default()),
            complex_possible: false,
            viewport: None,
            scale_handle: None,
            text_halos: Default::default(),
        }
    }

    fn rebuild_defns_upper(&mut self) {
        let mut upper = HashMap::with_capacity_and_hasher(self.defns.len(), Default::default());
        for (name, defn) in &self.defns {
            upper.insert(name.to_ascii_uppercase(), Arc::clone(defn));
        }
        self.defns_upper = upper;
    }

    pub fn record_cycle_warning(&self, block_name: &str) -> bool {
        let mut warnings = self
            .cycle_warnings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        warnings.insert(block_name.to_ascii_uppercase())
    }

    pub fn drain_cycle_warnings(&self) -> Vec<String> {
        let mut warnings = self
            .cycle_warnings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        warnings.drain().collect()
    }

    pub(in crate::scene) fn definition_names(&self) -> impl Iterator<Item = &String> {
        self.defns.keys()
    }

    pub fn defn(&self, block_name: &str) -> Option<&Arc<BlockDefn>> {
        self.defns
            .get(block_name)
            .or_else(|| lookup_ascii_upper(&self.defns_upper, block_name))
    }

    /// Whether every block `entity` is drawn with has its definition here.
    pub fn holds_blocks_of(&self, doc: &Document, entity: &EntityType) -> bool {
        match entity {
            EntityType::Insert(insert) => self.defn(&insert.block_name).is_some(),
            EntityType::Dimension(dimension) => {
                let name = dimension.base().block_name.trim();
                name.is_empty() || self.defn(name).is_some()
            }
            _ => block_object_names(doc, entity, 1.0)
                .iter()
                .all(|name| self.defn(name).is_some()),
        }
    }

    /// Build definitions referenced by block-backed entities. Space records stay
    /// roots so their direct entities preserve individual selection handles.
    pub fn build(
        doc: &Document,
        anno_scale: f32,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        viewport: Option<Handle>,
        // Scene draw-depth map ([depth, half] per handle) — source of each
        // block child's in-block rank, shared by cached wires and graph leaves.
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Self {
        Self::build_with_solid_snaps(
            doc,
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            &HashMap::default(),
            display_options,
        )
    }

    /// [`Self::build`], with the block-local B-rep snaps of block solids
    /// (their vertices and edge middles, from the scene's block meshes).
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_solid_snaps(
        doc: &Document,
        anno_scale: f32,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        viewport: Option<Handle>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Self {
        use crate::par::prelude::*;
        let perf = crate::perf::enabled();
        let t_all = perf.then(iced::time::Instant::now);
        let _owners = crate::scene::block_authoring::DictionaryOwners::publish(doc);
        let mut cache = Self::new();
        let complex_possible = crate::catalog::linetypes::defines_complex_lt(doc);
        cache.complex_possible = complex_possible;
        cache.viewport = viewport;
        let t_refs = perf.then(iced::time::Instant::now);
        let referenced = collect_referenced_blocks(doc, anno_scale);
        let refs_ms = crate::perf::elapsed_ms(t_refs);
        let block_count = referenced.len();
        // Each defn is built independently: nested INSERTs are stored as
        // by-name references (`LocalSub::Nested`), never expanded here, so a
        // block's build never depends on another block's defn. That makes the
        // builds embarrassingly parallel over the read-only `doc` — no
        // topological ordering required. Metrics are resolved after all
        // definitions exist.
        let t_defns = perf.then(iced::time::Instant::now);
        let empty_excluded = HashSet::default();
        cache.defns = referenced
            .par_iter()
            .map(|(record, is_prototype)| {
                (
                    record.name.clone(),
                    Arc::new(build_defn_from_record(
                        doc,
                        record,
                        anno_scale,
                        annotation_scale_handle,
                        all_visible,
                        bg_color,
                        viewport,
                        depth_map,
                        solid_snaps,
                        &empty_excluded,
                        complex_possible,
                        *is_prototype,
                        display_options,
                    )),
                )
            })
            .collect();
        let defns_ms = crate::perf::elapsed_ms(t_defns);
        let t_metrics = perf.then(iced::time::Instant::now);
        let nested_names: Vec<String> = referenced
            .iter()
            .filter_map(|(record, _)| {
                cache
                    .defns
                    .get(&record.name)
                    .is_some_and(|defn| defn.has_nested)
                    .then(|| record.name.clone())
            })
            .collect();
        cache.compute_block_metrics(&nested_names);
        cache.rebuild_defns_upper();
        if perf {
            crate::perf_record!(
                "[perf] blk_cache-build total={:.1}ms refs={:.1} defns={:.1} metrics={:.1} blocks={}",
                crate::perf::elapsed_ms(t_all),
                refs_ms,
                defns_ms,
                crate::perf::elapsed_ms(t_metrics),
                block_count,
            );
        }
        cache
    }

    /// Build a small cache rooted at one block. Used only when a synthetic or
    /// newly-added Insert is not present in the resident cache yet.
    pub fn build_for_block(
        doc: &Document,
        block_name: &str,
        anno_scale: f32,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        viewport: Option<Handle>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Self {
        Self::build_for_block_excluding(
            doc,
            block_name,
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            &HashSet::default(),
            display_options,
        )
    }

    /// This cache with the definitions named in `changed` rebuilt from `doc`
    /// and the rest shared, for an edit that can only change those (a layer
    /// switched on or off). The metrics of every definition that nests a
    /// rebuilt one are worked out again.
    #[allow(clippy::too_many_arguments)]
    pub fn with_rebuilt_blocks(
        &self,
        doc: &Document,
        changed: &HashSet<String>,
        anno_scale: f32,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        viewport: Option<Handle>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Self {
        use crate::par::prelude::*;
        let perf = crate::perf::enabled();
        let t_owners = perf.then(iced::time::Instant::now);
        let _owners = crate::scene::block_authoring::DictionaryOwners::publish(doc);
        let owners_ms = crate::perf::elapsed_ms(t_owners);
        let t_defs = perf.then(iced::time::Instant::now);
        let mut cache = Self::new();
        cache.complex_possible = self.complex_possible;
        cache.viewport = self.viewport;
        cache.text_halos = Arc::clone(&self.text_halos);
        cache.prototypes_enabled = self.prototypes_enabled;
        cache.defns = self.defns.clone();
        // For the common small edit, scan `changed` case-insensitively in
        // place: building the uppercase set (and uppercasing every defn key
        // on a miss) allocated per key. Bulk changes keep the set path.
        let mut touched: Vec<String> = if changed.len() <= 8 {
            cache
                .defns
                .keys()
                .filter(|name| changed.iter().any(|candidate| candidate.eq_ignore_ascii_case(name.as_str())))
                .cloned()
                .collect()
        } else {
            let changed_upper: HashSet<String> =
                changed.iter().map(|name| name.to_ascii_uppercase()).collect();
            cache
                .defns
                .keys()
                .filter(|name| {
                    changed_upper.contains(name.as_str())
                        || changed_upper.contains(&name.to_ascii_uppercase())
                })
                .cloned()
                .collect()
        };
        let mut rebuilt = Vec::new();
        let mut removed = Vec::new();
        for name in touched.drain(..) {
            if doc.block_records.get(&name).is_some() {
                rebuilt.push(name);
            } else {
                cache.defns.remove(&name);
                removed.push(name);
            }
        }
        // A shared layer can touch thousands of definitions. Checking every
        // changed name against the whole rebuild list made this quadratic.
        // Keep the spelling used by the cache, including on mixed-case edits.
        let mut seen = (changed.len() > 8).then(|| {
            rebuilt
                .iter()
                .map(|name| name.to_ascii_uppercase())
                .collect::<HashSet<_>>()
        });
        for name in changed {
            let missing = match &mut seen {
                Some(seen) => seen.insert(name.to_ascii_uppercase()),
                None => !rebuilt.iter().any(|r| r.eq_ignore_ascii_case(name)),
            };
            if missing && doc.block_records.get(name).is_some() {
                rebuilt.push(name.clone());
            }
        }
        let complex_possible = self.complex_possible;
        let defns: Vec<(String, Arc<BlockDefn>)> = rebuilt
            .par_iter()
            .map(|name| {
                let is_prototype = self
                    .defn(name)
                    .is_some_and(|existing| existing.is_prototype);
                (
                    name.clone(),
                    Arc::new(build_defn(
                        doc,
                        name,
                        anno_scale,
                        annotation_scale_handle,
                        all_visible,
                        bg_color,
                        viewport,
                        depth_map,
                        solid_snaps,
                        &HashSet::default(),
                        complex_possible,
                        is_prototype,
                        display_options,
                    )),
                )
            })
            .collect();
        cache.defns.extend(defns);
        let defns_ms = crate::perf::elapsed_ms(t_defs);
        let t_parents = perf.then(iced::time::Instant::now);
        let affected_nested: Vec<String> = {
            // Index parent edges in one pass, then visit each affected
            // ancestor once even in a deep or cyclic block graph.
            let mut parents: HashMap<&str, Vec<&str>> = HashMap::default();
            for (name, defn) in &cache.defns {
                if defn.has_nested {
                    for sub in defn.subs.iter() {
                        if let LocalSub::Nested(reference) = sub {
                            parents
                                .entry(reference.block_name.as_str())
                                .or_default()
                                .push(name.as_str());
                        }
                    }
                }
            }
            let mut queue: Vec<&str> = rebuilt.iter().chain(&removed).map(String::as_str).collect();
            let mut affected: HashSet<&str> = queue.iter().copied().collect();
            while let Some(name) = queue.pop() {
                for &parent in parents.get(name).into_iter().flatten() {
                    if affected.insert(parent) {
                        queue.push(parent);
                    }
                }
            }
            affected
                .into_iter()
                .filter(|&name| cache.defns.get(name).is_some_and(|defn| defn.has_nested))
                .map(str::to_owned)
                .collect()
        };
        let parents_ms = crate::perf::elapsed_ms(t_parents);
        let t_metrics = perf.then(iced::time::Instant::now);
        cache.compute_block_metrics(&affected_nested);
        let metrics_ms = crate::perf::elapsed_ms(t_metrics);
        let t_lookup = perf.then(iced::time::Instant::now);
        cache.rebuild_defns_upper();
        if perf {
            crate::perf_record!(
                "[perf] blk_cache-detail owners={owners_ms:.1}ms definitions={defns_ms:.1}ms parents={parents_ms:.1}ms metrics={metrics_ms:.1}ms lookup={:.1}ms rebuilt={} removed={} nested={}",
                crate::perf::elapsed_ms(t_lookup),
                rebuilt.len(),
                removed.len(),
                affected_nested.len(),
            );
        }
        cache
    }

    /// Build an isolated preview of a picture without the specified members.
    /// The resident cache and the document remain unchanged.
    #[allow(clippy::too_many_arguments)]
    pub fn build_for_block_excluding(
        doc: &Document,
        block_name: &str,
        anno_scale: f32,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        viewport: Option<Handle>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        excluded: &HashSet<Handle>,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Self {
        use crate::par::prelude::*;
        let _owners = crate::scene::block_authoring::DictionaryOwners::publish(doc);
        let mut cache = Self::new();
        let complex_possible = crate::catalog::linetypes::defines_complex_lt(doc);
        cache.complex_possible = complex_possible;
        cache.viewport = viewport;
        let referenced = referenced_block_tree(doc, block_name, anno_scale);
        cache.defns = referenced
            .par_iter()
            .map(|name| {
                (
                    name.clone(),
                    Arc::new(build_defn(
                        doc,
                        name,
                        anno_scale,
                        annotation_scale_handle,
                        all_visible,
                        bg_color,
                        viewport,
                        depth_map,
                        &HashMap::default(),
                        excluded,
                        complex_possible,
                        false,
                        display_options,
                    )),
                )
            })
            .collect();
        let nested_names: Vec<String> = referenced
            .into_iter()
            .filter(|name| cache.defns.get(name).is_some_and(|defn| defn.has_nested))
            .collect();
        cache.compute_block_metrics(&nested_names);
        cache.rebuild_defns_upper();
        cache
    }

    /// Resolve recursive bounds and point-marker presence for nested blocks.
    fn compute_block_metrics(&mut self, names: &[String]) {
        use crate::par::prelude::*;
        if names.is_empty() {
            return;
        }
        // Definitions are complete, so each recursive read can run independently.
        let this: &Self = self;
        let resolved: Vec<(&String, BlockMetrics, Option<usize>)> = names
            .par_iter()
            .map(|name| {
                let mut visited: Vec<String> = Vec::new();
                let metrics = this.defn_metrics_recursive(name, &mut visited);
                let inline_point_cost =
                    this.defn_inline_point_cost_recursive(name, &mut Vec::new());
                (name, metrics, inline_point_cost)
            })
            .collect();
        for (name, metrics, inline_point_cost) in resolved {
            if let Some(defn_arc) = self.defns.get_mut(name) {
                // An unchanged parent can still be in the old cache. Its
                // clone shares members but starts with fresh prototypes.
                let defn = Arc::make_mut(defn_arc);
                defn.metrics = metrics;
                defn.inline_point_cost = inline_point_cost;
            }
        }
    }

    fn defn_inline_point_cost_recursive(
        &self,
        block_name: &str,
        visited: &mut Vec<String>,
    ) -> Option<usize> {
        // `visited` is the current path, so it bounds cycles but not depth:
        // a legal acyclic chain B1 → … → Bn recursed n frames deep and
        // overflowed rayon's 2 MiB worker stacks (hard abort). Expansion
        // already truncates at `MAX_NESTING_DEPTH` (`depth > 32`); stopping
        // at the same boundary keeps cost/bounds in sync with what renders.
        if visited.len() > MAX_NESTING_DEPTH || visited.iter().any(|name| name == block_name) {
            return None;
        }
        let defn = self.defns.get(block_name)?;
        // A leaf already counted its wires when it was built. Many dimension
        // pictures can refer to the same leaf after a layer toggle.
        if !defn.has_nested && !defn.subs.is_empty() {
            return defn.inline_point_cost;
        }
        visited.push(block_name.to_string());
        let result = (|| {
            let mut cost = 0usize;
            let mut nested_costs = HashMap::<&str, usize>::default();
            for sub in defn.subs.iter() {
                let sub_cost = match sub {
                    LocalSub::Wire(wire) => inline_wire_point_cost(wire)?,
                    LocalSub::Nested(nested)
                        if nested.clip.is_none() && nested.attachments.is_empty() =>
                    {
                        let name = nested.block_name.as_str();
                        let per_instance = match nested_costs.get(name) {
                            Some(&cost) => cost,
                            None => {
                                let cost = self.defn_inline_point_cost_recursive(name, visited)?;
                                nested_costs.insert(name, cost);
                                cost
                            }
                        };
                        per_instance.checked_mul(nested.instance_offsets.len())?
                    }
                    LocalSub::Nested(_) => return None,
                };
                cost = cost.checked_add(sub_cost)?;
                if cost > INLINE_NESTED_POINT_BUDGET {
                    return None;
                }
            }
            Some(cost)
        })();
        visited.pop();
        result
    }

    fn defn_metrics_recursive(&self, block_name: &str, visited: &mut Vec<String>) -> BlockMetrics {
        // Same depth guard as `defn_inline_point_cost_recursive`: cycle-only
        // guarding let acyclic chains recurse until the stack overflowed.
        if visited.len() > MAX_NESTING_DEPTH || visited.iter().any(|name| name == block_name) {
            return BlockMetrics::default();
        }
        let Some(defn) = self.defns.get(block_name) else {
            return BlockMetrics::default();
        };
        if !defn.has_nested {
            return defn.metrics;
        }
        visited.push(block_name.to_string());
        let mut metrics = BlockMetrics::default();
        let mut nested_metrics = HashMap::<&str, BlockMetrics>::default();
        for sub in defn.subs.iter() {
            match sub {
                LocalSub::Wire(wire) => {
                    metrics.aabb_local = aabb_union(metrics.aabb_local, wire.aabb_local);
                    metrics.has_point_marker |= wire.point_marker.is_some();
                }
                LocalSub::Nested(nref) => {
                    let name = nref.block_name.as_str();
                    let nested = nested_metrics
                        .entry(name)
                        .or_insert_with(|| self.defn_metrics_recursive(name, visited));
                    metrics.has_point_marker |= nested.has_point_marker;
                    for offset in &nref.instance_offsets {
                        let transform = nested_instance_transform(nref, *offset);
                        metrics.aabb_local = aabb_union(
                            metrics.aabb_local,
                            transform_aabb_xy(nested.aabb_local, &transform),
                        );
                        let attachment_transform = nested_attachment_transform(nref, *offset);
                        for wire in &nref.attachments {
                            metrics.aabb_local = aabb_union(
                                metrics.aabb_local,
                                transform_aabb_xy(wire.aabb_local, &attachment_transform),
                            );
                            metrics.has_point_marker |= wire.point_marker.is_some();
                        }
                    }
                }
            }
        }
        visited.pop();
        metrics
    }
}

fn block_object_names(doc: &Document, entity: &EntityType, anno_scale: f32) -> Vec<String> {
    crate::scene::render_graph::entity_render_block_uses(doc, entity, anno_scale)
        .into_iter()
        .filter(|block_use| !block_use.block.is_null())
        .map(|block_use| block_use.insert.block_name)
        .collect()
}

struct BlockRecordLookup<'a> {
    doc: &'a Document,
    by_upper: HashMap<String, &'a document::tables::BlockRecord>,
}

impl<'a> BlockRecordLookup<'a> {
    fn new(doc: &'a Document) -> Self {
        let mut by_upper =
            HashMap::with_capacity_and_hasher(doc.block_records.len(), Default::default());
        for record in doc.block_records.iter() {
            by_upper
                .entry(record.name.to_ascii_uppercase())
                .or_insert(record);
        }
        Self { doc, by_upper }
    }

    fn get(&self, name: &str) -> Option<&'a document::tables::BlockRecord> {
        self.doc
            .block_records
            .get(name)
            .or_else(|| lookup_ascii_upper(&self.by_upper, name).copied())
    }
}

fn push_block_record<'a>(
    record: &'a document::tables::BlockRecord,
    seen: &mut HashSet<&'a str>,
    queue: &mut Vec<&'a document::tables::BlockRecord>,
) {
    if seen.insert(record.name.as_str()) {
        queue.push(record);
    }
}

fn visit_entity_block_refs<'a>(
    lookup: &BlockRecordLookup<'a>,
    doc: &'a Document,
    entity: &EntityType,
    anno_scale: f32,
    seen: &mut HashSet<&'a str>,
    queue: &mut Vec<&'a document::tables::BlockRecord>,
) {
    match entity {
        EntityType::Insert(insert) => {
            if let Some(record) = lookup.get(&insert.block_name) {
                push_block_record(record, seen, queue);
            }
        }
        EntityType::Dimension(dimension) => {
            let name = dimension.base().block_name.trim();
            if let Some(record) = lookup.get(name).filter(|r| !r.entity_handles.is_empty()) {
                push_block_record(record, seen, queue);
            }
        }
        EntityType::Table(_) | EntityType::MultiLeader(_) => {
            for name in block_object_names(doc, entity, anno_scale) {
                if let Some(record) = lookup.get(&name) {
                    push_block_record(record, seen, queue);
                }
            }
        }
        _ => {}
    }
}

/// Collect block definitions needed by rendered representations, and, from the
/// same walk, whether each referenced definition should enable prototype
/// caching (> 1 top-level instance across any case variant of its name).
fn collect_referenced_blocks<'a>(
    doc: &'a Document,
    anno_scale: f32,
) -> Vec<(&'a document::tables::BlockRecord, bool)> {
    let lookup = BlockRecordLookup::new(doc);
    let mut seen: HashSet<&'a str> =
        HashSet::with_capacity_and_hasher(doc.block_records.len(), Default::default());
    let mut queue: Vec<&'a document::tables::BlockRecord> = Vec::new();
    let mut raw_insert_counts: HashMap<&'a str, usize> = HashMap::default();

    for entity in doc.entities() {
        // Reference counts are top-level INSERTs only, as before: the nested
        // walk below never reaches this branch. Defer case-folding to unique
        // block names below instead of touching records per entity.
        match entity {
            EntityType::Insert(insert) => {
                *raw_insert_counts
                    .entry(insert.block_name.as_str())
                    .or_default() += 1;
            }
            EntityType::Dimension(dimension) => {
                let name = dimension.base().block_name.trim();
                if let Some(record) = lookup.get(name).filter(|r| !r.entity_handles.is_empty()) {
                    push_block_record(record, &mut seen, &mut queue);
                }
            }
            EntityType::Table(_) | EntityType::MultiLeader(_) => {
                for name in block_object_names(doc, entity, anno_scale) {
                    if let Some(record) = lookup.get(&name) {
                        push_block_record(record, &mut seen, &mut queue);
                    }
                }
            }
            _ => {}
        }
    }

    let mut canonical_counts: HashMap<&'a str, usize> =
        HashMap::with_capacity_and_hasher(raw_insert_counts.len(), Default::default());
    for (raw_name, count) in raw_insert_counts {
        if let Some(record) = lookup.get(raw_name) {
            let canonical = record.name.as_str();
            *canonical_counts.entry(canonical).or_default() += count;
            push_block_record(record, &mut seen, &mut queue);
        }
    }

    let mut out = Vec::with_capacity(seen.len() + queue.len());
    let mut cursor = 0usize;
    while cursor < queue.len() {
        let record = queue[cursor];
        cursor += 1;
        let is_prototype = canonical_counts
            .get(record.name.as_str())
            .copied()
            .unwrap_or(0)
            > 1;
        out.push((record, is_prototype));
        for &eh in &record.entity_handles {
            let Some(entity) = doc.get_entity(eh) else {
                continue;
            };
            visit_entity_block_refs(&lookup, doc, entity, anno_scale, &mut seen, &mut queue);
        }
    }
    out
}

fn referenced_block_tree(doc: &Document, root: &str, anno_scale: f32) -> Vec<String> {
    let lookup = BlockRecordLookup::new(doc);
    let Some(root_record) = lookup.get(root) else {
        return vec![root.to_string()];
    };
    let mut seen: HashSet<&str> = HashSet::default();
    let mut queue = Vec::new();
    push_block_record(root_record, &mut seen, &mut queue);
    let mut cursor = 0usize;
    while cursor < queue.len() {
        let record = queue[cursor];
        cursor += 1;
        for &handle in &record.entity_handles {
            let Some(entity) = doc.get_entity(handle) else {
                continue;
            };
            visit_entity_block_refs(&lookup, doc, entity, anno_scale, &mut seen, &mut queue);
        }
    }
    queue
        .into_iter()
        .map(|record| record.name.clone())
        .collect()
}

fn nested_instance_transform(nref: &NestedRef, offset: [f64; 3]) -> Transform {
    if offset == [0.0; 3] {
        nref.xform
    } else {
        Transform::from_translation(Vector3::new(offset[0], offset[1], offset[2])).then(&nref.xform)
    }
}

fn nested_attachment_transform(nref: &NestedRef, offset: [f64; 3]) -> Transform {
    let base = nref.xform.apply(Vector3::ZERO);
    let instance = nested_instance_transform(nref, offset).apply(Vector3::ZERO);
    Transform::from_translation(instance - base)
}

#[allow(clippy::too_many_arguments)]
fn build_defn(
    doc: &Document,
    block_name: &str,
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    bg_color: [f32; 4],
    viewport: Option<Handle>,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
    excluded: &HashSet<Handle>,
    complex_possible: bool,
    is_prototype: bool,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> BlockDefn {
    let Some(br) = crate::scene::render_graph::block_record_by_name(doc, block_name) else {
        return BlockDefn::default();
    };
    build_defn_from_record(
        doc,
        br,
        anno_scale,
        annotation_scale_handle,
        all_visible,
        bg_color,
        viewport,
        depth_map,
        solid_snaps,
        excluded,
        complex_possible,
        is_prototype,
        display_options,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_defn_from_record(
    doc: &Document,
    br: &document::tables::BlockRecord,
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    bg_color: [f32; 4],
    viewport: Option<Handle>,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
    excluded: &HashSet<Handle>,
    complex_possible: bool,
    is_prototype: bool,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> BlockDefn {
    use crate::par::prelude::*;

    // An annotative member of a block that is not annotative itself follows
    // the scale on its own, as it would outside the block: a 1:50 dimension's
    // text is 50 times its style height. An annotative block scales as a
    // whole at its insert instead.
    let member_scale = annotation_scale_handle
        .filter(|_| !crate::scene::annotative::block_is_annotative(doc, &br.name))
        .and_then(|handle| match doc.objects.get(&handle) {
            Some(document::objects::ObjectType::Scale(scale)) => {
                Some(scale.inverse_factor() as f32)
            }
            _ => None,
        });

    // XREFOVERRIDE 1: what an xref draws takes the properties of its layer.
    let xref_override = (br.flags.is_xref || br.flags.is_xref_overlay || br.name.contains('|'))
        && doc.drawing_variable("XREFOVERRIDE").is_some_and(|value| value.trim() == "1");

    // The picture of a table: its texts are cells', where a word wider than
    // the cell breaks inside, as it does in a table drawn from its cells.
    let cells = br.name.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("*T"));
    let append = |eh: Handle, subs: &mut Vec<LocalSub>| {
        crate::entities::mtext::laid_out_as_cell_text(cells, || {
            append_defn_entity(
                doc,
                eh,
                excluded,
                annotation_scale_handle,
                all_visible,
                anno_scale,
                member_scale,
                bg_color,
                viewport,
                depth_map,
                solid_snaps,
                complex_possible,
                subs,
                display_options,
                xref_override,
            )
        })
    };

    let cap = br.entity_handles.len();
    let mut subs: Vec<LocalSub> = Vec::with_capacity(cap);
    // How many subs each member contributed, in member order.
    let mut produced: Vec<u32> = Vec::with_capacity(cap);
    if cap >= 128 {
        let chunks: Vec<(Vec<LocalSub>, Vec<u32>)> = br
            .entity_handles
            .par_chunks(64)
            .map(|chunk| {
                let mut local = Vec::with_capacity(chunk.len());
                let mut counts = Vec::with_capacity(chunk.len());
                for &eh in chunk {
                    let before = local.len();
                    append(eh, &mut local);
                    counts.push((local.len() - before) as u32);
                }
                (local, counts)
            })
            .collect();
        for (chunk, counts) in chunks {
            subs.extend(chunk);
            produced.extend(counts);
        }
    } else {
        for &eh in &br.entity_handles {
            let before = subs.len();
            append(eh, &mut subs);
            produced.push((subs.len() - before) as u32);
        }
    }
    mark_stroke_runs(&mut subs, &br.entity_handles, &produced, depth_map);

    let mut has_nested = false;
    let mut has_masks = false;
    let mut flat_metrics = BlockMetrics::default();
    let mut flat_cost = Some(0usize);
    for sub in &subs {
        match sub {
            LocalSub::Wire(wire) => {
                has_masks |= wire.canvas_color;
                flat_metrics.aabb_local = aabb_union(flat_metrics.aabb_local, wire.aabb_local);
                flat_metrics.has_point_marker |= wire.point_marker.is_some();
                if let Some(total) = flat_cost {
                    flat_cost = inline_wire_point_cost(wire)
                        .and_then(|cost| total.checked_add(cost))
                        .filter(|&cost| cost <= INLINE_NESTED_POINT_BUDGET);
                }
            }
            LocalSub::Nested(_) => {
                has_nested = true;
                flat_cost = None;
            }
        }
    }

    BlockDefn {
        subs: Arc::new(subs),
        metrics: if has_nested {
            BlockMetrics::default()
        } else {
            flat_metrics
        },
        inline_point_cost: if has_nested { None } else { flat_cost },
        child_count: br.entity_handles.len(),
        has_nested,
        has_masks,
        is_xref: br.flags.is_xref || br.flags.is_xref_overlay,
        is_prototype,
        prototypes: BlockPrototypeCache::default(),
    }
}

/// A stroke and nothing else: no fill, band, text, marker or pattern walk of
/// its own, and not a curve the analytical pipelines draw. Its depth then
/// matters only where something else crosses it.
fn is_plain_stroke(wire: &LocalWire) -> bool {
    wire.points.len() >= 2
        && !wire.is_point
        && wire.point_marker.is_none()
        && wire.details().text_verts.is_empty()
        && wire.details().fill_tris.is_empty()
        && wire.details().pick_tris.is_empty()
        && wire
            .tangent_geoms
            .iter()
            .all(|tangent| matches!(tangent, TangentGeom::Line { .. }))
        && wire.world_width == 0.0
        && wire.taper_widths.is_empty()
        && wire.pattern_stations.is_empty()
        && !wire.is_fill_only
        && !wire.snap_only
        && !wire.canvas_color
        && !wire.hide_unselected
        && matches!(wire.complex_walk, ComplexWalk::None)
}

/// Mark the strokes that may take the depth of the stroke before them.
///
/// Every member of a block keeps its own draw rank, so that a line orders
/// correctly against the fills and masks of its block. Two strokes of the same
/// look next to each other in that order need no rank between them: nothing
/// can be drawn over one and under the other. Giving them one depth lets them
/// share a batch, which is what keeps a block of thousands of lines from
/// becoming thousands of wires.
///
/// `produced` holds how many subs each of `members` contributed. A stroke
/// qualifies when it and the sub before it are plain strokes, each the only
/// sub of its member, and their two ranks are neighbours among every rank a
/// member of the block holds, with no other member level with either.
fn mark_stroke_runs(
    subs: &mut [LocalSub],
    members: &[Handle],
    produced: &[u32],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) {
    // `+ 0.0` folds a negative zero into the positive one.
    let rank_of = |member: &Handle| depth_map.get(&member.value()).map_or(0.0, |d| d[0]) + 0.0;
    // Every rank something of this block may be drawn at. A member without a
    // rank of its own is drawn at 0; an insert's attributes are drawn at their
    // own rank, over every member.
    let mut taken: Vec<f32> = members
        .iter()
        .map(rank_of)
        .chain([crate::scene::INSERT_ATTRIBUTE_RANK])
        .collect();
    taken.sort_unstable_by(f32::total_cmp);
    // Where a rank sits among the taken ones, when one member alone holds it.
    let alone = |rank: f32| -> Option<usize> {
        let rank = rank + 0.0;
        let at = taken.partition_point(|other| other.total_cmp(&rank).is_lt());
        let held = |index: usize| taken.get(index).is_some_and(|other| *other == rank);
        (held(at) && !held(at + 1)).then_some(at)
    };
    let mut first = 0usize;
    // Rank of the member before, when the plain stroke just before is all it drew.
    let mut before: Option<f32> = None;
    for &count in produced.iter().take(members.len()) {
        let count = count as usize;
        if count == 0 {
            // Draws nothing here; its rank still counts as taken.
            continue;
        }
        let stroke = match subs.get_mut(first) {
            Some(LocalSub::Wire(wire)) if count == 1 && is_plain_stroke(wire) => Some(wire),
            _ => None,
        };
        before = match stroke {
            Some(wire) => {
                let neighbours = before
                    .and_then(alone)
                    .zip(alone(wire.local_rank))
                    .is_some_and(|(a, b)| a.abs_diff(b) == 1);
                wire.follows_previous_stroke = neighbours;
                Some(wire.local_rank)
            }
            None => None,
        };
        first += count;
    }
}

#[allow(clippy::too_many_arguments)]
fn append_defn_entity(
    doc: &Document,
    eh: Handle,
    excluded: &HashSet<Handle>,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    anno_scale: f32,
    member_scale: Option<f32>,
    bg_color: [f32; 4],
    viewport: Option<Handle>,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
    complex_possible: bool,
    subs: &mut Vec<LocalSub>,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
    xref_override: bool,
) {
    if !excluded.is_empty() && excluded.contains(&eh) {
        return;
    }
    let Some(source_entity) = doc.get_entity(eh) else {
        return;
    };
    let contextual = crate::scene::annotative::entity_for_annotation_context(
        doc,
        source_entity,
        annotation_scale_handle,
    );
    let entity = contextual.as_ref();
    let by_layer;
    let entity = if xref_override {
        let mut copy = entity.clone();
        crate::entities::common::set_by_layer(copy.common_mut(), 1 | 2 | 4 | 16 | 128, true);
        by_layer = copy;
        &by_layer
    } else {
        entity
    };
    // Skip entities flagged invisible. Dynamic blocks (e.g. a visibility-
    // state parametric block) keep the geometry for every state in one
    // anonymous block and mark all but the active state's entities
    // invisible — honouring the flag is what shows a single profile
    // instead of every variant stacked on top of each other.
    if entity.common().invisible
        || crate::scene::block_construction::is_construction(entity.common())
    {
        return;
    }
    // A sub-entity on a layer that is off or frozen must not render, same
    // as a top-level entity on that layer — except that layer 0 being off
    // or frozen leaves its members to the insert's layer. The defn cache is rebuilt on
    // every layer off/freeze toggle (bump_geometry bumps block_epoch), so
    // baking the visibility here stays in sync.
    // The defn cache is space-shared: a session LAYWALK never enters
    // here (`None`), so one walked space cannot bake its hides into the
    // block definitions every other space draws. Graph walks apply the
    // walk per instance instead.
    if crate::scene::render_graph::block_member_layer_hidden(doc, entity, None) {
        return;
    }
    // Annotative scale representation: bake only the current scale's copy
    // into the defn so off-scale representations don't stack (e.g. a 1×
    // copy under a 10×). See `annotative::annotative_offscale`.
    if crate::scene::annotative::annotative_offscale_for(
        doc,
        entity.common(),
        annotation_scale_handle,
        all_visible,
    ) {
        return;
    }
    if matches!(
        entity,
        EntityType::Insert(_)
            | EntityType::Dimension(_)
            | EntityType::Table(_)
            | EntityType::MultiLeader(_)
            | EntityType::Extended(_)
    ) {
        let mut replaces_host = false;
        for block_use in
            crate::scene::render_graph::entity_render_block_uses(doc, entity, anno_scale)
        {
            if !block_use.active {
                continue;
            }
            replaces_host |= block_use.replaces_host_wire;
            let mut nested = build_nested_ref(
                &block_use.insert,
                block_use.scale_policy,
                doc,
                anno_scale,
                annotation_scale_handle,
                bg_color,
                viewport,
                depth_map,
                complex_possible,
                display_options,
            );
            nested.suppress_root_points = block_use.suppress_root_points;
            subs.push(LocalSub::Nested(nested));
        }
        if replaces_host {
            return;
        }
    }
    match entity {
        EntityType::Block(_) | EntityType::BlockEnd(_) => return,
        // A non-constant ATTDEF is only a template — the insert supplies an
        // ATTRIB with the real value (tessellated separately). A CONSTANT
        // attribute has no ATTRIB; its value lives in the block itself, so
        // it must render as part of the block content (unless flagged
        // invisible). With an empty value there is nothing to draw: the
        // ATTDEF tessellator would fall back to its tag-placeholder
        // preview, which belongs to a standalone definition, not to
        // placed block content.
        EntityType::AttributeDefinition(ad)
            if !ad.flags.constant || ad.flags.invisible || ad.default_value.is_empty() =>
        {
            return
        }
        _ => {
            // A standalone definition draws its tag; as block content a
            // constant one draws its value, over several lines if it has them,
            // like the attribute of a placed one.
            let shown;
            let entity = match entity {
                EntityType::AttributeDefinition(ad) => {
                    let mut value = document::entities::AttributeEntity::from_definition(ad, None);
                    value.common = ad.common.clone();
                    shown = EntityType::AttributeEntity(Box::new(value));
                    &shown
                }
                other => other,
            };
            // A wide polyline inside a block carries its `world_width` on
            // the LocalWire; `emit_wire` scales it by the insert transform
            // so the shader band matches the scaled geometry (same band the
            // top-level path draws — depth-tested + linetype-dashed).
            let solid = if solid_snaps.is_empty() {
                None
            } else {
                solid_snaps.get(&entity.common().handle)
            };
            let sub_scale = member_scale
                .filter(|_| crate::scene::annotative::is_annotative(doc, entity))
                .unwrap_or(anno_scale);
            for mut lw in tessellate_sub_local(
                doc,
                entity,
                sub_scale,
                annotation_scale_handle,
                bg_color,
                viewport,
                depth_map,
                complex_possible,
                display_options,
            ) {
                // A solid's shell wire carries its corner snaps, as at
                // the top level; its box grows to hold them.
                if let Some(points) = solid.filter(|_| lw.points.is_empty()) {
                    lw.snap_pts.extend(points.iter().copied());
                    lw.aabb_local = aabb_from_points_iter(
                        lw.snap_pts.iter().map(|(p, _)| p.as_vec3().to_array()),
                    );
                }
                subs.push(LocalSub::Wire(lw));
            }
        }
    }
}

fn inline_wire_point_cost(wire: &LocalWire) -> Option<usize> {
    let line_tangents_only = wire
        .tangent_geoms
        .iter()
        .all(|tangent| matches!(tangent, TangentGeom::Line { .. }));
    (line_tangents_only
        && !wire.is_point
        && wire.point_marker.is_none()
        && wire.details().text_verts.is_empty()
        && wire.details().fill_tris.is_empty()
        && wire.details().pick_tris.is_empty()
        && wire.pattern_stations.is_empty()
        && wire.world_width == 0.0
        && matches!(wire.complex_walk, ComplexWalk::None))
    .then_some(wire.points.len())
}

fn build_nested_ref(
    nested_ins: &document::entities::Insert,
    scale_policy: crate::scene::BlockScalePolicy,
    doc: &Document,
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    bg_color: [f32; 4],
    viewport: Option<Handle>,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    complex_possible: bool,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> NestedRef {
    // Bake the XCLIP boundary (parent-defn-local) so the nested insert keeps
    // its clip when the parent block is expanded — the spatial filter object
    // isn't reachable at expand time.
    let xform = crate::scene::render_graph::insert_transform_with_policy(
        doc,
        nested_ins,
        anno_scale,
        scale_policy,
    );
    let clip = crate::scene::pick::xclip::insert_spatial_filter(doc, nested_ins)
        .map(|filter| crate::scene::pick::xclip::Clip::of(filter, &xform));
    let plot_l0 = crate::scene::view::render::is_effective_layer_zero(&nested_ins.common.layer);
    let layer_rec = doc.layers.get(&nested_ins.common.layer);
    let plot_visible = layer_rec.map(|layer| layer.is_plottable).unwrap_or(true);
    let layer_locked = layer_rec.is_some_and(|layer| layer.is_locked());
    let attachments = if nested_ins.attributes.is_empty() {
        Vec::new()
    } else {
        crate::entities::insert::insert_attribute_entities(
            doc,
            nested_ins,
            anno_scale,
            annotation_scale_handle,
            scale_policy,
        )
        .into_iter()
        .flat_map(|attribute| {
            tessellate_sub_local(
                doc, &attribute, 1.0, None, bg_color, viewport, depth_map, false,
                display_options,
            )
        })
        .map(|mut wire| {
            // Over every member of the nested block, its masks included, as
            // a top-level insert's attributes are (`insert_tess`).
            wire.local_rank = crate::scene::INSERT_ATTRIBUTE_RANK;
            wire
        })
        .collect()
    };

    NestedRef {
        block_name: nested_ins.block_name.clone(),
        xform,
        style: crate::scene::render_graph::InsertStyleSpec::new(doc, nested_ins, viewport),
        complex_style: NestedComplexStyle::new(doc, nested_ins, viewport, complex_possible),
        attachments,
        instance_offsets: crate::scene::render_graph::array_offsets(nested_ins),
        plot_visible,
        plot_l0,
        source_layer: Arc::from(nested_ins.common.layer.as_str()),
        layer_locked,
        clip,
        local_rank: depth_map
            .get(&nested_ins.common.handle.value())
            .map_or(0.0, |d| d[0]),
        suppress_root_points: false,
    }
}

/// An MLEADER whose content is text. One with block content draws that block
/// as a nested reference instead.
fn text_leader(entity: &EntityType) -> Option<&document::entities::MultiLeader> {
    match entity {
        EntityType::MultiLeader(leader)
            if leader.content_type == document::entities::LeaderContentType::MText =>
        {
            Some(leader)
        }
        _ => None,
    }
}

fn tessellate_sub_local(
    doc: &Document,
    sub: &EntityType,
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    bg_color: [f32; 4],
    viewport: Option<Handle>,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    complex_possible: bool,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<LocalWire> {
    let h = sub.common().handle;

    // Sanity guard: skip sub-entities whose primary dimension is so large
    // that adaptive tessellation will explode into hundreds of millions
    // of points. These are typically corrupt-radius primitives that slipped
    // past the codec's unusable-geometry audit (finite but absurd values).
    if is_unreasonable_extent(sub) {
        return vec![];
    }

    // Store the RAW colour. `Batches::finalize` applies `adapt_to_bg`
    // with the per-render bg, so the cache no longer has to rebuild on
    // BACKGROUND / layout-switch — the dynamic adaptation tracks the
    // live bg at render time.
    let (sub_color, pat_len, pat, lw_px, aci) =
        crate::scene::view::render::render_style_for_viewport(doc, sub, viewport);

    let has_book_color = crate::scene::view::render::has_resolved_book_color(doc, sub);
    let sub_layer = doc.layers.get(&sub.common().layer);
    let layer_locked = sub_layer.is_some_and(|layer| layer.is_locked());
    let color_is_byblock = !has_book_color && sub.common().color == AcadColor::ByBlock;
    let lt_is_byblock = sub.common().linetype.eq_ignore_ascii_case("byblock");
    let has_lineweight = !crate::scene::view::render::has_no_lineweight(sub);
    let lw_is_byblock =
        has_lineweight && matches!(sub.common().line_weight, LineWeight::ByBlock);

    // Layer-0 rule: a child on layer "0" with ByLayer properties inherits the
    // INSERT's layer at expand time. Flag each ByLayer property so emit_wire
    // can override the cached (layer-0-resolved) value with the insert layer's.
    let on_l0 = crate::scene::view::render::is_effective_layer_zero(&sub.common().layer);
    let layer_plottable = sub_layer.map(|layer| layer.is_plottable).unwrap_or(true);
    let color_l0 = !has_book_color && on_l0 && sub.common().color == AcadColor::ByLayer;
    let transparency_is_byblock = sub.common().transparency.is_by_block();
    let transparency_l0 = on_l0 && sub.common().transparency.is_by_layer();
    let lt_l0 = on_l0 && {
        let lt = &sub.common().linetype;
        lt.is_empty() || lt.eq_ignore_ascii_case("bylayer")
    };
    let lw_l0 =
        has_lineweight && on_l0 && matches!(sub.common().line_weight, LineWeight::ByLayer);

    // Pass `local_offset` as the f64 world-offset so tessellate subtracts it
    // before casting to f32 — same precision-preservation trick used for
    // top-level entities, applied per-defn.
    //
    // An application object draws the preview it carries, as at the top level;
    // its colours stay raw here, like `sub_color`.
    let proxy_wires = crate::scene::convert::tess::proxy_wires(
        doc,
        sub,
        crate::scene::convert::tess::ProxyInherit {
            color: sub_color,
            aci,
            pattern_length: pat_len,
            pattern: pat,
            line_weight_px: lw_px,
        },
        viewport,
        false,
        display_options.off_plan,
        &|color| color,
    );
    let is_proxy = proxy_wires.is_some();
    let wires_out = if let Some(wires) = proxy_wires {
        wires
    } else if let EntityType::Dimension(dimension) = sub {
        use crate::scene::convert::dimension_tess::DimensionTess;
        // Block-definition members never carry the reference-only
        // designation (it targets top-level geometry — see the API v9
        // known-limit note), so the block cache tessellates with an empty set.
        dimension.tessellate(
            doc,
            h,
            false,
            sub_color,
            lw_px,
            anno_scale,
            &HashSet::default(),
            None,
            bg_color,
            None,
            None,
            &HashSet::default(),
            display_options,
        )
    } else if let Some(leader) = text_leader(sub) {
        // As at the top level: the leader's text in its text colour and its
        // inline colours, as glyphs, not strokes in the entity colour.
        use crate::scene::convert::multileader_tess::MultiLeaderTess;
        leader.tessellate(
            doc,
            h,
            false,
            sub_color,
            lw_px,
            anno_scale,
            viewport,
            annotation_scale_handle,
            None,
            None,
            None,
            bg_color,
            1.0,
            display_options,
        )
    } else {
        tessellate::tessellate(
            doc,
            h,
            sub,
            false,
            sub_color,
            pat_len,
            pat,
            lw_px,
            anno_scale,
            annotation_scale_handle,
            None,
            bg_color,
            false,
            display_options,
        )
    };
    if wires_out.is_empty() {
        return vec![];
    }

    let frame_mode =
        crate::scene::frame::entity_kind(sub)
            .map(|kind| crate::scene::frame::mode(doc, kind, display_options.image_frame));
    // OLEFRAME 2 shows an OLE object's frame without plotting it, in a block
    // as outside one. It is no `frame_mode`: at 0 the object has no frame to
    // hide, and its picture still selects it.
    let frame_plots = !matches!(sub, EntityType::Ole2Frame(_))
        || crate::entities::ole2frame::frame_mode(doc) == 1;

    // A complex linetype follows the same entities it follows at the top level.
    // A child walks when it has one of its own, or when it can inherit one.
    let linetype_follows_path = linetype_follows_path(sub);
    let own_complex = linetype_follows_path
        .then(|| {
            named_complex_linetype(
                doc,
                crate::scene::view::render::linetype_name_for_viewport(doc, sub, viewport),
            )
        })
        .flatten();
    let inherits = lt_is_byblock || lt_l0;
    let walks_complex =
        linetype_follows_path && (own_complex.is_some() || (complex_possible && inherits));
    let inherits_over_split_wires = inherits
        && wires_out.iter().any(|wire| {
            wire.tangent_geoms
                .iter()
                .any(|t| matches!(t, TangentGeom::Arc { .. }))
        });
    let mut polyline_path = (walks_complex || inherits_over_split_wires)
        .then(|| crate::scene::convert::tess::polyline_lt_path(doc, sub))
        .flatten();
    let walks_whole_path = polyline_path.is_some();
    let complex_lt_scale = (doc.header.linetype_scale * sub.common().linetype_scale) as f32;

    let source_layer: Arc<str> = Arc::from(sub.common().layer.as_str());
    let mut result = Vec::with_capacity(wires_out.len());
    for wire in wires_out {
        // Per-wire point-count cap: a single wire that exceeds this is skipped
        // rather than aborting the whole sub-entity — with per-wire separation,
        // other colour segments from the same entity still render.
        if wire.points.len() > 100_000 {
            continue;
        }
        let implicit_node = wire.implicit_node_snap();
        let implicit_tangent = wire.implicit_line_tangent();
        let own_rank = wire.depth_override().unwrap_or(0.0);
        let own_pattern = (wire.pattern_length(), wire.pattern());
        let geom = std::sync::Arc::unwrap_or_clone(wire.geom);

        // Geometry is stored absolute; the double-single (high/low) render path
        // keeps it precise at UTM scale, so no per-defn offset is subtracted.
        // SDF text wires have no points/fills — fold in the glyph-quad positions
        // so the view-frustum cull uses the text's real box, not a degenerate
        // point at the block origin (which would drop the text entirely).
        // `pick_tris` is in here for the same reason `fill_tris` is: hit-testing
        // rejects on this box before it looks at the triangles, so a box drawn
        // only around `points` would make a block child's thickness wall or wide
        // polyline band unpickable — `points` merely bounds those.
        let aabb_local = aabb_from_points_iter(
            geom.points
                .iter()
                .copied()
                .chain(geom.fill_tris.iter().copied())
                .chain(geom.pick_tris.iter().copied())
                .chain(geom.text_verts.iter().map(|v| v.pos)),
        );
        let is_fill_only = geom.points.is_empty() && !geom.fill_tris.is_empty();
        let mtext_has_background = matches!(
            sub,
            EntityType::MText(text) if text.background_fill_flags & 0x01 != 0
        );
        // A mask the tessellator flagged itself (a leader's or a
        // dimension's background fill) covers with the canvas too.
        let own_mask = wire.bg_adapt.as_deref().is_some_and(|adapt| adapt.canvas_color);
        let preserve_color = (mtext_has_background && is_fill_only) || own_mask;
        let canvas_color = own_mask
            || is_fill_only
                && matches!(
                    sub,
                    EntityType::MText(text) if text.background_fill_flags & 0x02 != 0
                );
        let contrast_bg =
            if !preserve_color && (!geom.text_verts.is_empty() || !geom.points.is_empty()) {
                tessellate::explicit_mtext_background(sub)
            } else {
                None
            };
        // A wire whose colour differs from the entity's resolved base colour
        // carries an explicit per-segment override (e.g. an MTEXT `\C1;` inline
        // colour). ByBlock / layer-0 inheritance applies only to wires still on
        // the base colour — folding an explicit segment into the inherited
        // colour would collapse colour-split geometry to one colour. (PR #301,
        // Kevin Griffin — extended to SDF text per-vertex in emit_wire.)
        let wire_on_base_color = wire.color == sub_color && geom.element_color.is_none();
        // Only a polyline walks a band, with the widths of its whole path.
        // Hidden reference geometry is never drawn, so it has no linetype to
        // walk.
        let complex_walk = if !(walks_complex || walks_whole_path)
            || wire.snap_only
            || geom.points.len() < 2
            || (!walks_whole_path && (wire.world_width != 0.0 || !geom.taper_widths.is_empty()))
            || !geom.fill_tris.is_empty()
        {
            ComplexWalk::None
        } else if let Some((path, closure, band)) = polyline_path.take() {
            ComplexWalk::Path(Arc::new(path), closure, band.map(Arc::new))
        } else if walks_whole_path {
            ComplexWalk::Covered
        } else {
            ComplexWalk::Points
        };

        // An MLINE element is the line it explodes to, resolved in this
        // viewport: its colour (like its linetype) inherits from the INSERT when
        // ByBlock, and from the INSERT's layer when ByLayer on layer 0.
        let element = match (sub, geom.element_color, geom.element_linetype.as_deref()) {
            (EntityType::MLine(mline), Some(color), Some(linetype)) => Some((
                color,
                crate::scene::mline_style::element_style(doc, mline, color, linetype, viewport),
            )),
            _ => None,
        };
        let (wire_color, wire_aci, wire_pattern_length, wire_pattern) = match element {
            Some((_, (color, pattern_length, pattern, aci))) => {
                (color, aci, pattern_length, pattern)
            }
            None if is_proxy => (wire.color, wire.aci, own_pattern.0, own_pattern.1),
            // A member of an arrow block in a colour of its own.
            None => {
                let own = geom.element_color.map(|own| tessellate::own_colour_index(&own));
                (wire.color, own.unwrap_or(aci), pat_len, pat)
            }
        };
        // A preview primitive with a linetype or lineweight of its own keeps
        // it; only one drawn in the object's own inherits from the INSERT.
        let own_lt = is_proxy && own_pattern != (pat_len, pat);
        let own_lw = is_proxy && wire.line_weight_px != lw_px;
        // The strokes of a `\C256;` run are in the member's layer colour,
        // which on layer 0 inherits like a ByLayer colour.
        let strokes_by_layer = geom.strokes_by_layer;
        let (wire_color_is_byblock, wire_color_l0) = match element {
            Some((color, _)) => (
                color == AcadColor::ByBlock,
                on_l0 && color == AcadColor::ByLayer,
            ),
            None if strokes_by_layer => (false, on_l0),
            None => (
                color_is_byblock && wire_on_base_color,
                color_l0 && wire_on_base_color,
            ),
        };
        // An MLINE's linetypes are its elements': ByBlock and a layer-0 ByLayer
        // inherit from the INSERT, anything else is the element's own.
        let (lt_is_byblock, lt_l0, own_complex, complex_walk) =
            match geom.element_linetype.as_deref() {
                Some(element) => {
                    let byblock = element.eq_ignore_ascii_case("byblock");
                    let bylayer = element.is_empty() || element.eq_ignore_ascii_case("bylayer");
                    let own = if byblock {
                        None
                    } else {
                        named_complex_linetype(
                            doc,
                            crate::entities::mline::element_linetype_name(
                                doc,
                                &sub.common().layer,
                                element,
                                viewport,
                            ),
                        )
                    };
                    let inherited_l0 = bylayer && on_l0;
                    let walks = geom.points.len() >= 2
                        && (own.is_some() || (complex_possible && (byblock || inherited_l0)));
                    (
                        byblock,
                        inherited_l0,
                        own,
                        if walks {
                            ComplexWalk::Points
                        } else {
                            ComplexWalk::None
                        },
                    )
                }
                None => (
                    lt_is_byblock && !own_lt,
                    lt_l0 && !own_lt,
                    own_complex.clone(),
                    complex_walk,
                ),
            };
        let mut extras = geom.extras.map(|extras| *extras).unwrap_or_default();
        if extras.snap_pts.is_empty() {
            if let Some(node) = implicit_node {
                extras.snap_pts.push((node, SnapHint::Node));
            }
        }
        if extras.tangent_geoms.is_empty() {
            if let Some(tangent) = implicit_tangent {
                extras.tangent_geoms.push(tangent);
            }
        }
        // The tessellator turned colour 7's white and black for the sheet; the
        // set is resolved for its background later (`finalize`). A glyph in
        // the member's own colour goes back to it here, or it reads as an
        // inline colour below and no longer follows the INSERT.
        let turned =
            crate::scene::view::render::adapt_to_bg(wire.color, contrast_bg.unwrap_or(bg_color));
        for vertex in &mut extras.text_verts {
            if vertex.color[..3] == turned[..3] {
                vertex.color[..3].copy_from_slice(&wire.color[..3]);
            }
        }
        let details = LocalWireDetails {
            text_verts: extras.text_verts,
            text_by_layer: if on_l0 { extras.text_by_layer } else { Vec::new() },
            searchable_text: extras.searchable_text,
            fill_tris: extras.fill_tris,
            fill_tris_low: extras.fill_tris_low,
            pick_tris: extras.pick_tris,
            pick_tris_low: extras.pick_tris_low,
        }
        .into_optional();
        result.push(LocalWire {
            plot_member: (!doc.header.plotstyle_mode).then_some(sub.common().handle),
            points: geom.points.into_vec(),
            points_low: geom.points_low.into_dense(),
            is_point: matches!(sub, EntityType::Point(_)),
            point_marker: wire.point_marker,
            details,
            key_vertices: geom.key_vertices,
            snap_pts: extras.snap_pts,
            tangent_geoms: extras.tangent_geoms,
            fill_is_3d: wire.fill_is_3d,
            fill_is_2d_solid: wire.fill_is_2d_solid,
            solid_normal: extras.solid_normal,
            color: wire_color,
            layer_locked,
            contrast_bg,
            preserve_color,
            canvas_color,
            aci: wire_aci,
            pattern_length: wire_pattern_length,
            pattern: wire_pattern,
            line_weight_px: if is_proxy { wire.line_weight_px } else { lw_px },
            pattern_stations: extras.pattern_stations,
            world_width: wire.world_width,
            taper_widths: extras.taper_widths,
            plinegen: wire.plinegen,
            snap_only: wire.snap_only,
            region_boundary_click: wire.region_boundary_click,
            plot_visible: wire.plot_visible
                && !wire.snap_only
                && frame_mode.is_none_or(|mode| mode == 1)
                && frame_plots
                && (on_l0 || layer_plottable),
            plot_l0: on_l0,
            source_layer: Arc::clone(&source_layer),
            hide_unselected: frame_mode == Some(0),
            is_fill_only,
            color_is_byblock: wire_color_is_byblock,
            transparency_is_byblock,
            lt_is_byblock,
            entity_lt_scale: sub.common().linetype_scale as f32,
            complex_walk,
            own_complex,
            complex_lt_scale,
            dash_closure: wire.dash_closure,
            lw_is_byblock: lw_is_byblock && !own_lw,
            color_l0: wire_color_l0,
            transparency_l0,
            lt_l0,
            lw_l0: lw_l0 && !own_lw,
            aabb_local,
            // A wipeout's frame sits half a rank above its own mask, as at
            // the top level (convert/tess.rs). At the mask's rank the later
            // mask pass ties the depth test and erases part of the
            // anti-aliased frame, and the frame's fringe then hides a
            // coincident outline drawn after it in a bead pattern.
            local_rank: depth_map.get(&h.value()).map_or(0.0, |d| {
                if matches!(sub, EntityType::Wipeout(_)) {
                    d[0] + 0.5 * d[1]
                } else if is_proxy {
                    // Its fills stay under its lines, within its own slot.
                    d[0] + own_rank * d[1]
                } else {
                    d[0]
                }
            }),
            follows_previous_stroke: false,
            follows_scale: false,
        });
    }
    result
}

fn aabb_from_points_iter<I: IntoIterator<Item = [f32; 3]>>(pts: I) -> [f32; 4] {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in pts {
        if !p[0].is_finite() {
            continue;
        }
        if p[0] < min_x {
            min_x = p[0];
        }
        if p[1] < min_y {
            min_y = p[1];
        }
        if p[0] > max_x {
            max_x = p[0];
        }
        if p[1] > max_y {
            max_y = p[1];
        }
    }
    if min_x.is_infinite() {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        [min_x, min_y, max_x, max_y]
    }
}

/// Transform an absolute XY AABB by `t` and return the world-space XY AABB of
/// the transformed corners (computed in f64 so it stays accurate for distant
/// content).
fn transform_aabb_xy(local: [f32; 4], t: &Transform) -> [f32; 4] {
    let [x0, y0, x1, y1] = local;
    let corners = [
        Vector3::new(x0 as f64, y0 as f64, 0.0),
        Vector3::new(x1 as f64, y0 as f64, 0.0),
        Vector3::new(x1 as f64, y1 as f64, 0.0),
        Vector3::new(x0 as f64, y1 as f64, 0.0),
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for c in corners {
        let v = t.apply(c);
        if v.x < min_x {
            min_x = v.x;
        }
        if v.y < min_y {
            min_y = v.y;
        }
        if v.x > max_x {
            max_x = v.x;
        }
        if v.y > max_y {
            max_y = v.y;
        }
    }
    [min_x as f32, min_y as f32, max_x as f32, max_y as f32]
}

fn aabb_union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    // [0,0,0,0] is the "empty AABB" sentinel produced by aabb_from_points_iter
    // when a wire has no finite points — treat it as if the other side wins.
    if a == [0.0, 0.0, 0.0, 0.0] {
        return b;
    }
    if b == [0.0, 0.0, 0.0, 0.0] {
        return a;
    }
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

pub fn aabb_disjoint_xy(a: [f32; 4], b: [f32; 4]) -> bool {
    a[2] < b[0] || a[0] > b[2] || a[3] < b[1] || a[1] > b[3]
}

// ── Use-time expansion ───────────────────────────────────────────────────────

/// Expand one top-level INSERT into world-space WireModels via the cache.
///
/// Returns `None` if no defn is cached for `ins.block_name`. Returns
/// `Some(empty)` if the defn exists but is empty.
pub fn expand_insert(
    doc: &Document,
    cache: &BlockCache,
    ins: &document::entities::Insert,
    ins_handle: Handle,
    ins_resolved_color: [f32; 4],
    ins_aci: u8,
    ins_pat_len: f32,
    ins_pat: [f32; 8],
    ins_lw_px: f32,
    // The INSERT's own layer style — layer-0 inheritance target for children.
    ins_layer: crate::scene::view::render::InheritStyle,
    ins_layer_aci: u8,
    ins_layer_plottable: bool,
    selected: bool,
    pslt_factor: f32,
    // World-space XY view AABB (with world_offset already subtracted, so the
    // comparison is in the same f32 space as emitted wires). `None` disables
    // frustum culling — every cached sub is emitted.
    view_aabb: Option<[f32; 4]>,
    // World units per screen pixel. When `Some`, wires whose AABB projects
    // smaller than `MIN_PIXEL_SIZE` get skipped entirely (LOD).
    world_per_pixel: Option<f32>,
    // True when `ins.block_name` resolves to an xref BlockRecord. All emitted
    // colors are faded toward `bg_color` so xrefs are visually distinguishable
    // from native content.
    is_xref: bool,
    bg_color: [f32; 4],
    // Current annotation scale. An annotative block scales as one uniform unit
    // about its insertion point; a non-annotative block is unaffected.
    anno_scale: f32,
    scale_policy: crate::scene::BlockScalePolicy,
    // Dimension picture blocks store definition POINTs at their root. They are
    // metadata, not visible geometry; nested POINTs remain regular block data.
    suppress_root_points: bool,
    // The annotation ratio a child's complex linetype bakes in
    // (`tess::complex_linetype_anno`).
    complex_lt_anno: f32,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Option<Vec<WireModel>> {
    let defn = cache.defn(&ins.block_name)?;
    expand_insert_with_defn(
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
    let offsets = crate::scene::render_graph::array_offsets(ins);
    let cell_xform = |offset: &[f64; 3]| {
        crate::scene::render_graph::insert_instance_transform(
            doc,
            ins,
            *offset,
            anno_scale,
            scale_policy,
        )
    };
    if view_aabb.is_some() || world_per_pixel.is_some() {
        let bounds = offsets.iter().fold([0.0_f32; 4], |bounds, offset| {
            aabb_union(
                bounds,
                transform_aabb_xy(defn.metrics.aabb_local, &cell_xform(offset)),
            )
        });
        if view_aabb.is_some_and(|view| aabb_disjoint_xy(bounds, view))
            || world_per_pixel.is_some_and(|wpp| {
                !defn.metrics.has_point_marker && aabb_pixel_size(bounds, wpp) < MIN_PIXEL_SIZE
            })
        {
            return Some(Vec::new());
        }
    }

    let finish = |mut wires: Vec<WireModel>| {
        if let Some(clip) = clip {
            clip.clip_wires(&mut wires);
        }
        Some(wires)
    };
    let instantiate = |cached: &CachedExpansion| {
        let mut wires = Vec::new();
        cached.append_instance(transform_translation(&xform), &name, selected, &mut wires);
        for offset in offsets.iter().skip(1) {
            cached.append_instance(
                transform_translation(&cell_xform(offset)),
                &name,
                selected,
                &mut wires,
            );
        }
        wires
    };
    // Mask-bearing blocks must not reuse translated GPU prototypes: ordinary
    // strokes and wipeout fills have different upload paths. Their shared
    // source_id plus per-copy translated geometry can make a moved INSERT
    // display stale wipeout geometry or disappear as the view changes.
    // Expand these from their definition until both GPU paths share a
    // verified identical instancing convention.
    let can_prototype = cache.prototypes_enabled
        && defn.is_prototype
        && !defn.has_masks
        && !crate::scene::block_construction::is_construction(&ins.common);
    let proto_slot: Option<Arc<std::sync::Mutex<Option<Arc<CachedExpansion>>>>>;
    let mut proto_guard: Option<std::sync::MutexGuard<'_, Option<Arc<CachedExpansion>>>> = None;
    let mut proto_lookup: Option<(u64, ProtoNumericKey)> = None;
    if can_prototype {
        let numeric = proto_numeric_key(
            &xform,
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
            is_xref,
            bg_color,
            anno_scale,
            suppress_root_points,
            insert_layer_locked,
            complex_lt_anno,
            display_options,
        );
        let key = ProtoKeyRef {
            numeric,
            inherited_layer,
            ins_complex: ins_complex.as_ref().map(|lt| lt.name.as_str()),
            l0_complex: l0_complex.as_ref().map(|lt| lt.name.as_str()),
        };
        let hash = key.hash_u64();
        if let Some(cached) = defn.prototypes.get_ready(hash, key) {
            return finish(instantiate(&cached));
        }
        match defn.prototypes.acquire_or_get(hash, key) {
            ProtoAcquire::Ready(cached) => {
                return finish(instantiate(&cached));
            }
            ProtoAcquire::InFlight(slot) => {
                proto_slot = Some(slot);
                let slot_ref = proto_slot.as_ref().expect("slot initialized");
                let guard = slot_ref
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(cached) = guard.as_ref().cloned() {
                    drop(guard);
                    return finish(instantiate(&cached));
                }
                proto_guard = Some(guard);
                proto_lookup = Some((hash, numeric));
            }
        }
    }
    let mut batches = Batches::default();
    let mut visited: Vec<String> = vec![ins.block_name.clone()];

    let ctx = ExpandCtx {
        cache,
        ins_color: ins_resolved_color,
        ins_aci,
        ins_pat_len,
        ins_pat,
        ins_lw_px,
        l0: ins_layer,
        l0_aci: ins_layer_aci,
        l0_plottable: ins_layer_plottable,
        inherited_layer: inherited_layer.map(Arc::from),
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
    };
    // A cached prototype or an array must remain whole for the other
    // placements. Only the single-use root can clip during expansion.
    let mut grouped = clip
        .and_then(|clip| clip.plan_outline())
        .filter(|poly| {
            !cfg!(target_arch = "wasm32")
                && poly.len() >= 3
                && is_xref
                && defn.has_nested
                && defn.subs.len() >= 8192
                && !can_prototype
                && offsets.len() == 1
                && !crate::scene::Scene::low_memory_viewing()
        })
        .map(|poly| (poly, ClipGroups::default()));
    expand_defn(
        defn,
        &xform,
        &ctx,
        &mut batches,
        &mut visited,
        0,
        suppress_root_points,
        (0.0, 1.0),
        grouped.as_mut().map(|(_, groups)| groups),
    );
    if let Some((polygon, groups)) = grouped {
        let extra = std::mem::take(&mut batches.extra_wires);
        let mut wires = batches.finalize(&name, selected, bg_color);
        crate::scene::pick::xclip::clip_wires(&mut wires, polygon);
        let clipped = groups.finish(&ins.block_name, polygon, extra);
        append_extra_wires(&mut wires, clipped, &name, selected);
        return Some(wires);
    }
    let mut wires = batches.finalize(&name, selected, bg_color);
    if proto_guard.is_some() || offsets.len() > 1 {
        let translation = transform_translation(&xform);
        for wire in &mut wires {
            if !is_standalone_analytical_curve(wire) && wire.render_instance.is_none() {
                wire.render_instance = Some(Box::new(crate::display::instance_model::RenderInstance {
                    source_id: crate::display::instance_model::next_source_id(),
                    translation,
                }));
            }
        }
        let cached = Arc::new(CachedExpansion::new(translation, &wires));
        if let Some(mut guard) = proto_guard {
            *guard = Some(Arc::clone(&cached));
            drop(guard);
            if let Some((hash, numeric)) = proto_lookup {
                let key = ProtoKeyRef {
                    numeric,
                    inherited_layer,
                    ins_complex: ctx.ins_complex.as_ref().map(|lt| lt.name.as_str()),
                    l0_complex: ctx.l0_complex.as_ref().map(|lt| lt.name.as_str()),
                };
                defn.prototypes.mark_ready(hash, key, Arc::clone(&cached));
            }
        }
        for offset in offsets.iter().skip(1) {
            cached.append_instance(
                transform_translation(&cell_xform(offset)),
                &name,
                selected,
                &mut wires,
            );
        }
    }
    finish(wires)
}

fn transform_translation(transform: &Transform) -> [f64; 3] {
    [
        transform.matrix.m[0][3],
        transform.matrix.m[1][3],
        transform.matrix.m[2][3],
    ]
}

#[allow(clippy::too_many_arguments)]
fn proto_numeric_key(
    transform: &Transform,
    ins_color: [f32; 4],
    ins_aci: u8,
    ins_pat_len: f32,
    ins_pat: [f32; 8],
    ins_lw_px: f32,
    ins_layer: crate::scene::view::render::InheritStyle,
    layer_aci: u8,
    ins_layer_plottable: bool,
    selected: bool,
    pslt_factor: f32,
    is_xref: bool,
    bg_color: [f32; 4],
    anno_scale: f32,
    suppress_root_points: bool,
    insert_layer_locked: bool,
    complex_lt_anno: f32,
    display_options: DisplayOptions,
) -> ProtoNumericKey {
    let matrix = &transform.matrix.m;
    let flags = (ins_layer_plottable as u8)
        | ((insert_layer_locked as u8) << 1)
        | ((selected as u8) << 2)
        | ((is_xref as u8) << 3)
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
        ins_color: ins_color.map(f32::to_bits),
        ins_pat_len: ins_pat_len.to_bits(),
        ins_pat: ins_pat.map(f32::to_bits),
        ins_lw_px: ins_lw_px.to_bits(),
        layer_color: ins_layer.color.map(f32::to_bits),
        layer_pat_len: ins_layer.pat_len.to_bits(),
        layer_pat: ins_layer.pat.map(f32::to_bits),
        layer_lw_px: ins_layer.lw_px.to_bits(),
        pslt_factor: pslt_factor.to_bits(),
        bg_color: bg_color.map(f32::to_bits),
        anno_scale: anno_scale.to_bits(),
        complex_lt_anno: complex_lt_anno.to_bits(),
        fades: [display_options.xref, display_options.layer_lock, display_options.refedit],
        ins_aci,
        layer_aci,
        flags,
    }
}

pub use crate::display::instance_model::translated_prototype_wire;

fn aabb_pixel_size(local_aabb: [f32; 4], world_per_pixel: f32) -> f32 {
    let w = (local_aabb[2] - local_aabb[0]).abs();
    let h = (local_aabb[3] - local_aabb[1]).abs();
    w.max(h) / world_per_pixel
}

fn stubbable(wire: &WireModel) -> bool {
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
struct ExpandCtx<'a> {
    cache: &'a BlockCache,
    ins_color: [f32; 4],
    ins_aci: u8,
    ins_pat_len: f32,
    ins_pat: [f32; 8],
    ins_lw_px: f32,
    /// Layer-0 inheritance target — the current INSERT's *layer* style, used
    /// for child wires on layer "0" whose properties are ByLayer.
    l0: crate::scene::view::render::InheritStyle,
    l0_aci: u8,
    l0_plottable: bool,
    /// Nearest nonzero INSERT layer inherited by Layer-0 descendants.
    inherited_layer: Option<Arc<str>>,
    /// The nonzero layers of the nested references (block references and
    /// dimension pictures) between the expanded INSERT and this level,
    /// outermost first. See `WireStyle::container_layers`.
    container_layers: Option<Arc<[Arc<str>]>>,
    plot_visible: bool,
    selected: bool,
    pslt_factor: f32,
    // World-space XY view AABB (post world_offset). `None` = no culling.
    view_aabb: Option<[f32; 4]>,
    // World units per screen pixel. `None` = no pixel-size LOD.
    world_per_pixel: Option<f32>,
    // True when this expansion descends from an xref INSERT. Causes emitted
    // colors to be faded toward `bg_color` so the user can tell at a glance
    // which geometry comes from an external reference.
    is_xref: bool,
    bg_color: [f32; 4],
    /// The profile's fade ratios (XDWGFADECTL for `is_xref`).
    display_options: DisplayOptions,
    /// True when the current INSERT is on a locked layer.
    insert_layer_locked: bool,
    /// The linetypes this INSERT's children inherit when they are complex:
    /// ByBlock takes `ins_complex`, a layer-0 ByLayer child takes `l0_complex`.
    ins_complex: Option<Arc<NamedComplexLinetype>>,
    l0_complex: Option<Arc<NamedComplexLinetype>>,
    complex_lt_anno: f32,
    /// Only the walked complex linetypes ([`insert_walks`]).
    walks_only: bool,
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

/// Fade `color` toward `bg` by 50%, preserving alpha. Used to mark xref
/// geometry — the hue stays recognizable but the contrast against the
/// background drops, reading as "washed out".
pub fn fade_toward_bg(color: [f32; 4], bg: [f32; 4]) -> [f32; 4] {
    const T: f32 = 0.5;
    [
        color[0] * (1.0 - T) + bg[0] * T,
        color[1] * (1.0 - T) + bg[1] * T,
        color[2] * (1.0 - T) + bg[2] * T,
        color[3],
    ]
}

/// The fade ratios of the user profile, in percent of the way toward the
/// background: LAYLOCKFADECTL for objects on locked layers, XDWGFADECTL for
/// referenced drawings and XFADECTL for what is outside the REFEDIT working
/// set. Zero or negative fades nothing (a negative value keeps the amount for
/// when it is turned on again. With them FIELDDISPLAY, whether fields show on
/// a gray box. Each scene holds its copy (`display_settings.display_options`),
/// which the application sets; tessellation takes it down with the
/// background colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DisplayOptions {
    pub layer_lock: i32,
    pub xref: i32,
    pub refedit: i32,
    pub field_display: bool,
    pub hatch_osnap: bool,
    /// OLEHIDE: which OLE objects the views leave out (see
    /// `ole2frame::hidden`).
    pub ole_hide: i16,
    /// IMAGEFRAME of the user profile: the image frame a drawing without its
    /// own image variables shows (`frame::mode`).
    pub image_frame: i16,
    /// LINETYPE3DPLINE: 3D polylines draw their linetype; off, they stay
    /// continuous.
    pub linetype_3d_pline: u8,
    /// LWDEFAULT: the width of the Default lineweight, in hundredths of a
    /// millimetre.
    pub default_lineweight: i16,
    /// The view does not look straight down: objects with a plan and a
    /// model display draw the model's.
    pub off_plan: bool,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self { layer_lock: 50, xref: 70, refedit: 70, field_display: true, hatch_osnap: false, ole_hide: 0, image_frame: crate::scene::frame::DEFAULT_PROFILE_IMAGE_FRAME, linetype_3d_pline: 0, default_lineweight: DEFAULT_LINEWEIGHT, off_plan: false }
    }
}

/// The Default lineweight, in hundredths of a millimetre, until LWDEFAULT sets
/// another one.
pub const DEFAULT_LINEWEIGHT: i16 = 25;

/// LWDEFAULT as [`set_profile_display_options`] last set it. Lineweights are
/// resolved far below the places that know the options, so it is read here.
static PROFILE_DEFAULT_LINEWEIGHT: std::sync::atomic::AtomicI16 =
    std::sync::atomic::AtomicI16::new(DEFAULT_LINEWEIGHT);

/// The width the Default lineweight stands for, in millimetres.
pub fn default_lineweight_mm() -> f32 {
    f32::from(PROFILE_DEFAULT_LINEWEIGHT.load(std::sync::atomic::Ordering::Relaxed)) / 100.0
}

/// The profile's options, for a scene made where the application cannot
/// hand it its copy: the loader prepares a drawing's first sets in one of its
/// own, and those must carry the same fades (#4793).
static PROFILE_DISPLAY_OPTIONS: std::sync::Mutex<Option<DisplayOptions>> = std::sync::Mutex::new(None);

/// The application sets the profile's options here whenever they change.
pub fn set_profile_display_options(options: DisplayOptions) {
    PROFILE_DEFAULT_LINEWEIGHT.store(
        options.default_lineweight,
        std::sync::atomic::Ordering::Relaxed,
    );
    if let Ok(mut profile) = PROFILE_DISPLAY_OPTIONS.lock() {
        *profile = Some(options);
    }
}

/// What a new scene starts with: the profile's options, once the application
/// has set them.
pub fn profile_display_options() -> DisplayOptions {
    PROFILE_DISPLAY_OPTIONS.lock().ok().and_then(|profile| *profile).unwrap_or_default()
}

fn fade(color: [f32; 4], bg: [f32; 4], percent: i32) -> [f32; 4] {
    let t = percent.clamp(0, 90) as f32 / 100.0;
    [
        color[0] * (1.0 - t) + bg[0] * t,
        color[1] * (1.0 - t) + bg[1] * t,
        color[2] * (1.0 - t) + bg[2] * t,
        color[3],
    ]
}

/// A colour of an object on a locked layer, faded by LAYLOCKFADECTL.
pub fn layer_lock_fade(color: [f32; 4], bg: [f32; 4], display_options: DisplayOptions) -> [f32; 4] {
    fade(color, bg, display_options.layer_lock)
}

/// A colour outside the REFEDIT working set, faded by XFADECTL.
pub fn refedit_fade(color: [f32; 4], bg: [f32; 4], display_options: DisplayOptions) -> [f32; 4] {
    fade(color, bg, display_options.refedit)
}

/// A referenced drawing's colour faded by XDWGFADECTL.
pub fn xref_fade(color: [f32; 4], bg: [f32; 4], display_options: DisplayOptions) -> [f32; 4] {
    fade(color, bg, display_options.xref)
}

/// Style fingerprint used to group local wires into a single GPU buffer.
/// f32 fields are bit-cast to u32 to make the key Hash + Eq.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct StyleKey {
    plot_member: Option<Handle>,
    /// Keep identical geometry on different effective layers in distinct
    /// batches; a finalized WireModel has only one layer attribution.
    effective_layer: Option<Arc<str>>,
    /// Likewise for the references a wire is drawn through.
    container_layers: Option<Arc<[Arc<str>]>>,
    color: [u32; 4],
    contrast_bg: Option<[u32; 4]>,
    preserve_color: bool,
    canvas_color: bool,
    pattern_length: u32,
    pattern: [u32; 8],
    line_weight_px: u32,
    source_length: u32,
    /// Wide-polyline band width (bit-cast). Keeps bands of different widths — and
    /// bands vs thin wires of the same colour/style — in separate batches so the
    /// finalized WireModel carries one correct `world_width`.
    world_width: u32,
    point_marker: Option<PointMarkerKey>,
    aci: u8,
    plinegen: bool,
    /// Marks batches that emit only `fill_tris` with no wire `points`. The
    /// face3d pipeline uses `wire.points.is_empty()` as the "skip dim"
    /// discriminator, so greek fills must stay in their own batches even
    /// when their color/style would otherwise collide with regular wires.
    is_fill_only: bool,
    /// Part of the batch key so planar SOLID fills remain independently
    /// switchable after block geometry is merged by style.
    fill_is_2d_solid: bool,
    /// Bit-cast direction a planar SOLID was drawn with, so solids drawn in
    /// different directions stay in batches of their own.
    solid_normal: Option<[u32; 3]>,
    fill_is_3d: bool,
    snap_only: bool,
    dash_closure: DashClosure,
    region_boundary_click: bool,
    plot_visible: bool,
    hide_unselected: bool,
    /// Bit-cast composed block-local depth for band wires (`0` = no override).
    /// Keeps bands of different in-block draw ranks in separate batches so
    /// each finalized WireModel carries one correct `depth_override`.
    depth_bits: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PointMarkerKey {
    origin: [u64; 3],
    normal: [u64; 3],
    axis_x: [u64; 3],
    axis_y: [u64; 3],
    viewport_percent: u32,
}

#[derive(Default, Debug)]
struct BatchEntry {
    plot_member: Option<Handle>,
    effective_layer: Option<Arc<str>>,
    container_layers: Option<Arc<[Arc<str>]>>,
    color: [f32; 4],
    contrast_bg: Option<[f32; 4]>,
    preserve_color: bool,
    canvas_color: bool,
    pattern_length: f32,
    pattern: [f32; 8],
    line_weight_px: f32,
    pattern_stations: Vec<f32>,
    pattern_station_segments: Vec<i32>,
    pattern_station_pieces: Vec<PatternStationPiece>,
    source_length: f32,
    world_width: f32,
    /// Per-point band widths, aligned with `points`, once any member of the
    /// batch tapers; members appended before that are back-filled with the
    /// batch's constant `world_width`. Empty = every member is a constant band.
    taper_widths: Vec<f32>,
    point_marker: Option<PointMarker>,
    aci: u8,
    plinegen: bool,
    /// Composed block-local draw-order offset for a band batch (see
    /// `WireModel::depth_override`). `None` for every other batch.
    local_depth: Option<f32>,
    points: Vec<[f32; 3]>,
    points_low: Vec<[f32; 3]>,
    snap_pts: Vec<(glam::DVec3, SnapHint)>,
    key_vertices: Vec<[f64; 3]>,
    tangent_geoms: Vec<TangentGeom>,
    fill_tris: Vec<[f32; 3]>,
    /// Double-single low residual paired with `fill_tris`, so block fills stay
    /// precise at UTM-scale coordinates (the renderer's relative-to-eye path
    /// reconstructs `high + low`). Without it absolute f32 fills quantize to
    /// ~0.5 m and the greek-text rectangles shear.
    fill_tris_low: Vec<[f32; 3]>,
    fill_is_3d: bool,
    fill_is_2d_solid: bool,
    solid_normal: Option<[f32; 3]>,
    snap_only: bool,
    dash_closure: DashClosure,
    region_boundary_click: bool,
    plot_visible: bool,
    hide_unselected: bool,
    follows_scale: bool,
    text_halo: bool,
    /// Accumulated thickness-wall pick geometry, paired high/low like
    /// `fill_tris`. Pick-only — no GPU batch reads this.
    pick_tris: Vec<[f32; 3]>,
    pick_tris_low: Vec<[f32; 3]>,
    /// Accumulated SDF glyph quads (world space) for block-instance text.
    text_verts: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    searchable_text: Vec<crate::display::wire_model::SearchableTextRun>,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct NestedPrototypeKey {
    block_name: String,
    linear: [u64; 9],
    style: Vec<u32>,
    inherited_layer: Option<Arc<str>>,
    container_layers: Option<Arc<[Arc<str>]>>,
    selected: bool,
    is_xref: bool,
    depth_scale: u32,
    suppress_root_points: bool,
}

#[derive(Clone, Debug)]
struct NestedPrototype {
    translation: [f64; 3],
    depth_base: f32,
    /// The wires every further copy repeats one by one.
    wires: Arc<Vec<WireModel>>,
    /// The part a further copy carries as one stub wire, and its XY box.
    stubbed: Option<(Arc<Vec<WireModel>>, [f32; 4])>,
}

/// Hard cap on point count for a single batched WireModel. Above this the
/// current batch is finalized (pushed into `closed`) and a fresh one is
/// started under the same style. Each WireModel point becomes ~6 GPU
/// vertices of 96 bytes — 200k points fits well under wgpu's 256 MB
/// per-buffer ceiling.
const MAX_POINTS_PER_BATCH: usize = 200_000;

#[derive(Default, Debug)]
struct Batches {
    by_style: HashMap<StyleKey, BatchEntry>,
    /// Batches that overflowed `MAX_POINTS_PER_BATCH` and have been closed.
    closed: Vec<BatchEntry>,
    /// The walked complex linetypes ([`LocalWire::follows_scale`]), open and
    /// closed: a walk never shares a batch with what holds still. Apart from
    /// `by_style`, so the batches of a block that walks nothing come out in
    /// the order they always did.
    walks: HashMap<StyleKey, BatchEntry>,
    walks_closed: Vec<BatchEntry>,
    /// Already-finalized wires that bypass the point batcher — currently the
    /// clipped output of an XCLIP'd nested insert, which is produced as whole
    /// WireModels by `clip_wires`. Appended verbatim at `finalize` (only their
    /// name/selected flag are stamped to match the host insert).
    extra_wires: Vec<WireModel>,
    nested_prototypes: HashMap<NestedPrototypeKey, NestedPrototype>,
    /// The plain stroke batched last, for the stroke after it to join.
    stroke_run: Option<StrokeRun>,
}

/// Where the last plain stroke went: which definition wire it was (by
/// address, compared and never read), the batch it landed in and its depth.
#[derive(Debug)]
struct StrokeRun {
    wire: usize,
    key: StyleKey,
    depth: Option<f32>,
}

impl BatchEntry {
    fn new(
        effective_layer: Arc<str>,
        color: [f32; 4],
        contrast_bg: Option<[f32; 4]>,
        preserve_color: bool,
        canvas_color: bool,
        pat_len: f32,
        pat: [f32; 8],
        lw_px: f32,
        source_length: f32,
        world_width: f32,
        point_marker: Option<PointMarker>,
        aci: u8,
        plinegen: bool,
        _is_fill_only: bool,
        fill_is_2d_solid: bool,
        fill_is_3d: bool,
        plot_visible: bool,
        hide_unselected: bool,
    ) -> Self {
        // `is_fill_only` is part of the StyleKey hash so greek fills never
        // share a batch with regular wires (otherwise the finalized
        // WireModel would have both `points` and `fill_tris`, defeating
        // the face3d-dim discriminator). It isn't stored on the entry
        // itself — the empty `points` field is enough at finalize time.
        Self {
            effective_layer: Some(effective_layer),
            color,
            contrast_bg,
            preserve_color,
            canvas_color,
            pattern_length: pat_len,
            pattern: pat,
            line_weight_px: lw_px,
            source_length,
            world_width,
            point_marker,
            aci,
            plinegen,
            fill_is_2d_solid,
            solid_normal: None,
            fill_is_3d,
            plot_visible,
            hide_unselected,
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
            ..Default::default()
        }
    }
}

impl Batches {
    fn finalize(self, name: &str, selected: bool, bg_color: [f32; 4]) -> Vec<WireModel> {
        // Convert once: `name.to_string().into()` per wire allocated a heap
        // String even when the name fits WireName's inline form.
        let name: crate::display::wire_model::WireName = name.into();
        let extra = self.extra_wires;
        let mut out: Vec<WireModel> = self
            .closed
            .into_iter()
            .chain(self.by_style.into_values())
            .chain(self.walks_closed)
            .chain(self.walks.into_values())
            .map(|mut b| {
                if b.hide_unselected && !selected {
                    b.points.clear();
                    b.points_low.clear();
                    b.pattern_stations.clear();
                    b.pattern_station_segments.clear();
                    b.pattern_station_pieces.clear();
                }
                let aabb = if b.min_x.is_infinite() {
                    WireModel::UNBOUNDED_AABB
                } else {
                    [b.min_x, b.min_y, b.max_x, b.max_y]
                };
                let contrast_bg = b.contrast_bg.unwrap_or(bg_color);
                // Record what this resolution consumed, so switching layout can
                // redo it for another background instead of re-running the
                // tessellation that produced identical geometry. Skipped when
                // the resolution is a no-op — a preserved colour with no canvas
                // fill looks the same under every background.
                let bg_adapt: crate::display::wire_model::BgAdapt =
                    (b.canvas_color || !b.preserve_color).then(|| {
                        Box::new(crate::display::wire_model::BgAdaptInputs {
                            raw_color: b.color,
                            text_raw_colors: if b.preserve_color {
                                Vec::new()
                            } else {
                                b.text_verts.iter().map(|v| v.color).collect()
                            },
                            contrast_bg: b.contrast_bg,
                            canvas_color: b.canvas_color,
                            preserve_color: b.preserve_color,
                        })
                    });
                let color = if b.canvas_color {
                    bg_color
                } else if b.preserve_color {
                    b.color
                } else {
                    crate::scene::view::render::adapt_to_bg(b.color, contrast_bg)
                };
                if !b.preserve_color {
                    for vertex in &mut b.text_verts {
                        vertex.color =
                            crate::scene::view::render::adapt_to_bg(vertex.color, contrast_bg);
                    }
                }
                // Glyph quads stay at neutral depth on purpose: the per-wire
                // depth_override (b.local_depth) is composed with the insert's
                // scene-graph level at upload time (wire_draw_depth:
                // depths[insert] + override * half), the same place the
                // wipeout/hatch fills get theirs. Baking the raw child rank
                // into the vertices here would double-count it in per-block
                // label units — for a negative rank that sinks the text below
                // its own block's wipes instead of ahead of them.
                if !b.pattern_stations.is_empty() {
                    b.pattern_stations = encode_pattern_stations(
                        std::mem::take(&mut b.pattern_stations),
                        b.source_length,
                        &b.pattern_station_segments,
                        &b.pattern_station_pieces,
                    );
                }
                WireModel {
                    bg_adapt,
                    point_marker: b.point_marker.map(Box::new),
                    world_width: b.world_width,
                    display_visible: !b.snap_only && (!b.hide_unselected || selected),
                    snap_only: b.snap_only,
                    region_boundary_click: b.region_boundary_click,
                    plot_visible: b.plot_visible,
                    fill_is_3d: b.fill_is_3d,
                    fill_is_2d_solid: b.fill_is_2d_solid,
                    dash_closure: b.dash_closure,
                    name: name.clone(),
                    color,
                    selected,
                    line_weight_px: b.line_weight_px,
                    aci: b.aci,
                    aabb,
                    plinegen: b.plinegen,
                    style: crate::display::wire_model::WireStyle {
                        effective_layer: b.effective_layer,
                        container_layers: b.container_layers,
                        block_member: b
                            .plot_member
                            .and_then(|h| std::num::NonZeroU64::new(h.value())),
                        pattern_length: b.pattern_length,
                        pattern: b.pattern,
                        depth_override: b.local_depth,
                        follows_scale: b.follows_scale,
                        text_halo: b.text_halo,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::scene::WireGeom {
                        points: b.points.into(),
                        points_low: b.points_low.into(),
                        key_vertices: b.key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts: b.snap_pts,
                            tangent_geoms: b.tangent_geoms,
                            taper_widths: b.taper_widths,
                            pattern_stations: b.pattern_stations,
                            text_verts: b.text_verts,
                            searchable_text: b.searchable_text,
                            pick_tris: b.pick_tris,
                            pick_tris_low: b.pick_tris_low,
                            fill_tris: b.fill_tris,
                            fill_tris_low: b.fill_tris_low,
                            solid_normal: b.solid_normal,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                }
            })
            .collect();
        append_extra_wires(&mut out, extra, &name, selected);
        out
    }
}

// Clipped nested-insert wires are already whole WireModels. Stamp the
// host insert's name/selection so picking maps them back correctly.
fn append_extra_wires(
    out: &mut Vec<WireModel>,
    extra: Vec<WireModel>,
    name: &crate::display::wire_model::WireName,
    selected: bool,
) {
    for mut w in extra {
        w.name = name.clone();
        w.selected = selected;
        out.push(w);
    }
}

fn style_key(
    effective_layer: Arc<str>,
    color: [f32; 4],
    contrast_bg: Option<[f32; 4]>,
    preserve_color: bool,
    canvas_color: bool,
    pat_len: f32,
    pat: [f32; 8],
    lw_px: f32,
    source_length: f32,
    world_width: f32,
    point_marker: Option<PointMarker>,
    aci: u8,
    plinegen: bool,
    is_fill_only: bool,
    fill_is_2d_solid: bool,
    fill_is_3d: bool,
    plot_visible: bool,
    hide_unselected: bool,
    local_depth: Option<f32>,
) -> StyleKey {
    StyleKey {
        plot_member: None,
        effective_layer: Some(effective_layer),
        container_layers: None,
        color: [
            color[0].to_bits(),
            color[1].to_bits(),
            color[2].to_bits(),
            color[3].to_bits(),
        ],
        contrast_bg: contrast_bg.map(|color| color.map(f32::to_bits)),
        preserve_color,
        canvas_color,
        pattern_length: pat_len.to_bits(),
        pattern: [
            pat[0].to_bits(),
            pat[1].to_bits(),
            pat[2].to_bits(),
            pat[3].to_bits(),
            pat[4].to_bits(),
            pat[5].to_bits(),
            pat[6].to_bits(),
            pat[7].to_bits(),
        ],
        line_weight_px: lw_px.to_bits(),
        source_length: source_length.to_bits(),
        world_width: world_width.to_bits(),
        point_marker: point_marker.map(|marker| PointMarkerKey {
            origin: marker.origin.to_array().map(f64::to_bits),
            normal: marker.normal.to_array().map(f64::to_bits),
            axis_x: marker.axis_x.to_array().map(f64::to_bits),
            axis_y: marker.axis_y.to_array().map(f64::to_bits),
            viewport_percent: marker.viewport_percent.to_bits(),
        }),
        aci,
        plinegen,
        is_fill_only,
        fill_is_2d_solid,
        solid_normal: None,
        fill_is_3d,
        snap_only: false,
        dash_closure: DashClosure::Open,
        region_boundary_click: false,
        plot_visible,
        hide_unselected,
        depth_bits: local_depth.map_or(0, f32::to_bits),
    }
}

impl NestedPrototype {
    fn new(wires: Vec<WireModel>, translation: [f64; 3], depth_base: f32) -> Self {
        // Further copies carry the block-drawn part as one stub instead
        // of a wire per primitive (#1698).
        let (stubbed, repeated): (Vec<_>, Vec<_>) = wires.into_iter().partition(stubbable);
        let stubbed = (!stubbed.is_empty()).then(|| {
            let aabb = crate::display::instance_model::prototype_aabb(&stubbed);
            (Arc::new(stubbed), aabb)
        });
        Self {
            translation,
            depth_base,
            wires: Arc::new(repeated),
            stubbed,
        }
    }

    fn append(&self, out: &mut Vec<WireModel>, translation: [f64; 3], depth: f32) {
        let delta = std::array::from_fn(|axis| translation[axis] - self.translation[axis]);
        let depth_delta = depth - self.depth_base;
        out.extend(self.wires.iter().map(|wire| {
            let mut wire = translated_prototype_wire(wire, "", delta);
            crate::display::instance_model::shift_depth(&mut wire, depth_delta);
            wire
        }));
        if let Some((prototype, aabb)) = &self.stubbed {
            out.push(crate::display::instance_model::stub_wire(
                Arc::clone(prototype),
                *aabb,
                delta,
                depth_delta,
            ));
        }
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
    for wire in &mut wires {
        if !is_standalone_analytical_curve(wire) && wire.render_instance.is_none() {
            wire.render_instance = Some(Box::new(crate::display::instance_model::RenderInstance {
                source_id: crate::display::instance_model::next_source_id(),
                translation,
            }));
        }
    }
    wires
}

/// At the root of a large clipped reference, group just the independent
/// nested prototypes. The parent's style batches and inline children still
/// follow the ordinary walk. Positions in `extra_wires` include any text,
/// analytical curves and nested clips interleaved with these instances.
#[derive(Default)]
struct ClipGroups<'a> {
    keys: HashMap<NestedPrototypeKey, usize>,
    groups: Vec<ClipGroup<'a>>,
    order: Vec<(usize, usize)>,
}

struct ClipGroup<'a> {
    defn: &'a BlockDefn,
    name: String,
    transform: Transform,
    ctx: ExpandCtx<'a>,
    suppress_root_points: bool,
    range: (f32, f32),
    copies: Vec<([f64; 3], f32)>,
}

impl ClipGroup<'_> {
    fn clipped(self, root: &str, polygon: &[[f64; 2]]) -> std::vec::IntoIter<Box<[WireModel]>> {
        use crate::scene::pick::xclip::clip_wires;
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
        clip_wires(&mut first, polygon);
        // A retain can leave a mostly empty vector with the capacity of
        // the entire reference. Only hold the survivors until the merge.
        results.push(first.into_boxed_slice());
        if let Some(source) = source {
            use crate::par::prelude::*;
            let place = |&(translation, depth): &([f64; 3], f32)| {
                let mut copy = Vec::new();
                source.append(&mut copy, translation, depth);
                clip_wires(&mut copy, polygon);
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
    fn finish(self, root: &str, polygon: &[[f64; 2]], extra: Vec<WireModel>) -> Vec<WireModel> {
        use crate::par::prelude::*;
        use crate::scene::pick::xclip::clip_wires;
        drop(self.keys);
        let mut groups: Vec<_> = self
            .groups
            .into_par_iter()
            .map(|group| group.clipped(root, polygon))
            .collect();
        let mut out = Vec::new();
        let mut plain = extra.into_iter();
        let mut at = 0;
        for (position, group) in self.order {
            if position > at {
                let mut run: Vec<_> = plain.by_ref().take(position - at).collect();
                clip_wires(&mut run, polygon);
                out.extend(run);
                at = position;
            }
            out.extend(
                groups[group]
                    .next()
                    .expect("one result per nested placement")
                    .into_vec(),
            );
        }
        let mut tail: Vec<_> = plain.collect();
        clip_wires(&mut tail, polygon);
        out.extend(tail);
        out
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
                // `lw.aabb_local` is in the defn's offset frame; re-add
                // `defn_lo` (in f64) before composing with `accum_xform`
                // so culling uses correct world-space corners.
                let world = transform_aabb_xy(lw.aabb_local, accum_xform);
                let local = [
                    world[0] as f32,
                    world[1] as f32,
                    world[2] as f32,
                    world[3] as f32,
                ];
                if let Some(view) = ctx.view_aabb {
                    if aabb_disjoint_xy(local, view) {
                        continue;
                    }
                }
                if let Some(wpp) = ctx.world_per_pixel {
                    // SDF text wires carry glyph quads but no points; they
                    // render at every zoom (no text LOD), so exempt them from
                    // the sub-pixel cull that drops tiny stroke / fill geometry.
                    let is_text = !lw.details().text_verts.is_empty();
                    if !is_text && aabb_pixel_size(local, wpp) < MIN_PIXEL_SIZE {
                        continue;
                    }
                }
                let previous = match index.checked_sub(1).map(|before| &defn.subs[before]) {
                    Some(LocalSub::Wire(previous)) if lw.follows_previous_stroke => Some(previous),
                    _ => None,
                };
                emit_wire(lw, accum_xform, ctx, out, d_range, previous);
            }
            LocalSub::Nested(nref) => {
                out.stroke_run = None;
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
                let inner_ctx = ExpandCtx {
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
                };
                // The attributes sit in the nested insert's own slot, at their
                // rank over its members: in the outer block's range at rank 0
                // a solid mask of the nested block covered them (#4793).
                let attachment_range = (
                    d_range.0 + nref.local_rank * d_range.1,
                    d_range.1
                        / (ctx.cache.defn(&nref.block_name).map_or(1, |defn| defn.child_count.max(1))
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
                            &inner_ctx,
                            out,
                            attachment_range,
                            None,
                        );
                    }
                }
                if visited
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(&nref.block_name))
                {
                    if ctx.cache.record_cycle_warning(&nref.block_name) {
                        eprintln!(
                            "Warning: circular block reference detected for block \"{}\"; cutting cycle",
                            nref.block_name
                        );
                    }
                    continue;
                }
                let Some(nested_defn) = ctx.cache.defn(&nref.block_name) else {
                    continue;
                };
                // A reference attached inside a block fades as a reference,
                // under the block as at the top (#4793).
                let inner_ctx = ExpandCtx {
                    is_xref: inner_ctx.is_xref || nested_defn.is_xref,
                    ..inner_ctx
                };
                let world = nref
                    .instance_offsets
                    .iter()
                    .fold([0.0_f32; 4], |aabb, offset| {
                        let composed = nested_instance_transform(nref, *offset).then(accum_xform);
                        aabb_union(
                            aabb,
                            transform_aabb_xy(nested_defn.metrics.aabb_local, &composed),
                        )
                    });
                let local = [world[0], world[1], world[2], world[3]];
                if let Some(view) = ctx.view_aabb {
                    if aabb_disjoint_xy(local, view) {
                        continue;
                    }
                }
                if let Some(wpp) = ctx.world_per_pixel {
                    if aabb_pixel_size(local, wpp) < MIN_PIXEL_SIZE {
                        continue;
                    }
                }
                visited.push(nref.block_name.clone());
                // Children of this nested insert stack inside the slot its own
                // rank owns — same composition the scene graph applies.
                let nested_range = (
                    d_range.0 + nref.local_rank * d_range.1,
                    d_range.1 / (nested_defn.child_count.max(1) as f32 + 1.0),
                );
                let composed_for =
                    |offset: &[f64; 3]| nested_instance_transform(nref, *offset).then(accum_xform);
                if nested_defn.inline_point_cost.is_some() && nref.clip.is_none() {
                    for offset in &nref.instance_offsets {
                        expand_defn(
                            nested_defn,
                            &composed_for(offset),
                            &inner_ctx,
                            out,
                            visited,
                            depth + 1,
                            nref.suppress_root_points,
                            nested_range,
                            None,
                        );
                    }
                } else if let Some(clip) = &nref.clip {
                    let base_composed = nref.xform.then(accum_xform);
                    let base_translation = transform_translation(&base_composed);
                    let base_clip = clip.transformed(accum_xform);
                    let mut first: Option<(Vec<WireModel>, [f64; 3])> = None;
                    for offset in &nref.instance_offsets {
                        let composed = composed_for(offset);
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
                        expand_defn(
                            nested_defn,
                            &composed,
                            &inner_ctx,
                            &mut sub,
                            visited,
                            depth + 1,
                            nref.suppress_root_points,
                            nested_range,
                            None,
                        );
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
                } else {
                    for offset in &nref.instance_offsets {
                        let composed = composed_for(offset);
                        let translation = transform_translation(&composed);
                        let key = nested_prototype_key(
                            &nref.block_name,
                            &composed,
                            &inner_ctx,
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
                                &inner_ctx,
                                visited,
                                depth + 1,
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
                visited.pop();
            }
        }
    }
}

/// Resolve a cached LocalWire's final colour against the current expansion
/// context: selection override first, then ByBlock → insert colour, then the
/// layer-0 rule → insert-layer colour, else the cached colour; finally xref
/// fade. Shared by the stroke, fill, and greeked-text emit paths.
fn resolve_wire_color(lw: &LocalWire, ctx: &ExpandCtx) -> [f32; 4] {
    resolve_color(lw, ctx, lw.color_is_byblock, lw.color_l0)
}

/// [`resolve_wire_color`] for a colour that is ByBlock (`byblock`) or the
/// ByLayer of a layer-0 member (`l0`), whatever the wire's own flags say.
fn resolve_color(lw: &LocalWire, ctx: &ExpandCtx, byblock: bool, l0: bool) -> [f32; 4] {
    let mut color = if ctx.selected {
        WireModel::SELECTED
    } else if byblock {
        ctx.ins_color
    } else if l0 {
        ctx.l0.color
    } else {
        lw.color
    };
    if !ctx.selected {
        color[3] = if lw.transparency_is_byblock {
            ctx.ins_color[3]
        } else if lw.transparency_l0 {
            ctx.l0.color[3]
        } else {
            lw.color[3]
        };
    }
    if ctx.is_xref && !ctx.selected {
        color = xref_fade(color, ctx.bg_color, ctx.display_options);
    }
    // ByBlock and layer-0 colours may already inherit the faded INSERT style.
    // Do not fade those a second time; an explicitly coloured child still
    // needs the current INSERT-layer fade applied here.
    let inherited_color = byblock || l0;
    if !ctx.selected && (lw.layer_locked || (ctx.insert_layer_locked && !inherited_color)) {
        color = layer_lock_fade(color, ctx.bg_color, ctx.display_options);
    }
    color
}

/// The fades `resolve_color` gives a wire's own colour, for a glyph that keeps
/// a colour of its own (an inline `\C` run): XDWGFADECTL in a reference,
/// LAYLOCKFADECTL on a locked layer or under a reference on one.
fn fade_own_glyph_color(color: [f32; 4], lw: &LocalWire, ctx: &ExpandCtx) -> [f32; 4] {
    if ctx.selected {
        return color;
    }
    let mut color = color;
    if ctx.is_xref {
        color = xref_fade(color, ctx.bg_color, ctx.display_options);
    }
    if lw.layer_locked || ctx.insert_layer_locked {
        color = layer_lock_fade(color, ctx.bg_color, ctx.display_options);
    }
    color
}

/// How much an INSERT transform stretches this wire's length.
///
/// A non-uniform INSERT has no single global scale. Weight each segment by its
/// local length, producing the exact factor for a line and a stable
/// path-weighted approximation for a polyline or tessellated curve.
fn transformed_wire_length_scale(lw: &LocalWire, xform: &Transform) -> f32 {
    let mut local_length = 0.0_f64;
    let mut transformed_length = 0.0_f64;
    let mut previous: Option<Vector3> = None;

    for (index, point) in lw.points.iter().enumerate() {
        if !point.iter().all(|v| v.is_finite()) {
            previous = None;
            continue;
        }
        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
        let current = Vector3::new(
            point[0] as f64 + low[0] as f64,
            point[1] as f64 + low[1] as f64,
            point[2] as f64 + low[2] as f64,
        );
        if let Some(prev) = previous {
            let delta = current - prev;
            let segment_length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
            if segment_length > 1e-12 {
                let transformed = xform.matrix.transform_direction(delta);
                local_length += segment_length;
                transformed_length += (transformed.x * transformed.x
                    + transformed.y * transformed.y
                    + transformed.z * transformed.z)
                    .sqrt();
            }
        }
        previous = Some(current);
    }

    if local_length > 1e-12 && transformed_length.is_finite() {
        (transformed_length / local_length) as f32
    } else {
        1.0
    }
}

struct TransformedStationData {
    values: Vec<f32>,
    source_length: f32,
    point_segments: Vec<i32>,
    pieces: Vec<PatternStationPiece>,
}

fn transformed_station_data(
    values: &[f32],
    map: &PatternStationMap,
    plinegen: bool,
    xform: &Transform,
) -> Option<TransformedStationData> {
    if values.len() != map.point_segments.len() || map.pieces.is_empty() {
        return None;
    }

    let mut pieces = Vec::with_capacity(map.pieces.len());
    let mut global = 0.0_f32;
    let mut local = 0.0_f32;
    let mut current_segment = None;
    for piece in &map.pieces {
        if current_segment != Some(piece.source_segment) {
            current_segment = Some(piece.source_segment);
            local = 0.0;
        }
        let vector = Vector3::new(
            piece.vector[0] as f64,
            piece.vector[1] as f64,
            piece.vector[2] as f64,
        );
        let mapped = xform.matrix.transform_direction(vector);
        let chord = vector.length();
        let mapped_chord = mapped.length();
        let original_length = (piece.source_distances[1] - piece.source_distances[0]).abs();
        let length = if chord > 1e-12 && mapped_chord.is_finite() {
            original_length * (mapped_chord / chord) as f32
        } else {
            original_length
        };
        pieces.push(PatternStationPiece {
            source_segment: piece.source_segment,
            source_distances: [global, global + length],
            segment_distances: [local, local + length],
            vector: [mapped.x as f32, mapped.y as f32, mapped.z as f32],
        });
        global += length;
        local += length;
    }

    let fallback_scale = map
        .pieces
        .last()
        .map(|piece| piece.source_distances[1])
        .filter(|length| length.abs() > 1e-12)
        .map_or(1.0, |length| global / length);
    let mapped_values = values
        .iter()
        .zip(&map.point_segments)
        .map(|(&value, &segment)| {
            if segment < 0 {
                return 0.0;
            }
            let segment = segment as u32;
            let range = |piece: &PatternStationPiece| {
                if plinegen {
                    piece.source_distances
                } else {
                    piece.segment_distances
                }
            };
            let distance_to = |piece: &PatternStationPiece| {
                let [start, end] = range(piece);
                if value < start {
                    start - value
                } else if value > end {
                    value - end
                } else {
                    0.0
                }
            };
            let Some((old_piece, new_piece)) = map
                .pieces
                .iter()
                .zip(&pieces)
                .filter(|(piece, _)| piece.source_segment == segment)
                .min_by(|(a, _), (b, _)| distance_to(a).total_cmp(&distance_to(b)))
            else {
                return value * fallback_scale;
            };
            let old = range(old_piece);
            let new = range(new_piece);
            let span = old[1] - old[0];
            let t = if span.abs() > 1e-12 {
                ((value - old[0]) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            new[0] + (new[1] - new[0]) * t
        })
        .collect();

    Some(TransformedStationData {
        values: mapped_values,
        source_length: global,
        point_segments: map.point_segments.clone(),
        pieces,
    })
}

fn transformed_point_marker(marker: PointMarker, xform: &Transform) -> (PointMarker, f64) {
    let origin = xform.apply(Vector3::new(
        marker.origin.x,
        marker.origin.y,
        marker.origin.z,
    ));
    let map_direction = |direction: glam::DVec3| {
        let mapped =
            xform
                .matrix
                .transform_direction(Vector3::new(direction.x, direction.y, direction.z));
        KernelVec3::new(mapped.x, mapped.y, mapped.z)
    };
    let mapped_normal = map_direction(marker.normal);
    let normal_scale = mapped_normal.length().max(f64::MIN_POSITIVE);
    let normal = mapped_normal.normalize().unwrap_or(KernelVec3::Z);
    let mapped_x = map_direction(marker.axis_x);
    let axis_x = (mapped_x - normal * mapped_x.dot(normal))
        .normalize()
        .unwrap_or(KernelVec3::X);
    let mapped_y = map_direction(marker.axis_y);
    let axis_y = (mapped_y - normal * mapped_y.dot(normal) - axis_x * mapped_y.dot(axis_x))
        .normalize()
        .or_else(|| normal.cross(axis_x).normalize())
        .unwrap_or(KernelVec3::Y);
    (
        PointMarker {
            origin: glam::DVec3::new(origin.x, origin.y, origin.z),
            normal: glam::DVec3::from_array(normal.to_array()),
            axis_x: glam::DVec3::from_array(axis_x.to_array()),
            axis_y: glam::DVec3::from_array(axis_y.to_array()),
            viewport_percent: marker.viewport_percent,
        },
        normal_scale,
    )
}

fn transformed_marker_point(
    point: KernelVec3,
    source: PointMarker,
    target: PointMarker,
    axial_scale: f64,
) -> KernelVec3 {
    let source_origin = KernelVec3::from(source.origin.to_array());
    let source_normal = KernelVec3::from(source.normal.to_array())
        .normalize()
        .unwrap_or(KernelVec3::Z);
    let delta = point - source_origin;
    let axial = delta.dot(source_normal);
    let source_plane = KernelPlane::from_axes(
        source.origin.to_array(),
        source.axis_x.to_array(),
        source.axis_y.to_array(),
    );
    let uv = source_plane
        .project_vector((delta - source_normal * axial).to_array())
        .unwrap_or([0.0; 2]);
    let target_plane = KernelPlane::from_axes(
        target.origin.to_array(),
        target.axis_x.to_array(),
        target.axis_y.to_array(),
    );
    KernelVec3::from(target_plane.point_at(uv))
        + KernelVec3::from(target.normal.to_array()) * axial * axial_scale
}

/// Draw a block child with a complex linetype: walk its drawing-space path, so
/// the block's scale stretches the path and never the pattern. The child's own
/// wire stays as hidden reference geometry, which keeps its snaps and tangents.
fn emit_complex_walk(
    lw: &LocalWire,
    linetype: &crate::catalog::linetypes::ComplexLt,
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
) {
    let Some((path, closure, band, mut plain)) =
        emit_path_reference(lw, accum_xform, ctx, out, d_range)
    else {
        return;
    };
    let identity = Transform::identity();
    plain.follows_scale = true;

    // Glyphs carry this wire's colour, which `emit_wire` reads as "the base
    // colour": they follow a ByBlock or layer-0 colour like the strokes do.
    let walked = crate::scene::convert::tess::walk_complex_linetype(
        "",
        &path,
        linetype,
        (lw.complex_lt_scale * ctx.complex_lt_anno * ctx.pslt_factor).max(1e-4),
        closure,
        lw.color,
        false,
        lw.line_weight_px,
        band.as_deref(),
    );
    let Some(walked) = walked else {
        // Nothing to walk (pattern blow-up guard): the whole path, solid.
        set_path_points(&mut plain, &path, band.as_deref());
        emit_wire(&plain, &identity, ctx, out, d_range, None);
        return;
    };
    for wire in walked {
        let mut piece = plain.clone();
        let geom = std::sync::Arc::unwrap_or_clone(wire.geom);
        let extras = geom.extras.map(|e| *e).unwrap_or_default();
        piece.points = geom.points.into_vec();
        piece.points_low = geom.points_low.into_dense();
        piece.world_width = wire.world_width;
        piece.taper_widths = extras.taper_widths;
        let mut details = piece.details.take().map(|details| *details)
            .unwrap_or(LocalWireDetails::EMPTY);
        details.text_verts = extras.text_verts;
        details.searchable_text = extras.searchable_text;
        piece.details = details.into_optional();
        emit_wire(&piece, &identity, ctx, out, d_range, None);
    }
}

/// Draw a polyline with arcs, whose wires are separate, as one path under the
/// dash pattern it inherits.
fn emit_inherited_dash_path(
    lw: &LocalWire,
    pattern_length: f32,
    pattern: [f32; 8],
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
) {
    let Some((path, closure, band, mut piece)) =
        emit_path_reference(lw, accum_xform, ctx, out, d_range)
    else {
        return;
    };
    set_path_points(&mut piece, &path, band.as_deref());
    piece.pattern_length = pattern_length;
    piece.pattern = pattern;
    piece.plinegen = !path.iter().any(|p| p[0].is_nan());
    piece.dash_closure = closure;
    emit_wire(&piece, &Transform::identity(), ctx, out, d_range, None);
}

fn set_path_points(wire: &mut LocalWire, path: &[[f64; 3]], band: Option<&[f32]>) {
    (wire.world_width, wire.taper_widths) =
        crate::scene::text::complex_lt::band_widths(band.unwrap_or_default());
    let (points, points_low): (Vec<_>, Vec<_>) = path
        .iter()
        .map(|p| {
            if p[0].is_nan() {
                return ([f32::NAN; 3], [0.0; 3]);
            }
            let (hx, lx) = WireModel::split_ds(p[0]);
            let (hy, ly) = WireModel::split_ds(p[1]);
            let (hz, lz) = WireModel::split_ds(p[2]);
            ([hx, hy, hz], [lx, ly, lz])
        })
        .unzip();
    wire.points = points.into();
    wire.points_low = points_low;
}

/// Keep a walked child's own wire as hidden reference geometry. When this wire
/// is the one that walks, gives the drawing-space path, how the pattern closes
/// around it, its band widths at drawing scale, and an empty wire of the child's
/// style to draw it with.
fn emit_path_reference(
    lw: &LocalWire,
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
) -> Option<(Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>, LocalWire)> {
    let mut plain = lw.clone();
    plain.complex_walk = ComplexWalk::None;
    plain.own_complex = None;
    plain.lt_is_byblock = false;
    plain.lt_l0 = false;
    plain.pattern_length = 0.0;
    plain.pattern = [0.0; 8];
    plain.pattern_stations.clear();
    plain.plinegen = false;
    plain.dash_closure = DashClosure::Open;

    let mut reference = plain.clone();
    reference.snap_only = true;
    reference.plot_visible = false;
    emit_wire(&reference, accum_xform, ctx, out, d_range, None);

    let to_world = |x: f64, y: f64, z: f64| {
        let point = accum_xform.apply(Vector3::new(x, y, z));
        [point.x, point.y, point.z]
    };
    let (path, closure, band): (Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>) =
        match &lw.complex_walk {
            ComplexWalk::None | ComplexWalk::Covered => return None,
            ComplexWalk::Path(path, closure, band) => (
                path.iter()
                    .map(|p| {
                        if p[0].is_nan() {
                            [f64::NAN; 3]
                        } else {
                            to_world(p[0], p[1], p[2])
                        }
                    })
                    .collect(),
                *closure,
                band.as_ref().map(|band| {
                    let scale = band_scale(accum_xform);
                    band.iter().map(|width| width * scale).collect()
                }),
            ),
            ComplexWalk::Points => (
                lw.points
                    .iter()
                    .enumerate()
                    .map(|(index, p)| {
                        if p[0].is_nan() {
                            return [f64::NAN; 3];
                        }
                        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
                        to_world(
                            p[0] as f64 + low[0] as f64,
                            p[1] as f64 + low[1] as f64,
                            p[2] as f64 + low[2] as f64,
                        )
                    })
                    .collect(),
                lw.dash_closure,
                None,
            ),
        };

    // Everything here is already in drawing space and takes no further pattern.
    plain.world_width = 0.0;
    plain.taper_widths = Vec::new();
    plain.points = Vec::new();
    plain.points_low = Vec::new();
    plain.key_vertices = Vec::new();
    plain.snap_pts = Vec::new();
    plain.tangent_geoms = Vec::new();
    if let Some(mut details) = plain.details.take() {
        details.pick_tris = Vec::new();
        details.pick_tris_low = Vec::new();
        details.searchable_text = Vec::new();
        plain.details = (*details).into_optional();
    }
    Some((path, closure, band, plain))
}

/// A wide polyline's band width is baked in block-local units; this scales it by
/// the insert transform so the shader band matches the scaled geometry. The
/// average of the X and Y axis image lengths is exact for a uniform insert and a
/// sensible mean for a non-uniform one (the band carries one width).
fn band_scale(accum_xform: &Transform) -> f32 {
    let o = accum_xform.apply(Vector3::new(0.0, 0.0, 0.0));
    let ax = accum_xform.apply(Vector3::new(1.0, 0.0, 0.0));
    let ay = accum_xform.apply(Vector3::new(0.0, 1.0, 0.0));
    let sx = ((ax.x - o.x).powi(2) + (ax.y - o.y).powi(2) + (ax.z - o.z).powi(2)).sqrt();
    let sy = ((ay.x - o.x).powi(2) + (ay.y - o.y).powi(2) + (ay.z - o.z).powi(2)).sqrt();
    ((sx + sy) * 0.5) as f32
}

/// How an insert that does not keep shapes widens a wide polyline. A band's
/// edges run beside each segment, so the insert takes them to lines beside the
/// segment's image at the plane's area scale over the segment's length scale:
/// stretched only along a segment its band keeps its width, stretched only
/// across it the band takes the whole scale.
enum DirectionalBand {
    /// Every segment widens by this one factor.
    Uniform(f32),
    /// The segments widen differently. The wire is split at every joint where
    /// the width changes and carries each point's drawn width in
    /// `taper_widths`; `corners` are the drawing-space triangles that close
    /// the outer corner of each turn, which the split leaves unmitred.
    Split {
        wire: LocalWire,
        corners: Vec<[f64; 3]>,
    },
}

/// The band's own widening under `accum_xform`, or `None` when the insert
/// keeps shapes on the band's plane (any scale with rotation or mirror),
/// where `band_scale` widens every direction alike.
fn directional_band(lw: &LocalWire, accum_xform: &Transform) -> Option<DirectionalBand> {
    use glam::DVec3;
    let count = lw.points.len();
    if lw.world_width <= 0.0
        || lw.point_marker.is_some()
        || !lw.pattern_stations.is_empty()
        || count < 2
    {
        return None;
    }
    let at = |index: usize| -> Option<DVec3> {
        let point = lw.points[index];
        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
        point[0].is_finite().then(|| {
            DVec3::new(
                point[0] as f64 + low[0] as f64,
                point[1] as f64 + low[1] as f64,
                point[2] as f64 + low[2] as f64,
            )
        })
    };
    let linear = |v: DVec3| {
        let image = accum_xform.apply_rotation(Vector3::new(v.x, v.y, v.z));
        DVec3::new(image.x, image.y, image.z)
    };
    let normal = local_band_normal(lw, &at);
    let u = normal.any_orthonormal_vector();
    let (mu, mv) = (linear(u), linear(normal.cross(u)));
    let plane_image = mu.cross(mv);
    let area = plane_image.length();
    let largest = mu.length().max(mv.length());
    if area <= 1e-12 * largest * largest {
        return None;
    }
    if (mu.length() - mv.length()).abs() <= 1e-9 * largest
        && mu.dot(mv).abs() <= 1e-9 * largest * largest
    {
        return None;
    }

    // Each segment that has a length: where it starts, its direction, and
    // how much the insert widens it.
    let segments: Vec<(usize, DVec3, f64)> = (0..count - 1)
        .filter_map(|index| {
            let direction = (at(index + 1)? - at(index)?).try_normalize()?;
            Some((index, direction, area / linear(direction).length()))
        })
        .collect();
    let first = segments.first()?.2;
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.max(b);
    if segments.iter().all(|&(_, _, factor)| same(factor, first)) {
        return Some(DirectionalBand::Uniform(first as f32));
    }

    // The factor of the segment leaving each point; a zero-length one takes
    // its neighbour's, a NaN break has none.
    let mut factors: Vec<Option<f64>> = vec![None; count - 1];
    for &(index, _, factor) in &segments {
        factors[index] = Some(factor);
    }
    let joined = |index: usize| at(index).is_some() && at(index + 1).is_some();
    for index in 1..count - 1 {
        if factors[index].is_none() && joined(index) {
            factors[index] = factors[index - 1];
        }
    }
    for index in (0..count - 2).rev() {
        if factors[index].is_none() && joined(index) {
            factors[index] = factors[index + 1];
        }
    }

    let local_width = |index: usize| {
        f64::from(
            lw.taper_widths
                .get(index)
                .copied()
                .unwrap_or(lw.world_width),
        )
    };
    let mut wire = lw.clone();
    wire.points = Vec::with_capacity(count * 2).into();
    wire.points_low = Vec::with_capacity(count * 2);
    wire.taper_widths = Vec::with_capacity(count * 2);
    let push = |wire: &mut LocalWire, point: [f32; 3], low: [f32; 3], width: f64| {
        wire.points.push(point);
        wire.points_low.push(low);
        wire.taper_widths.push(width as f32);
    };
    for index in 0..count {
        let point = lw.points[index];
        if !point[0].is_finite() {
            push(&mut wire, [f32::NAN; 3], [0.0; 3], 0.0);
            continue;
        }
        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
        let width = local_width(index);
        let arriving = index.checked_sub(1).and_then(|before| factors[before]);
        let leaving = factors.get(index).copied().flatten();
        match (arriving, leaving) {
            (Some(before), Some(after)) if !same(before, after) => {
                push(&mut wire, point, low, width * before);
                push(&mut wire, [f32::NAN; 3], [0.0; 3], 0.0);
                push(&mut wire, point, low, width * after);
            }
            (Some(factor), _) | (None, Some(factor)) => push(&mut wire, point, low, width * factor),
            (None, None) => push(&mut wire, point, low, width * first),
        }
    }

    // A constant band is mitred at its joints; a tapered one meets them
    // square, inside the block and out.
    let mut corners = Vec::new();
    if lw.taper_widths.is_empty() {
        let world_normal = plane_image / area;
        let half = 0.5 * f64::from(lw.world_width);
        let same_point = |a: DVec3, b: DVec3| a.distance(b) <= 1e-9 * (1.0 + a.length());
        let mut corner = |arriving: (usize, DVec3, f64), leaving: (usize, DVec3, f64)| {
            let (Some(end), Some(start)) = (at(arriving.0 + 1), at(leaving.0)) else {
                return;
            };
            if !same_point(end, start) {
                return;
            }
            let (e1, e2) = (
                linear(arriving.1).normalize(),
                linear(leaving.1).normalize(),
            );
            let cos = e1.dot(e2);
            let turn = world_normal.dot(e1.cross(e2));
            let half_turn = turn / (1.0 + cos);
            if cos <= -1.0 + 1e-9
                || half_turn.abs() < 1e-9
                || half_turn.abs() > crate::scene::pipeline::wire_gpu::MITER_LIMIT
            {
                return;
            }
            // The outer side is right of a left turn; its two edges meet
            // where the shader's mitre would have put the corner.
            let side = -half_turn.signum();
            let joint = accum_xform.apply(Vector3::new(end.x, end.y, end.z));
            let joint = DVec3::new(joint.x, joint.y, joint.z);
            let a = joint + world_normal.cross(e1) * (side * half * arriving.2);
            let b = joint + world_normal.cross(e2) * (side * half * leaving.2);
            let tip = a + e1 * (world_normal.dot((b - a).cross(e2)) / turn);
            for vertex in [joint, a, tip, joint, tip, b] {
                corners.push(vertex.to_array());
            }
        };
        for pair in segments.windows(2) {
            corner(pair[0], pair[1]);
        }
        if segments.len() > 2 {
            corner(segments[segments.len() - 1], segments[0]);
        }
    }
    Some(DirectionalBand::Split { wire, corners })
}

/// The block-local plane of a band: its arcs' plane, else the plane through
/// its first turn, else the XY plane.
fn local_band_normal(lw: &LocalWire, at: &impl Fn(usize) -> Option<glam::DVec3>) -> glam::DVec3 {
    use glam::DVec3;
    for tangent in &lw.tangent_geoms {
        let normal = match tangent {
            TangentGeom::Arc { axis_x, axis_y, .. }
            | TangentGeom::PlanarCircle { axis_x, axis_y, .. } => {
                DVec3::from_array(*axis_x).cross(DVec3::from_array(*axis_y))
            }
            TangentGeom::PlanarEllipse { normal, .. } => DVec3::from_array(*normal),
            _ => continue,
        };
        if let Some(normal) = normal.try_normalize() {
            return normal;
        }
    }
    let mut points = (0..lw.points.len()).filter_map(at);
    if let Some(origin) = points.next() {
        let mut reference: Option<DVec3> = None;
        for point in points {
            let offset = point - origin;
            match reference {
                None if offset.length() > 0.0 => reference = Some(offset),
                Some(reference) => {
                    let cross = reference.cross(offset);
                    if cross.length() > 1e-9 * reference.length() * offset.length() {
                        if let Some(normal) = cross.try_normalize() {
                            return normal;
                        }
                    }
                }
                None => {}
            }
        }
    }
    DVec3::Z
}

fn emit_wire(
    lw: &LocalWire,
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
    // The definition wire before this one, when this one is marked as
    // following it (`LocalWire::follows_previous_stroke`).
    previous: Option<&LocalWire>,
) {
    if lw.points.is_empty()
        && lw.details().fill_tris.is_empty()
        && lw.details().text_verts.is_empty()
        && lw.details().pick_tris.is_empty()
        && lw.snap_pts.is_empty()
    {
        return;
    }
    // A member on layer 0 shows on the layer of the reference that places it;
    // that layer being off hides it, and only it.
    if lw.plot_l0 && ctx.l0.off {
        return;
    }

    if !matches!(lw.complex_walk, ComplexWalk::None) {
        let complex = if lw.lt_is_byblock {
            ctx.ins_complex.as_ref()
        } else if lw.lt_l0 {
            ctx.l0_complex.as_ref()
        } else {
            lw.own_complex.as_ref()
        };
        if let Some(complex) = complex {
            let linetype = &complex.linetype;
            emit_complex_walk(lw, linetype, accum_xform, ctx, out, d_range);
            return;
        }
        if matches!(
            lw.complex_walk,
            ComplexWalk::Path(..) | ComplexWalk::Covered
        ) && (lw.lt_is_byblock || lw.lt_l0)
        {
            let (pat_len, pat) = if lw.lt_is_byblock {
                (ctx.ins_pat_len, ctx.ins_pat)
            } else {
                (ctx.l0.pat_len, ctx.l0.pat)
            };
            if pat_len > 0.0 {
                let pat_len = pat_len * lw.entity_lt_scale;
                let pat = pat.map(|value| value * lw.entity_lt_scale);
                emit_inherited_dash_path(lw, pat_len, pat, accum_xform, ctx, out, d_range);
                return;
            }
        }
    }
    // The rest of the reference is at hand already.
    if ctx.walks_only && !lw.follows_scale {
        return;
    }

    // Resolve final style and occurrence layer against the outer Insert ctx
    // before we hash this child into a batch.
    let effective_layer = if lw.plot_l0 {
        ctx.inherited_layer
            .clone()
            .unwrap_or_else(|| Arc::clone(&lw.source_layer))
    } else {
        Arc::clone(&lw.source_layer)
    };
    let final_color = resolve_wire_color(lw, ctx);
    let final_aci = if lw.color_is_byblock {
        ctx.ins_aci
    } else if lw.color_l0 {
        ctx.l0_aci
    } else {
        lw.aci
    };
    let inherit = |pat_len: f32, pat: [f32; 8]| {
        (
            pat_len * lw.entity_lt_scale,
            pat.map(|value| value * lw.entity_lt_scale),
        )
    };
    let (final_pat_len, final_pat) = if lw.lt_is_byblock {
        inherit(ctx.ins_pat_len, ctx.ins_pat)
    } else if lw.lt_l0 {
        inherit(ctx.l0.pat_len, ctx.l0.pat)
    } else {
        (lw.pattern_length, lw.pattern)
    };
    let final_lw_px = if lw.lw_is_byblock {
        ctx.ins_lw_px
    } else if lw.lw_l0 {
        ctx.l0.lw_px
    } else {
        lw.line_weight_px
    };

    // A taper's per-point widths scale the same way as a constant band.
    let final_world_width = if lw.world_width > 0.0 {
        lw.world_width * band_scale(accum_xform)
    } else if lw.world_width < 0.0 {
        lw.world_width
    } else {
        0.0
    };
    let final_taper_widths: Vec<f32> = if lw.taper_widths.is_empty() {
        Vec::new()
    } else {
        let scale = band_scale(accum_xform);
        lw.taper_widths.iter().map(|width| width * scale).collect()
    };

    // For every way below to put the member out: the analytical one left the
    // reference's layer out, so circles and arcs plotted alone (#6241).
    let plot_visible = ctx.plot_visible && lw.plot_visible && (!lw.plot_l0 || ctx.l0_plottable);

    // Analytical GPU circle / arc / ellipse fast path:
    // If this LocalWire is a pure analytical curve (single tangent geometry, no fills/text/pick),
    // and transforms cleanly with accum_xform into an analytical curve, emit it as a standalone
    // wire in extra_wires. This lets partition_wires extract it into CircleGpu / EllipseGpu for
    // pixel-perfect analytical rendering on the GPU instead of segmented lines.
    if !lw.tangent_geoms.is_empty()
        && lw.details().fill_tris.is_empty()
        && lw.details().pick_tris.is_empty()
        && lw.details().text_verts.is_empty()
    {
        let transformed_tangents: Option<Vec<TangentGeom>> = lw
            .tangent_geoms
            .iter()
            .map(|tg| transform_tangent(tg, accum_xform))
            .collect();
        if let Some(tangents) = transformed_tangents {
            if tangents.iter().all(|tangent| {
                matches!(
                    tangent,
                    TangentGeom::Circle { .. }
                        | TangentGeom::PlanarCircle { .. }
                        | TangentGeom::Arc { .. }
                        | TangentGeom::PlanarEllipse { .. }
                )
            }) {
                let contrast_bg = lw.contrast_bg.unwrap_or(ctx.bg_color);
                let color = if lw.canvas_color {
                    ctx.bg_color
                } else if lw.preserve_color {
                    final_color
                } else {
                    crate::scene::view::render::adapt_to_bg(final_color, contrast_bg)
                };
                let bg_adapt: crate::display::wire_model::BgAdapt =
                    (lw.canvas_color || !lw.preserve_color).then(|| {
                        Box::new(crate::display::wire_model::BgAdaptInputs {
                            raw_color: final_color,
                            text_raw_colors: Vec::new(),
                            contrast_bg: lw.contrast_bg,
                            canvas_color: lw.canvas_color,
                            preserve_color: lw.preserve_color,
                        })
                    });

                let mut points = Vec::with_capacity(lw.points.len());
                let mut points_low = Vec::with_capacity(lw.points.len());
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                for (idx, p) in lw.points.iter().enumerate() {
                    let pl = lw.points_low.get(idx).copied().unwrap_or([0.0; 3]);
                    let point = accum_xform.apply(Vector3::new(
                        p[0] as f64 + pl[0] as f64,
                        p[1] as f64 + pl[1] as f64,
                        p[2] as f64 + pl[2] as f64,
                    ));
                    let (hx, lx) = WireModel::split_ds(point.x);
                    let (hy, ly) = WireModel::split_ds(point.y);
                    let (hz, lz) = WireModel::split_ds(point.z);
                    if hx < min_x {
                        min_x = hx;
                    }
                    if hy < min_y {
                        min_y = hy;
                    }
                    if hx > max_x {
                        max_x = hx;
                    }
                    if hy > max_y {
                        max_y = hy;
                    }
                    points.push([hx, hy, hz]);
                    points_low.push([lx, ly, lz]);
                }
                let aabb = if min_x.is_infinite() {
                    WireModel::UNBOUNDED_AABB
                } else {
                    [min_x, min_y, max_x, max_y]
                };
                let mut snap_pts = Vec::with_capacity(lw.snap_pts.len());
                for (p, hint) in &lw.snap_pts {
                    let v = accum_xform.apply(Vector3::new(p.x, p.y, p.z));
                    snap_pts.push((glam::DVec3::new(v.x, v.y, v.z), *hint));
                }
                let mut key_vertices = Vec::with_capacity(lw.key_vertices.len());
                for p in &lw.key_vertices {
                    let v = accum_xform.apply(Vector3::new(p[0], p[1], p[2]));
                    key_vertices.push([v.x, v.y, v.z]);
                }
                // The member's own block-local rank, as for every other
                // member below: a fill before it in the block (or in its sort
                // table) is then drawn under it, one after it over it.
                let local_depth = Some(d_range.0 + lw.local_rank * d_range.1);

                // A wide or tapered polyline arc keeps its band: the
                // analytical arc pipeline draws both (`circle_gpu`).
                let wire = WireModel {
                    bg_adapt,
                    point_marker: lw.point_marker.clone(),
                    world_width: final_world_width,
                    display_visible: !lw.snap_only && (!lw.hide_unselected || ctx.selected),
                    snap_only: lw.snap_only,
                    region_boundary_click: lw.region_boundary_click,
                    plot_visible,
                    dash_closure: lw.dash_closure,
                    color,
                    selected: ctx.selected,
                    line_weight_px: final_lw_px,
                    aci: final_aci,
                    aabb,
                    plinegen: lw.plinegen,
                    style: crate::display::wire_model::WireStyle {
                        effective_layer: Some(Arc::clone(&effective_layer)),
                        container_layers: ctx.container_layers.clone(),
                        block_member: lw
                            .plot_member
                            .and_then(|h| std::num::NonZeroU64::new(h.value())),
                        pattern_length: final_pat_len,
                        pattern: final_pat,
                        depth_override: local_depth,
                        follows_scale: lw.follows_scale,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::scene::WireGeom {
                        points: points.into(),
                        points_low: points_low.into(),
                        key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts,
                            tangent_geoms: tangents,
                            taper_widths: final_taper_widths,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                };
                out.extra_wires.push(wire);
                return;
            }
        }
    }

    // A band the insert stretches unevenly takes its width from the insert's
    // scale across each segment, not from the mean of its two axes.
    let split;
    let mut band_corners = Vec::new();
    let (lw, final_world_width, final_taper_widths) = match directional_band(lw, accum_xform) {
        None => (lw, final_world_width, final_taper_widths),
        Some(DirectionalBand::Uniform(factor)) => (
            lw,
            lw.world_width * factor,
            lw.taper_widths.iter().map(|width| width * factor).collect(),
        ),
        Some(DirectionalBand::Split { wire, corners }) => {
            band_corners = corners;
            split = wire;
            let widest = split.taper_widths.iter().copied().fold(0.0, f32::max);
            (&split, widest, split.taper_widths.clone())
        }
    };

    let station_values = pattern_station_values(&lw.pattern_stations, lw.points.len());
    let station_map = decode_pattern_station_map(&lw.pattern_stations, lw.points.len());
    let transformed_stations = station_values.and_then(|(values, _)| {
        station_map
            .as_ref()
            .and_then(|map| transformed_station_data(values, map, lw.plinegen, accum_xform))
    });
    let has_stations = station_values.is_some();
    // The stations measure this wire's own length, which the insert stretches.
    // The dash pattern is not scaled with them: a dash is as long in a scaled
    // block as outside one.
    let station_scale = transformed_stations.as_ref().map_or_else(
        || {
            if has_stations {
                transformed_wire_length_scale(lw, accum_xform)
            } else {
                1.0
            }
        },
        |data| {
            station_values.map_or(1.0, |(_, source_length)| {
                if source_length.abs() > 1e-12 {
                    data.source_length / source_length
                } else {
                    1.0
                }
            })
        },
    );
    let final_pat_len = final_pat_len * ctx.pslt_factor;
    let final_pat = final_pat.map(|v| v * ctx.pslt_factor);
    let source_length = transformed_stations.as_ref().map_or_else(
        || station_values.map_or(0.0, |(_, length)| length * station_scale),
        |data| data.source_length,
    );

    let marker_transform = lw
        .point_marker
        .as_deref()
        .map(|&marker| transformed_point_marker(marker, accum_xform));
    let point_marker = marker_transform.map(|(marker, _)| marker);

    // Band wires take a per-child composed depth: their solid area is what
    // covers siblings, and their width already splits them into their own
    // batches. Text-bearing wires need it too — but as `depth_override`, not
    // baked into vertices: the upload resolves it against the insert's
    // scene-graph entry (depths[insert] + override * half), which is what
    // keeps text interleaved with its sibling wipeout/hatch fills. Without a
    // composed rank the text sits at the bare insert level, an exact tie with
    // every sibling fill, and the later wipeout pass erases it (unselected
    // block text vanished under its wipeout; selecting won only because the
    // xray pass ignores depth). Fill-only wires take the rank as well: an
    // MTEXT background (a dimension's DIMTFILL box) left at the bare insert
    // level sat in front of its own text whenever that text's rank was
    // below zero.
    // Every block member must retain its block-local draw rank, including
    // ordinary thin LINE/LWPOLYLINE wires. Previously these wires had no
    // depth_override, so they were drawn at the INSERT's bare depth while
    // wipeout/hatch fills were positioned at the member rank. COPY and grip
    // moves rebuild instance batches and exposed this mismatch in model,
    // paper-space and PDF output.
    let mut local_depth = Some(d_range.0 + lw.local_rank * d_range.1);

    // Batched wires share one dash distance, which runs on across the NaN
    // joins only for plinegen wires. PLINEGEN is about a wire's own breaks;
    // a member without any (every LINE) must not carry its pattern into the
    // next member, or each line in a block starts mid-dash where the last
    // one stopped (#898). A member with stations keeps its own flag.
    let plinegen = lw.plinegen
        && (has_stations
            || transformed_stations.is_some()
            || lw.points.iter().any(|point| point[0].is_nan()));
    let mut key = style_key(
        Arc::clone(&effective_layer),
        final_color,
        lw.contrast_bg,
        lw.preserve_color,
        lw.canvas_color,
        final_pat_len,
        final_pat,
        final_lw_px,
        source_length,
        final_world_width,
        point_marker,
        final_aci,
        plinegen,
        lw.is_fill_only,
        lw.fill_is_2d_solid,
        lw.fill_is_3d,
        plot_visible,
        lw.hide_unselected,
        local_depth,
    );
    key.plot_member = lw.plot_member;
    key.container_layers = ctx.container_layers.clone();
    key.solid_normal = lw.solid_normal.map(|normal| normal.map(f32::to_bits));
    // Never fold reference-only boundaries into a visible geometry batch.
    key.snap_only = lw.snap_only;
    // A closed path is a wire of its own: its pattern fits its whole length.
    let dash_closure = if final_pat_len > 0.0 {
        lw.dash_closure
    } else {
        DashClosure::Open
    };
    key.dash_closure = dash_closure;
    key.region_boundary_click = lw.region_boundary_click;

    // A stroke that follows the one batched just before it, and looks the
    // same here, takes that one's depth and so joins its batch: one wire for
    // a run of lines, where their own ranks would make a wire of each line.
    // Nothing ranks between the two, so nothing can tell the difference.
    if let Some(run) = out.stroke_run.as_ref().filter(|run| {
        previous.is_some_and(|previous| run.wire == std::ptr::from_ref(previous) as usize)
    }) {
        let own = std::mem::replace(&mut key.depth_bits, run.key.depth_bits);
        if key == run.key {
            local_depth = run.depth;
        } else {
            key.depth_bits = own;
        }
    }
    out.stroke_run = is_plain_stroke(lw).then(|| StrokeRun {
        wire: std::ptr::from_ref(lw) as usize,
        key: key.clone(),
        depth: local_depth,
    });

    // Keep snap-only edges separate: concatenating key_vertices across
    // disconnected boundaries would invent midpoint references between them.
    let (by_style, closed_batches) = if lw.follows_scale {
        (&mut out.walks, &mut out.walks_closed)
    } else {
        (&mut out.by_style, &mut out.closed)
    };
    if lw.snap_only || transformed_stations.is_some() || dash_closure != DashClosure::Open {
        if let Some(closed) = by_style.remove(&key) {
            closed_batches.push(closed);
        }
    }

    // If the open batch for this style would exceed wgpu's per-buffer limit
    // after appending this wire, finalize it now and start a fresh batch.
    if let Some(existing) = by_style.get(&key) {
        if existing.points.len() + lw.points.len() + 1 > MAX_POINTS_PER_BATCH {
            if let Some(closed) = by_style.remove(&key) {
                closed_batches.push(closed);
            }
        }
    }
    let entry = by_style.entry(key).or_insert_with(|| {
        let mut batch = BatchEntry::new(
            Arc::clone(&effective_layer),
            final_color,
            lw.contrast_bg,
            lw.preserve_color,
            lw.canvas_color,
            final_pat_len,
            final_pat,
            final_lw_px,
            source_length,
            final_world_width,
            point_marker,
            final_aci,
            plinegen,
            lw.is_fill_only,
            lw.fill_is_2d_solid,
            lw.fill_is_3d,
            plot_visible,
            lw.hide_unselected,
        );
        // A style and draw depth often belong to a single member. Starting
        // with that member's lengths avoids four tangent slots for one arc
        // and repeated growth of long paths in every resident view. Later
        // members can still grow the batch geometrically.
        batch.points.reserve_exact(lw.points.len());
        batch.points_low.reserve_exact(lw.points.len());
        batch.key_vertices.reserve_exact(lw.key_vertices.len());
        batch.snap_pts.reserve_exact(lw.snap_pts.len());
        batch.tangent_geoms.reserve_exact(lw.tangent_geoms.len());
        batch
    });
    entry.plot_member = lw.plot_member;
    entry.container_layers = ctx.container_layers.clone();
    entry.local_depth = local_depth;
    entry.solid_normal = lw.solid_normal;
    entry.snap_only = lw.snap_only;
    entry.dash_closure = dash_closure;
    entry.region_boundary_click = lw.region_boundary_click;
    entry.follows_scale = lw.follows_scale;
    entry.text_halo = !lw.details().text_verts.is_empty() && ctx.cache.text_halos.has(&effective_layer);
    if let Some(data) = &transformed_stations {
        entry.pattern_station_pieces.clone_from(&data.pieces);
    }

    // NaN separator between previously-appended geometry and this wire so the
    // GPU shader treats them as disconnected polylines within one buffer.
    let needs_sep =
        !entry.points.is_empty() && !entry.points.last().map(|p| p[0].is_nan()).unwrap_or(false);

    // Once a member tapers, the batch carries a width per point: back-fill
    // the members already in it with their constant band.
    let tapered = !final_taper_widths.is_empty() || !entry.taper_widths.is_empty();
    if tapered && !lw.points.is_empty() {
        let fill = entry.world_width;
        entry.taper_widths.resize(entry.points.len(), fill);
    }
    if !lw.points.is_empty() {
        if needs_sep {
            entry.points.push([f32::NAN; 3]);
            entry.points_low.push([0.0; 3]);
            if tapered {
                entry.taper_widths.push(0.0);
            }
            if has_stations {
                entry.pattern_stations.push(0.0);
            }
            if transformed_stations.is_some() {
                entry.pattern_station_segments.push(-1);
            }
        }
        // Iterate paired with the matching low residual so the GPU keeps
        // sub-f32 precision once the INSERT transform lands the wire in
        // world space at UTM-scale coordinates.
        for (idx, p) in lw.points.iter().enumerate() {
            let station = transformed_stations
                .as_ref()
                .map(|data| data.values[idx])
                .or_else(|| has_stations.then(|| lw.pattern_stations[idx] * station_scale));
            let station_segment = transformed_stations
                .as_ref()
                .map(|data| data.point_segments[idx]);
            if tapered {
                let constant = if p[0].is_nan() {
                    0.0
                } else {
                    final_world_width
                };
                let width = final_taper_widths.get(idx).copied().unwrap_or(constant);
                entry.taper_widths.push(width);
            }
            if p[0].is_nan() {
                entry.points.push([f32::NAN; 3]);
                entry.points_low.push([0.0; 3]);
                if let Some(station) = station {
                    entry.pattern_stations.push(station);
                }
                if let Some(segment) = station_segment {
                    entry.pattern_station_segments.push(segment);
                }
                continue;
            }
            let pl = lw.points_low.get(idx).copied().unwrap_or([0.0; 3]);
            // Reconstruct the f64 source from (high, low) before applying the
            // insert transform — otherwise the low half is silently dropped.
            let source = KernelVec3::new(
                p[0] as f64 + pl[0] as f64,
                p[1] as f64 + pl[1] as f64,
                p[2] as f64 + pl[2] as f64,
            );
            let mapped = if let (Some(source_marker), Some((target_marker, axial_scale))) =
                (lw.point_marker.as_deref().copied(), marker_transform)
            {
                transformed_marker_point(source, source_marker, target_marker, axial_scale)
            } else {
                let point = accum_xform.apply(Vector3::new(source.x, source.y, source.z));
                KernelVec3::new(point.x, point.y, point.z)
            };
            let v = Vector3::new(mapped.x, mapped.y, mapped.z);
            let qx = (v.x) as f32;
            let qy = (v.y) as f32;
            let qz = (v.z) as f32;
            let qx_l = ((v.x) - qx as f64) as f32;
            let qy_l = ((v.y) - qy as f64) as f32;
            let qz_l = ((v.z) - qz as f64) as f32;
            let q = [qx, qy, qz];
            if qx < entry.min_x {
                entry.min_x = qx;
            }
            if qy < entry.min_y {
                entry.min_y = qy;
            }
            if qx > entry.max_x {
                entry.max_x = qx;
            }
            if qy > entry.max_y {
                entry.max_y = qy;
            }
            entry.points.push(q);
            entry.points_low.push([qx_l, qy_l, qz_l]);
            if let Some(station) = station {
                entry.pattern_stations.push(station);
            }
            if let Some(segment) = station_segment {
                entry.pattern_station_segments.push(segment);
            }
        }
    }

    for p in &lw.key_vertices {
        let v = accum_xform.apply(Vector3::new(p[0], p[1], p[2]));
        entry.key_vertices.push([v.x, v.y, v.z]);
    }
    for (p, hint) in &lw.snap_pts {
        let v = accum_xform.apply(Vector3::new(p.x, p.y, p.z));
        entry
            .snap_pts
            .push((glam::DVec3::new(v.x, v.y, v.z), *hint));
        // A solid's shell wire has only snaps: they bound it.
        if lw.points.is_empty() {
            entry.min_x = entry.min_x.min(v.x as f32);
            entry.min_y = entry.min_y.min(v.y as f32);
            entry.max_x = entry.max_x.max(v.x as f32);
            entry.max_y = entry.max_y.max(v.y as f32);
        }
    }
    for tg in &lw.tangent_geoms {
        if let Some(tangent) = transform_tangent(tg, accum_xform) {
            entry.tangent_geoms.push(tangent);
        }
    }
    // Per the WireModel contract an empty `fill_tris_low` means "all-zero low
    // half" (e.g. a Leader / dimension arrowhead fill, which the tessellator
    // emits without a low half). Only a *partially* populated low half is a
    // real bug — keep the tripwire for that, but permit the empty case so debug
    // builds don't panic on legitimate geometry.
    debug_assert!(
        lw.details().fill_tris_low.is_empty() || lw.details().fill_tris.len() == lw.details().fill_tris_low.len(),
        "fill_tris_low must be empty or the same length as fill_tris (got {} vs {})",
        lw.details().fill_tris.len(),
        lw.details().fill_tris_low.len(),
    );
    for (idx, p) in lw.details().fill_tris.iter().enumerate() {
        // Empty/short fill_tris_low means "no low half" (all-zero), per the
        // WireModel contract — same panic-safe access the other fill consumers
        // use (face3d_gpu, xclip). A Leader with a filled arrowhead nested in a
        // block reaches here with populated fill_tris but empty fill_tris_low;
        // a raw `[idx]` would panic in release (bounds checks are not gated by
        // debug-assertions). The debug_assert above stays as a tripwire.
        let pl = lw.details().fill_tris_low.get(idx).copied().unwrap_or([0.0; 3]);
        let v = accum_xform.apply(Vector3::new(
            p[0] as f64 + pl[0] as f64,
            p[1] as f64 + pl[1] as f64,
            p[2] as f64 + pl[2] as f64,
        ));
        let (hx, lx) = WireModel::split_ds(v.x);
        let (hy, ly) = WireModel::split_ds(v.y);
        let (hz, lz) = WireModel::split_ds(v.z);
        entry.fill_tris.push([hx, hy, hz]);
        entry.fill_tris_low.push([lx, ly, lz]);
    }
    // A band split at its joints has its turns' outer corners closed here,
    // already in drawing space.
    for corner in &band_corners {
        let (hx, lx) = WireModel::split_ds(corner[0]);
        let (hy, ly) = WireModel::split_ds(corner[1]);
        let (hz, lz) = WireModel::split_ds(corner[2]);
        entry.fill_tris.push([hx, hy, hz]);
        entry.fill_tris_low.push([lx, ly, lz]);
    }
    // Thickness walls: same reconstruct → transform → re-split as the fills
    // above, so a block child's wall tracks the insert's placement and scale.
    debug_assert!(
        lw.details().pick_tris_low.is_empty() || lw.details().pick_tris.len() == lw.details().pick_tris_low.len(),
        "pick_tris_low must be empty or the same length as pick_tris (got {} vs {})",
        lw.details().pick_tris.len(),
        lw.details().pick_tris_low.len(),
    );
    for (idx, p) in lw.details().pick_tris.iter().enumerate() {
        let pl = lw.details().pick_tris_low.get(idx).copied().unwrap_or([0.0; 3]);
        let v = accum_xform.apply(Vector3::new(
            p[0] as f64 + pl[0] as f64,
            p[1] as f64 + pl[1] as f64,
            p[2] as f64 + pl[2] as f64,
        ));
        let (hx, lx) = WireModel::split_ds(v.x);
        let (hy, ly) = WireModel::split_ds(v.y);
        let (hz, lz) = WireModel::split_ds(v.z);
        entry.pick_tris.push([hx, hy, hz]);
        entry.pick_tris_low.push([lx, ly, lz]);
    }
    // SDF glyph quads: reconstruct each block-local f64 position, apply the
    // insert transform, re-split — same path as points/fills so block-instance
    // text lands at the right world place and scale. Colour resolves to the
    // batch's final colour (ByBlock / layer-0 block text follows the insert).
    // Glyphs of a layer-0 member's `\C256;` runs take the colour layer 0
    // inherits here, as the member's own ByLayer colour would.
    let by_layer_color =
        (!lw.details().text_by_layer.is_empty()).then(|| resolve_color(lw, ctx, false, true));
    for (index, tv) in lw.details().text_verts.iter().enumerate() {
        let wx = tv.pos[0] as f64 + tv.pos_low[0] as f64;
        let wy = tv.pos[1] as f64 + tv.pos_low[1] as f64;
        let wz = tv.pos[2] as f64 + tv.pos_low[2] as f64;
        let v = accum_xform.apply(Vector3::new(wx, wy, wz));
        let (hx, lx) = WireModel::split_ds(v.x);
        let (hy, ly) = WireModel::split_ds(v.y);
        let (hz, lz) = WireModel::split_ds(v.z);
        // Grow the batch AABB by the glyph extent so a text-only block wire
        // (no points) still finalizes to a bounded pick box.
        if hx < entry.min_x {
            entry.min_x = hx;
        }
        if hy < entry.min_y {
            entry.min_y = hy;
        }
        if hx > entry.max_x {
            entry.max_x = hx;
        }
        if hy > entry.max_y {
            entry.max_y = hy;
        }
        // Base glyphs inherit the resolved (ByBlock / layer-0) colour; a glyph
        // carrying an inline `\C` / `\c` override — colour differs from the
        // wire's base — keeps it, so block-nested colour-split MTEXT stays
        // multi-colour. Per-vertex analogue of PR #301's wire-level gate.
        let by_layer =
            by_layer_color.filter(|_| lw.details().text_by_layer.iter().any(|run| run.contains(&index)));
        let rgb = if let Some(color) = by_layer {
            [color[0], color[1], color[2]]
        } else if [tv.color[0], tv.color[1], tv.color[2]] == [lw.color[0], lw.color[1], lw.color[2]]
        {
            [final_color[0], final_color[1], final_color[2]]
        } else {
            // Its own colour, faded as the base colour is: a run of a
            // reference or on a locked layer fades with the rest of it.
            let color = fade_own_glyph_color(tv.color, lw, ctx);
            [color[0], color[1], color[2]]
        };
        entry
            .text_verts
            .push(crate::scene::pipeline::text_gpu::TextVertex {
                pos: [hx, hy, hz],
                pos_low: [lx, ly, lz],
                uv: tv.uv,
                color: [rgb[0], rgb[1], rgb[2], final_color[3]],
                draw_depth: tv.draw_depth,
                pen: tv.pen,
                bg_rule: 0.0,
            });
    }
    // Searchable runs follow the same insert transform: origin via the full
    // matrix, cap height by the mean XY scale, rotation by the transformed
    // X-axis angle — so block-instance text plots searchable at its placed
    // size and angle, not its block-local one.
    //
    // Notes (review V2): `sx`/`sy` are axis *lengths* (always ≥ 0), so a
    // mirrored insert (`sx = -1`) yields length 1, not a zero mean — there is
    // no 0.1 pt collapse. Mirroring folds into `rotation += π` (readable
    // invisible text) rather than a reflected `Tm`: the visible outlines
    // carry the true mirror. Non-uniform scale, width factor, oblique and
    // tracking are approximated by the mean scale here; exact reproduction
    // needs `Tz`/`Tc`/skewed `Tm` (follow-up — selection-only mismatch on the
    // invisible layer, never a visual defect).
    if !lw.details().searchable_text.is_empty() {
        let x_axis = accum_xform.apply_rotation(Vector3::new(1.0, 0.0, 0.0));
        let y_axis = accum_xform.apply_rotation(Vector3::new(0.0, 1.0, 0.0));
        let sx = (x_axis.x * x_axis.x + x_axis.y * x_axis.y + x_axis.z * x_axis.z).sqrt();
        let sy = (y_axis.x * y_axis.x + y_axis.y * y_axis.y + y_axis.z * y_axis.z).sqrt();
        let mean_scale = ((sx + sy) * 0.5).max(1e-6);
        let rot_delta = (x_axis.y).atan2(x_axis.x);
        let base_len = entry.searchable_text.len();
        entry
            .searchable_text
            .extend(lw.details().searchable_text.iter().cloned());
        crate::display::wire_model::map_searchable_runs(
            &mut entry.searchable_text[base_len..],
            &|p| {
                let v = accum_xform.apply(Vector3::new(p[0], p[1], p[2]));
                [v.x, v.y, v.z]
            },
            mean_scale,
            rot_delta as f32,
        );
        for run in &mut entry.searchable_text[base_len..] {
            run.color = final_color;
        }
    }
}

fn transform_tangent(tg: &TangentGeom, t: &Transform) -> Option<TangentGeom> {
    match tg {
        TangentGeom::Line { p1, p2 } => {
            let q1 = t.apply(Vector3::new(p1[0] as f64, p1[1] as f64, p1[2] as f64));
            let q2 = t.apply(Vector3::new(p2[0] as f64, p2[1] as f64, p2[2] as f64));
            Some(TangentGeom::Line {
                p1: [(q1.x) as f32, (q1.y) as f32, (q1.z) as f32],
                p2: [(q2.x) as f32, (q2.y) as f32, (q2.z) as f32],
            })
        }
        TangentGeom::Circle { center, radius } => {
            let c = t.apply(Vector3::new(
                center[0] as f64,
                center[1] as f64,
                center[2] as f64,
            ));
            let m = &t.matrix.m;
            let sx = (m[0][0] * m[0][0] + m[0][1] * m[0][1] + m[0][2] * m[0][2]).sqrt();
            let sy = (m[1][0] * m[1][0] + m[1][1] * m[1][1] + m[1][2] * m[1][2]).sqrt();
            let s = ((sx + sy) * 0.5) as f32;
            Some(TangentGeom::Circle {
                center: [(c.x) as f32, (c.y) as f32, (c.z) as f32],
                radius: radius * s,
            })
        }
        TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } => {
            let c = t.apply(Vector3::new(center[0], center[1], center[2]));
            let x = t.apply_rotation(Vector3::new(axis_x[0], axis_x[1], axis_x[2]));
            let y = t.apply_rotation(Vector3::new(axis_y[0], axis_y[1], axis_y[2]));
            let sx = x.length();
            let sy = y.length();
            let scale = sx.max(sy);
            if !scale.is_finite() || scale <= 1.0e-12 || (sx - sy).abs() > scale * 1.0e-9 {
                return None;
            }
            let x = x / sx;
            let y = y / sy;
            if x.dot(&y).abs() > 1.0e-9 {
                return None;
            }
            Some(TangentGeom::Arc {
                center: [c.x, c.y, c.z],
                axis_x: [x.x, x.y, x.z],
                axis_y: [y.x, y.y, y.z],
                radius: radius * ((sx + sy) * 0.5),
                start_angle: *start_angle,
                end_angle: *end_angle,
            })
        }
        TangentGeom::PlanarCircle {
            center,
            axis_x,
            axis_y,
            radius,
        } => {
            let c = t.apply(Vector3::new(center[0], center[1], center[2]));
            let x = t.apply_rotation(Vector3::new(axis_x[0], axis_x[1], axis_x[2]));
            let y = t.apply_rotation(Vector3::new(axis_y[0], axis_y[1], axis_y[2]));
            let sx = x.length();
            let sy = y.length();
            let scale = sx.max(sy);
            if !scale.is_finite() || scale <= 1.0e-12 || (sx - sy).abs() > scale * 1.0e-9 {
                return None;
            }
            let x = x / sx;
            let y = y / sy;
            if x.dot(&y).abs() > 1.0e-9 {
                return None;
            }
            Some(TangentGeom::PlanarCircle {
                center: [c.x, c.y, c.z],
                axis_x: [x.x, x.y, x.z],
                axis_y: [y.x, y.y, y.z],
                radius: radius * ((sx + sy) * 0.5),
            })
        }
        TangentGeom::PlanarEllipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            start_param,
            end_param,
        } => {
            let (c, m, n, ratio, s, e) = crate::entities::transform::transform_ellipse_geometry(
                Vector3::new(center[0], center[1], center[2]),
                Vector3::new(major_axis[0], major_axis[1], major_axis[2]),
                Vector3::new(normal[0], normal[1], normal[2]),
                *minor_axis_ratio,
                *start_param,
                *end_param,
                t,
            )?;
            Some(TangentGeom::PlanarEllipse {
                center: [c.x, c.y, c.z],
                major_axis: [m.x, m.y, m.z],
                normal: [n.x, n.y, n.z],
                minor_axis_ratio: ratio,
                start_param: s,
                end_param: e,
            })
        }
    }
}

/// Coordinate cap for invalid or impractical extents.
const SANE_EXTENT: f64 = 1.0e8;

fn is_unreasonable_extent(e: &EntityType) -> bool {
    // Drop degenerate primitives and impractical coordinate ranges.
    match e {
        EntityType::Circle(c) => c.radius.abs() < 1.0e-9 || c.radius.abs() > SANE_EXTENT,
        EntityType::Arc(a) => a.radius.abs() < 1.0e-9 || a.radius.abs() > SANE_EXTENT,
        EntityType::Ellipse(el) => {
            let mx = el.major_axis.x.abs() + el.major_axis.y.abs() + el.major_axis.z.abs();
            mx < 1.0e-9
                || el.major_axis.x.abs() > SANE_EXTENT
                || el.major_axis.y.abs() > SANE_EXTENT
                || el.major_axis.z.abs() > SANE_EXTENT
        }
        _ => false,
    }
}

#[cfg(test)]
mod bg_resolution_tests {
    use super::*;
    use crate::scene::pipeline::text_gpu::TextVertex;
    use crate::scene::view::render::{adapt_to_bg, resolve_colors_for_bg};

    const DARK: [f32; 4] = [0.1, 0.1, 0.1, 1.0];
    const LIGHT: [f32; 4] = [0.95, 0.95, 0.95, 1.0];
    /// Near-white, not pure white: the case that makes `adapt_to_bg`
    /// non-re-appliable, so it must survive a round trip through the recorded
    /// raw colour.
    const NEAR_WHITE: [f32; 4] = [0.97, 0.99, 0.96, 1.0];

    fn entry(
        color: [f32; 4],
        contrast_bg: Option<[f32; 4]>,
        preserve_color: bool,
        canvas_color: bool,
    ) -> BatchEntry {
        let mut e = BatchEntry::new(
            Arc::from("0"),
            color,
            contrast_bg,
            preserve_color,
            canvas_color,
            0.0,
            [0.0; 8],
            1.0,
            0.0,
            0.0,
            None,
            1,
            false,
            false,
            false,
            false,
            true,
            false,
        );
        e.points = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        e.text_verts = vec![TextVertex {
            pos: [0.0; 3],
            pos_low: [0.0; 3],
            uv: [0.0; 2],
            color,
            draw_depth: 0.0,
            pen: 0.0,
            bg_rule: 0.0,
        }];
        e
    }

    /// Every combination `finalize` distinguishes, in one set.
    fn batches() -> Batches {
        Batches {
            by_style: HashMap::default(),
            closed: vec![
                entry(NEAR_WHITE, None, false, false),
                entry([0.0, 0.0, 0.0, 1.0], None, false, false),
                entry(NEAR_WHITE, None, true, false),
                entry(NEAR_WHITE, Some(LIGHT), false, false),
                entry(NEAR_WHITE, None, false, true),
            ],
            extra_wires: Vec::new(),
            nested_prototypes: HashMap::default(),
            stroke_run: None,
            walks: HashMap::default(),
            walks_closed: Vec::new(),
        }
    }

    fn colors(wires: &[WireModel]) -> Vec<([f32; 4], Vec<[f32; 4]>)> {
        wires
            .iter()
            .map(|w| (w.color, w.text_verts.iter().map(|v| v.color).collect()))
            .collect()
    }

    /// The contract the whole background-key removal rests on: resolving a set
    /// built under one background for another must land exactly where building
    /// it under that background would have.
    #[test]
    fn resolving_for_a_background_matches_building_under_it() {
        for (from, to) in [(DARK, LIGHT), (LIGHT, DARK), (DARK, DARK), (LIGHT, LIGHT)] {
            let mut resolved = batches().finalize("b", false, from);
            resolve_colors_for_bg(&mut resolved, to);
            let direct = batches().finalize("b", false, to);
            assert_eq!(
                colors(&resolved),
                colors(&direct),
                "built under {from:?}, resolved for {to:?}",
            );
        }
    }

    /// Safe to apply twice, and over a set mixing already-resolved wires with
    /// freshly built ones — which is exactly what a memo hit plus a miss is.
    #[test]
    fn resolving_twice_changes_nothing() {
        let mut once = batches().finalize("b", false, DARK);
        resolve_colors_for_bg(&mut once, LIGHT);
        let mut twice = once.clone();
        resolve_colors_for_bg(&mut twice, LIGHT);
        assert_eq!(colors(&once), colors(&twice));
    }

    /// Only colour 7's exact white / black swap with the background; a colour
    /// drawn as authored — near-white, or a true-colour white mask — keeps its
    /// value on any background. (#1500)
    #[test]
    fn only_colour_seven_swaps_with_the_background() {
        assert_eq!(
            adapt_to_bg([1.0, 1.0, 1.0, 1.0], LIGHT),
            [0.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(
            adapt_to_bg([0.0, 0.0, 0.0, 1.0], DARK),
            [1.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(adapt_to_bg(NEAR_WHITE, LIGHT), NEAR_WHITE);
        let mask = crate::scene::convert::tess_util::aci_to_rgba(&document::types::Color::Rgb {
            r: 255,
            g: 255,
            b: 255,
        });
        assert_eq!(adapt_to_bg(mask, LIGHT), mask);
        let seven =
            crate::scene::convert::tess_util::aci_to_rgba(&document::types::Color::Index(7));
        assert_eq!(adapt_to_bg(seven, LIGHT), [0.0, 0.0, 0.0, 1.0]);
    }
}

#[cfg(test)]
mod compact_nested_tests {
    use super::*;
    use crate::scene::view::render::InheritStyle;
    use document::entities::{Insert, Line};
    use document::tables::BlockRecord;

    fn add_block(document: &mut Document, name: &str) -> Handle {
        let mut block = BlockRecord::new(name);
        block.handle = document.allocate_handle();
        let handle = block.handle;
        document.block_records.add(block).unwrap();
        handle
    }

    fn add_owned(document: &mut Document, owner: Handle, mut entity: EntityType) {
        entity.common_mut().owner_handle = owner;
        document.add_entity(entity).unwrap();
    }

    // The first instance is completely outside. Two later instances of the
    // same nested prototype meet different edges, around an unrelated block
    // and a curve drawn by the parent itself.
    #[test]
    fn clipped_nested_groups_match_the_full_walk_in_placement_order() {
        use crate::scene::pick::xclip::clip_wires;
        use document::entities::Circle;
        let mut doc = Document::new();
        let circle = |x, y, radius| EntityType::Circle(Circle::from_coords(x, y, 0.0, radius));
        let leaf = add_block(&mut doc, "LEAF");
        add_owned(&mut doc, leaf, circle(0.0, 0.0, 2.0));
        add_owned(
            &mut doc,
            leaf,
            EntityType::Line(Line::from_points(
                Vector3::new(-3.0, 0.0, 0.0),
                Vector3::new(3.0, 0.0, 0.0),
            )),
        );
        let group = add_block(&mut doc, "GROUP");
        let mut row = Insert::new("LEAF", Vector3::ZERO);
        row.column_count = 2;
        row.column_spacing = 5.0;
        add_owned(&mut doc, group, EntityType::Insert(Box::new(row)));
        let root = add_block(&mut doc, "ROOT");
        let at = |name, x, y| EntityType::Insert(Box::new(Insert::new(name, Vector3::new(x, y, 0.0))));
        add_owned(&mut doc, root, at("GROUP", -50., 2.));
        add_owned(&mut doc, root, at("LEAF", 5., 8.));
        add_owned(&mut doc, root, at("GROUP", 0., 2.));
        add_owned(&mut doc, root, circle(4.0, 4.0, 0.5));
        add_owned(&mut doc, root, at("GROUP", 9., 5.));
        // The middle of this row straddles the boundary between two runs.
        let mut row = Insert::new("LEAF", Vector3::new(-124., 3., 0.));
        row.column_count = 132;
        row.column_spacing = 2.;
        add_owned(&mut doc, root, EntityType::Insert(Box::new(row)));
        add_owned(&mut doc, root, at("LEAF", 1., 8.));
        add_owned(
            &mut doc,
            root,
            EntityType::Line(Line::from_points(
                Vector3::new(-1., -40., 0.),
                Vector3::new(1., -40., 0.),
            )),
        );
        let x = 6_000_000.125;
        let mut insert = Insert::new("ROOT", Vector3::new(x, 0., 0.));
        let handle = doc.add_entity(EntityType::Insert(Box::new(insert.clone()))).unwrap();
        let bg = [0., 0., 0., 1.];
        let cache = BlockCache::build(
            &doc,
            1.,
            None,
            true,
            bg,
            None,
            &Default::default(),
            Default::default(),
        );
        let mut defn = Arc::clone(cache.defn("ROOT").unwrap());
        // Pad with off-clip strokes to exercise the production threshold.
        let root = Arc::make_mut(&mut defn);
        root.is_xref = true;
        assert!(root.has_nested && !root.is_prototype);
        let subs = Arc::make_mut(&mut root.subs);
        let pad = subs.last().unwrap().clone();
        subs.resize(8192, pad);
        let polygon = [[x, 0.], [x + 10., 0.], [x + 9., 10.], [x + 1., 10.]];
        for columns in [1, 2] {
            // A top-level array must place every uncut copy before clipping.
            insert.column_count = columns;
            insert.column_spacing = 4.;
            let expand = |clip: Option<&crate::scene::pick::xclip::Clip>| {
                expand_insert_with_clip(
                    &doc,
                    &cache,
                    &defn,
                    &insert,
                    handle,
                    [1.; 4],
                    0,
                    0.,
                    [0.; 8],
                    1.,
                    InheritStyle {
                        color: [1.; 4],
                        pat_len: 0.,
                        pat: [0.; 8],
                        lw_px: 1.,
                        off: false,
                    },
                    0,
                    true,
                    true,
                    1.,
                    None,
                    None,
                    true,
                    bg,
                    1.,
                    crate::scene::BlockScalePolicy::FromInsert,
                    false,
                    1.,
                    Default::default(),
                    clip,
                )
                .unwrap()
            };
            let mut reference = expand(None);
            clip_wires(&mut reference, &polygon);
            let clip = crate::scene::pick::xclip::Clip::on_plan(&polygon);
            let clipped = expand(Some(&clip));
            assert!(reference.len() > 5);
            assert_eq!(clipped.len(), reference.len());
            for (wire, expected) in clipped.iter().zip(&reference) {
                assert!(wire.stub().is_none() && wire.selected);
                assert_eq!(wire.name.as_str(), handle.value().to_string());
                assert_eq!(wire.depth_override(), expected.depth_override());
                assert_eq!(wire.color, expected.color);
                assert_eq!(wire.aabb, expected.aabb);
                assert_eq!(wire.key_vertices, expected.key_vertices);
                assert_eq!(wire.snap_pts.len(), expected.snap_pts.len());
                for ((p, hint), (q, kind)) in wire.snap_pts.iter().zip(&expected.snap_pts) {
                    assert_eq!(p, q);
                    assert_eq!(std::mem::discriminant(hint), std::mem::discriminant(kind));
                }
                assert_eq!(wire.points.len(), expected.points.len());
                for (i, p) in wire.points.iter().enumerate() {
                    assert_eq!(p.map(f32::to_bits), expected.points[i].map(f32::to_bits));
                    assert_eq!(wire.points_low.get(i), expected.points_low.get(i));
                }
            }
        }
    }

    #[test]
    fn repeated_small_nested_lines_fold_into_parent_batches() {
        let mut document = Document::new();
        let leaf = add_block(&mut document, "LEAF");
        for y in 0..6 {
            add_owned(
                &mut document,
                leaf,
                EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y as f64, 0.0),
                    Vector3::new(1.0, y as f64, 0.0),
                )),
            );
        }

        let twig = add_block(&mut document, "TWIG");
        for x in 0..5 {
            add_owned(
                &mut document,
                twig,
                EntityType::Insert(Box::new(Insert::new("LEAF", Vector3::new(x as f64 * 2.0, 0.0, 0.0)))),
            );
        }

        let root = add_block(&mut document, "ROOT");
        for x in 0..100 {
            add_owned(
                &mut document,
                root,
                EntityType::Insert(Box::new(Insert::new("TWIG", Vector3::new(x as f64 * 20.0, 0.0, 0.0)))),
            );
        }

        let root_insert = Insert::new("ROOT", Vector3::ZERO);
        let root_handle = document
            .add_entity(EntityType::Insert(Box::new(root_insert.clone())))
            .unwrap();
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );
        let wires = expand_insert(
            &document,
            &cache,
            &root_insert,
            root_handle,
            [1.0; 4],
            0,
            0.0,
            [0.0; 8],
            1.0,
            InheritStyle {
                color: [1.0; 4],
                pat_len: 0.0,
                pat: [0.0; 8],
                lw_px: 1.0,
                off: false,
            },
            0,
            true,
            false,
            1.0,
            None,
            None,
            false,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            crate::scene::BlockScalePolicy::FromInsert,
            false,
            1.0,
            Default::default(),
        )
        .unwrap();

        let finite_points = wires
            .iter()
            .flat_map(|wire| &wire.points)
            .filter(|point| point[0].is_finite())
            .count();
        assert_eq!(finite_points, 6_000);
        assert_eq!(wires.len(), 1);
        assert!(wires[0].render_instance.is_none());
    }

    /// #4559: a new XDWGFADECTL redraws a reference at the new fade. A block
    /// inserted twice is expanded once and its prototype reused; the fade is
    /// baked into the prototype's colours, so its key must hold the ratio.
    #[test]
    fn a_new_xref_fade_reaches_a_reused_reference() {
        let mut document = Document::new();
        let xref = add_block(&mut document, "XR");
        for record in document.block_records.iter_mut() {
            if record.handle == xref {
                record.flags.is_xref = true;
            }
        }
        add_owned(
            &mut document,
            xref,
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0))),
        );
        let insert = Insert::new("XR", Vector3::ZERO);
        let handle = document.add_entity(EntityType::Insert(Box::new(insert.clone()))).unwrap();
        document
            .add_entity(EntityType::Insert(Box::new(Insert::new("XR", Vector3::new(5.0, 0.0, 0.0)))))
            .unwrap();
        let black = [0.0, 0.0, 0.0, 1.0];
        let cache = BlockCache::build(&document, 1.0, None, true, black, None, &crate::scene::slot_table::DrawDepthMap::default(), Default::default());
        let color_at = |xref_fade: i32| {
            let display_options = DisplayOptions { xref: xref_fade, ..Default::default() };
            let wires = expand_insert(
                &document,
                &cache,
                &insert,
                handle,
                [1.0; 4],
                0,
                0.0,
                [0.0; 8],
                1.0,
                InheritStyle { color: [1.0; 4], pat_len: 0.0, pat: [0.0; 8], lw_px: 1.0, off: false },
                0,
                true,
                false,
                1.0,
                None,
                None,
                true,
                black,
                1.0,
                crate::scene::BlockScalePolicy::FromInsert,
                false,
                1.0,
                display_options,
            )
            .unwrap();
            // A reused prototype comes back as a stub holding the shared wires.
            match wires[0].stub() {
                Some(stub) => stub.prototype[0].color,
                None => wires[0].color,
            }
        };
        let half = color_at(50);
        let more = color_at(80);
        assert!(more[0] < half[0], "fade 80 is darker on black than fade 50: {more:?} vs {half:?}");
        assert_eq!(color_at(50), half);
    }

    /// A block arrow drawn as a tapered polyline segment (width 250 → 0, as
    /// AutoCAD drawings commonly make them) kept its taper only once
    /// exploded: inside an INSERT it drew as a constant 250-wide band, a
    /// rectangle. A constant wide polyline batched alongside keeps its band.
    #[test]
    fn tapered_polyline_keeps_its_taper_inside_an_insert() {
        use document::entities::{LwPolyline, LwVertex};
        use document::types::Vector2;

        let mut document = Document::new();
        let arrow = add_block(&mut document, "FLE");
        let mut tip = LwPolyline::new();
        let mut start = LwVertex::new(Vector2::new(0.0, 0.0));
        start.start_width = 250.0;
        tip.vertices = vec![start, LwVertex::new(Vector2::new(400.0, 0.0))];
        add_owned(&mut document, arrow, EntityType::LwPolyline(tip));
        let mut shaft =
            LwPolyline::from_points(vec![Vector2::new(0.0, 500.0), Vector2::new(400.0, 500.0)]);
        shaft.constant_width = 250.0;
        add_owned(&mut document, arrow, EntityType::LwPolyline(shaft));

        // Mirrored and scaled 5×, like the drawing's nested arrows.
        let insert = Insert::new("FLE", Vector3::ZERO).with_scale(-5.0, 5.0, 1.0);
        let handle = document
            .add_entity(EntityType::Insert(Box::new(insert.clone())))
            .unwrap();
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );
        let wires = expand_insert(
            &document,
            &cache,
            &insert,
            handle,
            [1.0; 4],
            0,
            0.0,
            [0.0; 8],
            1.0,
            InheritStyle {
                color: [1.0; 4],
                pat_len: 0.0,
                pat: [0.0; 8],
                lw_px: 1.0,
                off: false,
            },
            0,
            true,
            false,
            1.0,
            None,
            None,
            false,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            crate::scene::BlockScalePolicy::FromInsert,
            false,
            1.0,
            Default::default(),
        )
        .unwrap();

        // Width at each finite point, keyed by its (mirrored, scaled) position.
        let widths: Vec<([f32; 2], f32)> = wires
            .iter()
            .filter(|wire| wire.world_width > 0.0)
            .flat_map(|wire| {
                wire.points
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p[0].is_finite())
                    .map(move |(index, p)| {
                        let width = wire
                            .taper_widths
                            .get(index)
                            .copied()
                            .unwrap_or(wire.world_width);
                        ([p[0], p[1]], width)
                    })
            })
            .collect();
        let width_at = |x: f32, y: f32| {
            widths
                .iter()
                .find(|(p, _)| (p[0] - x).abs() < 1.0e-3 && (p[1] - y).abs() < 1.0e-3)
                .map(|(_, width)| *width)
        };
        assert_eq!(width_at(0.0, 0.0), Some(1250.0), "arrow base: 250 × 5");
        assert_eq!(width_at(-2000.0, 0.0), Some(0.0), "arrow tip tapers to 0");
        assert_eq!(width_at(0.0, 2500.0), Some(1250.0), "constant band, start");
        assert_eq!(
            width_at(-2000.0, 2500.0),
            Some(1250.0),
            "constant band, end"
        );
    }

    #[test]
    fn transform_tangent_ellipse_arc_negative_scale_and_rotation() {
        let ellipse_geom = TangentGeom::PlanarEllipse {
            center: [10.0, 20.0, 0.0],
            major_axis: [100.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            minor_axis_ratio: 0.5,
            start_param: std::f64::consts::FRAC_PI_4,
            end_param: 3.0 * std::f64::consts::FRAC_PI_4,
        };

        // Negative scale (-1, -1, 1), negative rotation -45 deg, distant translation (7000, 5000, 0)
        let t = Transform::from_scaling(Vector3::new(-1.0, -1.0, 1.0))
            .then(&Transform::from_rotation(
                Vector3::UNIT_Z,
                -std::f64::consts::FRAC_PI_4,
            ))
            .then(&Transform::from_translation(Vector3::new(
                7000.0, 5000.0, 0.0,
            )));

        let transformed =
            transform_tangent(&ellipse_geom, &t).expect("transform_tangent should succeed");
        let TangentGeom::PlanarEllipse {
            center: c,
            major_axis: m,
            normal: n,
            minor_axis_ratio: ratio,
            start_param: s,
            end_param: _e,
        } = transformed
        else {
            panic!("Expected PlanarEllipse");
        };

        // Center must be transformed
        let expected_c = t.apply(Vector3::new(10.0, 20.0, 0.0));
        assert!((c[0] - expected_c.x).abs() < 1e-9);
        assert!((c[1] - expected_c.y).abs() < 1e-9);

        // Major axis length must be 100, ratio 0.5
        let m_vec = Vector3::new(m[0], m[1], m[2]);
        assert!((m_vec.length() - 100.0).abs() < 1e-9);
        assert!((ratio - 0.5).abs() < 1e-9);
        assert!((n[2] - 1.0).abs() < 1e-9);

        // Start and end points on the curve must match mathematical transformation of original start/end
        let orig_start_pt = Vector3::new(10.0, 20.0, 0.0)
            + Vector3::new(100.0, 0.0, 0.0) * (std::f64::consts::FRAC_PI_4).cos()
            + Vector3::new(0.0, 50.0, 0.0) * (std::f64::consts::FRAC_PI_4).sin();
        let expected_start_pt = t.apply(orig_start_pt);

        let new_v = Vector3::new(n[0], n[1], n[2]).cross(&m_vec) * ratio;
        let actual_start_pt = Vector3::new(c[0], c[1], c[2]) + m_vec * s.cos() + new_v * s.sin();

        assert!(
            (actual_start_pt - expected_start_pt).length() < 1e-9,
            "Start point mismatch: expected {expected_start_pt:?}, got {actual_start_pt:?}"
        );
    }
}

#[cfg(test)]
mod metrics_depth_tests {
    use super::*;
    use document::entities::{Insert, Line};
    use document::tables::BlockRecord;

    fn add_block(document: &mut Document, name: &str) -> Handle {
        let mut block = BlockRecord::new(name);
        block.handle = document.allocate_handle();
        let handle = block.handle;
        document.block_records.add(block).unwrap();
        handle
    }

    fn add_owned(document: &mut Document, owner: Handle, mut entity: EntityType) {
        entity.common_mut().owner_handle = owner;
        document.add_entity(entity).unwrap();
    }

    /// Chain B0 → B1 → … → Bn (each block holds one INSERT of the next, the
    /// last a line). Both metrics recursions guard *cycles* only, so depth n
    /// reaches rayon's default 2 MiB stacks: `thread has overflowed its
    /// stack` — a hard abort, not a panic. Expansion already stops at
    /// `MAX_NESTING_DEPTH`; metrics must too.
    #[test]
    fn a_deep_insert_chain_computes_metrics_without_overflowing_the_stack() {
        const DEPTH: usize = 20_000;
        let mut document = Document::new();
        let mut prev = add_block(&mut document, "B0");
        for i in 1..=DEPTH {
            let cur = add_block(&mut document, &format!("B{i}"));
            add_owned(
                &mut document,
                prev,
                EntityType::Insert(Box::new(Insert::new(&format!("B{i}"), Vector3::ZERO))),
            );
            prev = cur;
        }
        add_owned(
            &mut document,
            prev,
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            )),
        );
        document
            .add_entity(EntityType::Insert(Box::new(Insert::new("B0", Vector3::ZERO))))
            .unwrap();

        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );
        assert_eq!(cache.defns.len(), DEPTH + 1);
        // The tail still carries the line's bounds through the depth cap.
        let tail = cache
            .defns
            .get(&format!("B{}", DEPTH - 1))
            .expect("tail block built");
        assert_ne!(tail.metrics.aabb_local, [0.0; 4]);
    }

    /// A chain well below the depth cap is aggregated end to end: the root
    /// block's bounds include the deepest line, identical to the tail's.
    #[test]
    fn metrics_below_the_depth_cap_are_still_fully_aggregated() {
        const DEPTH: usize = 10;
        let mut document = Document::new();
        let mut prev = add_block(&mut document, "B0");
        for i in 1..=DEPTH {
            let cur = add_block(&mut document, &format!("B{i}"));
            add_owned(
                &mut document,
                prev,
                EntityType::Insert(Box::new(Insert::new(&format!("B{i}"), Vector3::ZERO))),
            );
            prev = cur;
        }
        add_owned(
            &mut document,
            prev,
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            )),
        );
        document
            .add_entity(EntityType::Insert(Box::new(Insert::new("B0", Vector3::ZERO))))
            .unwrap();

        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );
        let root = cache.defns.get("B0").expect("root block built");
        let tail = cache
            .defns
            .get(&format!("B{DEPTH}"))
            .expect("tail block built");
        assert_ne!(root.metrics.aabb_local, [0.0; 4]);
        assert_eq!(root.metrics.aabb_local, tail.metrics.aabb_local);
    }

    #[test]
    fn locked_cyclic_block_document_renders_without_hanging_and_warns_once() {
        // Document built in code with pre-existing cycle:
        // A contains B, B contains A
        let mut document = Document::new();
        let blk_a = add_block(&mut document, "CYC_A");
        let blk_b = add_block(&mut document, "CYC_B");

        add_owned(
            &mut document,
            blk_a,
            EntityType::Insert(Box::new(Insert::new("CYC_B", Vector3::ZERO))),
        );
        add_owned(
            &mut document,
            blk_b,
            EntityType::Insert(Box::new(Insert::new("CYC_A", Vector3::ZERO))),
        );
        // Add a line in A so there is some actual geometry
        add_owned(
            &mut document,
            blk_a,
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )),
        );

        // Model space references CYC_A
        document
            .add_entity(EntityType::Insert(Box::new(Insert::new("CYC_A", Vector3::ZERO))))
            .unwrap();

        // Building the cache computes defns and metrics without hanging
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );

        // Verify defns exist
        assert!(cache.defns.contains_key("CYC_A"));
        assert!(cache.defns.contains_key("CYC_B"));

        // Expanding / tessellating into wires does not hang and cuts the cycle
        let ins = Insert::new("CYC_A", Vector3::ZERO);
        let inherit_style = crate::scene::view::render::InheritStyle {
            color: [1.0, 1.0, 1.0, 1.0],
            pat_len: 1.0,
            pat: [0.0; 8],
            lw_px: 1.0,
            off: false,
        };

        let result = expand_insert(
            &document,
            &cache,
            &ins,
            Handle::new(1),
            [1.0, 1.0, 1.0, 1.0],
            7,
            1.0,
            [0.0; 8],
            1.0,
            inherit_style,
            7,
            true,
            false,
            1.0,
            None,
            None,
            false,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            crate::scene::BlockScalePolicy::FromInsert,
            false,
            1.0,
            Default::default(),
        );

        assert!(result.is_some());

        // Warning was recorded once
        let warnings = cache.drain_cycle_warnings();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0], "CYC_A");

        // Subsequent expansion does not warn again because warned set retains it
        let warnings_after = cache.drain_cycle_warnings();
        assert!(warnings_after.is_empty());
    }
}

#[cfg(test)]
mod picture_preview_tests {
    use super::*;

    #[test]
    fn command_preview_visibility_does_not_regenerate_table_documents() {
        let mut scene = crate::scene::Scene::new();
        let mut table = document::entities::Table::new(document::types::Vector3::ZERO, 1, 1);
        table.set_cell_text(0, 0, "original");
        let handle = scene
            .session.document
            .add_entity(EntityType::Table(Box::new(table)))
            .unwrap();
        let before: Vec<_> = scene.session.document.entities().cloned().collect();
        scene.set_command_preview_hidden(&[handle]);
        assert_eq!(
            scene.session.document.entities().cloned().collect::<Vec<_>>(),
            before
        );
        scene.set_command_preview_hidden(&[]);
        assert_eq!(
            scene.session.document.entities().cloned().collect::<Vec<_>>(),
            before
        );
    }

    #[test]
    fn picture_preview_omits_only_requested_members_without_changing_document() {
        let mut doc = Document::new();
        let mut block = document::tables::BlockRecord::new("CELL_PREVIEW");
        block.handle = doc.allocate_handle();
        let owner = block.handle;
        doc.block_records.add(block).unwrap();
        let mut handles = Vec::new();
        for y in [0.0, 10.0] {
            let mut line = document::entities::Line::from_points(
                document::types::Vector3::new(0.0, y, 0.0),
                document::types::Vector3::new(10.0, y, 0.0),
            );
            line.common.owner_handle = owner;
            handles.push(doc.add_entity(EntityType::Line(line)).unwrap());
        }
        let preview = BlockCache::build_for_block_excluding(
            &doc,
            "CELL_PREVIEW",
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            &[handles[0]].into_iter().collect(),
            Default::default(),
        );
        assert_eq!(preview.defn("CELL_PREVIEW").unwrap().subs.len(), 1);
        let complete = BlockCache::build_for_block(
            &doc,
            "CELL_PREVIEW",
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );
        assert_eq!(complete.defn("CELL_PREVIEW").unwrap().subs.len(), 2);
        assert!(handles.iter().all(|h| doc.get_entity(*h).is_some()));
    }
}

#[cfg(test)]
mod stroke_run_tests {
    use super::*;
    use crate::scene::view::render::InheritStyle;
    use document::entities::{Insert, Line, LwPolyline};
    use document::tables::BlockRecord;
    use document::types::Vector2;

    const RED: AcadColor = AcadColor::Index(1);
    const BLUE: AcadColor = AcadColor::Index(5);

    fn add_block(document: &mut Document, name: &str) -> Handle {
        let mut block = BlockRecord::new(name);
        block.handle = document.allocate_handle();
        let handle = block.handle;
        document.block_records.add(block).unwrap();
        handle
    }

    fn add_member(document: &mut Document, owner: Handle, mut entity: EntityType) -> Handle {
        entity.common_mut().owner_handle = owner;
        document.add_entity(entity).unwrap()
    }

    /// A horizontal unit line at height `y`.
    fn line(y: usize, color: AcadColor) -> EntityType {
        let mut line = EntityType::Line(Line::from_points(
            Vector3::new(0.0, y as f64, 0.0),
            Vector3::new(1.0, y as f64, 0.0),
        ));
        line.common_mut().color = color;
        line
    }

    /// A wide polyline: a band, which covers what lies under it.
    fn band(y: usize) -> EntityType {
        let mut band = LwPolyline::from_points(vec![
            Vector2::new(0.0, y as f64),
            Vector2::new(1.0, y as f64),
        ]);
        band.constant_width = 0.5;
        let mut band = EntityType::LwPolyline(band);
        band.common_mut().color = RED;
        band
    }

    /// The rank of the member at `place` of `members`: all below zero, where
    /// members without a rank of their own are drawn.
    fn rank(members: usize, place: usize) -> f32 {
        -0.9 + 0.8 * place as f32 / (members as f32 + 1.0)
    }

    /// Ranks in member order.
    fn ranks(members: &[Handle]) -> crate::scene::slot_table::DrawDepthMap {
        members
            .iter()
            .enumerate()
            .map(|(place, member)| (member.value(), [rank(members.len(), place), 0.001]))
            .collect()
    }

    /// Block `B` holding `members`, placed once; the wires it expands to, as
    /// `(lines, depth)` sorted by depth.
    fn expand(
        members: Vec<EntityType>,
        ranks: impl Fn(&[Handle]) -> crate::scene::slot_table::DrawDepthMap,
    ) -> Vec<(usize, f32)> {
        let mut document = Document::new();
        let block = add_block(&mut document, "B");
        let handles: Vec<Handle> = members
            .into_iter()
            .map(|member| add_member(&mut document, block, member))
            .collect();
        let insert = Insert::new("B", Vector3::ZERO);
        let handle = document
            .add_entity(EntityType::Insert(Box::new(insert.clone())))
            .unwrap();
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &ranks(&handles),
            Default::default(),
        );
        let wires = expand_insert(
            &document,
            &cache,
            &insert,
            handle,
            [1.0; 4],
            0,
            0.0,
            [0.0; 8],
            1.0,
            InheritStyle {
                color: [1.0; 4],
                pat_len: 0.0,
                pat: [0.0; 8],
                lw_px: 1.0,
                off: false,
            },
            0,
            true,
            false,
            1.0,
            None,
            None,
            false,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            crate::scene::BlockScalePolicy::FromInsert,
            false,
            1.0,
            Default::default(),
        )
        .unwrap();
        let mut strokes: Vec<(usize, f32)> = wires
            .iter()
            .filter(|wire| wire.world_width == 0.0 && !wire.points.is_empty())
            .map(|wire| {
                let lines = wire
                    .points
                    .split(|point| point[0].is_nan())
                    .filter(|part| part.len() >= 2)
                    .count();
                (
                    lines,
                    wire.depth_override().expect("a block member keeps a rank"),
                )
            })
            .collect();
        strokes.sort_by(|a, b| a.1.total_cmp(&b.1));
        strokes
    }

    #[test]
    fn lines_alike_and_next_in_draw_order_share_one_wire() {
        let strokes = expand((0..500).map(|y| line(y, RED)).collect(), ranks);
        // One wire at the first line's rank, not a wire for every line.
        assert_eq!(strokes, vec![(500, rank(500, 0))]);
    }

    #[test]
    fn a_line_of_another_look_ends_the_run_and_keeps_its_place() {
        let strokes = expand(
            vec![
                line(0, RED),
                line(1, RED),
                line(2, BLUE),
                line(3, RED),
                line(4, RED),
            ],
            ranks,
        );
        // The blue line stays above the first two red ones and below the
        // last two, which is why the last two cannot join the first.
        assert_eq!(
            strokes,
            vec![(2, rank(5, 0)), (1, rank(5, 2)), (2, rank(5, 3))]
        );
    }

    #[test]
    fn a_member_that_covers_keeps_the_lines_on_either_side_apart() {
        let strokes = expand(
            vec![
                line(0, RED),
                line(1, RED),
                band(2),
                line(3, RED),
                line(4, RED),
            ],
            ranks,
        );
        // The band is drawn over the first two lines and under the last two.
        assert_eq!(strokes, vec![(2, rank(5, 0)), (2, rank(5, 3))]);
        assert!(rank(5, 0) < rank(5, 2) && rank(5, 2) < rank(5, 3));
    }

    #[test]
    fn circles_and_arcs_in_a_block_keep_their_own_ranks() {
        // A circle and an arc are drawn by the analytic curve pipeline; they
        // order against their block siblings (a solid fill before them, say)
        // by their own rank, as a line does, not at the insert's bare depth.
        use document::entities::{Arc, Circle};
        let members = vec![
            line(0, RED),
            EntityType::Circle(Circle::from_coords(5.0, 5.0, 0.0, 3.0)),
            EntityType::Arc(Arc::from_coords(5.0, 5.0, 0.0, 2.0, 0.0, 1.5)),
        ];
        let strokes = expand(members, ranks);
        assert_eq!(
            strokes,
            vec![(1, rank(3, 0)), (1, rank(3, 1)), (1, rank(3, 2))],
            "each member at its own rank, the curves included"
        );
    }

    #[test]
    fn lines_out_of_draw_order_keep_their_own_ranks() {
        // Ranks handed out against member order: places 1, 0, 3, 2.
        let shuffled = |members: &[Handle]| {
            let order = [1usize, 0, 3, 2];
            members
                .iter()
                .zip(order)
                .map(|(member, place)| (member.value(), [rank(4, place), 0.05]))
                .collect()
        };
        let strokes = expand((0..4).map(|y| line(y, RED)).collect(), shuffled);
        // The first two are neighbours in rank and so are the last two, each
        // pair at the depth of its first member. The second and third are
        // three places apart, with both others between them.
        assert_eq!(strokes, vec![(2, rank(4, 1)), (2, rank(4, 3))]);
    }

    #[test]
    fn a_run_stops_at_the_depth_of_the_inserts_attributes() {
        // An insert's attributes are drawn at their own rank: a line below it
        // may not be moved above it, nor one above it below.
        let at = crate::scene::INSERT_ATTRIBUTE_RANK;
        let straddling = |members: &[Handle]| {
            let around = [at - 0.05, at - 0.01, at + 0.01, at + 0.05];
            members
                .iter()
                .zip(around)
                .map(|(member, rank)| (member.value(), [rank, 0.01]))
                .collect()
        };
        let strokes = expand((0..4).map(|y| line(y, RED)).collect(), straddling);
        assert_eq!(strokes, vec![(2, at - 0.05), (2, at + 0.01)]);
    }

    #[test]
    fn lines_level_with_another_member_keep_their_own_ranks() {
        // No ranks at all: every member sits at 0, level with the others.
        let strokes = expand((0..3).map(|y| line(y, RED)).collect(), |_| {
            crate::scene::slot_table::DrawDepthMap::default()
        });
        assert_eq!(strokes, vec![(3, 0.0)]);
        // A rank shared with a band: the line may not leave it for another.
        let level = |members: &[Handle]| {
            let places = [0usize, 1, 1];
            members
                .iter()
                .zip(places)
                .map(|(member, place)| (member.value(), [rank(3, place), 0.05]))
                .collect()
        };
        let strokes = expand(vec![line(0, RED), line(1, RED), band(2)], level);
        assert_eq!(strokes, vec![(1, rank(3, 0)), (1, rank(3, 1))]);
    }

    #[test]
    fn clip_source_id_quantizes_float_jitter_and_caps_entries() {
        let cache = BlockCache::new();
        let p1 = [[10.0, 20.0], [30.0, 40.0]];
        let p2 = [[10.0 + 1e-10, 20.0 - 1e-10], [30.0, 40.0]];
        let id1 = cache.clip_source_id(7, &p1, [1.0, 2.0, 0.0]);
        let id2 = cache.clip_source_id(7, &p2, [1.0, 2.0, 0.0]);
        assert_eq!(id1, id2);

        for i in 0..(MAX_CLIP_PROTOTYPES + 100) {
            cache.clip_source_id(9, &[[i as f64, 0.0], [i as f64 + 1.0, 1.0]], [0.0; 3]);
        }
        assert!(cache.clip_prototypes.lock().unwrap().len() <= MAX_CLIP_PROTOTYPES);
    }
}

#[cfg(test)]
mod proxy_member_tests {
    use super::*;
    use document::entities::{Insert, UnknownEntity};
    use document::tables::BlockRecord;

    /// A preview of `records` as `(type, data)`.
    fn preview(records: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, data) in records {
            body.extend_from_slice(&(8 + data.len() as u32).to_le_bytes());
            body.extend_from_slice(&kind.to_le_bytes());
            body.extend_from_slice(data);
        }
        let mut blob = (8 + body.len() as u32).to_le_bytes().to_vec();
        blob.extend_from_slice(&(records.len() as u32).to_le_bytes());
        blob.extend(body);
        blob
    }

    fn word(value: u32) -> Vec<u8> {
        value.to_le_bytes().to_vec()
    }

    fn points(points: &[[f64; 2]]) -> Vec<u8> {
        let mut data = word(points.len() as u32);
        for [x, y] in points {
            for value in [*x, *y, 0.0] {
                data.extend_from_slice(&value.to_le_bytes());
            }
        }
        data
    }

    /// What a block holding one application object with `records` draws, seen
    /// through an insert at (100, 0) with the colour green.
    fn drawn(records: &[(u32, Vec<u8>)], invisible: bool) -> Vec<WireModel> {
        placed(records, invisible, 1.0, 0.0)
    }

    /// As [`drawn`], with the insert scaled by `scale` and turned by `angle`.
    fn placed(
        records: &[(u32, Vec<u8>)],
        invisible: bool,
        scale: f64,
        angle: f64,
    ) -> Vec<WireModel> {
        let mut document = Document::new();
        let mut block = BlockRecord::new("PART");
        block.handle = document.allocate_handle();
        let owner = block.handle;
        document.block_records.add(block).unwrap();
        let mut entity = EntityType::Unknown(Box::new(UnknownEntity::new("ACME_SHEET")));
        entity.common_mut().owner_handle = owner;
        entity.common_mut().color = AcadColor::ByBlock;
        entity.common_mut().invisible = invisible;
        entity.common_mut().graphic_data = Some(preview(records));
        let member = document.add_entity(entity).unwrap();
        let mut insert = Insert::new("PART", Vector3::new(100.0, 0.0, 0.0));
        insert.common.color = AcadColor::Index(3);
        insert.set_x_scale(scale);
        insert.set_y_scale(scale);
        insert.set_z_scale(scale);
        insert.rotation = angle;
        let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let mut ranks = crate::scene::slot_table::DrawDepthMap::default();
        ranks.insert(member.value(), [0.0, 0.5]);
        let background = [0.0, 0.0, 0.0, 1.0];
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            background,
            None,
            &ranks,
            Default::default(),
        );
        crate::scene::convert::tess::tessellate_entity(
            &document,
            &Default::default(),
            None,
            background,
            1.0,
            None,
            document.get_entity(handle).unwrap(),
            Some(&cache),
            None,
            None,
            None,
            &Default::default(),
            Default::default(),
        )
    }

    /// An application object in a block draws the preview it carries, placed by
    /// the insert, as one placed in the drawing itself does.
    #[test]
    fn an_application_object_in_a_block_draws_its_preview() {
        let run = points(&[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]]);
        let wires = drawn(&[(6, run.clone())], false);
        let stroke = wires
            .iter()
            .find(|wire| !wire.points.is_empty())
            .expect("the preview is drawn");
        assert_eq!(stroke.point_world(0, 1.0).x, 100.0);
        // ByBlock primitive of a ByBlock object: the insert's own colour.
        assert_eq!(stroke.color[..3], [0.0, 1.0, 0.0]);

        assert!(drawn(&[(6, run)], true)
            .iter()
            .all(|wire| wire.points.is_empty()));
    }

    /// A primitive with traits of its own keeps them, whatever the insert has,
    /// and a filled area lies under the outline drawn with it.
    #[test]
    fn a_preview_in_a_block_keeps_its_traits_and_order() {
        let square = points(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        let wires = drawn(
            &[(14, word(1)), (23, word(200)), (20, word(1)), (7, square)],
            false,
        );
        let fill = wires
            .iter()
            .find(|wire| !wire.fill_tris.is_empty())
            .expect("the filled area is drawn");
        let outline = wires
            .iter()
            .find(|wire| !wire.points.is_empty())
            .expect("the outline is drawn");
        for wire in [fill, outline] {
            assert_eq!(wire.color[..3], [1.0, 0.0, 0.0]);
            assert_eq!(wire.aci, 1);
        }
        let width = crate::scene::view::render::lineweight_to_px(&LineWeight::Value(200));
        assert_eq!(outline.line_weight_px, width);
        assert!(fill.depth_override() < outline.depth_override());
    }

    /// A TrueType label keeps its filled letters in a block: they follow the
    /// insert's place, scale and turn, take its colour when ByBlock and keep
    /// their own otherwise, lie over the mask, and hide with the object.
    #[test]
    fn a_label_in_a_block_is_drawn_in_its_typeface() {
        use crate::scene::convert::tess::proxy_text_tests::{family, label};
        let family = family();
        let mask = points(&[[0.0, 0.0], [50.0, 0.0], [50.0, 9.0], [0.0, 9.0]]);
        let records = [
            (20, word(1)),
            (7, mask),
            label("Wall 12", 5.0, 0.0, &family, ""),
            (14, word(1)),
            label("Door", 60.0, 0.0, &family, ""),
        ];
        let wires = placed(&records, false, 2.0, std::f64::consts::FRAC_PI_2);
        let corners = |rgb: [f32; 3]| -> Vec<[f64; 2]> {
            let vertices = wires.iter().flat_map(|wire| wire.text_verts.iter());
            vertices
                .filter(|vertex| vertex.color[..3] == rgb)
                .map(|vertex| [0, 1].map(|i| vertex.pos[i] as f64 + vertex.pos_low[i] as f64))
                .collect()
        };
        for (text, x, rgb) in [
            ("Wall 12", 5.0, [0.0, 1.0, 0.0]),
            ("Door", 60.0, [1.0, 0.0, 0.0]),
        ] {
            let (quads, _) = crate::text::glyph_quads::layout_glyph_quads_shared(
                9.0, 0.0, 1.0, 0.0, 1.0, &family, false, text,
            );
            let expected: Vec<_> = quads.iter().flat_map(|quad| quad.corners).collect();
            let drawn = corners(rgb);
            assert!(!expected.is_empty());
            assert_eq!(drawn.len(), expected.len(), "{text}");
            for ([drawn_x, drawn_y], [quad_x, quad_y]) in drawn.into_iter().zip(expected) {
                assert!((drawn_x - (100.0 - 2.0 * quad_y as f64)).abs() < 1e-3);
                assert!((drawn_y - 2.0 * (x + quad_x as f64)).abs() < 1e-3);
            }
        }

        let mask = wires.iter().find(|wire| !wire.fill_tris.is_empty());
        let mask = mask.expect("the mask is drawn").depth_override();
        let mut letters = wires.iter().filter(|wire| !wire.text_verts.is_empty());
        assert!(letters.all(|wire| mask < wire.depth_override()));

        assert!(placed(&records, true, 2.0, 0.0)
            .iter()
            .all(|wire| wire.text_verts.is_empty()));
    }
}

#[cfg(test)]
mod inherited_text_color_tests {
    use super::*;
    use document::entities::{Insert, MText, Text};
    use document::tables::BlockRecord;

    /// The glyph colours of `text` in a block placed in green, on `background`.
    fn glyph_colors(mut text: EntityType, background: [f32; 4]) -> Vec<[f32; 3]> {
        let mut document = Document::new();
        let mut block = BlockRecord::new("NOTE");
        block.handle = document.allocate_handle();
        text.common_mut().owner_handle = block.handle;
        document.block_records.add(block).unwrap();
        document.add_entity(text).unwrap();
        let mut insert = Insert::new("NOTE", Vector3::new(100.0, 0.0, 0.0));
        insert.common.color = AcadColor::Index(3);
        let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            background,
            None,
            &Default::default(),
            Default::default(),
        );
        let wires = crate::scene::convert::tess::tessellate_entity(
            &document,
            &Default::default(),
            None,
            background,
            1.0,
            None,
            document.get_entity(handle).unwrap(),
            Some(&cache),
            None,
            None,
            None,
            &Default::default(),
            Default::default(),
        );
        let mut colors: Vec<[f32; 3]> = wires
            .iter()
            .flat_map(|wire| wire.text_verts.iter())
            .map(|vertex| [vertex.color[0], vertex.color[1], vertex.color[2]])
            .collect();
        colors.dedup();
        assert!(!colors.is_empty(), "the text draws glyphs");
        colors
    }

    fn mtext(value: &str, color: AcadColor) -> EntityType {
        let mut text = MText::with_value(value, Vector3::new(0.0, 0.0, 0.0));
        text.common.color = color;
        EntityType::MText(Box::new(text))
    }

    const PAPER: [f32; 4] = [1.0; 4];
    const SCREEN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    const GREEN: [f32; 3] = [0.0, 1.0, 0.0];

    /// Text ByBlock takes the insert's colour on white paper as on a dark
    /// screen; it was drawn black there.
    #[test]
    fn byblock_text_follows_the_insert_on_white_paper() {
        for background in [SCREEN, PAPER] {
            assert_eq!(
                glyph_colors(mtext("12.05", AcadColor::ByBlock), background),
                [GREEN],
                "on {background:?}",
            );
            let mut text = Text::with_value("60", Vector3::new(0.0, 0.0, 0.0));
            text.common.color = AcadColor::ByBlock;
            assert_eq!(glyph_colors(EntityType::Text(Box::new(text)), background), [GREEN]);
        }
    }

    /// Colours of its own stay, and colour 7 still turns with the background.
    #[test]
    fn text_with_its_own_color_keeps_it_on_white_paper() {
        let red = [1.0, 0.0, 0.0];
        assert_eq!(glyph_colors(mtext("a", AcadColor::Index(1)), PAPER), [red]);
        assert_eq!(glyph_colors(mtext("a{\\C1;b}", AcadColor::ByBlock), PAPER), [GREEN, red]);
        assert_eq!(glyph_colors(mtext("a", AcadColor::Index(7)), PAPER), [[0.0; 3]]);
        assert_eq!(glyph_colors(mtext("a", AcadColor::Index(7)), SCREEN), [[1.0; 3]]);
    }
}

/// A constant attribute has no instance on the block references: the block
/// draws the value of its definition.
#[cfg(test)]
mod constant_attribute_tests {
    use super::*;
    use document::entities::attribute_definition::MTextFlag;
    use document::entities::{AttributeDefinition, Insert, MText};
    use document::tables::BlockRecord;

    /// Lowest and highest point of the letters block `B` draws for `definition`.
    fn drawn(mut definition: AttributeDefinition) -> [f32; 2] {
        let mut document = Document::new();
        let mut block = BlockRecord::new("B");
        block.handle = document.allocate_handle();
        definition.common.owner_handle = block.handle;
        document.block_records.add(block).unwrap();
        document.add_entity(EntityType::AttributeDefinition(Box::new(definition))).unwrap();
        let insert = Insert::new("B", Vector3::ZERO);
        document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let cache = BlockCache::build(
            &document,
            1.0,
            None,
            true,
            [0.0, 0.0, 0.0, 1.0],
            None,
            &crate::scene::slot_table::DrawDepthMap::default(),
            Default::default(),
        );
        let members = &cache.defn("B").expect("the block").subs;
        let wires = members.iter().filter_map(|member| match member {
            LocalSub::Wire(wire) => Some(wire),
            _ => None,
        });
        let letters = wires.flat_map(|wire| &wire.details().text_verts);
        letters.fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], vertex| {
            [low.min(vertex.pos[1]), high.max(vertex.pos[1])]
        })
    }

    fn constant(value: &str) -> AttributeDefinition {
        let mut definition = AttributeDefinition::new("NOTE".into(), String::new(), value.into());
        definition.height = 2.5;
        definition.flags.constant = true;
        definition
    }

    #[test]
    fn a_constant_attribute_draws_the_lines_of_its_value() {
        let [low, high] = drawn(constant("ONE"));
        assert!((2.0..4.0).contains(&(high - low)), "one line: {low} to {high}");

        let mut definition = constant("ONE\\PTWO");
        definition.is_multiline = true;
        definition.mtext_flag = MTextFlag::ConstantMultiLine;
        let mut text = MText::with_value("ONE\\PTWO", Vector3::ZERO);
        text.height = 2.5;
        definition.embedded_mtext = Some(Box::new(text));
        // Hung from its top corner, the second line 25/6 under the first.
        let [low, high] = drawn(definition);
        assert!(high < 1.0 && (-8.5..-6.0).contains(&low), "two lines: {low} to {high}");
    }
}
