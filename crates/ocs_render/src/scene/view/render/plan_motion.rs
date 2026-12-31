//! A temporary, world-space line set for very large 2D overlays. It is
//! built from the same ordered (including frozen layer overrides) source as
//! the upload windows, but independent of any one padded rectangle. A change
//! to the overlay cache key also discards a pending or completed plan.

use super::{OverlayIndex, OverlayOrder, OverlayPart, OverlayWindow, WireModel};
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
// Only prepare a new exact window after a pause in the input stream.
// A resident one can be drawn immediately after a shorter quiet period.
const PREPARE_MS: u128 = 45;
// Keep the exact pass beyond the native 130 ms navigation LOD interval.
const SMALL_RESIDENT_MS: u128 = 135;
const RESIDENT_MS: u128 = 145;
const QUIET_MS: u128 = 280;
// Even a resident overview can be expensive to draw. Do not start a
// full GPU pass in the short gap between successive zoom-out ticks.
const OVERVIEW_MS: u128 = 420;
const FALLBACK_MS: u128 = 420;
// Use the measured output size only for a completed visibility job.
// A large prepared window still gets the full quiet period.
const SMALL_DETAIL_MS: u128 = 165;
const MEDIUM_DETAIL_MS: u128 = 200;
const MODEL_OVERVIEW_MS: u128 = 280;

pub(super) struct Detail {
    pub wires: Vec<WireModel>,
    pub parts: Vec<OverlayPart>,
    pub omitted: Option<Vec<usize>>,
}

/// The cache entry already identifies the document generation and the
/// viewport. Also check the precise source allocation and camera bounds
/// before consuming an independently prepared visibility result.
struct Restore {
    source: std::sync::Weak<Vec<WireModel>>,
    window: OverlayWindow,
    job: std::thread::JoinHandle<Detail>,
    // A scheduling hint only. The actual result still requires a finished
    // worker and an exact source and window match.
    count: Arc<AtomicUsize>,
}

impl Restore {
    fn start(
        wires: &Arc<Vec<WireModel>>,
        order: &Arc<OverlayOrder>,
        window: OverlayWindow,
        tile: bool,
    ) -> Option<Self> {
        // Superseded jobs can finish after the next camera move. Bound
        // their total memory and never queue a backlog behind a gesture.
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if cfg!(target_arch = "wasm32") || BUSY.swap(true, Ordering::Acquire) {
            return None;
        }
        struct Ticket;
        impl Drop for Ticket {
            fn drop(&mut self) {
                BUSY.store(false, Ordering::Release);
            }
        }
        let ticket = Ticket;
        let source = Arc::downgrade(wires);
        let wires = Arc::clone(wires);
        let order = Arc::clone(order);
        let count = Arc::new(AtomicUsize::new(usize::MAX));
        let size = Arc::clone(&count);
        let job = std::thread::Builder::new()
            .name("plan-detail".into())
            .spawn(move || {
                let _ticket = ticket;
                let mut omitted = Some(Vec::new());
                let (wires, parts) =
                    order.collect_visible(&wires, Some(window), &mut omitted, tile);
                size.store(wires.len(), Ordering::Relaxed);
                Detail {
                    wires,
                    parts,
                    omitted,
                }
            })
            .ok()?;
        Some(Self {
            source,
            window,
            job,
            count,
        })
    }

    fn matches(&self, wires: &Arc<Vec<WireModel>>, window: OverlayWindow) -> bool {
        self.source.as_ptr() == Arc::as_ptr(wires) && self.window == window
    }
}

#[derive(Default)]
pub(super) struct Motion {
    last: Option<OverlayWindow>,
    moved: Option<Instant>,
    ready: Option<Arc<OnceLock<Plan>>>,
    // At most one close-up of this ordered source, never a trail of tiles.
    close: Option<(OverlayWindow, Arc<OnceLock<Plan>>)>,
    restore: Option<Restore>,
    zooming_out: bool,
    model_tile: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub(super) id: u64,
    pub(super) wires: Arc<Vec<WireModel>>,
    spacing: f64,
}

impl Plan {
    fn covers(&self, view: OverlayWindow) -> bool {
        self.spacing <= view.world_per_pixel * 10.0
    }
}

pub(super) fn eligible(order: &OverlayOrder) -> bool {
    !cfg!(target_arch = "wasm32")
        && order.own.len() + order.shared.iter().map(Vec::len).sum::<usize>() >= MIN_WIRES
}

impl Motion {
    fn plan(&self, view: OverlayWindow) -> Option<&Plan> {
        let overview = self.ready.as_ref()?.get()?;
        // Keep the currently uploaded close-up across small reversals at
        // the overview threshold. Do not upload the whole overview again
        // until the local window actually stops covering the view.
        if let Some((region, slot)) = &self.close {
            if let Some(plan) = slot.get().filter(|p| region.covers(view) && p.covers(view)) {
                return Some(plan);
            }
        }
        overview.covers(view).then_some(overview)
    }

    pub(super) fn id(&self) -> Option<u64> {
        Some(self.plan(self.last?)?.id)
    }

    pub(super) fn started(&self) -> bool {
        self.ready.is_some()
    }

    pub(super) fn prepare(
        &mut self,
        view: OverlayWindow,
        source: &Arc<Vec<WireModel>>,
        order: &Arc<OverlayOrder>,
        model_tile: bool,
    ) {
        self.model_tile = model_tile;
        // Remember the attempt even on a fallback path: in particular do
        // not rebuild a styled source on every redraw of a small viewport.
        let ready = self.ready.get_or_insert_with(Default::default);
        if !eligible(order) || order.bytes() > 8 << 20 {
            return;
        }

        if Self::build(ready, view, source, order, None) {
            self.last = Some(view);
        }
    }

    /// The whole drawing cannot stay within the line budget at every
    /// magnification. Build from the same immutable source, never from a
    /// clipped GPU upload. While this runs, use ordinary exact windows.
    pub(super) fn prepare_close(
        &mut self,
        view: OverlayWindow,
        source: &Arc<Vec<WireModel>>,
        order: &Arc<OverlayOrder>,
    ) {
        let Some(overview) = self.ready.as_ref().and_then(|slot| slot.get()) else {
            return;
        };
        if let Some((region, slot)) = &self.close {
            if region.covers(view) {
                match slot.get() {
                    Some(plan) if plan.covers(view) => return,
                    // While a worker is still running, allow moderate
                    // zooms. Once finished, use the actual precision.
                    None if !overview.covers(view)
                        && view.world_per_pixel * 3.0 >= region.world_per_pixel =>
                    {
                        return
                    }
                    _ => {}
                }
            }
        }
        self.close = None;
        if overview.covers(view) {
            return;
        }
        let region = view.padded();
        let slot = Arc::new(OnceLock::new());
        if Self::build(&slot, view, source, order, Some(region)) {
            self.close = Some((region, slot));
        }
    }

    fn build(
        ready: &Arc<OnceLock<Plan>>,
        view: OverlayWindow,
        source: &Arc<Vec<WireModel>>,
        order: &Arc<OverlayOrder>,
        region: Option<OverlayWindow>,
    ) -> bool {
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
            return false;
        }
        let target = Arc::downgrade(ready);
        let source = Arc::clone(source);
        let order = Arc::clone(order);
        let worker = std::thread::Builder::new()
            .name("plan-lines".into())
            .spawn(move || {
                let _ticket = ticket;
                let start = Instant::now();
                // No index on sheets or on views that only need the
                // overview. Never initialize or wait for it on the UI thread.
                if region.is_some() && target.strong_count() > 0 {
                    order.index.get_or_init(|| OverlayIndex::build(&source));
                }
                let index = order.index.get().and_then(Option::as_ref);
                let mut test = OverlayIndex::test(index, &source, region);
                let mut slots = Vec::new();
                for &slot in order.shared.iter().flatten().chain(&order.own) {
                    if target.strong_count() == 0 {
                        return;
                    }
                    if test(slot) {
                        slots.push(slot);
                    }
                }
                let mut spacing = if region.is_some() {
                    view.world_per_pixel * 2.0
                } else {
                    view.world_per_pixel
                };
                // Each failed pass stops at the budget, even for one huge
                // polyline. Never publish a prefix of a drawing.
                for _ in 0..20 {
                    if region.is_some() && spacing > view.world_per_pixel * 10.0 {
                        return;
                    }
                    let mut lines = Lines::new(spacing);
                    lines.region = region;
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
                                    "[perf] plan-lines wires={} vertices={} spacing={} build={}ms local={}",
                                    lines.wires.len(),
                                    lines.vertices,
                                    spacing,
                                    start.elapsed().as_millis(),
                                    region.is_some()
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
                    // Avoid jumping past the useful resolution of medium
                    // zooms. Neither per-plan memory limit changes.
                    spacing *= 1.5;
                }
            });
        worker.is_ok()
    }

    /// Once the overview stops moving, a fourfold zoom leaves at most
    /// 1/16 of its former area on screen. Avoid drawing a whole resident
    /// plan for this close-up. Keep the usual 8x hysteresis during input
    /// and on views too precise to have a motion preview.
    pub(super) fn tighten_after_preview(
        &self,
        held: OverlayWindow,
        view: OverlayWindow,
        count: usize,
    ) -> bool {
        count >= 2 * MIN_WIRES
            && held.world_per_pixel > 4.0 * view.world_per_pixel
            && self.last == Some(view)
            && self.moved.is_some()
            && self
                .ready
                .as_ref()
                .and_then(|slot| slot.get())
                .is_some_and(|plan| plan.covers(view))
    }

    /// On a jump beyond twice the cached model scale, the usual margin
    /// can upload four screens of geometry just before the next wheel tick.
    /// Narrow it only for a large partial window. Keep the usual reuse
    /// margin for small windows and near-full plans: in the latter case
    /// trimming a few outliers can force another almost full upload.
    pub(super) fn detail_window(
        &self,
        view: OverlayWindow,
        expanded_from: Option<usize>,
        total: usize,
    ) -> OverlayWindow {
        if expanded_from.is_some_and(|count| count >= 2 * MIN_WIRES && count < total / 2)
            && self.model_tile
            && self.zooming_out
            && self.last == Some(view)
            && self.plan(view).is_some()
        {
            view.with_margin(0.125)
        } else {
            view.padded()
        }
    }

    pub(super) fn prepare_detail(
        &mut self,
        now: Instant,
        view: OverlayWindow,
        wires: &Arc<Vec<WireModel>>,
        order: &Arc<OverlayOrder>,
        tile: bool,
        expanded_from: Option<usize>,
    ) {
        // A jump beyond twice the cached scale can already cost more
        // than the quiet period in the first frame. Start culling now,
        // but debounce the smaller misses during a sequence of ticks.
        if self.restore.is_none()
            && (expanded_from.is_some()
                || self
                    .moved
                    .is_some_and(|t| now.duration_since(t).as_millis() >= PREPARE_MS))
        {
            let window = self.detail_window(view, expanded_from, wires.len());
            self.restore = Restore::start(wires, order, window, tile);
        }
    }

    pub(super) fn take_detail(
        &mut self,
        wires: &Arc<Vec<WireModel>>,
        window: OverlayWindow,
    ) -> Option<Detail> {
        let work = self.restore.take()?;
        // Never wait on an unfinished worker on the render path.
        if !work.matches(wires, window) || !work.job.is_finished() {
            return None;
        }
        work.job.join().ok()
    }

    pub(super) fn cancel_detail(&mut self) {
        self.restore = None;
    }

    // A large zoom-out can be expensive even when all buffers are
    // resident. Preserve the long gap for sheets and the biggest plans.
    fn quiet_ms(&self, resident: Option<usize>) -> u128 {
        if let Some(count) = resident {
            if self.zooming_out && count >= MIN_WIRES {
                if self.model_tile && count < 4 * MIN_WIRES {
                    return MODEL_OVERVIEW_MS;
                }
                return OVERVIEW_MS;
            }
            // A large resident pass can still block the following wheel
            // tick, including on zoom-in. Shorten only the small case.
            return if count < MIN_WIRES { SMALL_RESIDENT_MS } else { RESIDENT_MS };
        }
        let Some(work) = &self.restore else {
            return QUIET_MS;
        };
        if !work.job.is_finished() {
            return FALLBACK_MS;
        }
        self.prepared_ms(work.count.load(Ordering::Relaxed))
    }

    fn prepared_ms(&self, count: usize) -> u128 {
        if count < MIN_WIRES {
            SMALL_DETAIL_MS
        } else if self.model_tile && count < 3 * MIN_WIRES {
            MEDIUM_DETAIL_MS
        } else {
            QUIET_MS
        }
    }

    pub(super) fn for_view(
        &mut self,
        view: OverlayWindow,
        now: Instant,
        dragging: bool,
        resident_wires: Option<usize>,
    ) -> Option<Plan> {
        self.ready.as_ref()?;
        let previous = self.last.replace(view);
        if previous != Some(view) {
            self.zooming_out = previous.is_some_and(|p| p.world_per_pixel < view.world_per_pixel);
            self.moved = Some(now);
            self.restore = None;
        }
        let plan = self.plan(view)?;
        let last = self.moved?;
        let quiet = self.quiet_ms(resident_wires);
        if !dragging && now.duration_since(last).as_millis() >= quiet {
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
    region: Option<OverlayWindow>,
    tiny: FxHashSet<(i64, i64)>,
    wires: Vec<WireModel>,
    vertices: usize,
    points: Vec<[f64; 3]>,
}

impl Lines {
    fn new(spacing: f64) -> Self {
        Self {
            spacing,
            region: None,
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
        // A single strip can cross the whole site. Reject only segments
        // wholly beyond a common edge, in world space after all placement
        // transforms. Wide strokes and markers keep the ordinary treatment.
        let bounds = self
            .region
            .filter(|_| wire.world_width == 0.0 && wire.line_weight_px.abs() <= 8.0)
            .map(|w| w.draw_bounds(2.0));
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
                if let Some([x0, y0, x1, y1]) = bounds {
                    if (end.x < x0 && p.x < x0)
                        || (end.x > x1 && p.x > x1)
                        || (end.y < y0 && p.y < y0)
                        || (end.y > y1 && p.y > y1)
                    {
                        // Restart at p. begin() separates this strip from
                        // the next even if it comes back across the view.
                        start -= 1;
                        break;
                    }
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
    fn close_plan_requires_both_bounds_and_precision() {
        let mut camera = super::super::plan_view_tests::plan_for_upload_test();
        let view = OverlayWindow::for_view(&camera).unwrap();
        let slot = |id, spacing| {
            Arc::new(OnceLock::from(Plan {
                id,
                spacing,
                wires: Arc::default(),
            }))
        };
        let motion = Motion {
            ready: Some(slot(1, view.world_per_pixel * 12.0)),
            close: Some((view.padded(), slot(2, view.world_per_pixel * 3.0))),
            ..Default::default()
        };
        assert_eq!(motion.plan(view).unwrap().id, 2);
        let mut overlap = view;
        overlap.world_per_pixel *= 1.25;
        assert!(motion
            .ready
            .as_ref()
            .unwrap()
            .get()
            .unwrap()
            .covers(overlap));
        assert_eq!(motion.plan(overlap).unwrap().id, 2);
        let mut fine = view;
        fine.world_per_pixel /= 4.0;
        assert!(motion.plan(fine).is_none());
        camera.camera.target.x += 120.0;
        let shifted = OverlayWindow::for_view(&camera).unwrap();
        assert!(motion.plan(shifted).is_none());
        let mut broad = shifted;
        broad.world_per_pixel *= 2.0;
        assert_eq!(motion.plan(broad).unwrap().id, 1);
    }

    #[test]
    fn close_plan_preserves_crossings_but_not_offscreen_connections() {
        let view = OverlayWindow::for_view(&super::super::plan_view_tests::plan_for_upload_test()).unwrap();
        let mut lines = Lines::new(view.world_per_pixel);
        lines.region = Some(view.padded());
        let mut wire = line(vec![
            [-400., 0., 0.],
            [-300., 0., 0.],
            [300., 0., 0.],
            [300., 3., 0.],
            [-300., 3., 0.],
        ]);
        wire.world_width = 0.;
        lines.push(BlockRef::from(&wire));
        assert_eq!(lines.wires.len(), 1);
        assert_eq!(lines.vertices, 5);
        assert!(lines.wires[0].points[2][0].is_nan());
        assert_eq!(lines.wires[0].point_world(0, 0.).x, -300.);
        lines.push(BlockRef {
            delta: [0., 1000., 0.],
            ..BlockRef::from(&wire)
        });
        assert_eq!(lines.wires.len(), 1);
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
        let first = OverlayWindow::for_view(&super::super::plan_view_tests::plan_for_upload_test()).unwrap();
        let mut motion = Motion {
            last: Some(first),
            ready: Some(Arc::new(OnceLock::from(Plan {
                id: 1,
                spacing: first.world_per_pixel,
                wires: Arc::default(),
            }))),
            moved: None,
            ..Default::default()
        };
        let now = Instant::now();
        assert!(motion.for_view(first, now, false, None).is_none());
        let next = first.padded();
        assert!(motion.for_view(next, now, false, None).is_some());
        assert!(motion
            .for_view(
                next,
                now + Duration::from_millis(QUIET_MS as u64),
                false,
                None
            )
            .is_none());
        assert!(motion
            .for_view(next, now + Duration::from_secs(1), true, None)
            .is_some());
        let mut detail = first;
        detail.world_per_pixel /= 100.;
        assert!(motion.for_view(detail, now, false, None).is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn detail_restore_matches_normal_order_and_rejects_stale_inputs() {
        let camera = super::super::plan_view_tests::plan_for_upload_test();
        let view = OverlayWindow::for_view(&camera).unwrap();
        let window = view.padded();
        let outside = WireModel {
            aabb: [300., 0., 301., 1.],
            ..Default::default()
        };
        let crossing = WireModel {
            aabb: [-500., -1., 500., 1.],
            ..Default::default()
        };
        let wires = Arc::new(vec![WireModel::default(), outside, crossing]);
        let order = Arc::new(OverlayOrder {
            shared: vec![vec![2, 1]],
            own: vec![0],
            ..Default::default()
        });
        let task = Restore::start(&wires, &order, window, true).unwrap();
        assert!(task.matches(&wires, window));
        assert!(!task.matches(&Arc::new(wires.as_ref().clone()), window));
        assert!(!task.matches(&wires, view));
        let ready = task.job.join().unwrap();
        assert_eq!(task.count.load(Ordering::Relaxed), ready.wires.len());
        let (normal, parts) = order.visible(&wires, Some(window));
        assert_eq!(ready.omitted.unwrap(), vec![1]);
        assert_eq!(ready.parts.len(), 1);
        assert_eq!(ready.parts[0].range, parts[0].range);
        assert_eq!(ready.parts[0].key, parts[0].key);
        assert_eq!(ready.wires.len(), 2);
        for (a, b) in ready.wires.iter().zip(&normal) {
            assert!(Arc::ptr_eq(&a.geom, &b.geom));
        }
    }

    #[test]
    fn detail_restore_returns_resident_wires_earlier_but_never_mid_drag() {
        let first = OverlayWindow::for_view(&super::super::plan_view_tests::plan_for_upload_test()).unwrap();
        let mut motion = Motion {
            last: Some(first),
            ready: Some(Arc::new(OnceLock::from(Plan {
                id: 2,
                spacing: first.world_per_pixel,
                wires: Arc::default(),
            }))),
            ..Default::default()
        };
        let start = Instant::now();
        let next = first.padded();
        assert!(motion.for_view(next, start, false, Some(0)).is_some());
        let tick = start + Duration::from_millis(RESIDENT_MS as u64);
        assert!(motion.for_view(next, tick, false, Some(0)).is_none());
        assert!(motion.for_view(next, tick, false, None).is_some());
        let later = start + Duration::from_secs(2);
        assert!(motion.for_view(next, later, true, None).is_some());
        assert!(motion.for_view(next, later, false, None).is_none());
        assert!(motion.for_view(first, later, false, None).is_some());

        let mut close = first;
        close.world_per_pixel /= 5.0;
        assert!(!motion.tighten_after_preview(first, close, 3 * MIN_WIRES));
        assert!(motion.for_view(close, later, false, Some(0)).is_some());
        assert!(motion.tighten_after_preview(first, close, 3 * MIN_WIRES));
        assert!(!motion.tighten_after_preview(first, close, MIN_WIRES));
        close.world_per_pixel /= 5.0;
        assert!(motion.for_view(close, later, false, Some(0)).is_none());
        assert!(!motion.tighten_after_preview(first, close, 3 * MIN_WIRES));
    }

    #[test]
    fn finished_model_windows_use_the_actual_visible_count() {
        let mut motion = Motion {
            model_tile: true,
            ..Default::default()
        };
        assert_eq!(motion.prepared_ms(MIN_WIRES - 1), 165);
        assert_eq!(motion.prepared_ms(MIN_WIRES), 200);
        assert_eq!(motion.prepared_ms(3 * MIN_WIRES), QUIET_MS);
        assert_eq!(motion.prepared_ms(usize::MAX), QUIET_MS);
        motion.model_tile = false;
        assert_eq!(motion.prepared_ms(MIN_WIRES - 1), SMALL_DETAIL_MS);
        assert_eq!(motion.prepared_ms(MIN_WIRES), QUIET_MS);
    }

    #[test]
    fn resident_detail_still_waits_for_the_end_of_interaction_lod() {
        let view = OverlayWindow::for_view(&super::super::plan_view_tests::plan_for_upload_test()).unwrap();
        let start = Instant::now();
        let mut motion = Motion {
            last: Some(view),
            moved: Some(start),
            ready: Some(Arc::new(OnceLock::from(Plan {
                id: 5,
                spacing: view.world_per_pixel,
                wires: Arc::default(),
            }))),
            ..Default::default()
        };
        let settling = start + Duration::from_millis(130);
        let done = start + Duration::from_millis(135);
        assert!(motion.for_view(view, settling, false, Some(1)).is_some());
        assert!(motion.for_view(view, done, true, Some(1)).is_some());
        assert!(motion.for_view(view, done, false, Some(1)).is_none());
        assert!(motion.for_view(view, done, false, Some(MIN_WIRES)).is_some());
        assert!(motion.for_view(view, done, false, None).is_some());
        assert_eq!(motion.quiet_ms(Some(MIN_WIRES)), RESIDENT_MS);
    }

    #[test]
    fn only_a_moderate_model_zoom_out_can_use_the_shorter_delay() {
        let mut motion = Motion {
            zooming_out: true,
            model_tile: true,
            ..Default::default()
        };
        assert_eq!(motion.quiet_ms(Some(MIN_WIRES - 1)), SMALL_RESIDENT_MS);
        assert_eq!(motion.quiet_ms(Some(MIN_WIRES)), 280);
        assert_eq!(motion.quiet_ms(Some(4 * MIN_WIRES)), OVERVIEW_MS);
        assert_eq!(motion.quiet_ms(None), QUIET_MS);
        motion.model_tile = false;
        assert_eq!(motion.quiet_ms(Some(MIN_WIRES)), OVERVIEW_MS);
    }

    #[test]
    fn only_a_previewed_model_expansion_limits_the_next_upload() {
        let view = OverlayWindow::for_view(&super::super::plan_view_tests::plan_for_upload_test()).unwrap();
        let mut motion = Motion {
            last: Some(view),
            model_tile: true,
            zooming_out: true,
            ..Default::default()
        };
        let total = 6 * MIN_WIRES;
        let large = Some(2 * MIN_WIRES);
        assert_eq!(motion.detail_window(view, large, total), view.padded());
        motion.ready = Some(Arc::new(OnceLock::from(Plan {
            id: 4,
            spacing: view.world_per_pixel,
            wires: Arc::default(),
        })));
        assert_eq!(motion.detail_window(view, large, total), view.with_margin(0.125));
        assert_eq!(motion.detail_window(view, None, total), view.padded());
        for count in [2 * MIN_WIRES - 1, total / 2, total] {
            assert_eq!(motion.detail_window(view, Some(count), total), view.padded());
        }
        assert_eq!(motion.detail_window(view.padded(), large, total), view.padded().padded());
        motion.model_tile = false;
        assert_eq!(motion.detail_window(view, large, total), view.padded());
        motion.model_tile = true;
        motion.zooming_out = false;
        assert_eq!(motion.detail_window(view, large, total), view.padded());
    }

    #[test]
    fn large_resident_zoom_out_avoids_a_full_draw_between_ticks() {
        let first = OverlayWindow::for_view(&super::super::plan_view_tests::plan_for_upload_test()).unwrap();
        let mut motion = Motion {
            last: Some(first),
            ready: Some(Arc::new(OnceLock::from(Plan {
                id: 3,
                spacing: first.world_per_pixel,
                wires: Arc::default(),
            }))),
            ..Default::default()
        };
        let mut next = first;
        next.world_per_pixel *= 1.5;
        let start = Instant::now();
        let early = start + Duration::from_millis(RESIDENT_MS as u64);
        let done = start + Duration::from_millis(OVERVIEW_MS as u64);
        let large = Some(MIN_WIRES);
        assert!(motion.for_view(next, start, false, large).is_some());
        assert!(motion.for_view(next, early, false, large).is_some());
        assert!(motion.for_view(next, early, false, Some(1)).is_none());
        assert!(motion.for_view(next, done, false, large).is_none());
        assert!(motion.for_view(first, done, false, large).is_some());
        assert!(motion
            .for_view(first, done + (early - start), false, large)
            .is_none());
    }
}
