//! What is prepared off the UI thread while a drawing opens, and its
//! installation into the scene.

use super::*;

#[derive(Clone)]
pub struct PreparedOpenGeometry {
    pub(super) dependency_index: Option<Arc<SceneDependencyIndex>>,
    pub wires: WireSet,
    pub interaction_index: Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>>,
    /// Loader-computed spatial entity index, re-stamped by the receiving scene.
    pub entity_index: Option<EntityIndex>,
    /// Loader tessellations and their guard; a state mismatch clears the memo.
    pub tess_memo: slot_table::MemoRuns,
    pub tess_memo_backing: MemoBacking,
    pub tess_guard: u64,
    pub tess_guard_parts: Option<(u64, u64, u64)>,
    /// The SDF atlas generation the loader's memo was built under.
    pub tess_atlas: u64,
    /// The loader's submission-order layout for `wires`.
    ///
    /// Without it the installed set has `layout: None`, and `try_resident_patch`
    /// refuses any set that has none — so the first edit after opening a file
    /// could never patch and rebuilt the whole wire assembly instead.
    pub resident_layout: Option<ResidentWireLayout>,
    /// Loader block definitions; the receiving scene supplies its own epoch.
    pub block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)>,
    /// Loader-computed draw-order map, re-stamped by the receiving scene.
    pub draw_depths: Option<DrawDepthCache>,
    /// Loader-computed hatch picking index with the interaction space it was
    /// built for; a receiving scene in another space rebuilds its own.
    pub handle_index: Option<(
        u64,
        Arc<crate::scene::pick::interaction_index::InteractionHandleIndex>,
    )>,
    /// Placed block hatches already built as input to the loader's handle index.
    pub(super) insert_hatches: Option<AtEpoch<HatchesByInsert>>,
    /// The complex-linetype factor the loader's memo was built under.
    pub(super) tess_complex_lt: u64,
    /// The saved paper layout's first frame, when the drawing opens on one.
    pub sheet_ready: Option<Box<PreparedSheet>>,
}

/// Reports how much of the first view's geometry is built, 0..=1000.
pub type OpenGeometryProgress = Arc<dyn Fn(u16) + Send + Sync>;

/// `progress` for part `part` of `parts` equal ones.
#[cfg(not(target_arch = "wasm32"))]
fn progress_part(progress: &OpenGeometryProgress, part: usize, parts: usize) -> OpenGeometryProgress {
    let progress = Arc::clone(progress);
    Arc::new(move |value| progress(((part * 1000 + value as usize) / parts) as u16))
}

/// Builds the saved paper layout's viewports on the opening worker.
#[cfg(not(target_arch = "wasm32"))]
struct SheetPrewarmJob {
    pub(super) document: Document,
    pub(super) hatches: HashMap<Handle, HatchModel>,
    pub(super) meshes: HashMap<Handle, MeshLodSet>,
    pub(super) block_meshes: HashMap<Handle, MeshLodSet>,
    pub(super) pending_meshes: std::collections::HashSet<Handle>,
    pub(super) local_extent_max: f32,
    pub(super) local_center: [f64; 2],
    pub(super) model_bg: [f32; 4],
    pub(super) paper_bg: [f32; 4],
    pub(super) sheet: String,
    progress: Option<OpenGeometryProgress>,
}

/// Saved-layout geometry for [`Scene::install_prepared_sheet`].
#[derive(Clone)]
pub struct PreparedSheet {
    pub(super) paper_bg: [f32; 4],
    /// The keys of the first sheet's sets: the ones whose GPU copies are
    /// built ahead too.
    pub(super) primary: HashSet<u64>,
    /// The drawing's 3D faces, which the view draws apart from the wires.
    pub(super) face3d: Arc<rustc_hash::FxHashSet<u64>>,
    /// The fills of block references and the fill pick index of each of its
    /// viewports entered, by interaction space: the first hover in one built
    /// them on the UI thread (~115 ms).
    fill_hatches: Vec<AtEpoch<HatchesByInsert>>,
    fill_indexes: Vec<(u64, Arc<crate::scene::pick::interaction_index::InteractionHandleIndex>)>,
    pub(super) sets: Vec<(u64, ResidentWireSet)>,
    pub(super) fills: Vec<(FrozenFillKey, Arc<Vec<HatchModel>>)>,
    pub(super) wipeouts: Vec<(FrozenFillKey, Arc<Vec<HatchModel>>)>,
    pub(super) meshes: Vec<(FrozenFillKey, Arc<MeshList>)>,
    pub(super) block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)>,
    /// The worker's resident memo, built under the paper background.
    pub(super) memo: Option<Box<ParkedMemo>>,
    /// Its walks for fills placed through references, by inputs.
    pub(super) instanced_fills: Vec<(u64, InstancedFills)>,
    /// [`Scene::scale_reaching_blocks`] of the drawing it prepared.
    pub(super) scale_reaching_blocks: Option<Arc<HashSet<String>>>,
}

impl std::fmt::Debug for PreparedSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedSheet").field("sets", &self.sets.len()).finish()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl SheetPrewarmJob {
    pub(super) fn run(self) -> PreparedSheet {
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let mut scene = Scene::new();
        scene.session.document = self.document;
        scene.models.hatches = self.hatches;
        scene.models.meshes = self.meshes;
        scene.models.block_meshes = self.block_meshes;
        scene.models.pending_meshes = self.pending_meshes;
        scene.display_settings.local_extent_max = self.local_extent_max;
        scene.display_settings.local_center = self.local_center;
        scene.view_state.bg_color = self.model_bg;
        scene.view_state.paper_bg_color = self.paper_bg;
        scene.sync_annotation_scale_from_header();
        // Enter the saved layout so its PSLTSCALE and frozen layers determine
        // the keys used by the receiving scene.
        scene.set_current_layout(self.sheet);
        let viewports = scene.paper_viewport_handles().2;
        // The sheet itself, then each of its viewports drawn and made ready
        // to pick in.
        let part = |scene: &Scene, index: usize| {
            let progress = self.progress.as_ref().map(|p| progress_part(p, index, 2 * viewports.len() + 1));
            if let Some(progress) = &progress {
                progress(0);
            }
            *scene.tessellation.open_progress.borrow_mut() = progress;
        };
        part(&scene, 0);
        let _ = scene.paper_sheet_wires_arc();
        for (index, &viewport) in viewports.iter().enumerate() {
            part(&scene, index + 1);
            let _ = scene.model_wires_for_viewport_arc(viewport, 0.0);
            let frozen = scene.viewport_hidden_handles(viewport);
            let _ = scene.hatch_models_for_viewport(viewport, &frozen, false);
            let _ = scene.wipeout_models_for_viewport(viewport, &frozen);
            let _ = scene.meshes_for_viewport(viewport, &frozen);
        }
        for (index, &viewport) in viewports.iter().enumerate() {
            part(&scene, viewports.len() + 1 + index);
            scene.session.active_viewport = Some(viewport);
            scene.warm_interaction_caches();
        }
        scene.session.active_viewport = None;
        let primary = scene.tessellation.resident_wire_sets.borrow().keys().copied().collect();
        let fill_hatches = std::mem::take(&mut *scene.caches.insert_hatch_cache.borrow_mut())
            .into_iter()
            .map(|(_, space, hatches)| (space, hatches))
            .collect();
        let fill_indexes = std::mem::take(&mut *scene.caches.interaction_handle_index_cache.borrow_mut())
            .into_iter()
            .map(|(_, space, index)| (space, index))
            .collect();
        let sets = scene
            .tessellation
            .resident_wire_sets
            .borrow_mut()
            .drain()
            .filter(|(_, set)| set.layout.is_some())
            .collect();
        let fills = std::mem::take(&mut *scene.caches.frozen_hatch_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_, _, arc))| (key, arc))
            .collect();
        let wipeouts = std::mem::take(&mut *scene.caches.frozen_wipeout_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_, arc))| (key, arc))
            .collect();
        let meshes = std::mem::take(&mut *scene.caches.frozen_mesh_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_, arc))| (key, arc))
            .collect();
        let block_defns = std::mem::take(&mut *scene.caches.block_defn_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_epoch, cache))| (key, cache))
            .collect();
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] sheet-prewarm {:.1}ms viewports={}",
                started.elapsed().as_secs_f64() * 1000.0,
                viewports.len(),
            );
        }
        let face3d = Arc::new(
            scene
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    EntityType::Face3D(face) => Some(face.common.handle.value()),
                    _ => None,
                })
                .collect(),
        );
        let memo = scene.tessellation.resident_tess_guard_parts.get().map(|parts| {
            Box::new(ParkedMemo {
                memo: std::mem::take(&mut *scene.tessellation.resident_tess_memo.borrow_mut()),
                backing: std::mem::take(&mut *scene.tessellation.resident_memo_backing.borrow_mut()),
                backing_gen: None,
                parts,
                atlas: scene.tessellation.resident_tess_atlas.get(),
                complex_lt: scene.tessellation.resident_tess_complex_lt.get(),
                epoch: 0,
                drops: 0,
            })
        });
        let instanced_fills = std::mem::take(&mut *scene.memos.instanced_fills.borrow_mut())
            .into_iter()
            .collect();
        // What a new viewport scale re-walks: ready before it is asked for.
        let scale_reaching_blocks = Some(scene.scale_reaching_blocks());
        PreparedSheet {
            paper_bg: self.paper_bg,
            primary,
            face3d,
            fill_hatches,
            fill_indexes,
            sets,
            fills,
            wipeouts,
            meshes,
            block_defns,
            memo,
            instanced_fills,
            scale_reaching_blocks,
        }
    }
}

impl std::fmt::Debug for PreparedOpenGeometry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedOpenGeometry")
            .field("wires", &self.wires.len())
            .field("interaction_index", &self.interaction_index.is_some())
            .field("tess_memo", &self.tess_memo.len())
            .field("block_defns", &self.block_defns.len())
            .finish()
    }
}

/// Pre-built entity caches returned by [`build_derived_caches`].
/// Produced in the file-load background task so the UI thread only assigns.
#[derive(Debug, Clone)]
pub struct DerivedCaches {
    pub read_stats: Option<document::ReadStats>,
    pub source_sha256: Option<String>,
    pub local_extent_max: f32,
    pub local_center: [f64; 2],
    pub hatches: HashMap<Handle, HatchModel>,
    pub images: HashMap<Handle, ImageModel>,
    pub meshes: HashMap<Handle, MeshLodSet>,
    /// Block-definition solid meshes, block-local frame (instanced per INSERT). (#123)
    pub block_meshes: HashMap<Handle, MeshLodSet>,
    /// Solids the open did not mesh, largest first: built off the UI thread
    /// after the drawing shows ([`build_deferred_mesh`]).
    pub deferred_meshes: Vec<Handle>,
    /// One block solid already started on the loader, if it is still running.
    pub early_block_mesh: Option<EarlyBlockMesh>,
    /// Non-graphical DWG object relationships and Drawing-property rows.
    /// Prepared during file open so entity selection/deselection never scans
    /// the complete object store on the UI thread.
    pub object_data: crate::entities::object_data::ObjectDataCache,
    /// XREF resolution results produced by the loader worker. Keeping these in
    /// the open bundle prevents parsing and merging references on the UI thread.
    pub xrefs: Vec<crate::scene::xref_info::XrefInfo>,
    /// Model wire set and its spatial interaction index, prepared on the loader
    /// thread. Installing these prevents the first visible frame from paying a
    /// whole-drawing tessellation/index build while the progress overlay freezes.
    pub prepared_geometry: Option<PreparedOpenGeometry>,
    /// Background-thread open-phase timings in milliseconds (parse, purge,
    /// derived-cache build). Filled in by `open_path_with_phase`; surfaced in
    /// the open-complete breakdown log so open-time regressions are visible.
    pub timings: OpenTimings,
}

/// Build hatch / image / mesh caches from a document without needing `&mut Scene`.
/// Intended to run on a background thread during file load.
#[cfg(target_arch = "wasm32")]
pub fn build_derived_caches(doc: &Document) -> DerivedCaches {
    build_derived_caches_impl(doc, None, None, false)
}

/// Build open-time caches while reporting monotonic progress in 0..=10000.
///
/// The callback is UI-agnostic and may run from Rayon workers. Callers should
/// keep it cheap, normally just updating atomics.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_derived_caches_with_progress(
    doc: &Document,
    progress: &(dyn Fn(u16) + Sync),
    material_base_dir: Option<&std::path::Path>,
) -> DerivedCaches {
    build_derived_caches_impl(doc, Some(progress), material_base_dir, false)
}

/// [`build_derived_caches_with_progress`] for an open that shows the drawing
/// before its heavy solids are meshed: those are listed in
/// [`DerivedCaches::deferred_meshes`] for [`build_deferred_mesh`] instead.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_derived_caches_deferring_solids(
    doc: &Document,
    progress: &(dyn Fn(u16) + Sync),
    material_base_dir: Option<&std::path::Path>,
) -> DerivedCaches {
    build_derived_caches_impl(doc, Some(progress), material_base_dir, true)
}

// Default bg adaptation target at load: the model background (paper
// bg is only relevant after the user enters a paper layout, and
// `synced_hatch_models` re-runs `render_style` per-frame anyway so
// the per-layout adaptation kicks in later regardless).
const LOAD_BG: [f32; 4] = [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0];

/// The block of model space (same logic as `Scene::model_space_block_handle`).
fn load_model_block(doc: &Document) -> Handle {
    doc.objects
        .values()
        .find_map(|obj| {
            if let document::objects::ObjectType::Layout(l) = obj {
                if l.name == "Model" && !l.block_record.is_null() {
                    Some(l.block_record)
                } else {
                    None
                }
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            doc.block_records
                .get("*Model_Space")
                .map(|br| br.handle)
                .unwrap_or(Handle::NULL)
        })
}

/// The layout blocks: the Layout objects' block_record handles.
/// `BlockRecord::is_layout()` is unreliable here (it flags ordinary blocks).
fn layout_blocks(doc: &Document) -> std::collections::HashSet<Handle> {
    doc.objects
        .values()
        .filter_map(|o| match o {
            document::objects::ObjectType::Layout(l) if !l.block_record.is_null() => {
                Some(l.block_record)
            }
            _ => None,
        })
        .collect()
}

/// The objects of an opened drawing that need a model of their own, by kind,
/// and the centres its world offset is chosen from.
struct LoadScan {
    hatches: Vec<Handle>,
    images: Vec<Handle>,
    meshes: Vec<Handle>,
    centers: Vec<[f64; 3]>,
}

#[derive(Clone, Copy)]
enum CacheKind {
    None,
    Hatch,
    Image,
    Mesh,
}

/// Sorts the objects of an opened drawing by the model they need and measures
/// the centres its world offset is chosen from.
///
/// Header `$EXTMIN`/`$EXTMAX` is the fast path, but it's untrustworthy:
/// the sentinel (1e20 / -1e20) when the writer never computed extents,
/// stale values when a drawing was edited and extents weren't refreshed,
/// and top-level extents that span only an Insert's bounding box rather
/// than the actual MSPACE geometry. Any of those
/// leave the precision-preserving offset wrong, so direct MSPACE
/// entities render at huge magnitudes and f32 wires lose precision.
///
/// Cross-check the header against a per-entity AABB scan of MSPACE
/// (same `bounding_box()` API and same SANE_EXTENT/zero-placeholder
/// filters that `cache::block_cache::build_defn` already uses for block defns)
/// and prefer the entity-scan when the header center drifts more than
/// 10× its own half-span away from the entity centroid.
fn scan_entities(
    doc: &Document,
    model_block: Handle,
    progress: Option<&(dyn Fn(u16) + Sync)>,
) -> LoadScan {
    use crate::par::prelude::*;

    // Single pass over entities does triple duty: classify cache-kind handle
    // lists (hatch / image / mesh) AND accumulate per-entity centroids for the
    // world_offset median. Folding the offset scan in here collapses what were
    // two O(N) `entities()` walks (offset scan + handle collection) into one.
    // Heavy tessellation runs in parallel below, reading entities via
    // `doc.get_entity(h)` (O(1) HashMap lookup); no clones in this pass.
    let prep = offset_prep(doc, model_block);
    let mut hatches: Vec<Handle> = Vec::new();
    let mut images: Vec<Handle> = Vec::new();
    let mut meshes: Vec<Handle> = Vec::new();
    let mut centers: Vec<[f64; 3]> = Vec::new();

    // The per-entity `bounding_box()` behind the centroid is the expensive
    // part, so the scan itself runs in parallel; the order-preserving collect
    // keeps the handle lists and centroids in document order, and the cheap
    // gather below stays serial.
    let entity_refs: Vec<&EntityType> = doc.entities().collect();
    let entity_total = entity_refs.len().max(1);
    let scanned_count = std::sync::atomic::AtomicUsize::new(0);
    let scanned: Vec<(CacheKind, Option<[f64; 3]>)> = entity_refs
        .par_iter()
        .map(|&e| {
            let kind = match e {
                EntityType::Hatch(_) | EntityType::Solid(_) => CacheKind::Hatch,
                EntityType::RasterImage(_) | EntityType::Ole2Frame(_) | EntityType::Underlay(_) => {
                    CacheKind::Image
                }
                EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
                | EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_) => CacheKind::Mesh,
                _ => CacheKind::None,
            };
            let centroid = offset_centroid(e, model_block, &prep);
            let done = scanned_count.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 0x1fff == 0 {
                if let Some(progress) = progress {
                    progress(((done as u64 * 4000) / entity_total as u64) as u16);
                }
            }
            (kind, centroid)
        })
        .collect();
    for (e, (kind, centroid)) in entity_refs.iter().zip(scanned) {
        let h = e.common().handle;
        match kind {
            CacheKind::Hatch => hatches.push(h),
            CacheKind::Image => images.push(h),
            CacheKind::Mesh => meshes.push(h),
            CacheKind::None => {}
        }
        if let Some(c) = centroid {
            centers.push(c);
        }
    }
    drop(entity_refs);
    if let Some(progress) = progress {
        progress(4000);
    }
    LoadScan { hatches, images, meshes, centers }
}

fn load_hatch(doc: &Document, source: &EntityType) -> Option<HatchModel> {
    let contextual = annotative::entity_for_annotation_context(
        doc,
        source,
        annotative::scale_handle_by_name(doc, &doc.header.current_annotation_scale),
    );
    let e = contextual.as_ref();
    let (raw, ..) = view::render::render_style_for(doc, e);
    let color = view::render::adapt_to_bg(raw, LOAD_BG);
    match e {
        EntityType::Hatch(dxf) => Scene::hatch_model_from_dxf(dxf, color),
        EntityType::Solid(solid) => Some(Scene::solid_hatch_model(solid, color)),
        _ => None,
    }
}

fn load_image(doc: &Document, source: &EntityType, model_block: Handle) -> Option<ImageModel> {
    match source {
        EntityType::RasterImage(img) => ImageModel::from_raster_image(img),
        EntityType::Ole2Frame(ole) => ImageModel::from_ole2frame(ole),
        EntityType::Underlay(u) => match doc.objects.get(&u.definition_handle) {
            Some(document::objects::ObjectType::UnderlayDefinition(def)) => {
                // Paper-space underlays adjust to the white sheet.
                let owner = u.common.owner_handle;
                let background = if owner.is_null() || owner == model_block {
                    LOAD_BG
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                };
                ImageModel::from_underlay(u, def, background, None)
            }
            _ => None,
        },
        _ => None,
    }
}

/// How the solids of an opened drawing are meshed.
struct LoadMeshes<'a> {
    doc: &'a Document,
    material_base_dir: Option<&'a std::path::Path>,
    settings: MeshBuildSettings,
    reduced: std::collections::HashMap<Handle, f64>,
    layout_blocks: std::collections::HashSet<Handle>,
}

impl LoadMeshes<'_> {
    /// Starts meshing the first of the `deferred` solids that sits in a block.
    fn start_early(&self, deferred: &[Handle]) -> Option<EarlyBlockMesh> {
        let job = deferred.iter().find_map(|&handle| {
            let entity = self.doc.get_entity(handle)?;
            let owner = entity.common().owner_handle;
            if owner.is_null() || self.layout_blocks.contains(&owner) {
                return None;
            }
            let key = crate::entities::solid3d::acis_data_key(deferrable_acis(entity)?);
            let (raw, ..) = view::render::render_style_for(self.doc, entity);
            Some(DeferredMeshJob {
                handle,
                entity: entity.clone(),
                color: view::render::adapt_to_bg(raw, LOAD_BG),
                key,
                placed: self.reduced.get(&owner).copied().unwrap_or(1.0),
                early: None,
            })
        });
        job.and_then(|job| EarlyBlockMesh::start(job, self.settings))
    }

    /// The mesh of the solid `handle`, made from `ready` when its shape was
    /// meshed already, and whether the solid sits in a layout.
    fn mesh(&self, handle: Handle, ready: Option<MeshLodSet>) -> Option<(Handle, MeshLodSet, bool)> {
        let (doc, settings) = (self.doc, self.settings);
        let e = doc.get_entity(handle)?;
        let (raw, ..) = view::render::render_style_for(doc, e);
        let color = view::render::adapt_to_bg(raw, LOAD_BG);
        let material = crate::scene::model::material_model::resolve_material_with_base(
            doc,
            e,
            color,
            None,
            self.material_base_dir,
        );
        let top_level = self.layout_blocks.contains(&e.common().owner_handle);
        let mesh = ready.or_else(|| {
            crate::scene::convert::solid3d_tess::tessellate_volume(
                e,
                color,
                settings.facet_res,
                crate::entities::solid3d::placed_deflection(
                    settings.chordal_deflection,
                    &self.reduced,
                    e.common().owner_handle,
                ),
                settings.isolines,
                settings.edge_smooth,
            )
        });
        mesh.map(|mut mesh| {
            // The mesh's box is the solid's extents: kept, the extents and the
            // entity index need no B-rep read of their own.
            if let Some(acis) = deferrable_acis(e) {
                let ([x0, y0, x1, y1], [z0, z1]) = (mesh.world_aabb, mesh.z_aabb);
                crate::entities::bounds::remember_acis_box(
                    acis,
                    [x0 as f64, y0 as f64, z0 as f64],
                    [x1 as f64, y1 as f64, z1 as f64],
                );
            }
            material.apply_to_with_face_overrides(&mut mesh, doc, self.material_base_dir);
            crate::scene::model::visual_style_model::apply_mesh_visual_style(&mut mesh, doc, e);
            let mesh = if top_level {
                offset_mesh_lod_set(mesh)
            } else {
                mesh
            };
            (handle, mesh, top_level)
        })
    }
}

pub fn build_derived_caches_impl(
    doc: &Document,
    progress: Option<&(dyn Fn(u16) + Sync)>,
    material_base_dir: Option<&std::path::Path>,
    defer_heavy_solids: bool,
) -> DerivedCaches {
    use crate::par::prelude::*;

    // A new drawing must not inherit the previous one's resolved images — drop
    // the memoised set so each reference re-reads / re-fetches once here (and
    // stays cached across this document's later cache rebuilds).
    crate::scene::model::image_model::clear_image_cache();
    let object_data = crate::entities::object_data::build_cache(doc);
    let model_block = load_model_block(doc);
    let LoadScan { hatches: hatch_handles, images: image_handles, meshes: mesh_handles, centers } =
        scan_entities(doc, model_block, progress);
    let (local_center, local_extent_max) = cluster_extent_from_centers(centers, &doc.header);
    let (mesh_handles, mut deferred_meshes) = split_open_meshes(doc, mesh_handles, defer_heavy_solids);
    for &handle in &deferred_meshes {
        if let Some(acis) = doc.get_entity(handle).and_then(deferrable_acis) {
            crate::entities::bounds::defer_acis_box(acis);
        }
    }

    // FACETRES biases one shared chordal tolerance for all solids.
    // Top-level (layout-owned) solids are offset into the render frame; block
    // definition solids keep block-local coords for per-INSERT instancing. (#123)
    let facet_res = doc.header.facet_resolution;
    let settings = MeshBuildSettings {
        facet_res,
        chordal_deflection: crate::entities::solid3d::display_deflection(&doc.header, facet_res),
        isolines: crate::entities::solid3d::clamp_header_isolines(doc.header.isolines),
        // The open builds at the default angle; the scene that takes
        // these meshes rebuilds them at another (`Scene::set_edge_smooth`).
        edge_smooth: crate::entities::mesh::DEFAULT_EDGE_SMOOTH,
    };
    let build = LoadMeshes {
        doc,
        material_base_dir,
        settings,
        // A solid in a block placed smaller than drawn is meshed that much coarser.
        reduced: crate::entities::solid3d::reduced_blocks(doc),
        layout_blocks: layout_blocks(doc),
    };
    // Leave the inline byte budget alone. Only a block solid can force a
    // large reference to expand again for its snap points. Start at most
    // one per open and let the normal queue handle all of the others.
    let mut early_block_mesh = if cfg!(target_arch = "wasm32") {
        None
    } else {
        build.start_early(&deferred_meshes)
    };

    let detail_total = hatch_handles
        .len()
        .saturating_add(image_handles.len())
        .saturating_add(mesh_handles.len())
        .max(1);
    let detail_done = std::sync::atomic::AtomicUsize::new(0);
    let detail_step = || {
        let done = detail_done.fetch_add(1, Ordering::Relaxed) + 1;
        if done & 0xff == 0 || done == detail_total {
            if let Some(progress) = progress {
                let value = 4000u64 + done as u64 * 6000 / detail_total as u64;
                progress(value.min(10000) as u16);
            }
        }
    };

    // hatches
    let hatches: HashMap<Handle, HatchModel> = hatch_handles
        .par_iter()
        .filter_map(|&handle| {
            let source = doc.get_entity(handle)?;
            let result = load_hatch(doc, source).map(|m| (handle, m));
            detail_step();
            result
        })
        .collect();

    // images
    let images: HashMap<Handle, ImageModel> = image_handles
        .par_iter()
        .filter_map(|&handle| {
            let source = doc.get_entity(handle)?;
            let result = load_image(doc, source, model_block).map(|m| (handle, m));
            detail_step();
            result
        })
        .collect();

    // Largest first, one solid per task: the slowest bodies start at once.
    let mut built: Vec<(Handle, MeshLodSet, bool)> = mesh_handles
        .par_iter()
        .with_max_len(1)
        .filter_map(|&handle| {
            let result = build.mesh(handle, None);
            detail_step();
            result
        })
        .collect();
    // Incorporate a ready result before constructing the first block cache.
    // The document has stayed immutable since this job was created.
    if let Some(ready) = early_block_mesh.as_ref().and_then(EarlyBlockMesh::ready) {
        early_block_mesh = None;
        if let Some(mesh) = ready.mesh.and_then(|m| build.mesh(ready.handle, Some(m))) {
            deferred_meshes.retain(|&h| h != ready.handle);
            built.push(mesh);
            crate::perf_record!("[perf] open-block-mesh ready before first wire build");
        }
    }
    let mut meshes: HashMap<Handle, MeshLodSet> = HashMap::default();
    let mut block_meshes: HashMap<Handle, MeshLodSet> = HashMap::default();
    for (handle, mut m, top_level) in built {
        if top_level {
            meshes.insert(handle, m);
        } else {
            m.prepare_instance_source(handle);
            block_meshes.insert(handle, m);
        }
    }

    if let Some(progress) = progress {
        progress(10000);
    }

    DerivedCaches {
        read_stats: None,
        source_sha256: None,
        local_extent_max,
        local_center,
        hatches,
        images,
        meshes,
        block_meshes,
        deferred_meshes,
        early_block_mesh,
        object_data,
        xrefs: Vec::new(),
        prepared_geometry: None,
        timings: OpenTimings::default(),
    }
}

/// Prepare the expensive first Model wire set and spatial interaction index on
/// the loader thread. The temporary `Scene` never crosses threads (it contains
/// `Rc`/`RefCell` state); only its Send-safe document and immutable prepared
/// geometry are returned.
#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_open_geometry(
    doc: Document,
    caches: &mut DerivedCaches,
    model_bg: [f32; 4],
) -> (Document, PreparedOpenGeometry) {
    prepare_open_geometry_with_sheet(doc, caches, model_bg, None, None)
}

/// Also prepares the saved paper layout when the drawing opens on one.
#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_open_geometry_with_sheet(
    doc: Document,
    caches: &mut DerivedCaches,
    model_bg: [f32; 4],
    paper_bg: Option<[f32; 4]>,
    progress: Option<OpenGeometryProgress>,
) -> (Document, PreparedOpenGeometry) {
    let mut scene = Scene::new();
    scene.session.document = doc;
    // The UI repairs the catalog linetypes of an opened drawing; repaired
    // here first, everything built below (the model, the sheets) is built
    // from the drawing the UI keeps, and the UI's pass finds nothing to do.
    // Built before it, a sheet's sets keyed on complex linetypes the drawing
    // did not have yet and were never found.
    crate::catalog::linetypes::repair_document(&mut scene.session.document);
    // Resolve style fonts on the loader so Properties need not read them on
    // its first refresh. Use this scene for the dependency index below.
    for style in scene.session.document.text_styles.iter() {
        let _ = crate::entities::text_support::resolve_text_style(&style.name, &scene.session.document);
    }
    // Solid meshes give solid wires their corner snaps; lent to the scene
    // for the build and handed back below.
    scene.models.meshes = std::mem::take(&mut caches.meshes);
    scene.models.block_meshes = std::mem::take(&mut caches.block_meshes);
    scene.models.pending_meshes = caches.deferred_meshes.iter().copied().collect();
    scene.display_settings.local_extent_max = caches.local_extent_max;
    scene.display_settings.local_center = caches.local_center;
    scene.view_state.bg_color = model_bg;
    scene.sync_annotation_scale_from_header();
    scene.session.current_layout = "Model".to_string();
    let camera = scene.view_state.camera.borrow().clone();
    let perf = crate::perf::enabled();
    let t_wires = perf.then(iced::time::Instant::now);
    let saved_model = crate::entities::drawing_vars::saved_active_layout(&scene.session.document)
        .map_or(scene.session.document.header.show_model_space, |name| {
            name.eq_ignore_ascii_case("Model")
        });
    // Prepare only the layout used on the first frame. Other layouts build
    // on demand and do not keep a second document alive after opening.
    let sheet_ready = paper_bg
        .filter(|_| !saved_model && !Scene::low_memory_viewing())
        .and_then(|paper_bg| {
            let names = scene.layout_names();
            let sheet = crate::entities::drawing_vars::saved_active_layout(&scene.session.document)
                .and_then(|name| names.iter().skip(1).find(|known| known.eq_ignore_ascii_case(&name)))
                .or_else(|| names.get(1))?
                .clone();
            let job = SheetPrewarmJob {
                document: scene.session.document.clone(),
                hatches: caches.hatches.clone(),
                meshes: scene.models.meshes.clone(),
                block_meshes: scene.models.block_meshes.clone(),
                pending_meshes: scene.models.pending_meshes.clone(),
                local_extent_max: caches.local_extent_max,
                local_center: caches.local_center,
                model_bg,
                paper_bg,
                sheet,
                progress: progress.clone(),
            };
            Some(Box::new(job.run()))
        });
    let model_ready = saved_model && !Scene::low_memory_viewing();
    let wires = if model_ready {
        *scene.tessellation.open_progress.borrow_mut() = progress.clone();
        scene.model_tile_wires_arc(0, &camera, 1.0, 1.0)
    } else {
        WireSet::default()
    };
    // A sheet has reported to the end by now; the model has its indexes left.
    let progress = progress.filter(|_| model_ready);
    if let Some(progress) = &progress {
        progress(700);
    }
    let wires_ms = crate::perf::elapsed_ms(t_wires);
    // The temporary scene is discarded after this function. Keep its spatial
    // entity index so opening a large drawing does not rebuild the same O(N)
    // index synchronously on the UI thread during the 99.5% finalization step.
    let t_entity_index = perf.then(iced::time::Instant::now);
    let _ = scene.entity_index();
    let entity_index =
        std::mem::take(&mut *scene.caches.entity_index_cache.borrow_mut()).map(|(_, index)| index);
    let entity_index_ms = crate::perf::elapsed_ms(t_entity_index);
    if let Some(progress) = &progress {
        progress(800);
    }
    // Build detailed picking indexes only for sources the user interacts with.
    if perf {
        crate::perf_record!(
            "[perf] open-finalize wires={:.1}ms entity_index={:.1}ms wire_models={}",
            wires_ms,
            entity_index_ms,
            wires.len(),
        );
    }
    // Taken, not cloned: the scene is discarded on the next line.
    let tess_memo = std::mem::take(&mut *scene.tessellation.resident_tess_memo.borrow_mut());
    let tess_memo_backing = std::mem::take(&mut *scene.tessellation.resident_memo_backing.borrow_mut());
    let tess_guard = scene.tessellation.resident_tess_guard.get();
    let tess_guard_parts = scene.tessellation.resident_tess_guard_parts.get();
    let tess_atlas = scene.tessellation.resident_tess_atlas.get();
    let tess_complex_lt = scene.tessellation.resident_tess_complex_lt.get();
    let draw_depths = scene.caches.draw_depth_cache.borrow_mut().take();
    // The layout the loader already built for exactly these wires. Taken by
    // identity so it cannot be paired with a different assembly.
    let resident_layout = scene
        .tessellation.resident_wire_sets
        .borrow_mut()
        .drain()
        .find_map(|(_, set)| {
            Arc::ptr_eq(&set.wires, &wires.wires)
                .then_some(set.layout)
                .flatten()
        });
    let block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)> =
        std::mem::take(&mut *scene.caches.block_defn_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_epoch, cache))| (key, cache))
            .collect();
    // Reuse the index if first-view preparation already built it.
    let dependency_index = scene
        .caches.dependency_index_cache
        .get_mut()
        .take()
        .unwrap_or_else(|| Arc::new(scene.rebuild_dependency_index()));
    let doc = std::mem::replace(&mut scene.session.document, Document::new());
    caches.meshes = std::mem::take(&mut scene.models.meshes);
    caches.block_meshes = std::mem::take(&mut scene.models.block_meshes);
    (
        doc,
        PreparedOpenGeometry {
            dependency_index: Some(dependency_index),
            wires,
            interaction_index: None,
            entity_index,
            tess_memo,
            tess_memo_backing,
            tess_guard,
            tess_guard_parts,
            tess_atlas,
            block_defns,
            draw_depths,
            resident_layout,
            handle_index: None,
            insert_hatches: None,
            tess_complex_lt,
            sheet_ready,
        },
    )
}

impl Scene {
    /// Install loader-thread geometry into this scene's Model resident cache.
    ///
    /// The target scene has a different epoch from the temporary loader scene,
    /// so only immutable geometry is transferred and re-stamped here. The
    /// optional interaction index is cached against the exact same `Arc`.
    /// Adopt what the loader built from the drawing as it was at
    /// `epoch` / `block_epoch` (when the open finished). Edits made since
    /// are patched in from the journal like any stale set; past what the
    /// journal holds, or under another sheet colour, nothing is kept. What
    /// this scene already built for itself meanwhile is left alone.
    pub fn install_prepared_sheet(&self, mut prepared: PreparedSheet, epoch: u64, block_epoch: u64) {
        if prepared.paper_bg != self.view_state.paper_bg_color
            || !self.parametrics.hidden_dynamic_dimensions.is_empty()
            || epoch < self.tessellation.geometry_journal_floor.get()
            || (epoch != self.epochs.geometry_epoch && self.replay_since(epoch).is_none())
        {
            if crate::perf::enabled() {
                crate::perf_record!("[perf] sheet-prewarm dropped epoch={epoch} now={}", self.epochs.geometry_epoch);
            }
            return;
        }
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] sheet-prewarm installed sets={} epoch={epoch} now={}",
                prepared.sets.len(),
                self.epochs.geometry_epoch
            );
        }
        let mut prewarm = Vec::new();
        {
            let model = self.model_space_block_handle();
            // The GPU copy of a viewport's model can be built ahead only for
            // exactly the wires it will draw: model content nothing filters,
            // in a drawing whose 3D faces are not split off them, unchanged
            // since the copy it was drawn from.
            let ahead = epoch == self.epochs.geometry_epoch;
            let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
            for (key, mut set) in prepared.sets {
                if let std::collections::hash_map::Entry::Vacant(slot) = sets.entry(key) {
                    set.epoch = epoch;
                    set.gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
                    // Unused so far: what memory pressure lets go first, before
                    // anything this scene drew.
                    set.used = std::cell::Cell::new(0);
                    if ahead && set.block == model && set.unfiltered && prepared.primary.contains(&key) {
                        prewarm.push((set.gen, Arc::clone(&set.wires)));
                    }
                    slot.insert(set);
                }
            }
            if let Some(reached) = prepared.scale_reaching_blocks.take() {
                let mut memo = self.memos.scale_reaching_blocks.borrow_mut();
                if memo.is_none() && block_epoch == self.epochs.block_epoch {
                    *memo = Some((block_epoch, reached));
                }
            }
            // A new viewport scale derives its fills from these walks.
            {
                let mut walks = self.memos.instanced_fills.borrow_mut();
                for (inputs, mut walk) in std::mem::take(&mut prepared.instanced_fills) {
                    walk.epoch = epoch;
                    walks.entry(inputs).or_insert(walk);
                }
            }
            // The worker's memo reads its runs from one of these sets: park it
            // for the first paper-background build (a new viewport scale).
            if let Some(mut memo) = prepared.memo {
                memo.epoch = epoch;
                memo.drops = self.tessellation.resident_memo_drops.get();
                memo.backing_gen = backing_gen(&sets, &memo.backing);
                *self.tessellation.parked_resident_memo.borrow_mut() = Some(memo);
            }
            // Within the memory budget as any other set; these go first.
            let shown = if self.session.current_layout == "Model" {
                0
            } else {
                self.paper_viewport_handles().2.len()
            };
            let before: Vec<u64> = sets.keys().copied().collect();
            self.prune_resident_wire_sets(&mut sets, shown);
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] sheet-prewarm kept={:x?} dropped={:x?}",
                    sets.keys().collect::<Vec<_>>(),
                    before.iter().filter(|key| !sets.contains_key(key)).collect::<Vec<_>>()
                );
            }
        }
        if !prewarm.is_empty() {
            let depths = self.draw_depth_map();
            let depth_generation = self.draw_depth_side_generation(false);
            for (gen, wires) in prewarm {
                pipeline::request_arena_prewarm(pipeline::ArenaPrewarmRequest {
                    // The `wire_content_id` of a viewport showing it: the
                    // set's own id. A slot takes a pooled arena by id alone,
                    // so one filed under any other id was taken by whatever
                    // content came to have it, another sheet's model at
                    // another viewport scale.
                    content_id: gen,
                    depth_generation,
                    wires,
                    depths: Arc::clone(&depths),
                    face3d: Arc::clone(&prepared.face3d),
                });
            }
        }
        let mut fills = self.caches.frozen_hatch_cache.borrow_mut();
        for (key, arc) in prepared.fills {
            fills.entry(key).or_insert((epoch, 0, arc));
        }
        drop(fills);
        let mut wipeouts = self.caches.frozen_wipeout_cache.borrow_mut();
        for (key, arc) in prepared.wipeouts {
            wipeouts.entry(key).or_insert((epoch, arc));
        }
        drop(wipeouts);
        // Kept only while nothing changed at all: this cache has no journal
        // replay, it is current or rebuilt.
        if epoch == self.epochs.geometry_epoch {
            let mut meshes = self.caches.frozen_mesh_cache.borrow_mut();
            for (key, arc) in prepared.meshes {
                meshes.entry(key).or_insert((epoch, arc));
            }
        }
        let mut defns = self.caches.block_defn_cache.borrow_mut();
        for (key, cache) in prepared.block_defns {
            defns.entry(key).or_insert((block_epoch, cache));
        }
        drop(defns);
        // What this scene built for a space itself stays: these only fill
        // free places, as the oldest.
        offer_by_space(&mut self.caches.insert_hatch_cache.borrow_mut(), epoch, prepared.fill_hatches);
        offer_by_space(
            &mut self.caches.interaction_handle_index_cache.borrow_mut(),
            epoch,
            prepared.fill_indexes,
        );
    }

    fn install_prepared_block_defns(&self, block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)>) {
        if block_defns.is_empty() {
            return;
        }
        let epoch = self.epochs.block_epoch;
        let mut cache = self.caches.block_defn_cache.borrow_mut();
        for (key, defns) in block_defns {
            cache.insert(key, (epoch, defns));
        }
    }

    pub fn install_prepared_open_geometry(&self, prepared: PreparedOpenGeometry) {
        *self.caches.dependency_index_cache.borrow_mut() = prepared.dependency_index;
        if let Some(index) = prepared.entity_index {
            *self.caches.entity_index_cache.borrow_mut() = Some((self.epochs.geometry_epoch, index));
        }
        // The loader tessellated before the constraints were read, so its
        // wires still hold the dynamic dimensions that must stay hidden.
        if !self.parametrics.hidden_dynamic_dimensions.is_empty() {
            return;
        }
        // Nor had it the resolved review notes, which draw faded or hidden.
        if !self.session.visibility.resolved_notes.is_empty() {
            return;
        }
        if prepared.wires.is_empty() && prepared.resident_layout.is_none() {
            // Nothing for Model; the sheet's block definitions, memo and
            // draw order still describe the drawing as it is.
            self.install_prepared_block_defns(prepared.block_defns);
            if let Some(mut depths) = prepared.draw_depths {
                depths.epoch = self.epochs.geometry_epoch;
                *self.caches.draw_depth_cache.borrow_mut() = Some(depths);
            }
            if !prepared.tess_memo.is_empty() {
                self.note_resident_memo_drop();
                *self.tessellation.resident_tess_memo.borrow_mut() = prepared.tess_memo;
                *self.tessellation.resident_memo_backing.borrow_mut() = prepared.tess_memo_backing;
                self.tessellation.resident_tess_guard.set(prepared.tess_guard);
                self.tessellation.resident_tess_guard_parts.set(prepared.tess_guard_parts);
                self.tessellation.resident_tess_atlas.set(prepared.tess_atlas);
                self.tessellation.resident_tess_complex_lt.set(prepared.tess_complex_lt);
            }
            return;
        }
        let block = self.model_space_block_handle();
        let scale = crate::scene::annotative::scale_handle_by_name(
            &self.session.document,
            &self.session.document.header.current_annotation_scale,
        );
        // The loader built the Model view's set, against the model background.
        let spec = self.view_spec(block, None, scale, None, None).with_bg(self.view_state.bg_color);
        let key = self.resident_wire_key(&spec);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        self.tessellation.resident_wire_sets.borrow_mut().insert(
            key,
            ResidentWireSet {
                estimated_bytes: Self::resident_wire_bytes(&prepared.wires.wires),
                epoch: self.epochs.geometry_epoch,
                gen,
                used: std::cell::Cell::new(resident_touch()),
                wires: Arc::clone(&prepared.wires.wires),
                points: prepared.wires.points,
                layout: prepared.resident_layout,
                block,
                unfiltered: true,
                family: self.resident_wire_family(&spec),
                annotation: self.annotation_context(&spec),
            },
        );
        // Adopt the loader thread's tessellation memo so the first edit patches
        // the entities it touched instead of rebuilding every one of them.
        if !prepared.tess_memo.is_empty() {
            self.note_resident_memo_drop();
            *self.tessellation.resident_tess_memo.borrow_mut() = prepared.tess_memo;
            *self.tessellation.resident_memo_backing.borrow_mut() = prepared.tess_memo_backing;
            self.tessellation.resident_tess_guard.set(prepared.tess_guard);
            self.tessellation.resident_tess_guard_parts.set(prepared.tess_guard_parts);
            self.tessellation.resident_tess_atlas.set(prepared.tess_atlas);
            // Model space, outside any viewport, when it was built last.
            self.tessellation.resident_tess_complex_lt.set(prepared.tess_complex_lt);
        }
        // Reuse the loader's draw-order map with this scene's epoch.
        if let Some(mut depths) = prepared.draw_depths {
            depths.epoch = self.epochs.geometry_epoch;
            *self.caches.draw_depth_cache.borrow_mut() = Some(depths);
        }
        // Same for the block definitions, stamped with this scene's block
        // epoch: the document has not been touched between the loader
        // finishing and this call, so they describe it exactly.
        self.install_prepared_block_defns(prepared.block_defns);
        if let Some(index) = prepared.interaction_index {
            self.cache_interaction_index(self.epochs.geometry_epoch, prepared.wires.wires, index);
        }
        if let Some((space_key, index)) = prepared.handle_index {
            keep_by_space(
                &mut self.caches.interaction_handle_index_cache.borrow_mut(),
                (self.epochs.geometry_epoch, space_key, index),
            );
        }
        if let Some((space_key, hatches)) = prepared.insert_hatches {
            keep_by_space(
                &mut self.caches.insert_hatch_cache.borrow_mut(),
                (self.epochs.geometry_epoch, space_key, hatches),
            );
        }
    }
}
