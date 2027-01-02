//! Object snap to the points of a point cloud: the 3D mode "Point cloud node".
//!
//! It works on the points the view draws, so points that a crop, a hidden scan
//! or a section leaves out are not found either.

use super::Scene;
use crate::par::prelude::*;
use crate::scene::model::point_cloud::{PlacedCloud, PointInstance};
use crate::scene::pick::interaction_index::ScreenRectFrustum;
use crate::scene::view::projection::project_screen;
use crate::snap::{SnapResult, SnapType, ViewportSnapClip};
use glam::DVec3;
use iced::{Point, Rectangle};
use std::sync::Arc;

/// How many points a cell of [`Cells`] holds, about.
const PER_CELL: usize = 512;
/// A cloud with fewer points is walked whole: that takes no time.
const WALKED: usize = 200_000;

fn world(point: &PointInstance) -> DVec3 {
    glam::Vec3::from(point.pos).as_dvec3() + glam::Vec3::from(point.pos_low).as_dvec3()
}

/// The points of a cloud by place, so a pick reads only those near it.
#[derive(Debug)]
pub struct Cells {
    /// Indices of the cloud's points, cell after cell.
    order: Vec<u32>,
    /// Each cell's box and its part of `order`.
    cells: Vec<([f64; 3], [f64; 3], std::ops::Range<usize>)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Cells {
    pub fn of(points: &[PointInstance]) -> Self {
        let (low, high) = extent(points.iter().map(world));
        // A scan is a surface: its cells go with the square of its extent.
        let per_side = (points.len() as f64 / PER_CELL as f64).sqrt().max(1.0);
        let side = ((high - low).max_element() / per_side).max(1e-9);
        let key = |point: &PointInstance| {
            let [x, y, z] = ((world(point) - low) / side).to_array().map(|v| v.min(2e6) as u64);
            x << 42 | y << 21 | z
        };
        let mut keyed: Vec<(u64, u32)> =
            points.par_iter().enumerate().map(|(i, point)| (key(point), i as u32)).collect();
        rayon::slice::ParallelSliceMut::par_sort_unstable(&mut keyed[..]);
        let parts: Vec<_> = rayon::slice::ParallelSlice::par_chunk_by(&keyed[..], |a, b| a.0 == b.0)
            .flat_map_iter(|cell| {
                split(&mut cell.iter().map(|&(_, i)| (world(&points[i as usize]), i)).collect::<Vec<_>>())
            })
            .collect();
        let mut order = Vec::with_capacity(points.len());
        let mut cells = Vec::with_capacity(parts.len());
        for (low, high, part) in parts {
            cells.push((low.to_array(), high.to_array(), order.len()..order.len() + part.len()));
            order.extend(part);
        }
        Self { order, cells }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn extent(points: impl Iterator<Item = DVec3>) -> (DVec3, DVec3) {
    points.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)))
}

/// The box and the points of each part of `cell`, halved until none is
/// crowded. A view close to a large cloud draws most of its points in a few
/// cells of the grid. The places go along: looking them up costs more.
#[cfg(not(target_arch = "wasm32"))]
fn split(cell: &mut [(DVec3, u32)]) -> Vec<(DVec3, DVec3, Vec<u32>)> {
    let (low, high) = extent(cell.iter().map(|&(at, _)| at));
    if cell.len() <= 2 * PER_CELL {
        return vec![(low, high, cell.iter().map(|&(_, i)| i).collect())];
    }
    let size = high - low;
    let axis = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b])).unwrap_or(0);
    let middle = cell.len() / 2;
    cell.select_nth_unstable_by(middle, |a, b| a.0[axis].total_cmp(&b.0[axis]));
    let (first, second) = cell.split_at_mut(middle);
    let (mut parts, rest) = rayon::join(|| split(first), || split(second));
    parts.extend(rest);
    parts
}

/// A point near the cursor: whether it lies under it, its distance squared on
/// screen, its depth and itself.
type Near = (bool, f32, f64, DVec3);

/// Under the cursor the point nearest to the viewer wins, else the one nearest
/// to the cursor.
fn better(a: Near, b: Near) -> Near {
    let first = match (a.0, b.0) {
        (true, false) => true,
        (false, true) => false,
        (true, true) => (a.2, a.1) <= (b.2, b.1),
        (false, false) => (a.1, a.2) <= (b.1, b.2),
    };
    if first { a } else { b }
}

impl PlacedCloud {
    /// The cells of a large cloud, sorted once beside the window; `None` until
    /// they are ready and for a small cloud.
    fn cells(self: &Arc<Self>) -> Option<&Cells> {
        if self.instances.len() < WALKED {
            return None;
        }
        if let Some(cells) = self.cells.get() {
            return Some(cells);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.sorting.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let cloud = Arc::clone(self);
            std::thread::spawn(move || {
                let cells = crate::par::background(|| Cells::of(&cloud.instances));
                let _ = cloud.cells.set(cells);
            });
        }
        None
    }
}

impl Scene {
    /// The view whose clouds a pick is among, as the renderer tells them apart:
    /// a layout viewport by its handle, a tile of the Model tab by its place.
    pub fn cloud_view_id(viewport: document::Handle, tile: Option<usize>) -> u64 {
        viewport.value() ^ tile.map_or(0, |tile| (tile as u64 + 1) << 56)
    }

    /// The drawn cloud point at the cursor. Of a cloud with classes only a
    /// point of `classes`, when any are given.
    #[allow(clippy::too_many_arguments)]
    pub fn point_cloud_snap(
        &self,
        cursor: Point,
        view_rot: glam::Mat4,
        eye: DVec3,
        bounds: Rectangle,
        aperture_px: f32,
        clip: Option<&ViewportSnapClip>,
        classes: &[u8],
    ) -> Option<SnapResult> {
        let view = match self.session.active_viewport {
            Some(viewport) => Self::cloud_view_id(viewport, None),
            None => {
                let tiles = self.view_state.model_tiles.borrow().len();
                let active = self.view_state.active_model_tile.get().min(tiles.saturating_sub(1));
                Self::cloud_view_id(document::Handle::NULL, (tiles > 0).then_some(active))
            }
        };
        let block = self.content_render_block_handle();
        // What the view drew last; nothing where it draws no points.
        let set = {
            let cache = self.caches.point_cloud_cache.borrow();
            let (_, (.., set)) = cache.iter().find(|(key, _)| (key.0, key.2) == (block, view))?;
            Arc::clone(set)
        };
        let under = set.point_size.max(3.0);
        let reach = aperture_px.max(under);
        let frustum = ScreenRectFrustum::new(
            [cursor.x - reach, cursor.y - reach, cursor.x + reach, cursor.y + reach],
            view_rot,
            eye,
            bounds,
        );
        // The view's own slice and a live section cut the points when they are
        // drawn, not in the set.
        let planes = match self.session.current_layout.as_str() {
            "Model" => self.cloud_look_of(self.view_state.active_model_tile.get()).planes.clone(),
            _ => Vec::new(),
        };
        let planes = [planes, self.live_section_clip_planes()].concat();
        let near = |point: &PointInstance, any: bool| -> Option<Near> {
            if !any && !classes.contains(&(point.normal[3] as u8)) {
                return None;
            }
            let at = world(point);
            if planes.iter().any(|&[x, y, z, d]| DVec3::new(x, y, z).dot(at) + d < 0.0) {
                return None;
            }
            let screen = project_screen(view_rot, eye, bounds, at)?;
            let d2 = (screen.x - cursor.x).powi(2) + (screen.y - cursor.y).powi(2);
            (d2 < reach * reach && clip.is_none_or(|clip| clip.contains_screen_point(screen, bounds)))
                .then(|| {
                    // Along the view: how far the clip depth lies from the eye.
                    let depth = view_rot.project_point3((at - eye).as_vec3()).z;
                    (d2 <= under * under, d2, f64::from(depth), at)
                })
        };
        let mut hits: Vec<Near> = Vec::new();
        for cloud in &set.clouds {
            let any = classes.is_empty() || !cloud.classed;
            let near = |point| near(point, any);
            match cloud.cells() {
                Some(cells) => hits.extend(cells.cells.par_iter().filter_map(|(low, high, range)| {
                    if !frustum.aabb_intersects(*low, *high) {
                        return None;
                    }
                    let points = cells.order[range.clone()].iter().map(|&i| &cloud.instances[i as usize]);
                    points.filter_map(near).reduce(better)
                }).collect::<Vec<_>>()),
                None => hits.extend(
                    cloud.instances.par_chunks(8192).filter_map(|points| points.iter().filter_map(near).reduce(better)).collect::<Vec<_>>(),
                ),
            }
        }
        let (.., at) = hits.into_iter().reduce(better)?;
        Some(SnapResult {
            world: at,
            screen: project_screen(view_rot, eye, bounds, at)?,
            snap_type: SnapType::CloudNode,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_hold_every_point_once_in_a_box_around_it() {
        let point = |i: u32| PointInstance {
            pos: [500_000.0 + (i * 7919 % 1000) as f32, (i * 104_729 % 1000) as f32, (i % 13) as f32],
            pos_low: [0.01, 0.0, 0.0],
            color: [255; 4],
            normal: [0; 4],
        };
        // The last one is far away, so the grid alone puts all others in one cell.
        let mut points: Vec<_> = (0..19_999).map(point).collect();
        points.push(PointInstance { pos: [900_000.0, 0.0, 0.0], ..point(0) });
        let cells = Cells::of(&points);
        assert!(cells.cells.iter().all(|(.., range)| range.len() <= 2 * PER_CELL));
        let mut order = cells.order.clone();
        order.sort_unstable();
        assert!(order.into_iter().eq(0..20_000));
        assert_eq!(cells.cells.last().unwrap().2.end, 20_000);
        for (low, high, range) in &cells.cells {
            for &i in &cells.order[range.clone()] {
                let at = world(&points[i as usize]);
                assert!(at.cmpge(DVec3::from(*low)).all() && at.cmple(DVec3::from(*high)).all());
            }
        }
    }

    #[test]
    fn under_the_cursor_the_nearest_to_the_viewer_wins() {
        let near = |under, d2, depth| (under, d2, depth, DVec3::ZERO);
        // Two under the cursor: depth decides, not the distance on screen.
        assert_eq!(better(near(true, 0.0, 0.9), near(true, 4.0, 0.1)).2, 0.1);
        // One beside it does not hide the one under it.
        assert_eq!(better(near(false, 50.0, 0.1), near(true, 4.0, 0.9)).2, 0.9);
        // None under it: the closest on screen.
        assert_eq!(better(near(false, 50.0, 0.1), near(false, 40.0, 0.9)).2, 0.9);
    }
}
