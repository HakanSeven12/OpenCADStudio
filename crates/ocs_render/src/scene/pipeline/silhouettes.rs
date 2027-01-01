//! The silhouettes of curved solids: finding them on a worker and uploading them.

use super::*;

/// One group's outline: its run of a vertex buffer many groups share.
pub(super) struct SilhouetteChunk {
    pub(super) vertex_buffer: wgpu::Buffer,
    pub(super) vertices: std::ops::Range<u32>,
    pub(super) instance_buffer: wgpu::Buffer,
    pub(super) instance_count: u32,
}

/// The largest part, in pixels across, that draws no silhouette.
const SILHOUETTE_MIN_PIXELS: f32 = 4.0;
/// A part whose outline has more points than this draws only those half a
/// pixel tells apart.
const SILHOUETTE_THIN_POINTS: usize = 512;

/// The size a part must pass to draw its silhouette, where one pixel shows
/// `world_per_pixel`: smaller, its edges cover it, and an assembly's
/// thousands of bolts took their outlines from every triangle at each step
/// of an orbit. It halves as the zoom doubles, so a zoom between two such
/// steps finds no outline anew. Zero (every part) in a perspective view,
/// where a pixel shows more the farther it looks.
pub fn silhouette_min_size(world_per_pixel: f32, view_rot: &glam::Mat4) -> f32 {
    let parallel = view_rot.row(3).truncate() == glam::Vec3::ZERO;
    if !parallel || !world_per_pixel.is_normal() || world_per_pixel < 0.0 {
        return 0.0;
    }
    SILHOUETTE_MIN_PIXELS * world_per_pixel.log2().floor().exp2()
}

/// See [`SilhouetteRegion::key`]: the reach, the cell and the direction of the screen's x axis.
pub type SilhouetteRegionKey = (u64, [i64; 2], [i32; 3]);

/// The part of a parallel view whose silhouettes are kept: the screen and about as much again
/// around it, in steps of half a screen, so a short pan finds no outline anew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilhouetteRegion {
    pub(super) axes: [glam::DVec3; 2],
    /// A power of two no smaller than half the screen.
    pub(super) reach: f64,
    /// The screen's centre, in halves of `reach`.
    pub(super) cell: [i64; 2],
}

impl SilhouetteRegion {
    /// None (everything) in a perspective view.
    pub fn new(view_rot: &glam::Mat4, eye: glam::DVec3) -> Option<Self> {
        if view_rot.row(3).truncate() != glam::Vec3::ZERO {
            return None;
        }
        let rows = [view_rot.row(0).as_dvec4(), view_rot.row(1).as_dvec4()];
        let sizes = rows.map(|row| row.truncate().length());
        if !sizes.iter().all(|size| size.is_normal()) {
            return None;
        }
        let axes = [rows[0].truncate() / sizes[0], rows[1].truncate() / sizes[1]];
        let reach = (1.0 / sizes[0].min(sizes[1])).log2().ceil().exp2();
        let cell = [0, 1].map(|k| {
            let centre = axes[k].dot(eye) - rows[k].w / sizes[k];
            (centre / (reach * 0.5)).floor() as i64
        });
        Some(Self { axes, reach, cell })
    }

    /// What tells two regions of one view direction apart. The screen's own direction is part of
    /// it: a view twisted about its centre keeps the cell, and its corners reach new parts.
    pub fn key(region: Option<Self>) -> SilhouetteRegionKey {
        region.map_or_else(Default::default, |r| {
            // Coarse, so the rounding of a zoom step is no twist.
            (r.reach.to_bits(), r.cell, (r.axes[0] * 256.0).round().as_ivec3().to_array())
        })
    }

    /// Whether any of the box of this centre and half size can be in it.
    pub(super) fn holds(&self, centre: glam::DVec3, half: glam::DVec3) -> bool {
        let step = self.reach * 0.5;
        (0..2).all(|k| {
            let at = self.axes[k].dot(centre);
            // The boxes are kept in single precision.
            let around = self.axes[k].abs().dot(half) + centre.abs().max_element() * 1e-6;
            let cell = self.cell[k] as f64;
            at + around >= (cell - 2.0) * step && at - around <= (cell + 3.0) * step
        })
    }
}

#[cfg(test)]
mod silhouette_size_tests {
    use super::*;

    /// All the screen shows is in the region, wherever the view looks from; far off is not.
    #[test]
    fn the_silhouette_region_holds_the_screen_and_not_the_rest() {
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        for target in [glam::DVec3::ZERO, glam::DVec3::new(512_345.6, 7_654_321.0, 80.0)] {
            for (yaw, pitch) in [(0.0, 1.5), (0.7, 0.4), (3.0, -0.9)] {
                let camera = Camera {
                    projection: Projection::Orthographic,
                    target,
                    rotation: glam::Quat::from_rotation_z(yaw) * glam::Quat::from_rotation_x(pitch),
                    ..Camera::default()
                };
                let uniforms = uniforms::Uniforms::new(&camera, bounds, false);
                let region = SilhouetteRegion::new(&uniforms.view_rot, uniforms.eye()).unwrap();
                let back = uniforms.view_rot.as_dmat4().inverse();
                let at = |x: f64, y: f64| uniforms.eye() + back.project_point3(glam::DVec3::new(x, y, 0.5));
                for (x, y) in [(0.0, 0.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                    assert!(region.holds(at(x, y), glam::DVec3::ZERO), "{x} {y}");
                }
                let small = glam::DVec3::splat(f64::from(uniforms.world_per_pixel));
                for (x, y) in [(9.0, 0.0), (-9.0, 0.0), (0.0, 9.0), (0.0, -9.0)] {
                    assert!(!region.holds(at(x, y), small), "{x} {y}");
                    let across = (at(x, y) - at(0.0, 0.0)).length();
                    assert!(region.holds(at(x, y), glam::DVec3::splat(across)), "{x} {y}");
                }
            }
        }
    }
    use crate::scene::view::camera::{Camera, Projection};

    /// A view twisted about its centre shows other parts in its corners; a small zoom does not.
    #[test]
    fn a_twisted_view_has_a_silhouette_region_of_its_own() {
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        let mut camera = Camera { projection: Projection::Orthographic, ..Camera::default() };
        let key = |camera: &Camera| {
            let uniforms = uniforms::Uniforms::new(camera, bounds, false);
            SilhouetteRegion::key(SilhouetteRegion::new(&uniforms.view_rot, uniforms.eye()))
        };
        camera.rotation = glam::Quat::IDENTITY;
        let straight = key(&camera);
        camera.rotation = glam::Quat::from_rotation_z(0.7);
        let twisted = key(&camera);
        assert_eq!((straight.0, straight.1), (twisted.0, twisted.1), "one reach and cell");
        assert_ne!(straight, twisted);
        camera.distance *= 1.0001;
        assert_eq!(key(&camera), twisted);
    }

    #[test]
    fn a_part_a_few_pixels_wide_draws_no_silhouette_in_a_parallel_view() {
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        let mut camera = Camera { projection: Projection::Orthographic, ..Camera::default() };
        let shown = |camera: &Camera| {
            let uniforms = uniforms::Uniforms::new(camera, bounds, false);
            let size = silhouette_min_size(uniforms.world_per_pixel, &uniforms.view_rot);
            (size, size / uniforms.world_per_pixel)
        };
        let (size, pixels) = shown(&camera);
        assert!(pixels > 2.0 && pixels <= 4.0, "{pixels} px");
        camera.distance *= 0.5;
        assert_eq!(shown(&camera).0, size * 0.5, "a closer view draws smaller parts");
        camera.projection = Projection::Perspective;
        assert_eq!(shown(&camera).0, 0.0, "every part in perspective");
    }
}

/// What a group's outline is found from.
enum SilhouetteOutline {
    /// The mesh's own sources, placed by the reference if one shows it.
    Shared(std::sync::Arc<MeshLodSet>, Option<crate::scene::model::silhouette::Placement>),
    /// Sources moved into place, where the reference stretches them unevenly.
    Moved(Vec<crate::scene::model::silhouette::SilhouetteSource>),
}

fn silhouette_generators(set: &MeshLodSet) -> &[crate::scene::model::mesh_model::CurvedGen] {
    set.instance_source.as_ref().map_or(set.curved_gens.as_slice(), |source| source.curved_gens.as_slice())
}

/// A part, known by where its generators lie, and the size of the cell in its own units.
type SilhouettePart = (usize, u64);
type CoarseSilhouette = std::sync::Arc<Vec<crate::scene::model::silhouette::SilhouetteSource>>;

pub(super) struct SilhouetteSourceGroup {
    color: [f32; 4],
    /// The diagonal of the part's box as placed.
    size: f32,
    outline: SilhouetteOutline,
    /// The centre and half size of the box of each reference.
    boxes: Vec<(glam::DVec3, glam::DVec3)>,
    pub(super) instance_buffers: Vec<(wgpu::Buffer, u32)>,
}

impl SilhouetteSourceGroup {
    /// Whether any of its references can be in the region.
    pub(super) fn shown(&self, region: Option<SilhouetteRegion>) -> bool {
        region.is_none_or(|region| self.boxes.iter().any(|&(centre, half)| region.holds(centre, half)))
    }

    /// The part to read in place of the shared sources, where it has more triangles than the
    /// zoom of `find` can show and is drawn at all.
    fn coarse_part(&self, find: &SilhouetteFind) -> Option<SilhouettePart> {
        let SilhouetteOutline::Shared(set, placement) = &self.outline else { return None };
        let generators = silhouette_generators(set);
        let cell = find.cell();
        if cell <= 0.0 || self.size < find.min_size || !self.shown(find.region) {
            return None;
        }
        if generators.iter().map(|g| g.source.len()).sum::<usize>() <= SILHOUETTE_THIN_POINTS {
            return None;
        }
        let scale = placement.map_or(1.0, |p| p.scale());
        // Rounded, so turned references of one scale agree on it.
        let own = f64::from((cell / scale) as f32);
        Some((generators.as_ptr() as usize, own.to_bits()))
    }
}

/// The sets that share one outline: the placements of one source with the same
/// rotation and scale, in the same colour.
fn silhouette_groups(
    sets: &[std::sync::Arc<MeshLodSet>],
) -> Vec<Vec<&std::sync::Arc<MeshLodSet>>> {
    let mut slots = rustc_hash::FxHashMap::default();
    let mut groups: Vec<Vec<&std::sync::Arc<MeshLodSet>>> = Vec::new();
    for (index, set) in sets.iter().enumerate() {
        let color = set
            .edge_color
            .or_else(|| set.display_color())
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let key = match (&set.instance_source, set.instance_transform) {
            (Some(source), Some(transform)) => {
                let matrix = &transform.matrix.m;
                (
                    true,
                    source.key(),
                    [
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
                    color.map(f32::to_bits),
                )
            }
            _ => (false, index as u64, [0; 9], color.map(f32::to_bits)),
        };
        let slot = *slots.entry(key).or_insert_with(|| {
            let slot = groups.len();
            groups.push(Vec::new());
            slot
        });
        groups[slot].push(set);
    }
    groups
}

/// What the outlines are found for: [`silhouette_min_size`], [`SilhouetteRegion`] and the view.
#[derive(Clone, Copy)]
struct SilhouetteFind {
    view: glam::DVec3,
    min_size: f32,
    region: Option<SilhouetteRegion>,
}

impl SilhouetteFind {
    /// Half a pixel; zero where every outline is drawn in full.
    fn cell(&self) -> f64 {
        f64::from(self.min_size / SILHOUETTE_MIN_PIXELS * 0.5)
    }
}

/// The sources as fine as one zoom shows, of the parts that have more triangles than that.
#[derive(Clone, Default)]
pub(super) struct SilhouetteDetail {
    min_size: f32,
    parts: rustc_hash::FxHashMap<SilhouettePart, CoarseSilhouette>,
}

/// The outlines of `groups`, uploaded, and the coarser sources they were read from, which start
/// as `detail`.
fn find_silhouettes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    groups: &[SilhouetteSourceGroup],
    mut detail: SilhouetteDetail,
    find: SilhouetteFind,
) -> (SilhouetteDetail, Vec<SilhouetteChunk>) {
    use crate::scene::model::silhouette::SilhouetteSource;
    use crate::scene::pipeline::mesh_gpu::SilhouetteVertex;
    if detail.min_size != find.min_size {
        detail = SilhouetteDetail { min_size: find.min_size, ..Default::default() };
    }
    let mut wanted: rustc_hash::FxHashMap<SilhouettePart, usize> = Default::default();
    for (index, group) in groups.iter().enumerate() {
        if let Some(part) = group.coarse_part(&find).filter(|part| !detail.parts.contains_key(part)) {
            wanted.entry(part).or_insert(index);
        }
    }
    let wanted: Vec<(SilhouettePart, usize)> = wanted.into_iter().collect();
    let coarsen = |&(part, index): &(SilhouettePart, usize)| {
        let SilhouetteOutline::Shared(set, _) = &groups[index].outline else { return None };
        let own = f64::from_bits(part.1);
        let sources = silhouette_generators(set).iter().map(|g| g.source.coarser(own)).collect();
        Some((part, std::sync::Arc::new(sources)))
    };
    let outline = |group: &SilhouetteSourceGroup, detail: &SilhouetteDetail| -> Vec<SilhouetteVertex> {
        let mut points = Vec::new();
        if group.size < find.min_size || !group.shown(find.region) {
            return Vec::new();
        }
        let view = find.view.to_array();
        match &group.outline {
            SilhouetteOutline::Moved(sources) => {
                points.extend(sources.iter().flat_map(|source| source.outline(view)));
            }
            SilhouetteOutline::Shared(set, placement) => {
                let mut add = |source: &SilhouetteSource| {
                    points.extend(match placement {
                        Some(placement) => source.outline_placed(view, placement),
                        None => source.outline(view),
                    });
                };
                match group.coarse_part(&find).and_then(|part| detail.parts.get(&part)) {
                    Some(sources) => sources.iter().for_each(&mut add),
                    None => silhouette_generators(set).iter().for_each(|g| add(&g.source)),
                }
            }
        }
        // A threaded bolt a few pixels across has thousands of points.
        if find.min_size > 0.0 && points.len() > SILHOUETTE_THIN_POINTS {
            points = crate::scene::model::silhouette::thin_outline(points, find.cell());
        }
        points
            .into_iter()
            .map(|[x, y, z]| {
                let high = [x as f32, y as f32, z as f32];
                SilhouetteVertex {
                    position: high,
                    color: group.color,
                    position_low: [
                        (x - f64::from(high[0])) as f32,
                        (y - f64::from(high[1])) as f32,
                        (z - f64::from(high[2])) as f32,
                    ],
                }
            })
            .collect()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let outlines: Vec<_> = {
        use rayon::prelude::*;
        let made: Vec<_> = wanted.par_iter().with_max_len(1).filter_map(coarsen).collect();
        detail.parts.extend(made);
        groups.par_iter().map(|group| outline(group, &detail)).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let outlines: Vec<_> = {
        let made: Vec<_> = wanted.iter().filter_map(coarsen).collect();
        detail.parts.extend(made);
        groups.iter().map(|group| outline(group, &detail)).collect()
    };

    // The groups follow one another in as few buffers as the device allows: one of its own for
    // each of a thousand took as long as finding the outlines.
    let max_vertices =
        gpu_budget::buffer_budget(device) / std::mem::size_of::<SilhouetteVertex>() / 2 * 2;
    let mut chunks = Vec::new();
    if max_vertices < 2 {
        return (detail, chunks);
    }
    let total: usize = outlines.iter().map(Vec::len).sum();
    let mut packed: Vec<SilhouetteVertex> = Vec::with_capacity(total.min(max_vertices));
    let mut runs: Vec<(usize, std::ops::Range<u32>)> = Vec::new();
    let mut flush = |packed: &mut Vec<SilhouetteVertex>, runs: &mut Vec<(usize, std::ops::Range<u32>)>| {
        if packed.is_empty() {
            return;
        }
        let vertex_buffer = gpu_upload::upload_buffer(
            device,
            queue,
            "mesh.silhouette.vbuf",
            packed,
            wgpu::BufferUsages::VERTEX,
        );
        for (index, vertices) in runs.drain(..) {
            for (instance_buffer, instance_count) in &groups[index].instance_buffers {
                chunks.push(SilhouetteChunk {
                    vertex_buffer: vertex_buffer.clone(),
                    vertices: vertices.clone(),
                    instance_buffer: instance_buffer.clone(),
                    instance_count: *instance_count,
                });
            }
        }
        packed.clear();
    };
    for (index, outline) in outlines.iter().enumerate() {
        let mut rest = &outline[..outline.len() / 2 * 2];
        while !rest.is_empty() {
            if packed.len() == max_vertices {
                flush(&mut packed, &mut runs);
            }
            let (now, later) = rest.split_at(rest.len().min(max_vertices - packed.len()));
            let start = packed.len() as u32;
            packed.extend_from_slice(now);
            runs.push((index, start..packed.len() as u32));
            rest = later;
        }
    }
    flush(&mut packed, &mut runs);
    (detail, chunks)
}

/// See `silhouette_key` of [`Pipeline`]: the meshes, their content, the view direction, the
/// smallest size and the region drawn, and whether any are.
pub type SilhouetteKey = (usize, u64, [u32; 3], u32, SilhouetteRegionKey, bool);

pub(super) const NO_SILHOUETTE_KEY: SilhouetteKey =
    (usize::MAX, u64::MAX, [u32::MAX; 3], u32::MAX, (0, [0; 2], [0; 3]), false);

/// Outlines being found off the render path, for a view that zooms or slides meanwhile.
pub(super) struct SilhouetteJob {
    key: SilhouetteKey,
    source_key: (usize, usize, u64),
    thread: std::thread::JoinHandle<FoundSilhouettes>,
}

/// What such a thread finds.
pub(super) type FoundSilhouettes = (SilhouetteDetail, Vec<SilhouetteChunk>);

/// The thread still finding outlines is waited for with those left before it.
impl Drop for Pipeline {
    fn drop(&mut self) {
        self.leave_silhouette_job();
    }
}

/// Outlines being found on threads, and when the last were: the app keeps drawing frames until
/// they are on screen.
static SILHOUETTES_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static SILHOUETTES_LANDED_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether outlines are being found or have just been.
pub fn silhouettes_pending() -> bool {
    use std::sync::atomic::Ordering::Acquire;
    SILHOUETTES_IN_FLIGHT.load(Acquire) > 0 || {
        let landed = SILHOUETTES_LANDED_AT.load(Acquire);
        landed != 0 && wire_lod::frame_clock().saturating_sub(landed) < 300
    }
}

/// Counts a thread in [`silhouettes_pending`] until it ends, however it does.
struct SilhouetteFlight;

impl SilhouetteFlight {
    fn new() -> Self {
        SILHOUETTES_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Self
    }
}

impl Drop for SilhouetteFlight {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering::{AcqRel, Release};
        SILHOUETTES_LANDED_AT.store(wire_lod::frame_clock().max(1), Release);
        SILHOUETTES_IN_FLIGHT.fetch_sub(1, AcqRel);
    }
}

/// Outlines found faster than this are found within the frame.
pub(super) const SLOW_SILHOUETTES: std::time::Duration = std::time::Duration::from_millis(4);

/// Whether the outlines of `shown` still lie right in the view of `key`: only the zoom or the
/// place it looks at is another, so they are at worst coarse or missing at the border.
fn silhouettes_hold(shown: &SilhouetteKey, key: &SilhouetteKey) -> bool {
    (shown.0, shown.1, shown.2, shown.5) == (key.0, key.1, key.2, key.5)
}

impl Pipeline {
    /// Nobody waits for the outlines being found any more.
    pub(super) fn leave_silhouette_job(&mut self) {
        if let Some(job) = self.silhouette_job.take() {
            self.silhouettes_left.push(job.thread);
        }
    }

    /// Whether a thread has found outlines the last frame lacked.
    pub fn silhouettes_due(&self) -> bool {
        self.silhouette_job.as_ref().is_some_and(|job| job.thread.is_finished())
    }

    /// The outlines of `sets` for the view of `key`. Where finding them is slow and the caller
    /// draws again once they are found (`later`), those drawn last stay until then while the
    /// view only zooms or slides: a zoom over a large assembly stopped for a tenth of a second
    /// each time it doubled.
    #[allow(clippy::too_many_arguments)]
    pub fn update_silhouettes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sets: &[std::sync::Arc<MeshLodSet>],
        mut key: SilhouetteKey,
        view_dir: glam::Vec3,
        mut min_size: f32,
        region: Option<SilhouetteRegion>,
        later: bool,
    ) {
        let source_key = (sets.as_ptr() as usize, sets.len(), key.1);
        let hold = silhouettes_hold(&self.silhouette_key, &key);
        if !self.silhouette_job.as_ref().is_some_and(|job| later && job.source_key == source_key) {
            self.leave_silhouette_job();
        }
        if let Some(job) = self.silhouette_job.take() {
            if !job.thread.is_finished() {
                self.silhouette_job = Some(job);
                if hold {
                    return;
                }
                // The view turned: the sources at hand do until the thread's are.
                min_size = self.silhouette_detail.min_size;
                key.3 = min_size.to_bits();
            } else if let Ok((detail, chunks)) = job.thread.join() {
                // Not over the outlines of this very view, where a zoom turned back.
                if self.silhouette_key != key {
                    self.silhouette_detail = detail;
                    if silhouettes_hold(&job.key, &key) {
                        self.silhouette_chunks = chunks;
                        self.silhouette_key = job.key;
                    }
                }
            } else {
                self.silhouettes_slow = false;
            }
        }
        if self.silhouette_key == key {
            return;
        }
        let find = SilhouetteFind {
            view: view_dir.as_dvec3().normalize_or(glam::DVec3::NEG_Z),
            min_size,
            region,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if later
            && self.silhouettes_slow
            && self.silhouette_source_key == source_key
            && silhouettes_hold(&self.silhouette_key, &key)
        {
            let (device, queue) = (device.clone(), queue.clone());
            let groups = std::sync::Arc::clone(&self.silhouette_source_groups);
            let detail = self.silhouette_detail.clone();
            let flight = SilhouetteFlight::new();
            let thread = std::thread::Builder::new().name("silhouettes".into()).spawn(move || {
                let _flight = flight;
                find_silhouettes(&device, &queue, &groups, detail, find)
            });
            if let Ok(thread) = thread {
                self.silhouette_job = Some(SilhouetteJob { key, source_key, thread });
                return;
            }
        }
        let new_source = self.silhouette_source_key != source_key;
        let started = iced::time::Instant::now();
        self.upload_silhouettes(device, queue, sets, source_key, find);
        let slow = started.elapsed() >= SLOW_SILHOUETTES;
        self.silhouettes_slow = slow || (self.silhouettes_slow && !new_source);
        self.silhouette_key = key;
    }

    /// The source of one group's outline and the placements it is drawn at, in
    /// buffers of at most `chunk_bytes`.
    fn silhouette_source_group(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        group: Vec<&std::sync::Arc<MeshLodSet>>,
        chunk_bytes: usize,
    ) -> Option<SilhouetteSourceGroup> {
        use crate::scene::pipeline::mesh_gpu::SilhouetteInstance;
        let source = *group.first()?;
        let translation = |set: &crate::scene::model::mesh_model::MeshLodSet| {
            set.instance_transform.map_or([0.0; 3], |transform| {
                let matrix = &transform.matrix.m;
                [matrix[0][3], matrix[1][3], matrix[2][3]]
            })
        };
        let base = translation(source);
        let instances: Vec<SilhouetteInstance> = group
            .iter()
            .map(|set| {
                let placement = translation(set);
                let delta = [
                    placement[0] - base[0],
                    placement[1] - base[1],
                    placement[2] - base[2],
                ];
                let high = delta.map(|value| value as f32);
                let order = set
                    .entity_handle()
                    .and_then(|handle| self.mesh_orders.get(&handle).copied())
                    .unwrap_or(0.0);
                SilhouetteInstance {
                    translation: high,
                    translation_low: [
                        (delta[0] - high[0] as f64) as f32,
                        (delta[1] - high[1] as f64) as f32,
                        (delta[2] - high[2] as f64) as f32,
                        order + mesh_gpu::backdrop_order(set.backdrop),
                    ],
                }
            })
            .collect();
        let max_instances = chunk_bytes / std::mem::size_of::<SilhouetteInstance>();
        let instance_buffers = instances
            .chunks(max_instances.max(1))
            .map(|instances| {
                (
                    gpu_upload::upload_buffer(
                        device,
                        queue,
                        "mesh.silhouette.instances",
                        instances,
                        wgpu::BufferUsages::VERTEX,
                    ),
                    instances.len() as u32,
                )
            })
            .collect();
        let placement = source.instance_transform.map(|transform| {
            let origin = transform.apply(document::types::Vector3::ZERO);
            crate::scene::model::silhouette::Placement {
                vectors: [
                    transform.apply_rotation(document::types::Vector3::UNIT_X),
                    transform.apply_rotation(document::types::Vector3::UNIT_Y),
                    transform.apply_rotation(document::types::Vector3::UNIT_Z),
                ]
                .map(|vector| [vector.x, vector.y, vector.z]),
                origin: [origin.x, origin.y, origin.z],
            }
        });
        let outline = match placement {
            Some(placement) if !placement.rigid() => SilhouetteOutline::Moved(
                silhouette_generators(source)
                    .iter()
                    .filter_map(|generator| {
                        generator.source.transformed(placement.vectors, placement.origin)
                    })
                    .collect(),
            ),
            placement => {
                SilhouetteOutline::Shared(std::sync::Arc::clone(source), placement)
            }
        };
        // The outline is drawn as an edge, so it takes the colour the
        // feature edges get (the edge colour adapted to the background,
        // through the visual style); the face colour left a light
        // body's outline white on a white sheet.
        let edge_base = source
            .edge_color
            .or_else(|| source.display_color())
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let color = source
            .visual_style
            .as_ref()
            .map_or(edge_base, |style| style.edge_color(edge_base));
        let ([x0, y0, x1, y1], [z0, z1]) = (source.world_aabb, source.z_aabb);
        Some(SilhouetteSourceGroup {
            color,
            size: glam::Vec3::new(x1 - x0, y1 - y0, z1 - z0).length(),
            outline,
            boxes: group
                .iter()
                .map(|set| {
                    let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
                    let low = glam::Vec3::new(x0, y0, z0).as_dvec3();
                    let high = glam::Vec3::new(x1, y1, z1).as_dvec3();
                    ((low + high) * 0.5, (high - low) * 0.5)
                })
                .collect(),
            instance_buffers,
        })
    }

    /// Rebuild view-dependent silhouette lines through the kernel.
    fn upload_silhouettes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sets: &[std::sync::Arc<MeshLodSet>],
        source_key: (usize, usize, u64),
        find: SilhouetteFind,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        if self.silhouette_source_key != source_key {
            let chunk_bytes = gpu_budget::buffer_budget(device);
            let groups = silhouette_groups(sets)
                .into_iter()
                .filter_map(|group| self.silhouette_source_group(device, queue, group, chunk_bytes))
                .collect();
            self.silhouette_source_groups = std::sync::Arc::new(groups);
            self.silhouette_source_key = source_key;
            self.silhouette_detail = Default::default();
        }
        let detail = std::mem::take(&mut self.silhouette_detail);
        let (detail, chunks) = find_silhouettes(device, queue, &self.silhouette_source_groups, detail, find);
        self.silhouette_detail = detail;
        self.silhouette_chunks = chunks;
        if let Some(started) = perf_started {
            crate::perf_record!(
                "[perf] silhouettes {:>7.1}ms sets={} sources={} source_vertices={} chunks={}",
                started.elapsed().as_secs_f64() * 1000.0,
                sets.len(),
                self.silhouette_source_groups.len(),
                self.silhouette_chunks.iter().map(|chunk| chunk.vertices.len()).sum::<usize>(),
                self.silhouette_chunks.len(),
            );
        }
    }
}
