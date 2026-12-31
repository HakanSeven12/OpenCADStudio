//! Solids meshed after the drawing is shown.

use super::*;

/// A solid's ACIS data, for the solids the open may leave to a background job.
pub(super) fn deferrable_acis(e: &EntityType) -> Option<&document::entities::AcisData> {
    match e {
        EntityType::Solid3D(solid) => Some(&solid.acis_data),
        EntityType::Body(body) => Some(&body.acis_data),
        EntityType::Surface(surface) => Some(&surface.acis_data),
        _ => None,
    }
}

fn acis_bytes(acis: &document::entities::AcisData) -> usize {
    acis.sat_data.len() + acis.sab_data.len()
}

/// A solid of more ACIS data than this is meshed after the drawing shows.
const OPEN_INLINE_SOLID_BYTES: usize = 64 * 1024;

/// The open meshes small solids itself up to this much ACIS data in all; the
/// rest follow off the UI thread. A drawing of a few small solids opens whole.
const OPEN_INLINE_SOLID_BUDGET: usize = 2 * 1024 * 1024;

/// What an open that leaves its heavy solids for later goes through before the
/// drawing shows: the ACIS data it meshes, in bytes, and the objects it draws.
/// A sheet draws them for itself and twice for each of its viewports.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_work(doc: &Document) -> (usize, usize) {
    let sheet = crate::entities::drawing_vars::saved_active_layout(doc).and_then(|name| {
        doc.objects.values().find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name.eq_ignore_ascii_case(&name) => {
                Some(layout.block_record)
            }
            _ => None,
        })
    });
    let (mut bytes, mut objects, mut viewports) = (0, 0, 0);
    for entity in doc.entities() {
        objects += 1;
        bytes += deferrable_acis(entity).map(acis_bytes).filter(|&bytes| bytes <= OPEN_INLINE_SOLID_BYTES).unwrap_or(0);
        // The sheet's own viewport is one of them.
        viewports += usize::from(
            matches!(entity, EntityType::Viewport(_)) && Some(entity.common().owner_handle) == sheet,
        );
    }
    (bytes.min(OPEN_INLINE_SOLID_BUDGET), objects * (2 * viewports).saturating_sub(1).max(1))
}

/// Split the solids to mesh into those the open builds and those left to a
/// background job: the smallest are kept while they fit the budget. Both lists
/// come back largest first, so the slowest bodies start first and do not end a
/// parallel build alone.
pub(super) fn split_open_meshes(doc: &Document, handles: Vec<Handle>, defer: bool) -> (Vec<Handle>, Vec<Handle>) {
    let sized: Vec<(Handle, Option<usize>)> = handles
        .into_iter()
        .map(|handle| {
            let acis = doc.get_entity(handle).and_then(deferrable_acis);
            (handle, acis.map(acis_bytes))
        })
        .collect();
    if !defer {
        return split_by_size(sized, usize::MAX, usize::MAX);
    }
    split_by_size(sized, OPEN_INLINE_SOLID_BYTES, OPEN_INLINE_SOLID_BUDGET)
}

/// [`split_open_meshes`] on the sizes: `None` is no ACIS solid, always built
/// at once; the smallest solids are kept while each is at most `each` bytes
/// and they total at most `budget`.
pub(super) fn split_by_size(
    mut sized: Vec<(Handle, Option<usize>)>,
    each: usize,
    budget: usize,
) -> (Vec<Handle>, Vec<Handle>) {
    sized.sort_by_key(|&(_, bytes)| bytes.unwrap_or(0));
    let (mut inline, mut deferred) = (Vec::new(), Vec::new());
    let mut spent = 0usize;
    for (handle, bytes) in sized {
        match bytes {
            None => inline.push(handle),
            Some(bytes) if bytes <= each && spent.saturating_add(bytes) <= budget => {
                spent += bytes;
                inline.push(handle);
            }
            Some(_) => deferred.push(handle),
        }
    }
    inline.reverse();
    deferred.reverse();
    (inline, deferred)
}

/// One solid the open left to a background job, read off the scene so the job
/// needs no document.
pub struct DeferredMeshJob {
    pub handle: Handle,
    pub entity: EntityType,
    pub color: [f32; 4],
    pub key: u64,
    /// The scale its block is placed at where that is smaller than drawn,
    /// else one ([`crate::entities::solid3d::reduced_blocks`]).
    pub placed: f64,
    pub(super) early: Option<EarlyBlockMesh>,
}

/// A solid in a block also contributes snaps to its references' wires. Give
/// one such solid a head start while the loader prepares the other geometry.
/// The first view never waits for it. If it is late, the usual background
/// job takes over the same work, including its stale-result checks.
#[derive(Debug, Clone)]
pub struct EarlyBlockMesh {
    pub(super) handle: Handle,
    pub(super) color: [f32; 4],
    pub(super) receiver: Arc<std::sync::Mutex<std::sync::mpsc::Receiver<DeferredMesh>>>,
}

impl EarlyBlockMesh {
    pub(super) fn start(job: DeferredMeshJob, settings: MeshBuildSettings) -> Option<Self> {
        let handle = job.handle;
        let color = job.color;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("open-block-mesh".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let _ = sender.send(build_deferred_mesh(&job, settings));
            })
            .ok()?;
        Some(Self {
            handle,
            color,
            receiver: Arc::new(std::sync::Mutex::new(receiver)),
        })
    }

    pub(super) fn ready(&self) -> Option<DeferredMesh> {
        self.receiver.try_lock().ok()?.try_recv().ok()
    }
}

/// The display settings a solid's mesh is built at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshBuildSettings {
    pub facet_res: f64,
    pub chordal_deflection: Option<f64>,
    pub isolines: usize,
    pub edge_smooth: f32,
}

/// A deferred solid's mesh, as the background job built it.
pub struct DeferredMesh {
    pub handle: Handle,
    pub key: u64,
    pub settings: MeshBuildSettings,
    /// The job's [`DeferredMeshJob::placed`].
    pub placed: f64,
    pub mesh: Option<MeshLodSet>,
}

/// Build one deferred solid's mesh, off the UI thread. Only the kernel's
/// tessellation runs here; materials and the render frame are applied when the
/// scene installs it ([`Scene::install_deferred_meshes`]).
pub fn build_deferred_mesh(job: &DeferredMeshJob, settings: MeshBuildSettings) -> DeferredMesh {
    if let Some(early) = &job.early {
        if let Some(built) = early.receiver.lock().ok().and_then(|rx| rx.recv().ok()) {
            if built.handle == job.handle
                && built.key == job.key
                && built.settings == settings
                && built.placed == job.placed
                && early.color == job.color
            {
                return built;
            }
        }
    }
    let mesh = crate::scene::convert::solid3d_tess::tessellate_volume(
        &job.entity,
        job.color,
        settings.facet_res,
        settings.chordal_deflection.map(|chord| chord / job.placed),
        settings.isolines,
        settings.edge_smooth,
    );
    DeferredMesh {
        handle: job.handle,
        key: job.key,
        settings,
        placed: job.placed,
        mesh,
    }
}

impl Scene {
    /// The settings solids are meshed at now.
    pub fn mesh_build_settings(&self) -> MeshBuildSettings {
        let header = &self.session.document.header;
        let facet_res = header.facet_resolution;
        MeshBuildSettings {
            facet_res,
            chordal_deflection: crate::entities::solid3d::display_deflection(header, facet_res),
            isolines: crate::entities::solid3d::clamp_header_isolines(header.isolines),
            edge_smooth: self.display_settings.edge_smooth,
        }
    }

    /// Whether solids are still being meshed off the UI thread.
    pub fn has_pending_meshes(&self) -> bool {
        !self.models.pending_meshes.is_empty()
    }

    /// Whether the background job can mesh this object.
    pub(in crate::scene) fn solid_can_wait(&self, handle: Handle) -> bool {
        self.session
            .document
            .get_entity(handle)
            .and_then(deferrable_acis)
            .is_some()
    }

    /// Mesh the small ones of the pending solids among `handles` here, as an
    /// open does, and give back the rest for the background job.
    pub fn mesh_small_pending_solids(&mut self, handles: &[Handle]) -> Vec<Handle> {
        let pending = handles
            .iter()
            .copied()
            .filter(|handle| self.models.pending_meshes.contains(handle))
            .collect();
        let (now, later) = split_open_meshes(&self.session.document, pending, true);
        self.refresh_meshes_for_handles(&now);
        later
    }

    /// Mark the solids the open left unmeshed and read them for the background
    /// job, largest first.
    pub fn take_deferred_mesh_jobs(&mut self, handles: &[Handle]) -> Vec<DeferredMeshJob> {
        let mut jobs = Vec::with_capacity(handles.len());
        let reduced = crate::entities::solid3d::reduced_blocks(&self.session.document);
        for &handle in handles {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            let Some(acis) = deferrable_acis(entity) else {
                continue;
            };
            let key = crate::entities::solid3d::acis_data_key(acis);
            let color = self.render_style(entity).0;
            let early = self.models.early_block_mesh.take_if(|job| job.handle == handle);
            jobs.push(DeferredMeshJob {
                handle,
                entity: entity.clone(),
                color,
                key,
                placed: reduced.get(&entity.common().owner_handle).copied().unwrap_or(1.0),
                early,
            });
            self.models.pending_meshes.insert(handle);
        }
        jobs
    }

    /// Mesh every solid still waiting, here and now, largest first: for what
    /// reads every solid (a plot, an export, a script). A body the background
    /// job is lifting is waited for, not lifted again. Returns how many meshes
    /// went in.
    pub fn finish_pending_meshes(&mut self) -> usize {
        if self.models.pending_meshes.is_empty() {
            return 0;
        }
        let mut handles: Vec<Handle> = self.models.pending_meshes.iter().copied().collect();
        handles.sort_by_key(|&handle| {
            std::cmp::Reverse(
                self.session
                    .document
                    .get_entity(handle)
                    .and_then(deferrable_acis)
                    .map_or(0, acis_bytes),
            )
        });
        let jobs = self.take_deferred_mesh_jobs(&handles);
        let settings = self.mesh_build_settings();
        use crate::par::prelude::*;
        let built: Vec<DeferredMesh> = jobs
            .par_iter()
            .with_max_len(1)
            .map(|job| build_deferred_mesh(job, settings))
            .collect();
        let installed = self.install_deferred_meshes(built);
        // What is left names no solid any more.
        self.models.pending_meshes.clear();
        installed
    }

    /// Install meshes the background job built. A solid edited, erased or
    /// meshed again since is skipped; one built at settings changed since is
    /// meshed again here (its lift is kept, so only the tessellation repeats).
    /// Returns how many meshes went in.
    pub fn install_deferred_meshes(&mut self, built: Vec<DeferredMesh>) -> usize {
        if built.is_empty() {
            return 0;
        }
        let layout_blocks: std::collections::HashSet<Handle> = self
            .session
            .document
            .objects
            .values()
            .filter_map(|o| match o {
                document::objects::ObjectType::Layout(l) if !l.block_record.is_null() => {
                    Some(l.block_record)
                }
                _ => None,
            })
            .collect();
        let now = self.mesh_build_settings();
        let base_dir = self.models.material_base_dir.clone();
        let mut installed = Vec::new();
        let mut block_owners = HashSet::default();
        for item in built {
            if !self.models.pending_meshes.remove(&item.handle) {
                continue;
            }
            let Some(entity) = self.session.document.get_entity(item.handle) else {
                continue;
            };
            let Some(acis) = deferrable_acis(entity) else {
                continue;
            };
            if crate::entities::solid3d::acis_data_key(acis) != item.key {
                continue;
            }
            let color = self.render_style(entity).0;
            let mesh = if item.settings == now {
                item.mesh
            } else {
                crate::scene::convert::solid3d_tess::tessellate_volume(
                    entity,
                    color,
                    now.facet_res,
                    now.chordal_deflection.map(|chord| chord / item.placed),
                    now.isolines,
                    now.edge_smooth,
                )
            };
            let Some(mut mesh) = mesh else {
                continue;
            };
            let ([x0, y0, x1, y1], [z0, z1]) = (mesh.world_aabb, mesh.z_aabb);
            crate::entities::bounds::remember_acis_box(
                acis,
                [x0 as f64, y0 as f64, z0 as f64],
                [x1 as f64, y1 as f64, z1 as f64],
            );
            let doc = &self.session.document;
            let material = crate::scene::model::material_model::resolve_material_with_base(
                doc,
                entity,
                color,
                None,
                base_dir.as_deref(),
            );
            material.apply_to_with_face_overrides(&mut mesh, doc, base_dir.as_deref());
            crate::scene::model::visual_style_model::apply_mesh_visual_style(&mut mesh, doc, entity);
            if layout_blocks.contains(&entity.common().owner_handle) {
                self.models.meshes.insert(item.handle, offset_mesh_lod_set(mesh));
            } else {
                mesh.prepare_instance_source(item.handle);
                self.models.block_meshes.insert(item.handle, mesh);
                block_owners.insert(entity.common().owner_handle);
            }
            installed.push((item.handle, ChangeKind::Modified));
        }
        let count = installed.len();
        if count > 0 {
            self.show_arrived(|scene| scene.redraw_arrived_meshes(installed, block_owners));
        }
        count
    }

    /// Redraws with what came in from the background (meshes, the points of a
    /// cloud): `redraw` raises the geometry epoch, the drawing is the same.
    pub fn show_arrived(&mut self, redraw: impl FnOnce(&mut Self)) {
        let drawing = self.drawing_epoch();
        redraw(self);
        self.epochs.shown_of = Some((self.epochs.geometry_epoch, drawing));
    }
}
