//! A temporary, world-space line set for very large 2D overlays. It is
//! built from the same ordered (including frozen layer overrides) source as
//! the upload windows, but independent of any one padded rectangle. A change
//! to the overlay cache key also discards a pending or completed plan.

use super::{OverlayOrder, OverlayWindow, WireModel};
use crate::scene::pipeline::wire_gpu::{visit_block_leaves, BlockRef};
use glam::DVec3;
use iced::time::Instant;
use rustc_hash::FxHashSet;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, OnceLock,
};

const MIN_WIRES: usize = 65_536;
const MAX_VERTICES: usize = 480_000;
const MAX_WIRES: usize = 96_000;
const QUIET_MS: u128 = 300;

#[derive(Default)]
pub(super) struct Motion {
    last: Option<OverlayWindow>,
    moved: Option<Instant>,
    ready: Option<Arc<OnceLock<Plan>>>,
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub(super) id: u64,
    pub(super) wires: Arc<Vec<WireModel>>,
    spacing: f64,
}

pub(super) fn eligible(order: &OverlayOrder) -> bool {
    !cfg!(target_arch = "wasm32")
        && order.own.len() + order.shared.iter().map(Vec::len).sum::<usize>() >= MIN_WIRES
}

impl Motion {
    pub(super) fn id(&self) -> Option<u64> {
        Some(self.ready.as_ref()?.get()?.id)
    }

    pub(super) fn started(&self) -> bool {
        self.ready.is_some()
    }

    pub(super) fn prepare(
        &mut self,
        view: OverlayWindow,
        source: &Arc<Vec<WireModel>>,
        order: &OverlayOrder,
    ) {
        // Remember the attempt even on a fallback path: in particular do
        // not rebuild a styled source on every redraw of a small viewport.
        let ready = self.ready.get_or_insert_with(Default::default);
        if !eligible(order) || order.bytes() > 8 << 20 {
            return;
        }

        // Do not queue a whole sheet of work or keep an evicted drawing
        // alive. A view without a worker continues with normal windows.
        static RUNNING: AtomicUsize = AtomicUsize::new(0);
        struct Ticket;
        impl Drop for Ticket {
            fn drop(&mut self) {
                RUNNING.fetch_sub(1, Ordering::Relaxed);
            }
        }
        let busy = RUNNING.fetch_add(1, Ordering::Relaxed);
        let ticket = Ticket;
        if busy >= 2 {
            return;
        }
        let target = Arc::downgrade(ready);
        let source = Arc::clone(source);
        let slots: Vec<_> = order
            .shared
            .iter()
            .flatten()
            .chain(&order.own)
            .copied()
            .collect();
        let worker = std::thread::Builder::new()
            .name("plan-lines".into())
            .spawn(move || {
                let _ticket = ticket;
                let start = Instant::now();
                let mut spacing = view.world_per_pixel;
                // Each failed pass stops at the budget, even for one huge
                // polyline. Never publish a prefix of a drawing.
                for _ in 0..12 {
                    let mut lines = Lines::new(spacing);
                    for chunk in slots.chunks(512) {
                        if target.strong_count() == 0 {
                            return;
                        }
                        for &slot in chunk {
                            let wire = &source[slot];
                            if wire.display_visible && !wire.snap_only {
                                visit_block_leaves(wire, |leaf| lines.push(leaf));
                            }
                            if lines.full() {
                                break;
                            }
                        }
                        if lines.full() {
                            break;
                        }
                    }
                    if !lines.full() {
                        if let Some(sink) = target.upgrade().filter(|_| !lines.wires.is_empty()) {
                            if crate::perf::enabled() {
                                crate::perf_record!(
                                    "[perf] plan-lines wires={} vertices={} spacing={} build={}ms",
                                    lines.wires.len(),
                                    lines.vertices,
                                    spacing,
                                    start.elapsed().as_millis()
                                );
                            }
                            let _ = sink.set(Plan {
                                id: crate::scene::WIRE_CONTENT_GEN
                                    .fetch_add(1, Ordering::Relaxed)
                                    .rotate_left(32),
                                wires: Arc::new(lines.wires),
                                spacing,
                            });
                        }
                        return;
                    }
                    spacing *= 2.0;
                }
            });
        if worker.is_ok() {
            self.last = Some(view);
        }
    }

    pub(super) fn for_view(
        &mut self,
        view: OverlayWindow,
        now: Instant,
        dragging: bool,
    ) -> Option<Plan> {
        let ready = self.ready.as_ref()?;
        if self.last.replace(view) != Some(view) {
            self.moved = Some(now);
        }
        let plan = ready.get()?;
        let last = self.moved?;
        if (!dragging && now.duration_since(last).as_millis() >= QUIET_MS)
            || plan.spacing > view.world_per_pixel * 10.0
        {
            return None;
        }
        Some(plan.clone())
    }
}

/// Retain actual vertices and the endpoints of every strip. Keep only a
/// representative of tiny features sharing a cell. In particular, never
/// connect the ends across two runs, across blocks or across NaN pen lifts.
struct Lines {
    spacing: f64,
    tiny: FxHashSet<(i64, i64)>,
    wires: Vec<WireModel>,
    vertices: usize,
    points: Vec<[f64; 3]>,
}

impl Lines {
    fn new(spacing: f64) -> Self {
        Self {
            spacing,
            tiny: FxHashSet::default(),
            wires: Vec::new(),
            vertices: 0,
            points: Vec::new(),
        }
    }

    fn full(&self) -> bool {
        self.vertices >= MAX_VERTICES || self.wires.len() >= MAX_WIRES
    }

    fn push(&mut self, leaf: BlockRef<'_>) {
        let wire = leaf.wire;
        if self.full()
            || !wire.display_visible
            || wire.snap_only
            || wire.point_marker.is_some()
            || wire.points.len() < 2
        {
            return;
        }
        let placed = |i| {
            let p = wire.point_world(i, 0.0);
            let p = match leaf.linear {
                Some(rows) => DVec3::from_array(rows.map(|r| DVec3::from_array(r).dot(p))),
                None => p,
            };
            p + DVec3::from_array(leaf.delta)
        };
        let mut start = 0;
        while start < wire.points.len() {
            let first = placed(start);
            start += 1;
            if !first.is_finite() {
                continue;
            }
            let mut last = first;
            let mut end = first;
            let mut farthest = first;
            let before = self.points.len();
            while start < wire.points.len() {
                let p = placed(start);
                start += 1;
                if !p.is_finite() {
                    break;
                }
                end = p;
                if self.points.len() == before
                    && p.distance_squared(first) > farthest.distance_squared(first)
                {
                    farthest = p;
                }
                if (p - last).truncate().abs().max_element() >= self.spacing {
                    if self.points.len() == before {
                        self.begin(first);
                    }
                    self.points.push(p.to_array());
                    last = p;
                    if self.vertices + self.points.len() >= MAX_VERTICES {
                        self.vertices = MAX_VERTICES;
                        return;
                    }
                }
            }
            if self.points.len() == before {
                let cell = first.truncate() / self.spacing;
                if first == farthest
                    || !self
                        .tiny
                        .insert((cell.x.floor() as i64, cell.y.floor() as i64))
                {
                    continue;
                }
                self.begin(first);
                if first == end {
                    self.points.push(farthest.to_array());
                    last = farthest;
                }
            }
            if last != end {
                self.points.push(end.to_array());
            }
            if self.vertices + self.points.len() >= MAX_VERTICES {
                self.vertices = MAX_VERTICES;
                return;
            }
        }
        if self.points.is_empty() {
            return;
        }
        self.vertices += self.points.len();
        let mut out = WireModel::solid_f64_named(
            leaf.named().name.clone(),
            std::mem::take(&mut self.points),
            wire.color,
            false,
        );
        out.bg_adapt = wire.bg_adapt.clone();
        out.line_weight_px = wire.line_weight_px;
        out.world_width = wire.world_width;
        out.set_depth_override(wire.depth_override().map(|rank| rank + leaf.depth_delta));
        self.wires.push(out);
    }

    fn begin(&mut self, p: DVec3) {
        if !self.points.is_empty() {
            self.points.push([f64::NAN; 3]);
        }
        self.points.push(p.to_array());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn line(points: Vec<[f64; 3]>) -> WireModel {
        WireModel::solid_f64("42".into(), points, [1.0; 4], false)
    }

    #[test]
    fn pen_lifts_and_precise_instance_coordinates_survive() {
        let wire = line(vec![
            [0.25, 0.0, 0.0],
            [1.25, 0.0, 0.0],
            [f64::NAN; 3],
            [2.25, 0.0, 0.0],
            [4.25, 0.0, 0.0],
        ]);
        let mut lines = Lines::new(0.5);
        let turn = [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]];
        lines.push(BlockRef {
            linear: Some(&turn),
            delta: [0., 50_000_000., 0.],
            ..BlockRef::from(&wire)
        });
        let result = &lines.wires[0];
        assert_eq!(result.points.len(), 5);
        assert!(result.points[2][0].is_nan());
        assert_eq!(result.point_world(0, 0.).y, 50_000_000.25);
        assert_eq!(result.point_world(4, 0.).y, 50_000_004.25);
    }

    #[test]
    fn small_closed_symbols_are_represented_once_per_cell() {
        let wire = line(vec![[0.; 3], [0.1; 3], [0.; 3]]);
        let mut lines = Lines::new(1.0);
        lines.push(BlockRef::from(&wire));
        lines.push(BlockRef::from(&wire));
        lines.push(BlockRef {
            delta: [2., 0., 0.],
            ..BlockRef::from(&wire)
        });
        assert_eq!(lines.wires.len(), 2);
        assert_eq!(lines.vertices, 6);
    }

    #[test]
    fn hidden_lines_and_snap_only_geometry_stay_out_of_motion() {
        let mut wire = line(vec![[0.; 3], [1.; 3]]);
        let mut lines = Lines::new(0.5);
        wire.display_visible = false;
        lines.push(BlockRef::from(&wire));
        wire.display_visible = true;
        wire.snap_only = true;
        lines.push(BlockRef::from(&wire));
        assert!(lines.wires.is_empty());
    }

    #[test]
    fn only_a_moving_overview_can_use_the_temporary_lines() {
        let first = OverlayWindow::for_view(&super::super::plan_for_upload_test()).unwrap();
        let mut motion = Motion {
            last: Some(first),
            ready: Some(Arc::new(OnceLock::from(Plan {
                id: 1,
                spacing: first.world_per_pixel,
                wires: Arc::default(),
            }))),
            moved: None,
        };
        let now = Instant::now();
        assert!(motion.for_view(first, now, false).is_none());
        let next = first.padded();
        assert!(motion.for_view(next, now, false).is_some());
        assert!(motion
            .for_view(next, now + Duration::from_millis(QUIET_MS as u64), false)
            .is_none());
        assert!(motion
            .for_view(next, now + Duration::from_secs(1), true)
            .is_some());
        let mut detail = first;
        detail.world_per_pixel /= 100.;
        assert!(motion.for_view(detail, now, false).is_none());
    }
}
