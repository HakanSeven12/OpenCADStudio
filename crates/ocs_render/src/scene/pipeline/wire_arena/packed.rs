//! The arena of packed wire instances, for devices with no storage buffers in
//! the vertex stage.

use super::*;

/// Persistent arena for devices without vertex-stage storage buffers. Shared
/// wire constants stay duplicated in each packed instance, but residency,
/// entity-local patches, tombstones, headroom, and visibility ranges match the
/// indexed-storage arena above.
pub(super) struct PackedWireArena {
    pub(super) inst_buf: wgpu::Buffer,
    pub(super) inst_cap: u32,
    pub(super) inst_tail: u32,
    pub(super) slabs: FxHashMap<Handle, Slab>,
    pub(super) cull_index: std::sync::OnceLock<WireCullIndex>,
    pub(super) vacant: FxHashMap<Handle, Slab>,
    pub(super) tombstoned: u32,
    pub(super) mesh_edge: bool,
    pub(super) order_sensitive: bool,
}

struct PreparedPackedPatchRun {
    insts: Vec<PackedWireInstance>,
    base_depth: f32,
    bounds: RunBounds,
    order_sensitive: bool,
}

pub(super) fn blank_packed_instance() -> PackedWireInstance {
    let mut blank = <PackedWireInstance as bytemuck::Zeroable>::zeroed();
    blank.pattern_length = -1.0;
    blank
}

pub(super) fn can_resize_packed_terminal_slab(
    slab: &Slab,
    inst_tail: u32,
    inst_cap: u32,
    new_inst_len: u32,
    change_count: usize,
) -> bool {
    change_count == 1
        && slab.inst_off + slab.inst_len == inst_tail
        && slab.inst_off + new_inst_len <= inst_cap
}

fn alloc_packed_initialized(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cap: u64,
    data: &[PackedWireInstance],
) -> wgpu::Buffer {
    super::super::gpu_upload::alloc_with_prefix(
        device,
        queue,
        "wire_arena.packed.ibuf",
        cap * std::mem::size_of::<PackedWireInstance>() as u64,
        data,
        wgpu::BufferUsages::VERTEX,
    )
}

impl PackedWireArena {
    pub(super) fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        mesh_edge: bool,
    ) -> Option<Self> {
        let packed_limit =
            super::super::gpu_budget::max_arena_elements::<PackedWireInstance>(device) as u64;
        let ranges = handle_ranges(wires)?;
        let max_instances: usize = wires
            .iter()
            .map(|wire| wire.points.len().saturating_sub(1))
            .sum();
        if max_instances as u64 > packed_limit {
            return None;
        }

        struct PackedSlab {
            handle: Handle,
            base_depth: f32,
            bounds: RunBounds,
            instances: Vec<PackedWireInstance>,
        }

        use crate::par::prelude::*;
        let packed: Vec<PackedSlab> = ranges
            .par_iter()
            .map(|&(handle, start, end)| {
                let run = &wires[start..end];
                let base_depth = if mesh_edge {
                    0.0
                } else {
                    depth_map.get(&handle.value()).map_or(0.0, |depth| depth[0])
                };
                let mut instances = Vec::with_capacity(
                    run.iter()
                        .map(|wire| wire.points.len().saturating_sub(1))
                        .sum(),
                );
                for &wire in run {
                    let draw_depth = if mesh_edge {
                        0.0
                    } else {
                        wire_draw_depth(wire, depth_map)
                    };
                    instances.extend(emit_wire_packed(wire, wire.color, draw_depth));
                }
                PackedSlab {
                    handle,
                    base_depth,
                    bounds: run_bounds(run),
                    instances,
                }
            })
            .collect();

        let inst_count: usize = packed.iter().map(|slab| slab.instances.len()).sum();
        if inst_count as u64 > packed_limit {
            return None;
        }
        let mut instances = Vec::with_capacity(inst_count);
        let mut slabs = FxHashMap::with_capacity_and_hasher(packed.len(), Default::default());
        for mut packed_slab in packed {
            let inst_off = instances.len() as u32;
            let inst_len = packed_slab.instances.len() as u32;
            instances.append(&mut packed_slab.instances);
            slabs.insert(
                packed_slab.handle,
                Slab {
                    inst_off,
                    inst_len,
                    const_off: 0,
                    const_len: 0,
                    bounds: packed_slab.bounds,
                    base_depth: packed_slab.base_depth,
                    content: 0,
                    geometry: 0,
                },
            );
        }

        let inst_tail = instances.len() as u32;
        let inst_cap = ((inst_tail as u64 * HEADROOM_NUM / HEADROOM_DEN)
            .max(MIN_INST_CAP)
            .min(packed_limit)) as u32;
        let inst_buf = alloc_packed_initialized(device, queue, inst_cap as u64, &instances);

        Some(Self {
            inst_buf,
            inst_cap,
            inst_tail,
            slabs,
            cull_index: std::sync::OnceLock::new(),
            vacant: FxHashMap::default(),
            tombstoned: 0,
            mesh_edge,
            order_sensitive: order_sensitive(wires, depth_map),
        })
    }

    /// Hold back the instances written at `off`, as [`WireArena::write_insts`].
    pub(super) fn write_insts(writes: &mut WriteBatch, off: u32, data: &[PackedWireInstance]) {
        let size = std::mem::size_of::<PackedWireInstance>() as u64;
        writes.push(off as u64 * size, bytemuck::cast_slice(data));
    }

    pub(super) fn patch(
        &mut self,
        queue: &wgpu::Queue,
        patch: ArenaPatch<'_>,
        reuse_cull: &mut Option<WireCullView>,
    ) -> bool {
        let ArenaPatch { changes, runs, new_handles_are_suffix, preserve_hidden, depth_map } =
            patch;
        // Any slab may move, appear or go: the cull regroups them next time.
        self.cull_index = std::sync::OnceLock::new();
        let Some(mut prepared) = self.prepare_runs(changes, runs, depth_map) else {
            return false;
        };

        let mut inst_writes = WriteBatch::default();
        for &(handle, kind) in changes {
            if matches!(kind, ChangeKind::Removed) || runs.get(&handle).is_none_or(Vec::is_empty) {
                if let Some(slab) = self.slabs.remove(&handle) {
                    *reuse_cull = None;
                    let blanks = vec![blank_packed_instance(); slab.inst_len as usize];
                    Self::write_insts(&mut inst_writes, slab.inst_off, &blanks);
                    self.tombstoned += slab.inst_len;
                    if matches!(kind, ChangeKind::Modified) {
                        self.vacant.insert(handle, slab);
                    }
                }
                if matches!(kind, ChangeKind::Removed) {
                    self.vacant.remove(&handle);
                }
                continue;
            }

            let Some(run) = prepared.remove(&handle) else {
                // Named twice in the change list: its run is written already.
                continue;
            };
            if self.write_in_place(handle, &run, &mut inst_writes, reuse_cull) {
                continue;
            }
            *reuse_cull = None;
            if self.resize_tail(handle, &run, changes.len(), &mut inst_writes) {
                continue;
            }
            if !self.append_run(handle, &run, new_handles_are_suffix, &mut inst_writes) {
                return false;
            }
        }

        let inst_writes = inst_writes.writes();
        if rebuild_is_cheaper(inst_writes.len(), self.inst_tail as u64) {
            return false;
        }
        write_all(queue, &self.inst_buf, &inst_writes);
        preserve_hidden || self.tombstoned <= self.inst_tail / 2
    }

    /// What every changed handle that still draws is written with. `None` when
    /// a slab would change its size where it cannot.
    fn prepare_runs(
        &self,
        changes: &[(Handle, ChangeKind)],
        runs: &FxHashMap<Handle, Vec<&WireModel>>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> Option<FxHashMap<Handle, PreparedPackedPatchRun>> {
        let mut prepared: FxHashMap<Handle, PreparedPackedPatchRun> = FxHashMap::default();
        for &(handle, kind) in changes {
            let run = runs.get(&handle).map(Vec::as_slice).unwrap_or(&[]);
            if matches!(kind, ChangeKind::Removed) || run.is_empty() {
                continue;
            }
            let mut insts = Vec::new();
            for &wire in run {
                let draw_depth = if self.mesh_edge {
                    0.0
                } else {
                    wire_draw_depth(wire, depth_map)
                };
                insts.extend(emit_wire_packed(wire, wire.color, draw_depth));
            }
            let inst_len = insts.len() as u32;
            if matches!(kind, ChangeKind::Modified) {
                let known = self.slabs.get(&handle).or_else(|| self.vacant.get(&handle));
                let shape_changed = known.is_some_and(|slab| slab.inst_len != inst_len);
                let can_resize_tail = self.slabs.get(&handle).is_some_and(|slab| {
                    can_resize_packed_terminal_slab(
                        slab,
                        self.inst_tail,
                        self.inst_cap,
                        inst_len,
                        changes.len(),
                    )
                });
                if shape_changed && !can_resize_tail {
                    return None;
                }
            }
            prepared.insert(
                handle,
                PreparedPackedPatchRun {
                    insts,
                    base_depth: if self.mesh_edge {
                        0.0
                    } else {
                        depth_map.get(&handle.value()).map_or(0.0, |depth| depth[0])
                    },
                    bounds: run_bounds(run),
                    order_sensitive: order_sensitive(run, depth_map),
                },
            );
        }
        Some(prepared)
    }

    /// As [`WireArena::write_in_place`].
    fn write_in_place(
        &mut self,
        handle: Handle,
        run: &PreparedPackedPatchRun,
        inst_writes: &mut WriteBatch,
        reuse_cull: &mut Option<WireCullView>,
    ) -> bool {
        let inst_len = run.insts.len() as u32;
        let same = |slab: &Slab| slab.inst_len == inst_len;
        if !self.slabs.contains_key(&handle) && self.vacant.get(&handle).is_some_and(same) {
            if let Some(slab) = self.vacant.remove(&handle) {
                *reuse_cull = None;
                self.tombstoned = self.tombstoned.saturating_sub(slab.inst_len);
                self.slabs.insert(handle, slab);
            }
        }
        let Some(slab) = self.slabs.get_mut(&handle).filter(|slab| same(slab)) else {
            return false;
        };
        Self::write_insts(inst_writes, slab.inst_off, &run.insts);
        WireCullView::check_patch(reuse_cull, slab, run.bounds);
        slab.base_depth = run.base_depth;
        slab.bounds = run.bounds;
        true
    }

    /// As [`WireArena::resize_tail`].
    fn resize_tail(
        &mut self,
        handle: Handle,
        run: &PreparedPackedPatchRun,
        change_count: usize,
        inst_writes: &mut WriteBatch,
    ) -> bool {
        let inst_len = run.insts.len() as u32;
        let Some(slab) = self.slabs.get_mut(&handle).filter(|slab| {
            can_resize_packed_terminal_slab(
                slab,
                self.inst_tail,
                self.inst_cap,
                inst_len,
                change_count,
            )
        }) else {
            return false;
        };
        Self::write_insts(inst_writes, slab.inst_off, &run.insts);
        self.inst_tail = slab.inst_off + inst_len;
        slab.inst_len = inst_len;
        slab.base_depth = run.base_depth;
        slab.bounds = run.bounds;
        self.order_sensitive |= run.order_sensitive;
        true
    }

    /// As [`WireArena::append_run`].
    fn append_run(
        &mut self,
        handle: Handle,
        run: &PreparedPackedPatchRun,
        new_handles_are_suffix: bool,
        inst_writes: &mut WriteBatch,
    ) -> bool {
        let inst_len = run.insts.len() as u32;
        let is_new = !self.slabs.contains_key(&handle);
        let preserves_submission_order = is_new && new_handles_are_suffix;
        if (self.order_sensitive || run.order_sensitive || self.mesh_edge)
            && !preserves_submission_order
        {
            return false;
        }
        if self.inst_tail + inst_len > self.inst_cap {
            return false;
        }
        self.vacant.remove(&handle);
        if let Some(slab) = self.slabs.remove(&handle) {
            let blanks = vec![blank_packed_instance(); slab.inst_len as usize];
            Self::write_insts(inst_writes, slab.inst_off, &blanks);
            self.tombstoned += slab.inst_len;
        }
        let inst_off = self.inst_tail;
        Self::write_insts(inst_writes, inst_off, &run.insts);
        self.inst_tail += inst_len;
        self.slabs.insert(
            handle,
            Slab {
                inst_off,
                inst_len,
                const_off: 0,
                const_len: 0,
                bounds: run.bounds,
                base_depth: run.base_depth,
                content: 0,
                geometry: 0,
            },
        );
        self.order_sensitive |= run.order_sensitive;
        true
    }

    pub(super) fn wire_gpus(&self) -> Vec<WireGpu> {
        if self.inst_tail == 0 {
            return Vec::new();
        }
        vec![WireGpu {
            instance_buffer: self.inst_buf.clone(),
            first_instance: 0,
            instance_count: self.inst_tail,
            is_3d_mesh_edge: self.mesh_edge,
            const_bind_group: None,
            const_buffer: None,
        }]
    }

    pub(super) fn wire_gpus_visible(
        &self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) -> Vec<WireGpu> {
        if self.inst_tail == 0 {
            return Vec::new();
        }
        self.cull_index
            .get_or_init(|| WireCullIndex::new(self.slabs.values().map(cull_slab)))
            .visible(view_rot, eye, clip_w, clip_h)
            .into_iter()
        .map(|(start, end)| WireGpu {
            instance_buffer: self.inst_buf.clone(),
            first_instance: start,
            instance_count: end - start,
            is_3d_mesh_edge: self.mesh_edge,
            const_bind_group: None,
            const_buffer: None,
        })
        .collect()
    }
}
