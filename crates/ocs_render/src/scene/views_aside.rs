//! The views of model space set aside while a window shows its own in their
//! place. The drawing keeps the views set aside: a save writes those, and
//! coming back from a layout brings them back.

use super::*;

/// The Model views as they were.
#[derive(Clone)]
pub struct ViewsAside {
    panes: iced::widget::pane_grid::State<usize>,
    tiles: Vec<ModelTile>,
    active: usize,
    /// The camera of the active view.
    camera: Camera,
}

impl Scene {
    /// Whether a window shows its own views in place of the drawing's.
    pub fn views_are_aside(&self) -> bool {
        self.view_state.aside.is_some()
    }

    /// Sets the Model views aside and shows `config` in their place, as
    /// [`Scene::set_model_panes`] does. Nothing on a layout, or when views
    /// are set aside already.
    pub fn set_views_aside(&mut self, config: iced::widget::pane_grid::Configuration<usize>) -> bool {
        if self.session.current_layout != "Model" || self.views_are_aside() {
            return false;
        }
        self.view_state.aside = Some(self.current_views());
        self.set_model_panes(config);
        self.lay_out_tiles();
        true
    }

    /// Brings back the views set aside.
    pub fn bring_views_back(&mut self) -> bool {
        let Some(views) = self.view_state.aside.take() else { return false };
        self.show_views(views);
        self.lay_out_tiles();
        true
    }

    /// Runs `work` with the views set aside in their place.
    pub(super) fn with_own_views(&mut self, work: impl FnOnce(&mut Self)) {
        match self.view_state.aside.take() {
            Some(views) => {
                let shown = self.current_views();
                self.show_views(views.clone());
                work(self);
                self.show_views(shown);
                self.view_state.aside = Some(views);
            }
            None => work(self),
        }
    }

    fn current_views(&self) -> ViewsAside {
        ViewsAside {
            panes: self.view_state.model_panes.clone(),
            tiles: self.view_state.model_tiles.borrow().clone(),
            active: self.view_state.active_model_tile.get(),
            camera: self.view_state.camera.borrow().clone(),
        }
    }

    fn show_views(&mut self, views: ViewsAside) {
        self.view_state.model_panes = views.panes;
        *self.view_state.model_tiles.borrow_mut() = views.tiles;
        self.view_state.active_model_tile.set(views.active);
        // On a layout the camera is the sheet's.
        if self.session.current_layout == "Model" {
            *self.view_state.camera.borrow_mut() = views.camera;
            self.epochs.projection_bounds_epoch.set(0);
        }
    }

    /// The panes' sizes now, not at the next frame.
    fn lay_out_tiles(&mut self) {
        let (width, height) = self.selection.borrow().view.vp_size;
        self.sync_tiles_from_panes(width, height);
        self.epochs.camera_generation += 1;
    }
}
