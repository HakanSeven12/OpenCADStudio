//! Which stretches of an arena a view draws.

use super::*;

/// One entity slab as the camera cull sees it: its instance range and the
/// world bounds of the wires it holds.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireCullSlab {
    pub inst_off: u32,
    pub inst_len: u32,
    pub aabb: [f32; 4],
    pub z: [f32; 2],
}

pub(super) fn cull_slab(slab: &Slab) -> WireCullSlab {
    WireCullSlab {
        inst_off: slab.inst_off,
        inst_len: slab.inst_len,
        aabb: slab.bounds.aabb,
        z: slab.bounds.z,
    }
}

pub(super) fn slab_range(slab: &Slab) -> (u32, u32) {
    (slab.inst_off, slab.inst_off + slab.inst_len)
}

/// Slabs per cull chunk: on 600k POINT a few thousand bounds tests per camera
/// move instead of 600k, while a chunk on the view's edge tests few slabs.
const WIRE_CULL_CHUNK: usize = 256;

/// The camera cull's view of an arena: its slabs in submission order, grouped
/// into chunks of consecutive slabs with the bounds of all of them.
///
/// A chunk wholly off screen is skipped and one wholly on screen keeps every
/// slab without testing them; only a chunk across the view's edge tests its
/// slabs one by one. The slabs inside a chunk's bounds answer as the chunk
/// does, so the ranges match a per-slab cull exactly, at a cost that follows
/// the chunks rather than the entities (#4429). The instance buffer keeps its
/// order: draw order is untouched.
#[doc(hidden)]
#[derive(Debug)]
pub struct WireCullIndex {
    pub(super) slabs: Vec<WireCullSlab>,
    /// Each chunk's slabs joined where they touch.
    pub(super) runs: Vec<(u32, u32)>,
    pub(super) chunks: Vec<WireCullChunk>,
}

#[derive(Debug)]
pub(super) struct WireCullChunk {
    slabs: std::ops::Range<usize>,
    runs: std::ops::Range<usize>,
    bounds: RunBounds,
}

impl WireCullIndex {
    pub fn new(slabs: impl Iterator<Item = WireCullSlab>) -> Self {
        let mut slabs: Vec<WireCullSlab> = slabs.filter(|slab| slab.inst_len > 0).collect();
        slabs.sort_unstable_by_key(|slab| slab.inst_off);
        let mut runs: Vec<(u32, u32)> = Vec::new();
        let mut chunks = Vec::with_capacity(slabs.len().div_ceil(WIRE_CULL_CHUNK));
        for (index, group) in slabs.chunks(WIRE_CULL_CHUNK).enumerate() {
            let first_run = runs.len();
            let mut aabb = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
            let mut z = [f32::INFINITY, f32::NEG_INFINITY];
            let mut bounded = true;
            for slab in group {
                let range = (slab.inst_off, slab.inst_off + slab.inst_len);
                let joins = runs.len() > first_run && runs.last().is_some_and(|last| last.1 == range.0);
                match runs.last_mut() {
                    Some(last) if joins => last.1 = range.1,
                    _ => runs.push(range),
                }
                bounded &= slab.aabb.iter().chain(&slab.z).all(|value| value.is_finite());
                aabb = [
                    aabb[0].min(slab.aabb[0]),
                    aabb[1].min(slab.aabb[1]),
                    aabb[2].max(slab.aabb[2]),
                    aabb[3].max(slab.aabb[3]),
                ];
                z = [z[0].min(slab.z[0]), z[1].max(slab.z[1])];
            }
            if !bounded {
                // A slab with no finite bounds is kept by every view; so is
                // its chunk, whose slabs are then tested one by one.
                aabb = [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];
                z = [0.0, 0.0];
            }
            let start = index * WIRE_CULL_CHUNK;
            chunks.push(WireCullChunk {
                slabs: start..start + group.len(),
                runs: first_run..runs.len(),
                bounds: RunBounds { aabb, z },
            });
        }
        Self { slabs, runs, chunks }
    }

    /// [`visible_wire_ranges`] over the indexed slabs.
    pub fn visible(
        &self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) -> Vec<(u32, u32)> {
        self.visible_around(&[], view_rot, eye, clip_w, clip_h)
    }

    /// [`visible_wire_ranges_around`] over the indexed slabs, of which those at
    /// `barriers` are hidden: a view with frozen layers costs what its hidden
    /// slabs do, not a test of every slab on every camera move (#6142).
    pub fn visible_around(
        &self,
        barriers: &[(u32, u32)],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) -> Vec<(u32, u32)> {
        use crate::par::prelude::*;
        let view = WireCullView::new(view_rot, eye, clip_w, clip_h);
        let parts: Vec<Vec<(u32, u32)>> = self
            .chunks
            .par_iter()
            .map(|chunk| {
                if view.offscreen(chunk.bounds) {
                    Vec::new()
                } else if view.onscreen(chunk.bounds) {
                    self.runs[chunk.runs.clone()].to_vec()
                } else {
                    self.slabs[chunk.slabs.clone()]
                        .iter()
                        .filter(|slab| {
                            !view.offscreen(RunBounds {
                                aabb: slab.aabb,
                                z: slab.z,
                            })
                        })
                        .map(|slab| (slab.inst_off, slab.inst_off + slab.inst_len))
                        .collect()
                }
            })
            .collect();
        // Chunks follow the buffer, so the parts come out sorted by offset.
        merge_wire_ranges(without(parts.into_iter().flatten().collect(), barriers), barriers)
    }
}

/// `ranges` without what `barriers` cover, both sorted.
fn without(ranges: Vec<(u32, u32)>, barriers: &[(u32, u32)]) -> Vec<(u32, u32)> {
    if barriers.is_empty() {
        return ranges;
    }
    let mut left = Vec::with_capacity(ranges.len() + barriers.len());
    let mut next = 0;
    for (mut start, end) in ranges {
        while barriers.get(next).is_some_and(|barrier| barrier.1 <= start) {
            next += 1;
        }
        // The last of them can reach into the range after this one.
        let inside = barriers[next..].iter().take_while(|barrier| barrier.0 < end);
        for &(from, to) in inside {
            if start < from {
                left.push((start, from));
            }
            start = start.max(to);
        }
        if start < end {
            left.push((start, end));
        }
    }
    left
}

/// Ranges of the instance buffer that can reach the viewport, merged and capped
/// so the draw stays a handful of calls. Slabs are visited in map order and the
/// survivors sorted by offset, so the returned ranges keep submission order.
#[doc(hidden)]
pub fn visible_wire_ranges(
    slabs: impl Iterator<Item = WireCullSlab>,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> Vec<(u32, u32)> {
    visible_wire_ranges_around(slabs, &[], view_rot, eye, clip_w, clip_h)
}

/// [`visible_wire_ranges`] that never closes a gap over one of `barriers`
/// (sorted instance ranges a view hides: its frozen layers' slabs).
pub fn visible_wire_ranges_around(
    slabs: impl Iterator<Item = WireCullSlab>,
    barriers: &[(u32, u32)],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> Vec<(u32, u32)> {
    use crate::par::prelude::*;
    let view = WireCullView::new(view_rot, eye, clip_w, clip_h);
    // One test per entity; a million-instance drawing has ~100k of them, so
    // they are tested side by side (each viewport culls on every view change).
    let slabs: Vec<WireCullSlab> = slabs.filter(|slab| slab.inst_len > 0).collect();
    let mut ranges: Vec<(u32, u32)> = slabs
        .par_iter()
        .filter(|slab| {
            !view.offscreen(RunBounds {
                aabb: slab.aabb,
                z: slab.z,
            })
        })
        .map(|slab| (slab.inst_off, slab.inst_off + slab.inst_len))
        .collect();
    ranges.sort_unstable_by_key(|range| range.0);
    merge_wire_ranges(ranges, barriers)
}

/// Visible instance ranges, sorted by offset, joined where they touch and
/// capped so the draw stays a handful of calls; a gap over one of `barriers`
/// is never closed.
fn merge_wire_ranges(ranges: Vec<(u32, u32)>, barriers: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some((_, previous_end)) = merged.last_mut() {
            if *previous_end == start {
                *previous_end = end;
                continue;
            }
        }
        merged.push((start, end));
    }

    // Cap CPU draw-call overhead on pathologically interleaved draw order by
    // closing the smallest gaps first. Merging fixed-size chunks end to end
    // drew most of the invisible drawing back in once the visible entities
    // were scattered through the buffer (zoomed out, or a viewport showing a
    // corner of a big sheet).
    const MAX_RANGES: usize = 256;
    if merged.len() > MAX_RANGES {
        let blocked = |start: u32, end: u32| {
            let at = barriers.partition_point(|barrier| barrier.1 <= start);
            barriers.get(at).is_some_and(|barrier| barrier.0 < end)
        };
        let mut gaps: Vec<(u32, usize)> = merged
            .windows(2)
            .enumerate()
            .map(|(index, pair)| {
                let gap = pair[1].0 - pair[0].1;
                (if blocked(pair[0].1, pair[1].0) { u32::MAX } else { gap }, index)
            })
            .collect();
        let close = merged.len() - MAX_RANGES;
        gaps.select_nth_unstable(close - 1);
        let mut joined = vec![false; merged.len()];
        for &(gap, index) in &gaps[..close] {
            joined[index] = gap != u32::MAX;
        }
        let mut capped: Vec<(u32, u32)> = Vec::with_capacity(MAX_RANGES);
        let mut open = merged[0];
        for (index, &range) in merged.iter().enumerate().skip(1) {
            if joined[index - 1] {
                open.1 = range.1;
            } else {
                capped.push(open);
                open = range;
            }
        }
        capped.push(open);
        merged = capped;
    }
    merged
}
