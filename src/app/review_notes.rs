//! Review notes: placing a note, its dialog and its commit.

use super::{Message, ModalKind, OpenCADStudio};
use crate::ui::window::review_note::{ReviewNoteMsg, ReviewNoteTarget, State};
use document::types::Vector3;
use document::EntityType;
use iced::Task;
use ocs_session::review_notes as notes;

/// The size of a new note's marker on screen, in pixels.
const MARKER_PIXELS: f64 = 24.0;

#[cfg(test)]
thread_local! {
    /// Stands in for the computer's user name in tests: `Some(None)` is a
    /// computer that gives none.
    pub(super) static SYSTEM_NAME: std::cell::RefCell<Option<Option<String>>> = const { std::cell::RefCell::new(None) };
}

fn system_name() -> Option<String> {
    #[cfg(test)]
    if let Some(name) = SYSTEM_NAME.with(|name| name.borrow().clone()) {
        return name;
    }
    ocs_model::entities::field::login_name()
}

/// The author written on a new entry: the name set in Options, else the
/// computer's user name.
pub(crate) fn review_note_author(setting: &str) -> Option<String> {
    match setting.trim() {
        "" => system_name(),
        name => Some(name.to_string()),
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn open_review_note(&mut self, target: ReviewNoteTarget) {
        let name_needed = review_note_author(&self.prefs.review_note_name).is_none();
        self.dialogs.review_note = Some(State::new(target, Vec::new(), false, name_needed));
        self.active_modal = Some(ModalKind::ReviewNote);
        self.reset_modal_geometry();
    }

    pub(in crate::app) fn on_review_note(&mut self, msg: ReviewNoteMsg) -> Task<Message> {
        let Some(state) = self.dialogs.review_note.as_mut() else {
            return Task::none();
        };
        match msg {
            ReviewNoteMsg::Reply(action) => {
                state.reply.perform(action);
                state.error = None;
            }
            ReviewNoteMsg::Raw(action) => {
                if let Some(raw) = state.raw.as_mut() {
                    raw.perform(action);
                }
            }
            ReviewNoteMsg::Name(name) => {
                state.name = Some(name);
                state.error = None;
            }
            ReviewNoteMsg::ToggleStatus => state.status_resolved = !state.status_resolved,
            ReviewNoteMsg::EditText(_) => {}
            ReviewNoteMsg::Commit => self.commit_review_note(),
        }
        Task::none()
    }

    /// The author of the next entry: the name typed in the dialog when it
    /// asked for one, else the name from Options or the computer.
    fn review_note_entry_author(&self, state: &State) -> Option<String> {
        match &state.name {
            Some(name) => Some(name.trim().to_string()).filter(|name| !name.is_empty()),
            None => review_note_author(&self.prefs.review_note_name),
        }
    }

    fn review_note_error(&mut self, error: String) {
        if let Some(state) = self.dialogs.review_note.as_mut() {
            state.error = Some(error);
        }
    }

    fn commit_review_note(&mut self) {
        let Some(state) = self.dialogs.review_note.as_ref() else {
            return;
        };
        let Some(author) = self.review_note_entry_author(state) else {
            self.review_note_error(crate::tr!("review-note-dialog", "name-needed"));
            return;
        };
        let reply = state.reply.text();
        let asked_name = state.name.is_some();
        match state.target {
            ReviewNoteTarget::New(at) => {
                if reply.trim().is_empty() {
                    self.review_note_error(crate::tr!("review-note-dialog", "empty"));
                    return;
                }
                let today = today();
                let comment = notes::thread::append("", &author, &today, &reply);
                self.place_review_note(at, &comment);
            }
            ReviewNoteTarget::Existing(_) => {}
        }
        if asked_name {
            self.prefs.review_note_name = author;
            self.persist_settings_if_changed();
        }
        self.close_active_modal();
    }

    /// Adds a note at `at` with `comment`, with the note layer and block when
    /// the drawing has none: one undo step.
    fn place_review_note(&mut self, at: [f64; 3], comment: &str) {
        let i = self.active_tab;
        let scale = self.review_note_scale(i, at);
        self.push_undo_snapshot(i, "REVIEWNOTE");
        let scene = &mut self.tabs[i].scene;
        notes::ensure_note_layer(&mut scene.session.document);
        if notes::note_block(&scene.session.document).is_none() {
            // Through the scene, so the block's display caches know it.
            let name = notes::free_block_name(&scene.session.document);
            scene.define_block_raw(&name, Vector3::new(0.0, 0.0, 0.0), notes::marker());
            notes::tag_note_block(&mut scene.session.document, &name);
        }
        let note = notes::new_note(
            &scene.session.document,
            Vector3::new(at[0], at[1], at[2]),
            scale,
            comment,
        );
        self.commit_entity_handle_preserve_layer(EntityType::Insert(note));
        self.sync_layer_panel(i);
        self.tabs[i].dirty = true;
    }

    /// The scale that makes a new marker `MARKER_PIXELS` wide at the current
    /// zoom.
    fn review_note_scale(&self, i: usize, at: [f64; 3]) -> f64 {
        let tab = &self.tabs[i];
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let camera = tab.scene.view_state.camera.borrow();
        let pixels_per_unit = if tab.scene.session.current_layout != "Model" {
            // The paper view: the camera's half height spans half the canvas.
            f64::from(vh) / (2.0 * f64::from(camera.ortho_size()))
        } else {
            let tile = tab.scene.active_model_tile_bounds(vw, vh);
            let project = camera.projector(tile);
            let p = glam::DVec3::from_array(at);
            match (project(p), project(p + glam::DVec3::X)) {
                (Some(a), Some(b)) => f64::from(a.distance(b)),
                _ => 0.0,
            }
        };
        if pixels_per_unit.is_finite() && pixels_per_unit > 1e-12 {
            MARKER_PIXELS / pixels_per_unit
        } else {
            1.0
        }
    }
}

/// Today's local date, `yyyy-mm-dd`, for a new entry's header.
pub(in crate::app) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local = secs as f64 + crate::entities::field::utc_offset_days_at(secs) * 86_400.0;
    ocs_survey::conform::iso_date((local / 86_400.0).floor() as i64)
}
