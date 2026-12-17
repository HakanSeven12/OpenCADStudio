//! The 2D lock of the model view (PLANLOCK). While it is on, the model view
//! stays on the drafting plane: orbit gestures pan instead, the SpaceMouse
//! does not rotate, and a command that tilts the view asks first.
//!
//! One check covers every command: after each message, a tilted model view
//! goes back to the last view on the plane, and a prompt offers to allow the
//! tilt once or to unlock.
//!
//! Each document has its own lock, for its model space only. Floating
//! viewports are left alone: their views belong to the sheet, and changing
//! them would edit the drawing.

use super::*;
use crate::scene::view::camera::Camera;

/// The lock's state for one document.
#[derive(Default)]
pub(crate) struct TabPlanLock {
    /// The state of this document. It starts as the option when the document
    /// opens (`None` until the first check), and changes only for it.
    on: Option<bool>,
    /// The last view seen on the plane: put back when a command tilts it.
    plan_view: Option<Camera>,
    /// The tilted view a command asked for, while the prompt is open.
    asked: Option<Camera>,
    /// "Allow once": the view may leave the plane until it is back on it.
    allowed: bool,
    /// 3DORBIT waits for the answer to the prompt.
    orbit_asked: bool,
    /// The camera generation the lock last checked.
    seen: u64,
}

/// The prompt's command name. The keywords come back as `_PLANLOCK ONCE` and
/// `_PLANLOCK UNLOCK`.
const PROMPT: &str = "_PLANLOCK";

impl OpenCADStudio {
    /// Whether the lock of document `i` is on. It acts in model space only.
    pub(in crate::app) fn plan_lock_on(&self, i: usize) -> bool {
        self.tabs
            .get(i)
            .filter(|tab| !tab.is_start)
            .is_some_and(|tab| tab.plan_lock.on.unwrap_or(self.prefs.plan_lock))
    }

    /// True when the lock keeps the model view of document `i` on the drafting
    /// plane now.
    pub(in crate::app) fn plan_locked(&self, i: usize) -> bool {
        self.plan_lock_on(i)
            && self.tabs.get(i).is_some_and(|tab| {
                !tab.plan_lock.allowed && tab.scene.session.current_layout == "Model"
            })
    }

    /// Turns the lock of the active document on or off. Turning it on puts a
    /// tilted model view on its drafting plane. From a sheet, that waits for
    /// the return to model space, where the prompt asks first.
    pub(in crate::app) fn set_plan_lock(&mut self, on: bool) {
        let i = self.active_tab;
        self.tabs[i].plan_lock = TabPlanLock {
            on: Some(on),
            ..Default::default()
        };
        if !on || self.tabs[i].is_start || self.tabs[i].scene.session.current_layout != "Model" {
            return;
        }
        self.tabs[i].orbit_mode = false;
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
            tab.plan_lock.on.get_or_insert(start);
        }
        let i = self.active_tab;
        if !self.plan_lock_on(i) {
            return;
        }
        let Some(tab) = self.tabs.get(i) else {
            return;
        };
        if tab.is_start
            || tab.scene.session.current_layout != "Model"
            || tab.scene.session.active_viewport.is_some()
            // A running command finishes first (its prompts may still move
            // the view); the check runs when it ends. This also skips the
            // lock's own prompt.
            || tab.active_cmd.is_some()
        {
            return;
        }
        if tab.plan_lock.asked.is_some() || tab.plan_lock.orbit_asked {
            // The prompt was cancelled: the view stays on the plane.
            let tab = &mut self.tabs[i];
            tab.plan_lock.asked = None;
            tab.plan_lock.orbit_asked = false;
            return;
        }
        let generation = tab.scene.epochs.camera_generation;
        if generation == tab.plan_lock.seen && tab.plan_lock.plan_view.is_some() {
            return;
        }
        let on_plane = self.model_view_on_plane(i);
        let tab = &mut self.tabs[i];
        tab.plan_lock.seen = generation;
        let camera = tab.scene.view_state.camera.borrow().clone();
        if on_plane {
            tab.plan_lock.allowed = false;
            tab.plan_lock.plan_view = Some(camera);
            return;
        }
        if tab.plan_lock.allowed {
            return;
        }
        tab.plan_lock.asked = Some(camera);
        match tab.plan_lock.plan_view.clone() {
            Some(plan) => {
                *tab.scene.view_state.camera.borrow_mut() = plan;
                tab.scene.epochs.camera_generation += 1;
            }
            None => {
                let r = tab.scene.viewcube_ucs_mat();
                self.plan_snap_model(i, r);
            }
        }
        self.tabs[i].plan_lock.seen = self.tabs[i].scene.epochs.camera_generation;
        self.ask_plan_lock(i);
    }

    /// 3DORBIT while the lock is on: ask before the orbit starts. True when
    /// the prompt is open and the orbit waits for it.
    pub(in crate::app) fn plan_lock_holds_orbit(&mut self, i: usize) -> bool {
        if !self.plan_locked(i) {
            return false;
        }
        self.tabs[i].plan_lock.orbit_asked = true;
        self.ask_plan_lock(i);
        true
    }

    fn ask_plan_lock(&mut self, i: usize) {
        use crate::command::{CadCommand, KeywordCommand};
        let c = KeywordCommand::new(
            PROMPT,
            "View is locked to the drafting plane. [Allow once / Unlock] <Allow once>:",
            vec![("Allow once", "ONCE", None), ("Unlock", "UNLOCK", None)],
        )
        .with_default("ONCE");
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// The answer to the prompt: `ONCE` or `UNLOCK`.
    fn answer_plan_lock(&mut self, i: usize, answer: &str) {
        let asked = self.tabs[i].plan_lock.asked.take();
        let orbit = std::mem::take(&mut self.tabs[i].plan_lock.orbit_asked);
        match answer {
            "UNLOCK" => self.set_plan_lock(false),
            _ => self.tabs[i].plan_lock.allowed = true,
        }
        let tab = &mut self.tabs[i];
        if let Some(asked) = asked {
            *tab.scene.view_state.camera.borrow_mut() = asked;
            tab.scene.epochs.camera_generation += 1;
        }
        tab.plan_lock.seen = tab.scene.epochs.camera_generation;
        if orbit {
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
