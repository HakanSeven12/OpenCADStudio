//! Point clouds hidden in one view of model space (POINTCLOUDHIDE).
//!
//! Each `ModelTile` keeps the clouds it does not show, for the session only:
//! the drawing holds nothing of it, so there is nothing to save or undo. A
//! view that hides a cloud draws none of it (points, frame, extents box),
//! and picks, snaps and Zoom Extents in that view leave it out. Every other
//! reader of the drawing's clouds sees them all.

use super::*;
use std::collections::BTreeSet;

/// The clouds one view hides. Shared, and ordered so that it can be a key.
pub type HiddenClouds = Arc<BTreeSet<Handle>>;

impl Scene {
    /// The clouds the Model view `tile` hides.
    pub fn hidden_clouds_of(&self, tile: usize) -> HiddenClouds {
        let tiles = self.view_state.model_tiles.borrow();
        tiles.get(tile).map(|tile| Arc::clone(&tile.hidden_clouds)).unwrap_or_default()
    }

    /// The clouds the current view hides; none on a layout.
    pub fn hidden_clouds(&self) -> HiddenClouds {
        if self.session.current_layout != "Model" {
            return HiddenClouds::default();
        }
        self.hidden_clouds_of(self.view_state.active_model_tile.get())
    }

    /// Hide exactly `hidden` in the Model view `tile`. A cloud it did not hide
    /// before is no longer selected: an edit must not reach what the user has
    /// just put away. `false` when nothing changes.
    pub fn set_hidden_clouds_of(&mut self, tile: usize, hidden: BTreeSet<Handle>) -> bool {
        let before = self.hidden_clouds_of(tile);
        if *before == hidden {
            return false;
        }
        let mut selected = self.selected_handles_in_order();
        let count = selected.len();
        selected.retain(|handle| before.contains(handle) || !hidden.contains(handle));
        let hidden = Arc::new(hidden);
        // The depth of the view is that of what it shows: a cloud shown again
        // must not be cut by the depth of the others.
        let bounds = self.bounds_shown(self.model_space_block_handle(), &hidden);
        let fit_depth = |camera: &mut Camera| {
            camera.invalidate_model_bounds();
            if let Some((min, max)) = bounds {
                camera.fit_depth_to_bounds_f64(min, max);
            }
        };
        match self.view_state.model_tiles.borrow_mut().get_mut(tile) {
            Some(tile) => {
                tile.hidden_clouds = hidden;
                fit_depth(&mut tile.camera);
            }
            None => return false,
        }
        if self.session.current_layout == "Model" && tile == self.view_state.active_model_tile.get() {
            fit_depth(&mut self.view_state.camera.borrow_mut());
        }
        if selected.len() != count {
            self.replace_selection_exact(&selected);
        }
        self.epochs.camera_generation += 1;
        true
    }

    /// `candidates` of a pick or a snap in the current view, without the
    /// clouds it hides.
    pub(super) fn without_hidden_clouds(&self, mut candidates: InteractionCandidates) -> InteractionCandidates {
        let hidden = self.hidden_clouds();
        if !hidden.is_empty() {
            candidates.exclude_wires(|wire| hides(&hidden, wire));
        }
        candidates
    }

    /// What a hit test at `cursor` in the current view reads when it needs no
    /// index: every wire the view shows, and the points near the cursor.
    pub fn pick_wires_near(
        &self,
        cursor: glam::DVec3,
        radius_px: f32,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> InteractionCandidates {
        self.without_hidden_clouds(self.hit_test_wires().near(cursor, radius_px, view_rot, eye, bounds))
    }

    /// What the copies of [`Self::wires_without_hidden_clouds`] hold.
    pub(super) fn hidden_cloud_wire_bytes(&self) -> usize {
        self.caches.hidden_cloud_wires.borrow().values().map(|kept| kept.bytes).sum()
    }

    /// The wires the Model view `tile` draws out of `source`: a copy without
    /// the clouds it hides, and what tells the copy from its source. `None`
    /// when the source has nothing to leave out, which is the usual case: a
    /// cloud draws no wire but the frame of a crop or its boundary.
    pub(super) fn wires_without_hidden_clouds(
        &self,
        tile: usize,
        source: &Arc<Vec<WireModel>>,
    ) -> Option<(Arc<Vec<WireModel>>, u64)> {
        let hidden = self.hidden_clouds_of(tile);
        let mut cache = self.caches.hidden_cloud_wires.borrow_mut();
        // A closed view leaves nothing behind.
        let views = self.view_state.model_tiles.borrow().len();
        cache.retain(|view, _| *view < views);
        if hidden.is_empty() {
            cache.remove(&tile);
            return None;
        }
        let known = cache.get(&tile).is_some_and(|kept| kept.hidden == hidden && kept.source.ptr_eq(&Arc::downgrade(source)));
        if !known {
            let drawn = source.iter().any(|wire| wire.display_visible && hides(&hidden, wire));
            let wires = drawn.then(|| Arc::new(source.iter().filter(|wire| !hides(&hidden, wire)).cloned().collect()));
            // The copies share their geometry with the source.
            let bytes = wires.as_ref().map_or(0, |wires: &Arc<Vec<WireModel>>| {
                wires.capacity() * std::mem::size_of::<WireModel>()
            });
            cache.insert(tile, HiddenCloudWires { hidden: Arc::clone(&hidden), source: Arc::downgrade(source), wires, bytes });
        }
        let wires = Arc::clone(cache.get(&tile)?.wires.as_ref()?);
        let mut hasher = rustc_hash::FxHasher::default();
        std::hash::Hash::hash(&hidden, &mut hasher);
        Some((wires, std::hash::Hasher::finish(&hasher)))
    }
}

/// Whether `wire` is drawn by one of the `hidden` clouds.
pub(super) fn hides(hidden: &HiddenClouds, wire: &WireModel) -> bool {
    !hidden.is_empty() && Scene::handle_from_wire_name(&wire.name).is_some_and(|handle| hidden.contains(&handle))
}

/// The wires of one view that hides clouds, for the wire set they come from.
pub(super) struct HiddenCloudWires {
    hidden: HiddenClouds,
    /// Not held: a replaced or idle set must be free to go.
    source: std::sync::Weak<Vec<WireModel>>,
    /// `None`: the source draws nothing of them.
    wires: Option<Arc<Vec<WireModel>>>,
    bytes: usize,
}
