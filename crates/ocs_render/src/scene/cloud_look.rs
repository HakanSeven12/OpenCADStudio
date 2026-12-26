//! How one Model view shows its point clouds while they are being aligned: in
//! one colour, at another place, and as a slice.
//!
//! Each `ModelTile` keeps its own, for the session only. Nothing of it is in
//! the drawing: a moved cloud is only drawn there, and every other reader
//! finds it where it is.

use super::*;
use crate::scene::model::point_cloud;
use document::types::Transform;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

/// What one view does with its point clouds. By default nothing.
#[derive(Clone, Default)]
pub struct CloudLook {
    /// One colour instead of the cloud's own, by cloud.
    pub colors: BTreeMap<Handle, [u8; 3]>,
    /// Clouds shown somewhere else. Shown there even when the view hides the
    /// cloud at its own place.
    pub moved: BTreeMap<Handle, Transform>,
    /// Only points on the kept side of each plane are drawn: `n·p + d >= 0`.
    pub planes: Vec<[f64; 4]>,
}

impl CloudLook {
    /// Tells looks apart that place or colour points differently. The planes
    /// are left out: they only clip what is drawn.
    pub(super) fn stamp(&self) -> u64 {
        if self.colors.is_empty() && self.moved.is_empty() {
            return 0;
        }
        let mut hasher = rustc_hash::FxHasher::default();
        self.colors.hash(&mut hasher);
        for (handle, transform) in &self.moved {
            handle.hash(&mut hasher);
            transform.matrix.m.iter().flatten().for_each(|v| v.to_bits().hash(&mut hasher));
        }
        hasher.finish() | 1
    }

    /// The points of a cloud as this view draws them, `None` when it draws
    /// none.
    pub(super) fn placed(
        &self,
        document: &document::Document,
        handle: Handle,
        data: &document::entities::PointCloudExData,
        object_color: [u8; 3],
        transform: Option<&Transform>,
        focus: Option<&point_cloud::ViewFocus>,
    ) -> Option<Arc<point_cloud::PlacedCloud>> {
        let hidden = point_cloud::hidden(data);
        let transform = transform.or_else(|| self.moved.get(&handle));
        match self.colors.get(&handle) {
            Some(color) => {
                // Drawn by its object colour, which is this one here.
                let painted = document::entities::PointCloudExData { stylization_type: 2, ..data.clone() };
                point_cloud::placed(document, &painted, *color, transform, &hidden, focus)
            }
            None => point_cloud::placed(document, data, object_color, transform, &hidden, focus),
        }
    }
}

impl Scene {
    /// How the Model view `tile` shows its point clouds.
    pub fn cloud_look_of(&self, tile: usize) -> Arc<CloudLook> {
        let tiles = self.view_state.model_tiles.borrow();
        tiles.get(tile).map(|tile| Arc::clone(&tile.cloud_look)).unwrap_or_default()
    }

    /// Show the point clouds of the Model view `tile` like this. `false` when
    /// there is no such view.
    pub fn set_cloud_look_of(&mut self, tile: usize, look: CloudLook) -> bool {
        match self.view_state.model_tiles.borrow_mut().get_mut(tile) {
            Some(tile) => tile.cloud_look = Arc::new(look),
            None => return false,
        }
        self.fit_view_depth(tile);
        self.epochs.camera_generation += 1;
        true
    }

    /// The depth of a view is that of what it shows: a cloud shown again, or
    /// somewhere else, must not be cut by the depth of the others.
    pub(super) fn fit_view_depth(&mut self, tile: usize) {
        let bounds = self.bounds_of_view(self.model_space_block_handle(), tile);
        let fit = |camera: &mut Camera| {
            camera.invalidate_model_bounds();
            if let Some((min, max)) = bounds {
                camera.fit_depth_to_bounds_f64(min, max);
            }
        };
        if let Some(tile) = self.view_state.model_tiles.borrow_mut().get_mut(tile) {
            fit(&mut tile.camera);
        }
        if self.session.current_layout == "Model" && tile == self.view_state.active_model_tile.get() {
            fit(&mut self.view_state.camera.borrow_mut());
        }
    }

    /// The bounds of what the Model view `tile` shows of `block`, clouds shown
    /// somewhere else included.
    pub(super) fn bounds_of_view(&self, block: Handle, tile: usize) -> Option<(glam::DVec3, glam::DVec3)> {
        let mut bounds = self.block_bounds_in_view(block, &self.hidden_clouds_of(tile));
        for (handle, transform) in &self.cloud_look_of(tile).moved {
            let Some(EntityType::Extended(extended)) = self.session.document.get_entity(*handle) else { continue };
            let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data else { continue };
            for corner in document::entities::point_cloud_ex_corners(data) {
                let at = transform.apply(corner);
                let at = glam::DVec3::new(at.x, at.y, at.z);
                if at.is_finite() {
                    bounds = Some(bounds.map_or((at, at), |(min, max)| (min.min(at), max.max(at))));
                }
            }
        }
        bounds
    }

    /// [`Self::bounds_of_view`] of the current view; a layout has no look.
    pub(super) fn bounds_of_current_view(&self, block: Handle) -> Option<(glam::DVec3, glam::DVec3)> {
        if self.session.current_layout == "Model" {
            self.bounds_of_view(block, self.view_state.active_model_tile.get())
        } else {
            self.block_bounds_in_view(block, &Default::default())
        }
    }

    /// Frames what the Model view `tile` shows, looked at from `eye` where one
    /// is given.
    pub fn frame_view(&mut self, tile: usize, eye: Option<glam::DVec3>) {
        let Some((min, max)) = self.bounds_of_view(self.model_space_block_handle(), tile) else { return };
        let max = if min == max { max + glam::DVec3::ONE } else { max };
        let (width, height) = self.selection.borrow().view.vp_size;
        let active = tile == self.view_state.active_model_tile.get();
        let mut tiles = self.view_state.model_tiles.borrow_mut();
        let Some(tile) = tiles.get_mut(tile) else { return };
        if active {
            tile.camera = self.view_state.camera.borrow().clone();
        }
        if let Some(eye) = eye {
            tile.camera.snap_to_face(eye.as_vec3(), glam::Mat4::IDENTITY);
        }
        let (width, height) = (tile.rect.width * width, tile.rect.height * height);
        let whole = width > 0.0 && height > 0.0;
        tile.camera.fit_to_bounds_bordered(min, max, if whole { width / height } else { 1.0 }, whole.then_some((width, height)));
        if active {
            *self.view_state.camera.borrow_mut() = tile.camera.clone();
        }
        drop(tiles);
        self.epochs.camera_generation += 1;
    }
}
