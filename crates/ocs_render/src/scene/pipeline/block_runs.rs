//! Many small block draws as one. Lines of a block share a draw only while
//! they look alike and stand at the same copies, so a drawing of many
//! different blocks takes a draw for almost every line, and writing those
//! commands costs the processor more than drawing them costs the graphics
//! card (#6142: 616,000 draws, 80 ms a frame). A run draws the neighbouring
//! batches of an arena in one command: a table names, for every segment in
//! draw order, its record, its placement and its look, so nothing is
//! reordered. Storage mode only; the batches stay as they are for every pass
//! that draws them one by one.

use super::wire_gpu::{BlockDrawBounds, BlockWireGpu, WireConst};
use iced::wgpu;
use std::ops::Range;
use std::sync::{Arc, Mutex};

/// Batches fewer than this are drawn one by one.
const MIN_BATCHES: usize = 8;
/// A batch that draws more segments than this, over all its placements, is
/// worth a draw of its own.
const MAX_DRAWN: usize = 1024;
/// Storage buffers `vs_run` reads.
const STORAGE_BINDINGS: u32 = 4;

/// One segment a run draws: indices of its record, placement and look.
/// Mirrors `RunRef` in block_wire_storage.wgsl.
type RunRef = [u32; 3];

/// Whether small batches are drawn together (`OCS_BLOCK_RUNS`). On by default;
/// `0` (or off / false / no) draws every batch on its own, to compare.
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("OCS_BLOCK_RUNS").ok().as_deref(),
            Some("0") | Some("off") | Some("false") | Some("no")
        )
    })
}

pub(super) fn supported(device: &wgpu::Device) -> bool {
    enabled()
        && device.limits().max_storage_buffers_per_shader_stage >= STORAGE_BINDINGS
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Group 1 of a run: the segments, the looks, the table and the placements.
/// One group, as the program's device has only two.
pub(super) fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    super::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("block_wire_run.bgl"),
        entries: &[1, 2, 3, 4].map(storage_entry),
    })
}

/// A batch as the planning sees it.
pub(super) struct Candidate {
    pub(super) segments: u32,
    pub(super) first_instance: u32,
    pub(super) instances: u32,
    pub(super) mesh_edge: bool,
}

impl Candidate {
    fn drawn(&self) -> usize {
        self.segments as usize * self.instances as usize
    }
}

#[derive(Clone, Copy)]
struct Member {
    look: u32,
    first_instance: u32,
    instances: u32,
}

struct Run {
    batches: Range<u32>,
    members: Vec<Member>,
    /// Some line of it may draw in the pass of see-through lines.
    see_through: bool,
}

/// Which batches of an arena are drawn together, and their looks. Shared by
/// the arena, the copies viewports hold of it and its levels of detail.
pub(crate) struct RunPlan {
    runs: Vec<Run>,
    looks: wgpu::Buffer,
}

/// The table of one detail and each run's vertices in it.
pub(crate) struct RunTable {
    segments: wgpu::Buffer,
    looks: wgpu::Buffer,
    entries: wgpu::Buffer,
    vertices: Vec<Range<u32>>,
    /// A level's bind groups, by the placements they draw: the arena's and
    /// the copies viewports hold of them, the last ones used.
    groups: Mutex<Vec<(wgpu::Buffer, wgpu::BindGroup)>>,
    pub(crate) bytes: u64,
}

/// Bind groups a level keeps at most.
const KEPT_GROUPS: usize = 8;

impl RunTable {
    fn bind_group(&self, device: &wgpu::Device, placements: &wgpu::Buffer) -> wgpu::BindGroup {
        let buffers = [&self.segments, &self.looks, &self.entries, placements];
        let entries: [_; 4] = std::array::from_fn(|at| wgpu::BindGroupEntry {
            binding: at as u32 + 1,
            resource: buffers[at].as_entire_binding(),
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("block_wire_run.bg"),
            layout: &layout(device),
            entries: &entries,
        })
    }

    fn kept_group(&self, device: &wgpu::Device, placements: &wgpu::Buffer) -> wgpu::BindGroup {
        let mut groups = self.groups.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, group)) = groups.iter().find(|(buffer, _)| buffer == placements) {
            return group.clone();
        }
        let group = self.bind_group(device, placements);
        if groups.len() == KEPT_GROUPS {
            groups.remove(0);
        }
        groups.push((placements.clone(), group.clone()));
        group
    }
}

/// The runs of an arena at full detail, with its placements.
#[derive(Clone)]
pub struct BlockRuns {
    pub(super) plan: Arc<RunPlan>,
    table: Arc<RunTable>,
    placements: wgpu::Buffer,
    /// Draws `table` with `placements`.
    group: wgpu::BindGroup,
    device: wgpu::Device,
    bounds: Option<Arc<BlockDrawBounds>>,
}

/// The runs of batches worth drawing together, `capacity` being the most
/// table entries one buffer holds.
fn plan(batches: &[Candidate], capacity: usize) -> Vec<Range<usize>> {
    let mut limit = MAX_DRAWN;
    loop {
        let mut runs: Vec<Range<usize>> = Vec::new();
        let mut entries = 0usize;
        let mut start = 0;
        for end in 0..=batches.len() {
            let joins = batches
                .get(end)
                .is_some_and(|batch| !batch.mesh_edge && batch.drawn() <= limit);
            if joins {
                continue;
            }
            if end - start >= MIN_BATCHES {
                entries += batches[start..end].iter().map(Candidate::drawn).sum::<usize>();
                runs.push(start..end);
            }
            start = end + 1;
        }
        if entries <= capacity {
            return runs;
        }
        // Too many copies: the batches drawing the most go back to draws of
        // their own. At 0 nothing is left to join.
        limit /= 2;
    }
}

impl RunPlan {
    /// `None` when the arena has nothing to gain.
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batches: &[Candidate],
        look_of: impl Fn(usize) -> WireConst,
    ) -> Option<Self> {
        let capacity = super::gpu_budget::max_storage_elements::<RunRef>(device);
        let ranges = plan(batches, capacity);
        if ranges.is_empty() {
            return None;
        }
        let mut looks: Vec<WireConst> = Vec::new();
        let mut known: rustc_hash::FxHashMap<[u8; std::mem::size_of::<WireConst>()], u32> =
            rustc_hash::FxHashMap::default();
        let runs = ranges
            .into_iter()
            .map(|range| {
                let mut see_through = false;
                let members = range
                    .clone()
                    .map(|index| {
                        let look = look_of(index);
                        see_through |= look.color[3] != 1.0;
                        let slot = *known.entry(bytemuck::cast(look)).or_insert_with(|| {
                            looks.push(look);
                            looks.len() as u32 - 1
                        });
                        Member {
                            look: slot,
                            first_instance: batches[index].first_instance,
                            instances: batches[index].instances,
                        }
                    })
                    .collect();
                Run { batches: range.start as u32..range.end as u32, members, see_through }
            })
            .collect();
        let looks = super::gpu_upload::upload_buffer(
            device,
            queue,
            "block_wire_run.looks",
            &looks,
            wgpu::BufferUsages::STORAGE,
        );
        Some(Self { runs, looks })
    }

    pub(super) fn looks_bytes(&self) -> u64 {
        self.looks.size()
    }

    /// The batches of each run.
    pub(super) fn batches(&self) -> impl Iterator<Item = Range<u32>> + '_ {
        self.runs.iter().map(|run| run.batches.clone())
    }

    /// Whether batch `index` is drawn by a run.
    pub(crate) fn holds(&self, index: usize) -> bool {
        let at = self.runs.partition_point(|run| run.batches.end as usize <= index);
        self.runs.get(at).is_some_and(|run| run.batches.start as usize <= index)
    }

    /// The table entries of every run, batch by batch, copy by copy, segment
    /// by segment as the batches draw them. `segments_of` gives a batch's
    /// first segment and how many it draws.
    fn entries(&self, segments_of: impl Fn(usize) -> (u32, u32)) -> (Vec<RunRef>, Vec<Range<u32>>) {
        let mut entries: Vec<RunRef> = Vec::new();
        let vertices = self
            .runs
            .iter()
            .map(|run| {
                let start = entries.len() as u32 * 6;
                for (batch, member) in run.batches.clone().zip(&run.members) {
                    let (first, count) = segments_of(batch as usize);
                    for placement in member.first_instance..member.first_instance + member.instances {
                        entries.extend(
                            (first..first + count).map(|segment| [segment, placement, member.look]),
                        );
                    }
                }
                start..entries.len() as u32 * 6
            })
            .collect();
        (entries, vertices)
    }

    /// The table drawing the records of `segments`.
    pub(crate) fn table(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        segments: &wgpu::Buffer,
        segments_of: impl Fn(usize) -> (u32, u32),
    ) -> RunTable {
        let (entries, vertices) = self.entries(segments_of);
        let buffer = super::gpu_upload::upload_buffer(
            device,
            queue,
            "block_wire_run.table",
            &entries,
            wgpu::BufferUsages::STORAGE,
        );
        RunTable {
            segments: segments.clone(),
            looks: self.looks.clone(),
            bytes: buffer.size(),
            entries: buffer,
            vertices,
            groups: Mutex::default(),
        }
    }
}

impl BlockRuns {
    pub(super) fn new(
        device: &wgpu::Device,
        plan: Arc<RunPlan>,
        table: RunTable,
        placements: &wgpu::Buffer,
        bounds: Option<BlockDrawBounds>,
    ) -> Self {
        Self {
            plan,
            group: table.bind_group(device, placements),
            table: Arc::new(table),
            placements: placements.clone(),
            device: device.clone(),
            bounds: bounds.map(Arc::new),
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        self.table.bytes + self.plan.looks_bytes()
    }

    /// These runs with a viewport's own copy of the placements, which it can
    /// move or hide: the bounds no longer hold.
    pub(super) fn with_placements(&self, device: &wgpu::Device, placements: &wgpu::Buffer) -> Self {
        Self {
            placements: placements.clone(),
            group: self.table.bind_group(device, placements),
            bounds: None,
            ..self.clone()
        }
    }

    /// The run that starts at `batches[0]`, when the list holds it whole.
    pub(super) fn starting_at(&self, batches: &[BlockWireGpu]) -> Option<usize> {
        let first = &batches[0];
        let index = self
            .plan
            .runs
            .binary_search_by_key(&first.lod_batch, |run| run.batches.start)
            .ok()?;
        let last = batches.get(self.len(index) - 1)?;
        (Arc::ptr_eq(&first.arena, &last.arena)
            && last.lod_batch + 1 == self.plan.runs[index].batches.end)
            .then_some(index)
    }

    /// How many batches run `index` draws.
    pub(super) fn len(&self, index: usize) -> usize {
        self.plan.runs[index].members.len()
    }

    pub(super) fn see_through(&self, index: usize) -> bool {
        self.plan.runs[index].see_through
    }

    /// Draw run `index`, at `level` when a level of detail is shown, else
    /// only the part of it inside `view` where that is known.
    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        index: usize,
        level: Option<&RunTable>,
        view: Option<[f64; 4]>,
    ) {
        let table = level.unwrap_or(&self.table);
        let vertices = table.vertices[index].clone();
        match level {
            Some(level) => {
                pass.set_bind_group(1, &level.kept_group(&self.device, &self.placements), &[]);
            }
            None => pass.set_bind_group(1, &self.group, &[]),
        }
        match (&self.bounds, view) {
            (Some(bounds), Some(view)) if level.is_none() => {
                bounds.visible(index, vertices, view, |part| pass.draw(part, 0..1));
            }
            _ => pass.draw(vertices, 0..1),
        }
    }

    /// How many draws `batches` take, for the performance log.
    pub(super) fn draw_count(batches: &[BlockWireGpu]) -> usize {
        let (mut at, mut draws) = (0, 0);
        while let Some(batch) = batches.get(at) {
            let run = batch
                .arena
                .runs
                .as_ref()
                .and_then(|runs| Some(runs.len(runs.starting_at(&batches[at..])?)));
            draws += usize::from(batch.instance_count > 0);
            at += run.unwrap_or(1);
        }
        draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(segments: u32, instances: u32) -> Candidate {
        Candidate { segments, first_instance: 0, instances, mesh_edge: false }
    }

    #[test]
    fn small_neighbours_run_together_and_the_rest_keep_their_draws() {
        let mut batches: Vec<Candidate> = (0..10).map(|_| batch(2, 1)).collect();
        batches.push(batch(5000, 1));
        batches.extend((0..7).map(|_| batch(1, 1)));
        batches.push(Candidate { mesh_edge: true, ..batch(1, 1) });
        batches.extend((0..8).map(|_| batch(3, 2)));
        assert_eq!(plan(&batches, 1000), vec![0..10, 19..27]);
    }

    #[test]
    fn a_full_table_leaves_out_the_batches_with_the_most_copies() {
        let mut batches: Vec<Candidate> = (0..9).map(|_| batch(2, 1)).collect();
        batches.extend((0..9).map(|_| batch(2, 400)));
        assert_eq!(plan(&batches, 100_000), vec![0..18]);
        assert_eq!(plan(&batches, 1000), vec![0..9]);
        assert!(plan(&batches, 1).is_empty());
    }
}
