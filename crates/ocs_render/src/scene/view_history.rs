//! The views ZOOM Previous steps back through and ZOOM Next steps forward to.
//!
//! Each layout has its own list, and in it each model tile and each floating
//! viewport: a step never changes the layout or moves another viewport.

use std::collections::HashMap;
use std::time::Duration;

use document::entities::Viewport;
use document::types::Vector3;
use document::Handle;
use iced::time::Instant;

use super::view::camera::Camera;

/// The most views a list keeps. The oldest goes first.
const LIMIT: usize = 100;
/// Wheel steps closer together than this are one move.
const STEP_PAUSE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Pane {
    /// The sheet of a paper layout, or a tile of the Model layout.
    Tile(usize),
    Viewport(Handle),
}

/// What a navigation changes in a floating viewport.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ViewportView {
    center: Vector3,
    direction: Vector3,
    target: Vector3,
    lens_length: f64,
    front_clip_z: f64,
    back_clip_z: f64,
    height: f64,
    twist_angle: f64,
    custom_scale: f64,
    perspective: bool,
}

impl ViewportView {
    pub(super) fn of(viewport: &Viewport) -> Self {
        Self {
            center: viewport.view_center,
            direction: viewport.view_direction,
            target: viewport.view_target,
            lens_length: viewport.lens_length,
            front_clip_z: viewport.front_clip_z,
            back_clip_z: viewport.back_clip_z,
            height: viewport.view_height,
            twist_angle: viewport.twist_angle,
            custom_scale: viewport.custom_scale,
            perspective: viewport.status.perspective,
        }
    }

    pub(super) fn show_in(&self, viewport: &mut Viewport) {
        viewport.view_center = self.center;
        viewport.view_direction = self.direction;
        viewport.view_target = self.target;
        viewport.lens_length = self.lens_length;
        viewport.front_clip_z = self.front_clip_z;
        viewport.back_clip_z = self.back_clip_z;
        viewport.view_height = self.height;
        viewport.twist_angle = self.twist_angle;
        viewport.custom_scale = self.custom_scale;
        viewport.status.perspective = self.perspective;
    }
}

#[derive(Clone)]
pub(super) enum View {
    Camera(Camera),
    Viewport(ViewportView),
}

impl View {
    fn same(&self, other: &View) -> bool {
        match (self, other) {
            (View::Camera(a), View::Camera(b)) => a.same_view(b),
            (View::Viewport(a), View::Viewport(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Default)]
struct Trail {
    back: Vec<View>,
    forward: Vec<View>,
    /// The view the last step showed. `forward` goes on from there only.
    shown: Option<View>,
    last_wheel_step: Option<Instant>,
}

impl Trail {
    /// A move to a new view ends the way forward. A press that moved nothing
    /// does not, so this looks at the view and not at the press.
    fn end_forward_if_moved(&mut self, current: &View) {
        if !self.shown.as_ref().is_some_and(|shown| shown.same(current)) {
            self.forward.clear();
            self.shown = None;
        }
    }

    fn remember(&mut self, current: View, wheel_step: Option<Instant>) {
        self.end_forward_if_moved(&current);
        let same_move = matches!(
            (self.last_wheel_step, wheel_step),
            (Some(last), Some(now)) if now.saturating_duration_since(last) < STEP_PAUSE
        );
        self.last_wheel_step = wheel_step;
        if same_move || self.back.last().is_some_and(|last| last.same(&current)) {
            return;
        }
        if self.back.len() == LIMIT {
            self.back.remove(0);
        }
        self.back.push(current);
    }

    fn previous(&mut self, current: View) -> Option<View> {
        self.last_wheel_step = None;
        self.end_forward_if_moved(&current);
        // A press that moved nothing left the current view on the list.
        while let Some(view) = self.back.pop() {
            if !view.same(&current) {
                self.forward.push(current);
                self.shown = Some(view.clone());
                return Some(view);
            }
        }
        None
    }

    fn next(&mut self, current: View) -> Option<View> {
        self.last_wheel_step = None;
        self.end_forward_if_moved(&current);
        let view = self.forward.pop()?;
        if !self.back.last().is_some_and(|last| last.same(&current)) {
            self.back.push(current);
        }
        self.shown = Some(view.clone());
        Some(view)
    }
}

#[derive(Default)]
pub(super) struct ViewHistory {
    layouts: HashMap<String, HashMap<Pane, Trail>>,
}

impl ViewHistory {
    fn trail(&mut self, layout: &str, pane: Pane) -> &mut Trail {
        self.layouts
            .entry(layout.to_string())
            .or_default()
            .entry(pane)
            .or_default()
    }

    /// Keep `current`, the view a navigation is about to leave. `wheel_step`
    /// is the time of a step that belongs to the one just before it.
    pub(super) fn remember(
        &mut self,
        layout: &str,
        pane: Pane,
        current: View,
        wheel_step: Option<Instant>,
    ) {
        self.trail(layout, pane).remember(current, wheel_step);
    }

    pub(super) fn previous(&mut self, layout: &str, pane: Pane, current: View) -> Option<View> {
        self.trail(layout, pane).previous(current)
    }

    pub(super) fn next(&mut self, layout: &str, pane: Pane, current: View) -> Option<View> {
        self.trail(layout, pane).next(current)
    }

    pub(super) fn rename_layout(&mut self, old: &str, new: &str) {
        if let Some(panes) = self.layouts.remove(old) {
            self.layouts.insert(new.to_string(), panes);
        }
    }

    pub(super) fn forget_layout(&mut self, layout: &str) {
        self.layouts.remove(layout);
    }
}

#[cfg(test)]
#[path = "view_history_tests.rs"]
mod tests;
