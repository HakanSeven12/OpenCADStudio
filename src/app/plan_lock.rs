//! The 2D lock of the model view (PLANLOCK). While it is on, the model view
//! stays on the drafting plane: orbit gestures pan instead, the SpaceMouse
//! does not rotate, and a command that tilts the view asks first.
//!
//! One check covers every command: after each message, a tilted model view
//! goes back to the last view on the plane, and a prompt offers to allow the
//! tilt once or to unlock.
//!
//! Each view of a split model view has its own lock, kept in its `ModelTile`.
//! Floating viewports are left alone: their views belong to the sheet, and
//! changing them would edit the drawing.

use super::*;
use crate::scene::view::camera::Camera;
use crate::scene::PlanLock;

/// The lock's prompt in one document.
#[derive(Default)]
pub(crate) struct TabPlanLock {
    asked: Option<Asked>,
}

/// What the open prompt asks for.
struct Asked {
    /// The view that asked. The cursor can make another one active before the
    /// answer.
    tile: usize,
    /// The tilted view a command asked for.
    view: Option<Camera>,
    /// 3DORBIT waits for the answer.
    orbit: bool,
}

/// The prompt's command name. The keywords come back as `_PLANLOCK ONCE` and
/// `_PLANLOCK UNLOCK`.
const PROMPT: &str = "_PLANLOCK";

impl DocumentTab {
    /// Changes the lock of one model view.
    fn edit_plan_lock(&self, tile: usize, edit: impl FnOnce(&mut PlanLock)) {
        if let Some(tile) = self.scene.view_state.model_tiles.borrow_mut().get_mut(tile) {
            edit(&mut tile.plan_lock);
        }
    }

    fn active_plan_lock(&self) -> PlanLock {
        let tile = self.scene.view_state.active_model_tile.get();
        let tiles = self.scene.view_state.model_tiles.borrow();
        tiles
            .get(tile)
            .map(|tile| tile.plan_lock.clone())
            .unwrap_or_default()
    }
}

impl OpenCADStudio {
    /// Whether the lock of the active model view of document `i` is on. It acts
    /// in model space only.
    pub(in crate::app) fn plan_lock_on(&self, i: usize) -> bool {
        self.tabs
            .get(i)
            .filter(|tab| !tab.is_start)
            .is_some_and(|tab| tab.active_plan_lock().on.unwrap_or(self.prefs.plan_lock))
    }

    /// True when the lock keeps the active model view of document `i` on the
    /// drafting plane now.
    pub(in crate::app) fn plan_locked(&self, i: usize) -> bool {
        self.plan_lock_on(i)
            && self.tabs.get(i).is_some_and(|tab| {
                !tab.active_plan_lock().allowed && tab.scene.session.current_layout == "Model"
            })
    }

    /// Turns the lock of the active model view on or off. Turning it on puts a
    /// tilted view on its drafting plane. From a sheet, that waits for the
    /// return to model space, where the prompt asks first.
    pub(in crate::app) fn set_plan_lock(&mut self, on: bool) {
        let i = self.active_tab;
        let tab = &mut self.tabs[i];
        tab.plan_lock = TabPlanLock::default();
        tab.edit_plan_lock(tab.scene.view_state.active_model_tile.get(), |lock| {
            *lock = PlanLock {
                on: Some(on),
                ..Default::default()
            }
        });
        if !on || tab.is_start || tab.scene.session.current_layout != "Model" {
            return;
        }
        tab.orbit_mode = false;
        if !self.model_view_on_plane(i) {
            let r = self.tabs[i].scene.viewcube_ucs_mat();
            self.plan_snap_model(i, r);
        }
    }

    /// Whether the model view of document `i` looks straight down on the
    /// current UCS or on the world XY plane. Roll is allowed: it stays on the
    /// plane.
    pub(in crate::app) fn model_view_on_plane(&self, i: usize) -> bool {
        let scene = &self.tabs[i].scene;
        let top = crate::scene::CubeRegion::Face(crate::scene::pipeline::viewcube::FACE_TOP)
            .snap_direction();
        let ucs_up = scene
            .viewcube_ucs_mat()
            .transform_vector3(top)
            .normalize_or_zero();
        let view = (scene.view_state.camera.borrow().rotation * glam::Vec3::Z).normalize_or_zero();
        // About 0.8°: a view a user sees as plan.
        const ON_PLANE: f32 = 0.9999;
        view.dot(ucs_up) > ON_PLANE || view.dot(top) > ON_PLANE
    }

    /// PLAN for the model view, also when a floating viewport is active.
    fn plan_snap_model(&mut self, i: usize, r_ucs: glam::Mat4) {
        let eye = r_ucs.transform_vector3(
            crate::scene::CubeRegion::Face(crate::scene::pipeline::viewcube::FACE_TOP)
                .snap_direction(),
        );
        self.tabs[i].scene.refresh_projection_bounds();
        self.tabs[i]
            .scene
            .view_state
            .camera
            .borrow_mut()
            .snap_to_face(eye, r_ucs);
        self.tabs[i].scene.epochs.camera_generation += 1;
    }

    /// Runs after each message: a model view that a command tilted while the
    /// lock is on goes back on the plane, and the prompt asks what to do.
    pub(in crate::app) fn enforce_plan_lock(&mut self) {
        let start = self.prefs.plan_lock;
        for tab in self.tabs.iter_mut().filter(|tab| !tab.is_start) {
            for tile in tab.scene.view_state.model_tiles.borrow_mut().iter_mut() {
                tile.plan_lock.on.get_or_insert(start);
            }
        }
        let i = self.active_tab;
        let Some(tab) = self.tabs.get_mut(i) else {
            return;
        };
        // A running command finishes first (its prompts may still move the
        // view); the check runs when it ends. This also skips the lock's own
        // prompt.
        if tab.active_cmd.is_some() {
            return;
        }
        if tab.plan_lock.asked.take().is_some() {
            // The prompt was cancelled: the view stays on the plane.
            return;
        }
        if !self.plan_lock_on(i) {
            return;
        }
        let tab = &mut self.tabs[i];
        if tab.scene.session.current_layout != "Model"
            || tab.scene.session.active_viewport.is_some()
        {
            return;
        }
        let generation = tab.scene.epochs.camera_generation;
        let lock = tab.active_plan_lock();
        if generation == lock.seen && lock.plan_view.is_some() {
            return;
        }
        let tile = tab.scene.view_state.active_model_tile.get();
        let camera = tab.scene.view_state.camera.borrow().clone();
        let on_plane = self.model_view_on_plane(i);
        let tab = &mut self.tabs[i];
        if on_plane || lock.allowed {
            tab.edit_plan_lock(tile, |lock| {
                lock.seen = generation;
                if on_plane {
                    lock.allowed = false;
                    lock.plan_view = Some(camera);
                }
            });
            return;
        }
        match lock.plan_view {
            Some(plan) => {
                *tab.scene.view_state.camera.borrow_mut() = plan;
                tab.scene.epochs.camera_generation += 1;
            }
            None => {
                let r = tab.scene.viewcube_ucs_mat();
                self.plan_snap_model(i, r);
            }
        }
        let tab = &self.tabs[i];
        let seen = tab.scene.epochs.camera_generation;
        tab.edit_plan_lock(tile, |lock| lock.seen = seen);
        self.ask_plan_lock(i, Some(camera));
    }

    /// 3DORBIT while the lock is on: ask before the orbit starts. True when
    /// the prompt is open and the orbit waits for it.
    pub(in crate::app) fn plan_lock_holds_orbit(&mut self, i: usize) -> bool {
        if !self.plan_locked(i) {
            return false;
        }
        self.ask_plan_lock(i, None);
        true
    }

    /// Opens the prompt for the active model view: for the tilted `view` of a
    /// command, or for 3DORBIT.
    fn ask_plan_lock(&mut self, i: usize, view: Option<Camera>) {
        use crate::command::{CadCommand, KeywordCommand};
        let c = KeywordCommand::new(
            PROMPT,
            "View is locked to the drafting plane. [Allow once / Unlock] <Allow once>:",
            vec![("Allow once", "ONCE", None), ("Unlock", "UNLOCK", None)],
        )
        .with_default("ONCE");
        self.command_line.push_info(&c.prompt());
        let tab = &mut self.tabs[i];
        tab.plan_lock.asked = Some(Asked {
            tile: tab.scene.view_state.active_model_tile.get(),
            orbit: view.is_none(),
            view,
        });
        tab.active_cmd = Some(Box::new(c));
    }

    /// The answer to the prompt: `ONCE` or `UNLOCK`.
    fn answer_plan_lock(&mut self, i: usize, answer: &str) {
        let tab = &mut self.tabs[i];
        let Some(asked) = tab.plan_lock.asked.take() else {
            return;
        };
        if let Some(view) = asked.view {
            if asked.tile == tab.scene.view_state.active_model_tile.get() {
                *tab.scene.view_state.camera.borrow_mut() = view;
            } else if let Some(tile) = tab
                .scene
                .view_state
                .model_tiles
                .borrow_mut()
                .get_mut(asked.tile)
            {
                tile.camera = view;
            }
            tab.scene.epochs.camera_generation += 1;
        }
        let seen = tab.scene.epochs.camera_generation;
        tab.edit_plan_lock(asked.tile, |lock| {
            if answer == "UNLOCK" {
                *lock = PlanLock {
                    on: Some(false),
                    ..Default::default()
                };
            } else {
                lock.allowed = true;
            }
            lock.seen = seen;
        });
        if asked.orbit {
            tab.orbit_mode = true;
            self.clear_navigation_hover(i);
        }
    }
}

fn start_plan_lock_answer(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let answer = command_text
        .split_whitespace()
        .nth(1)
        .unwrap_or("ONCE")
        .to_ascii_uppercase();
    app.answer_plan_lock(i, &answer);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PLANLOCK ",
    start: start_plan_lock_answer,
});
