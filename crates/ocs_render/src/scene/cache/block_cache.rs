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

pub(crate) mod refedit;
mod prototypes;
mod build;
mod bounds;
mod expand;
mod display_options;
mod batches;
mod emit;
use prototypes::*;
use build::*;
pub use bounds::*;
pub use expand::*;
pub use display_options::*;
use batches::*;
use emit::*;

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

// Nearly every member is a wire, and each expansion of a block reads all of
// them: they stay side by side instead of behind a pointer each.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum LocalSub {
    Wire(LocalWire),
    Nested(Box<NestedRef>),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BlockMetrics {
    pub aabb_local: [f32; 4],
    pub has_point_marker: bool,
}

#[derive(Clone, Debug, Default)]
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

#[derive(Debug)]
pub struct BlockCache {
    pub(crate) refedit_placements: refedit::Placements,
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
    pub text_halos: Arc<ocs_session::plugin_layers::LayerNames>,
}

impl Default for BlockCache {
    fn default() -> Self {
        Self::new()
    }
}

/// What the definitions of a [`BlockCache`] are tessellated for.
#[derive(Clone, Copy)]
pub struct BlockBuild<'a> {
    pub anno_scale: f32,
    pub annotation_scale_handle: Option<Handle>,
    pub all_visible: bool,
    pub bg_color: [f32; 4],
    pub viewport: Option<Handle>,
    /// Scene draw-depth map ([depth, half] per handle) — source of each
    /// block child's in-block rank, shared by cached wires and graph leaves.
    pub depth_map: &'a crate::scene::slot_table::DrawDepthMap,
    pub display_options: DisplayOptions,
}

impl<'a> BlockBuild<'a> {
    /// Every member shown at its own size on black, in no viewport.
    pub fn new(depth_map: &'a crate::scene::slot_table::DrawDepthMap) -> Self {
        Self {
            anno_scale: 1.0,
            annotation_scale_handle: None,
            all_visible: true,
            bg_color: [0.0, 0.0, 0.0, 1.0],
            viewport: None,
            depth_map,
            display_options: Default::default(),
        }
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
                            std::mem::size_of::<NestedRef>()
                                + r.block_name.capacity()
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
        let clip = crate::scene::pick::xclip::Clip::on_plan(polygon);
        self.clipped_source_id(source_id, &clip, translation)
    }

    /// [`Self::clip_source_id`] for a boundary that may look any way.
    pub fn clipped_source_id(
        &self,
        source_id: u64,
        clip: &crate::scene::pick::xclip::Clip,
        translation: [f64; 3],
    ) -> u64 {
        let shape = clip.shape_from(translation.into());
        self.source_id_of(source_id, shape.into_iter().map(quantize_clip_coord).collect())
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
            refedit_placements: None,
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
        what: BlockBuild<'_>,
    ) -> Self {
        Self::build_with_solid_snaps(doc, what, &HashMap::default())
    }

    /// [`Self::build`], with the block-local B-rep snaps of block solids
    /// (their vertices and edge middles, from the scene's block meshes).
    pub fn build_with_solid_snaps(
        doc: &Document,
        what: BlockBuild<'_>,
        solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
    ) -> Self {
        let BlockBuild {
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            display_options,
        } = what;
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
        let ctx = DefnContext {
            doc,
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            solid_snaps,
            excluded: &empty_excluded,
            complex_possible,
            display_options,
        };
        cache.defns = referenced
            .par_iter()
            .map(|(record, is_prototype)| {
                (
                    record.name.clone(),
                    Arc::new(build_defn_from_record(&ctx, record, *is_prototype)),
                )
            })
            .collect();
        let defns_ms = crate::perf::elapsed_ms(t_defns);
        let t_metrics = perf.then(iced::time::Instant::now);
        let nested_names: Vec<String> = referenced
            .iter()
            .filter(|(record, _)| {
                cache
                    .defns
                    .get(&record.name)
                    .is_some_and(|defn| defn.has_nested)
            })
            .map(|(record, _)| record.name.clone())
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
        what: BlockBuild<'_>,
    ) -> Self {
        Self::build_for_block_excluding(doc, block_name, what, &HashSet::default())
    }

    /// This cache with the definitions named in `changed` rebuilt from `doc`
    /// and the rest shared, for an edit that can only change those (a layer
    /// switched on or off). The metrics of every definition that nests a
    /// rebuilt one are worked out again.
    pub fn with_rebuilt_blocks(
        &self,
        doc: &Document,
        changed: &HashSet<String>,
        what: BlockBuild<'_>,
        solid_snaps: &HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
    ) -> Self {
        let BlockBuild {
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            display_options,
        } = what;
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
        let ctx = DefnContext {
            doc,
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            solid_snaps,
            excluded: &HashSet::default(),
            complex_possible: self.complex_possible,
            display_options,
        };
        let defns: Vec<(String, Arc<BlockDefn>)> = rebuilt
            .par_iter()
            .map(|name| {
                let is_prototype = self
                    .defn(name)
                    .is_some_and(|existing| existing.is_prototype);
                (name.clone(), Arc::new(build_defn(&ctx, name, is_prototype)))
            })
            .collect();
        cache.defns.extend(defns);
        let defns_ms = crate::perf::elapsed_ms(t_defs);
        let t_parents = perf.then(iced::time::Instant::now);
        let affected_nested = cache.ancestors_of(rebuilt.iter().chain(&removed));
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

    /// `changed` and every definition that nests one of them, by name; only
    /// the ones that nest something.
    fn ancestors_of<'a>(&'a self, changed: impl Iterator<Item = &'a String>) -> Vec<String> {
        // Index parent edges in one pass, then visit each affected
        // ancestor once even in a deep or cyclic block graph.
        let mut parents: HashMap<&str, Vec<&str>> = HashMap::default();
        for (name, defn) in &self.defns {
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
        let mut queue: Vec<&str> = changed.map(String::as_str).collect();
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
            .filter(|&name| self.defns.get(name).is_some_and(|defn| defn.has_nested))
            .map(str::to_owned)
            .collect()
    }

    /// Build an isolated preview of a picture without the specified members.
    /// The resident cache and the document remain unchanged.
    pub fn build_for_block_excluding(
        doc: &Document,
        block_name: &str,
        what: BlockBuild<'_>,
        excluded: &HashSet<Handle>,
    ) -> Self {
        let BlockBuild {
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            display_options,
        } = what;
        use crate::par::prelude::*;
        let _owners = crate::scene::block_authoring::DictionaryOwners::publish(doc);
        let mut cache = Self::new();
        let complex_possible = crate::catalog::linetypes::defines_complex_lt(doc);
        cache.complex_possible = complex_possible;
        cache.viewport = viewport;
        let referenced = referenced_block_tree(doc, block_name, anno_scale);
        let ctx = DefnContext {
            doc,
            anno_scale,
            annotation_scale_handle,
            all_visible,
            bg_color,
            viewport,
            depth_map,
            solid_snaps: &HashMap::default(),
            excluded,
            complex_possible,
            display_options,
        };
        cache.defns = referenced
            .par_iter()
            .map(|name| (name.clone(), Arc::new(build_defn(&ctx, name, false))))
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

#[cfg(test)]
mod bg_resolution_tests;
#[cfg(test)]
mod compact_nested_tests;
#[cfg(test)]
mod metrics_depth_tests;
#[cfg(test)]
mod picture_preview_tests;
#[cfg(test)]
mod stroke_run_tests;
#[cfg(test)]
mod proxy_member_tests;
#[cfg(test)]
mod inherited_text_color_tests;
/// A constant attribute has no instance on the block references: the block
/// draws the value of its definition.
#[cfg(test)]
mod constant_attribute_tests;
