//! Review notes: placing a note, its dialog and its commit.

use super::{Message, ModalKind, OpenCADStudio};
use crate::ui::window::review_note::{EntryView, ReviewNoteMsg, ReviewNoteTarget, State};
use document::entities::Insert;
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::widget::text_editor;
use iced::Task;
use ocs_session::review_notes::{self as notes, NoteStatus};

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

/// The entries of `comment` as the dialog and the card show them.
pub(in crate::app) fn entry_views(comment: &str) -> Vec<EntryView> {
    notes::thread::parse(comment)
        .into_iter()
        .map(|entry| EntryView {
            header: match (entry.author, entry.date) {
                (Some(author), Some(date)) => format!("{author} · {date}"),
                _ => crate::tr!("review-note-dialog", "no-author"),
            },
            body: entry.body,
        })
        .collect()
}

/// The text of a text editor without the line end it keeps after the last line.
fn editor_text(content: &text_editor::Content) -> String {
    content.text().trim_end_matches(['\n', '\r']).to_string()
}

/// What a commit changes on a note in the drawing: the whole text (an
/// edit), an entry to append (a reply) and the status.
struct NoteChange<'a> {
    text: Option<&'a str>,
    entry: Option<(&'a str, &'a str, &'a str)>,
    status: Option<NoteStatus>,
}

impl OpenCADStudio {
    /// Sets the "Hide resolved notes" option, saves it and applies it to
    /// every open drawing. Nothing in a drawing changes.
    pub(in crate::app) fn set_hide_resolved_review_notes(&mut self, hide: bool) {
        self.prefs.hide_resolved_review_notes = hide;
        self.persist_settings_if_changed();
        for i in 0..self.tabs.len() {
            self.refresh_review_notes(i);
        }
    }

    /// The resolved notes of tab `i` and the hide option, up to date.
    pub(in crate::app) fn refresh_review_notes(&mut self, i: usize) {
        let hide = self.prefs.hide_resolved_review_notes;
        self.tabs[i].scene.refresh_review_notes(hide);
    }

    /// The note `handle` names in tab `i`, when it is one.
    pub(in crate::app) fn review_note_insert(&self, i: usize, handle: Handle) -> Option<&Insert> {
        let doc = &self.tabs[i].scene.session.document;
        match doc.get_entity(handle) {
            Some(EntityType::Insert(insert)) if notes::is_note(doc, insert) => Some(insert),
            _ => None,
        }
    }

    pub(in crate::app) fn open_review_note(&mut self, target: ReviewNoteTarget) {
        let (comment, resolved) = match target {
            ReviewNoteTarget::New(_) => (String::new(), false),
            ReviewNoteTarget::Existing(handle) => {
                let Some(note) = self.review_note_insert(self.active_tab, handle) else {
                    return;
                };
                (
                    notes::note_comment(note),
                    notes::note_status(note) == NoteStatus::Resolved,
                )
            }
        };
        let name_needed = review_note_author(&self.prefs.review_note_name).is_none();
        let entries = entry_views(&comment);
        self.dialogs.review_note =
            Some(State::new(target, comment, entries, resolved, name_needed));
        self.active_modal = Some(ModalKind::ReviewNote);
        self.reset_modal_geometry();
    }

    /// The note the card is for, with its entries and status: one note
    /// selected, no command running and the dialog closed. Check the block
    /// table only if the selection is a single visible insert.
    pub(in crate::app) fn review_note_card_content(
        &self,
        i: usize,
    ) -> Option<(Handle, Vec<EntryView>, bool)> {
        let tab = &self.tabs[i];
        // This runs on every pan and zoom. Only a selected insert needs
        // the block table scan, which review_note_insert already performs.
        if tab.is_start
            || tab.active_cmd.is_some()
            || !self.command_line.input.is_empty()
            || self.active_modal == Some(ModalKind::ReviewNote)
        {
            return None;
        }
        let selected = &tab.scene.session.selection_set.selected;
        if selected.len() != 1 {
            return None;
        }
        let handle = *selected.iter().next()?;
        if tab.scene.entity_temporarily_hidden(handle) {
            return None;
        }
        let note = self.review_note_insert(i, handle)?;
        // Folded by a click outside it, for as long as the selection stays.
        let generation = tab.scene.session.selection_set.membership_generation;
        if self.dialogs.review_note_card_folded == Some((i, handle, generation)) {
            return None;
        }
        let resolved = notes::note_status(note) == NoteStatus::Resolved;
        Some((handle, entry_views(&notes::note_comment(note)), resolved))
    }

    /// A press on the canvas of tab `i` at `p`: off the selected note's
    /// marker, its card folds away (the note stays selected); on the marker,
    /// the card opens again. True when the press folded an open card: that
    /// click is used up, as a click off a popup is, and starts no selection.
    pub(in crate::app) fn review_note_card_press(&mut self, i: usize, p: iced::Point) -> bool {
        let shown = self
            .review_note_card_content(i)
            .map(|(handle, _, _)| handle);
        let selection = &self.tabs[i].scene.session.selection_set;
        let generation = selection.membership_generation;
        let handle = match selection.selected.iter().collect::<Vec<_>>()[..] {
            [handle] => *handle,
            _ => return false,
        };
        if self.review_note_insert(i, handle).is_none() {
            return false;
        }
        if self.review_note_marker_hit(i, handle, p) {
            self.dialogs.review_note_card_folded = None;
            return false;
        }
        self.dialogs.review_note_card_folded = Some((i, handle, generation));
        shown == Some(handle)
    }

    /// Whether `p` on the canvas is on the marker of the note `handle`.
    fn review_note_marker_hit(&self, i: usize, handle: Handle, p: iced::Point) -> bool {
        let Some(note) = self.review_note_insert(i, handle) else {
            return false;
        };
        let base = glam::DVec3::new(
            note.insert_point.x,
            note.insert_point.y,
            note.insert_point.z,
        );
        let corner = base + glam::DVec3::new(note.x_scale(), note.y_scale(), 0.0);
        let (Some(a), Some(b)) = (
            self.review_note_screen_point(i, base),
            self.review_note_screen_point(i, corner),
        ) else {
            return false;
        };
        // A few pixels of slack, as a pick has.
        let slack = 4.0;
        p.x >= a.x.min(b.x) - slack
            && p.x <= a.x.max(b.x) + slack
            && p.y >= a.y.min(b.y) - slack
            && p.y <= a.y.max(b.y) + slack
    }

    /// The card beside the selected note, and its place on the canvas: the
    /// marker's top right corner.
    pub(in crate::app) fn review_note_card(
        &self,
        i: usize,
    ) -> Option<(iced::Point, iced::Element<'_, Message>)> {
        let (handle, entries, resolved) = self.review_note_card_content(i)?;
        let note = self.review_note_insert(i, handle)?;
        let corner = glam::DVec3::new(
            note.insert_point.x + note.x_scale(),
            note.insert_point.y + note.y_scale(),
            note.insert_point.z,
        );
        let at = self.review_note_screen_point(i, corner)?;
        Some((
            at,
            crate::ui::window::review_note::card(handle, entries, resolved),
        ))
    }

    /// A drawing point on the canvas of tab `i`: through the model camera
    /// in Model, through the paper view on a layout.
    fn review_note_screen_point(&self, i: usize, p: glam::DVec3) -> Option<iced::Point> {
        let tab = &self.tabs[i];
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let camera = tab.scene.view_state.camera.borrow();
        if tab.scene.session.current_layout != "Model" {
            // The paper view, as its grips are placed.
            let half_h = f64::from(camera.ortho_size());
            let half_w = half_h * f64::from(if vh > 0.0 { vw / vh } else { 1.0 });
            let x = (p.x - camera.target.x + half_w) / (2.0 * half_w) * f64::from(vw);
            let y = (camera.target.y + half_h - p.y) / (2.0 * half_h) * f64::from(vh);
            return (x.is_finite() && y.is_finite()).then(|| iced::Point::new(x as f32, y as f32));
        }
        let tile = tab.scene.active_model_tile_bounds(vw, vh);
        let at = camera.projector(tile)(p)?;
        Some(iced::Point::new(tile.x + at.x, tile.y + at.y))
    }

    pub(in crate::app) fn on_review_note(&mut self, msg: ReviewNoteMsg) -> Task<Message> {
        if let ReviewNoteMsg::Open(handle) = msg {
            self.open_review_note(ReviewNoteTarget::Existing(handle));
            return Task::none();
        }
        let Some(state) = self.dialogs.review_note.as_mut() else {
            return Task::none();
        };
        match msg {
            ReviewNoteMsg::Open(_) => {}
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
            // Resolve and Reopen act at once, with any reply typed so far.
            ReviewNoteMsg::ToggleStatus => {
                state.status_resolved = !state.status_resolved;
                self.commit_review_note();
                // Still open: the commit was refused (no name); the status
                // goes back to what the drawing has.
                if let Some(state) = self.dialogs.review_note.as_mut() {
                    state.status_resolved = state.saved_resolved;
                }
            }
            ReviewNoteMsg::EditText(true) => {
                state.raw = Some(text_editor::Content::with_text(&state.comment));
            }
            ReviewNoteMsg::EditText(false) => {
                if let Some(raw) = state.raw.take() {
                    state.comment = editor_text(&raw);
                    state.entries = entry_views(&state.comment);
                }
            }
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
        let reply = state.reply.text();
        let replied = !reply.trim().is_empty();
        if !replied && matches!(state.target, ReviewNoteTarget::New(_)) {
            self.review_note_error(crate::tr!("review-note-dialog", "empty"));
            return;
        }
        // A name is needed only for an entry to append.
        let author = self.review_note_entry_author(state);
        if replied && author.is_none() {
            self.review_note_error(crate::tr!("review-note-dialog", "name-needed"));
            return;
        }
        // The whole text as edited (Edit text, now or before), and the entry
        // to add. A reply is appended to the stored text, so the codes of
        // the earlier entries stay; only an edit rewrites the whole text.
        let edited = state
            .raw
            .as_ref()
            .map_or_else(|| state.comment.clone(), editor_text);
        let today = today();
        let entry = author
            .as_deref()
            .filter(|_| replied)
            .map(|author| (author, today.as_str(), reply.as_str()));
        let status = if state.status_resolved {
            NoteStatus::Resolved
        } else {
            NoteStatus::Open
        };
        let text_changed = edited != state.saved_comment;
        let status_changed = state.status_resolved != state.saved_resolved;
        let asked_name = state.name.is_some() && replied;
        match state.target {
            ReviewNoteTarget::New(at) => {
                let comment = entry.map_or_else(String::new, |(author, date, body)| {
                    notes::thread::append("", author, date, body)
                });
                self.place_review_note(at, &comment);
            }
            ReviewNoteTarget::Existing(handle)
                if text_changed || entry.is_some() || status_changed =>
            {
                let change = NoteChange {
                    text: text_changed.then_some(edited.as_str()),
                    entry,
                    status: status_changed.then_some(status),
                };
                self.change_review_note(handle, change);
            }
            // Nothing to change: no undo step, the drawing stays unmodified.
            ReviewNoteTarget::Existing(_) => {}
        }
        if let (true, Some(author)) = (asked_name, author) {
            self.prefs.review_note_name = author;
            self.persist_settings_if_changed();
        }
        self.close_active_modal();
    }

    /// Writes a note's changes: one undo step.
    fn change_review_note(&mut self, handle: Handle, change: NoteChange<'_>) {
        let i = self.active_tab;
        self.push_undo_snapshot(i, "REVIEWNOTE");
        if let Some(EntityType::Insert(note)) =
            self.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            if let Some(text) = change.text {
                notes::set_note_comment(note, text);
            }
            if let Some((author, date, body)) = change.entry {
                notes::append_note_entry(note, author, date, body);
            }
            if let Some(status) = change.status {
                notes::set_note_status(note, status);
            }
        }
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
    }

    /// Adds a note at `at` with `comment`, with the note layer and block when
    /// the drawing has none: one undo step.
    fn place_review_note(&mut self, at: [f64; 3], comment: &str) {
        let i = self.active_tab;
        // The size the notes here already share, so all notes in a space
        // are one size; the first note's size comes from the zoom.
        let scale = self
            .review_note_space_size(i)
            .unwrap_or_else(|| self.review_note_scale(i, at));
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
        self.commit_entity_handle_preserve_layer(EntityType::Insert(Box::new(note)));
        self.sync_layer_panel(i);
        self.tabs[i].dirty = true;
    }

    /// The marker size the notes in the space of tab `i` share (model space,
    /// the layout, or the block in the block editor), or `None` when the
    /// space has no note.
    pub(in crate::app) fn review_note_space_size(&self, i: usize) -> Option<f64> {
        let scene = &self.tabs[i].scene;
        notes::note_block(&scene.session.document)?;
        notes::space_note_size(&scene.session.document, scene.interaction_block_handle())
    }

    /// Gives every note in the space of tab `i` the marker size `size`: one
    /// undo step. Notes on a locked layer keep their size. The number of notes
    /// whose size changed, and of those the lock kept; when none changed, the
    /// drawing stays as it was and there is no undo step.
    pub(in crate::app) fn resize_review_notes(&mut self, i: usize, size: f64) -> (usize, usize) {
        let doc = &self.tabs[i].scene.session.document;
        let space = self.tabs[i].scene.interaction_block_handle();
        let (locked, handles): (Vec<Handle>, Vec<Handle>) = doc
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(note)
                    if note.common.owner_handle == space
                        && notes::is_note(doc, note)
                        && !notes::same_size(notes::note_size(note), size) =>
                {
                    Some(note.common.handle)
                }
                _ => None,
            })
            .partition(|&handle| self.tabs[i].scene.is_layer_locked(handle));
        if handles.is_empty() {
            return (0, locked.len());
        }
        self.push_undo_snapshot(i, "REVIEWNOTE");
        let scene = &mut self.tabs[i].scene;
        for &handle in &handles {
            if let Some(EntityType::Insert(note)) = scene.session.document.get_entity_mut(handle) {
                notes::set_note_size(note, size);
            }
        }
        let changes: Vec<_> = handles
            .iter()
            .map(|&handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        (handles.len(), locked.len())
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
