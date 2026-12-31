//! Unified GPU shader widget for both model and paper layouts.
//!
//! There is one `shader::Program` for the whole canvas. `Scene::build_viewports`
//! decides what to render — model layout produces one viewport per tile
//! (`active_viewports` iterates `model_tiles`), paper layout produces one per
//! content viewport entity. Each one is drawn into its own scissor rect by a
//! dedicated inner `Pipeline` (kept in the `MultiPipeline` outer).

use super::render::{CameraState, Primitive};
use crate::scene::Scene;
use iced::widget::shader;
use iced::{mouse, Event, Rectangle};

// ── Widget struct ─────────────────────────────────────────────────────────

pub struct ViewportPane<'a> {
    pub scene: &'a Scene,
    pub show_viewcube: bool,
    pub show_interaction: bool,
    /// Render mode applied to the active Model tile or active paper viewport.
    /// The app may supply a temporary gallery-hover mode; inactive viewports
    /// keep the values stored on their own tile/entity.
    pub render_mode: document::entities::ViewportRenderMode,
    /// `Some(tile_idx)` → this widget renders a single Model pane (one shader
    /// per `pane_grid` pane, filling its own bounds). `None` → the unified
    /// full-canvas path (paper layout, or the whole-canvas Model fallback).
    pub pane: Option<usize>,
    /// Active Iced theme text colour, forwarded to the GPU-rendered ViewCube
    /// face and compass labels.
    pub viewcube_text_color: [f32; 4],
}

impl<'a> ViewportPane<'a> {
    pub fn model(
        scene: &'a Scene,
        show_viewcube: bool,
        show_interaction: bool,
        render_mode: document::entities::ViewportRenderMode,
        viewcube_text_color: [f32; 4],
    ) -> Self {
        Self {
            scene,
            show_viewcube,
            show_interaction,
            render_mode,
            pane: None,
            viewcube_text_color,
        }
    }

    /// One Model `pane_grid` pane: renders just `tile_idx` into this widget's
    /// own bounds (the pane rectangle).
    pub fn for_pane(
        scene: &'a Scene,
        show_viewcube: bool,
        show_interaction: bool,
        render_mode: document::entities::ViewportRenderMode,
        tile_idx: usize,
        viewcube_text_color: [f32; 4],
    ) -> Self {
        Self {
            scene,
            show_viewcube,
            show_interaction,
            render_mode,
            pane: Some(tile_idx),
            viewcube_text_color,
        }
    }
}

// ── shader::Program impl ──────────────────────────────────────────────────

impl<'a, Msg: std::fmt::Debug + Clone> shader::Program<Msg> for ViewportPane<'a> {
    type State = CameraState;
    type Primitive = Primitive;

    fn draw(
        &self,
        state: &Self::State,
        _cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive {
        // Every renderer calls this; only wgpu goes on to `prepare` the
        // primitive. The count is how the app notices when nobody does.
        crate::scene::pipeline::note_scene_draw();
        let started = iced::time::Instant::now();
        let primitive = match self.pane {
            Some(idx) => self.scene.build_viewport_for_pane(
                bounds,
                idx,
                self.render_mode,
                self.show_viewcube,
                self.show_interaction,
                self.viewcube_text_color,
            ),
            None => self.scene.build_viewports(
                bounds,
                self.render_mode,
                state.hover_region,
                self.show_viewcube,
                self.show_interaction,
                self.viewcube_text_color,
            ),
        };
        self.scene.record_view_memory();
        crate::perf::note_scene_drawn(started);
        primitive
    }

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<iced::widget::Action<Msg>> {
        // ViewCube hover is also driven from the app-level CursorMoved /
        // ViewportMove handlers (the cube hit-area overlay shadows this
        // widget for those events). Keeping the call here gives a fallback
        // path while the cursor is over the bare shader.
        if self.show_viewcube {
            self.scene.update_viewcube_state(state, bounds, cursor);
        } else {
            state.hover_region = None;
        }
        let _ = event;
        None
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        _b: Rectangle,
        _c: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.show_viewcube {
            self.scene.viewcube_mouse_interaction(state)
        } else {
            mouse::Interaction::default()
        }
    }
}

/// A Start-tab primitive lets the existing renderer reclaim the closed
/// document's GPU slots even when there is no drawing viewport to prepare.
pub struct ReleaseClosedViewports;

impl<Msg> shader::Program<Msg> for ReleaseClosedViewports {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        Primitive {
            scene_owner: std::sync::Weak::new(),
            viewports: Vec::new(),
            bg_color: [0.0; 4],
            viewcube_text_color: [0.0; 4],
            selection_color: [0.0; 4],
            selection_effect: false,
            selection_glow: true,
            selection_widen: 0.0,
            selection_halo: 8.0,
            nav_perf: None,
            layer_pick: None,
            geometry_epoch: 0,
            display_scale: None,
            off_canvas: Vec::new(),
        }
    }
}
