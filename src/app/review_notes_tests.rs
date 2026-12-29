use super::review_notes::review_note_author;

#[test]
fn author_prefers_the_setting() {
    assert_eq!(review_note_author("  Pat  ").as_deref(), Some("Pat"));
}

#[test]
fn author_falls_back_to_the_system_name() {
    assert_eq!(
        review_note_author(""),
        ocs_model::entities::field::login_name()
    );
    assert_eq!(
        review_note_author("   "),
        ocs_model::entities::field::login_name()
    );
}

use super::OpenCADStudio;
use crate::ui::window::review_note::ReviewNoteMsg;
use document::entities::Insert;
use document::EntityType;
use iced::widget::text_editor::{Action, Edit};
use ocs_session::review_notes as notes;

/// A drawing in a sized view, with a name for the entries.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.prefs.review_note_name = "Tester".into();
    app
}

fn type_text(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let _ = app.on_review_note(ReviewNoteMsg::Reply(Action::Edit(Edit::Insert(c))));
    }
}

fn start_note(app: &mut OpenCADStudio, x: f64, y: f64) {
    let _ = app.dispatch_command("REVIEWNOTE");
    let _ = app.dispatch_command(&format!("REVIEWNOTE_POINT_PICKED {x} {y} 0"));
}

fn notes_in(app: &OpenCADStudio) -> Vec<Insert> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Insert(insert) if notes::is_note(doc, insert) => Some(insert.as_ref().clone()),
            _ => None,
        })
        .collect()
}

fn undo_count(app: &OpenCADStudio) -> usize {
    let tab = app.active_tab;
    app.tabs[tab]
        .history
        .undo_stack
        .step_labels(app.open_command_run(tab))
        .len()
}

#[test]
fn reviewnote_creates_one_note_in_one_undo_step() {
    let mut app = app();
    app.finish_all_pending_history();
    let before = undo_count(&app);
    start_note(&mut app, 5.0, 5.0);
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ReviewNote));
    type_text(&mut app, "Check this.");
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    app.finish_all_pending_history();
    assert_eq!(app.active_modal, None);

    let placed = notes_in(&app);
    assert_eq!(placed.len(), 1);
    let note = &placed[0];
    assert_eq!(
        note.insert_point,
        document::types::Vector3::new(5.0, 5.0, 0.0)
    );
    assert_eq!(note.common.layer, notes::LAYER_NAME);
    let entries = notes::thread::parse(&notes::note_comment(note));
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].author.as_deref(), Some("Tester"));
    assert_eq!(
        entries[0].date.as_deref(),
        Some(super::review_notes::today().as_str())
    );
    assert_eq!(entries[0].body, "Check this.");
    assert_eq!(notes::note_status(note), notes::NoteStatus::Open);
    assert!(app.tabs[app.active_tab].dirty);
    assert_eq!(undo_count(&app), before + 1);

    app.undo_active_tab();
    let doc = &app.tabs[app.active_tab].scene.session.document;
    assert!(notes_in(&app).is_empty());
    assert!(notes::note_block(doc).is_none());
    assert!(!doc.layers.contains(notes::LAYER_NAME));
}

#[test]
fn cancel_creates_nothing() {
    let mut app = app();
    app.finish_all_pending_history();
    let before = undo_count(&app);
    start_note(&mut app, 1.0, 1.0);
    type_text(&mut app, "Never mind.");
    let _ = app.update(crate::app::Message::CloseModal);
    app.finish_all_pending_history();
    let doc = &app.tabs[app.active_tab].scene.session.document;
    assert!(notes::note_block(doc).is_none());
    assert!(!doc.layers.contains(notes::LAYER_NAME));
    assert_eq!(undo_count(&app), before);
    assert!(!app.tabs[app.active_tab].dirty);
}

#[test]
fn empty_first_comment_cannot_commit() {
    let mut app = app();
    start_note(&mut app, 1.0, 1.0);
    type_text(&mut app, "  ");
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ReviewNote));
    assert!(app.dialogs.review_note.as_ref().unwrap().error.is_some());
    assert!(notes::note_block(&app.tabs[app.active_tab].scene.session.document).is_none());
}

#[test]
fn missing_name_is_asked_once_and_saved() {
    let mut app = app();
    app.prefs.review_note_name = String::new();
    super::review_notes::SYSTEM_NAME.with(|name| *name.borrow_mut() = Some(None));
    start_note(&mut app, 1.0, 1.0);
    type_text(&mut app, "x");
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    assert!(notes_in(&app).is_empty(), "no author, no note");
    let _ = app.on_review_note(ReviewNoteMsg::Name("Pat".into()));
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    assert_eq!(app.prefs.review_note_name, "Pat");
    let entries = notes::thread::parse(&notes::note_comment(&notes_in(&app)[0]));
    assert_eq!(entries[0].author.as_deref(), Some("Pat"));
}

/// Shows `size` drawing units, places a note at `x` and gives its marker
/// size.
fn place_at_zoom(app: &mut OpenCADStudio, x: f64, size: f64) -> f64 {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .fit_to_bounds_f64(
            glam::DVec3::new(0.0, 0.0, 0.0),
            glam::DVec3::new(size, size, 0.0),
            800.0 / 600.0,
        );
    let handle = place(app, x, "x");
    notes::note_size(&note_at(app, handle))
}

#[test]
fn the_first_note_takes_its_size_from_the_zoom() {
    let near = place_at_zoom(&mut app(), 1.0, 100.0);
    let far = place_at_zoom(&mut app(), 1.0, 400.0);
    assert!((far / near - 4.0).abs() < 1e-3, "{near} and {far}");
}

#[test]
fn the_next_notes_take_the_size_of_the_first() {
    let mut app = app();
    let first = place_at_zoom(&mut app, 1.0, 100.0);
    let second = place_at_zoom(&mut app, 2.0, 400.0);
    assert!(notes::same_size(first, second), "{first} and {second}");
}

/// Types the Size keyword and `answer` at the REVIEWNOTE prompts.
/// What the command line said to it.
fn type_size(app: &mut OpenCADStudio, answer: &str) -> String {
    use crate::app::Message;
    use crate::ui::command_line::CommandLineMsg;
    let mut said = 0;
    for text in ["REVIEWNOTE", "S", answer] {
        if text == answer {
            let command = app.tabs[app.active_tab].active_cmd.as_ref();
            let prompt = command.expect("the command runs").prompt();
            assert!(prompt.contains("marker size"), "{prompt}");
            said = app.command_line.history.len();
        }
        let _ = app.update(Message::CommandInput(text.to_string()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    }
    app.finish_all_pending_history();
    let lines = app.command_line.history[said..].iter();
    let said: Vec<_> = lines.map(|line| line.text.as_str()).collect();
    // Without the marks that keep a number apart from right-to-left text.
    said.join("\n").replace(['\u{2068}', '\u{2069}'], "")
}

#[test]
fn the_size_keyword_resizes_every_note_in_one_undo_step() {
    let mut app = app();
    let handles = [place(&mut app, 1.0, "a"), place(&mut app, 2.0, "b")];
    let old = notes::note_size(&note_at(&app, handles[0]));
    let before = undo_count(&app);
    let said = type_size(&mut app, "7.5");
    assert!(said.contains("resized: 2"), "{said}");
    assert!(!said.contains("locked"), "{said}");
    for (handle, x) in handles.into_iter().zip([1.0, 2.0]) {
        let note = note_at(&app, handle);
        assert!(notes::same_size(notes::note_size(&note), 7.5));
        assert!((note.insert_point.x - x).abs() < 1e-9, "the marker moved");
    }
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert_eq!(undo_count(&app), before + 1);
    // The next note takes the new size.
    let next = place(&mut app, 3.0, "c");
    assert!(notes::same_size(
        notes::note_size(&note_at(&app, next)),
        7.5
    ));

    app.undo_active_tab();
    app.undo_active_tab();
    for handle in handles {
        assert!(notes::same_size(
            notes::note_size(&note_at(&app, handle)),
            old
        ));
    }
}

#[test]
fn enter_at_the_size_prompt_makes_notes_of_different_sizes_even() {
    let mut app = app();
    for x in [1.0, 2.0, 3.0] {
        place(&mut app, x, "x");
    }
    let shared = notes::note_size(&notes_in(&app)[0]);
    set_note(&mut app, 1, |note| notes::set_note_size(note, shared * 3.0));
    type_size(&mut app, "");
    for note in notes_in(&app) {
        assert!(notes::same_size(notes::note_size(&note), shared));
    }
}

#[test]
fn a_size_that_changes_nothing_is_not_an_undo_step() {
    let mut app = app();
    place(&mut app, 1.0, "x");
    app.tabs[app.active_tab].dirty = false;
    let before = undo_count(&app);
    let said = type_size(&mut app, "");
    assert!(said.contains("resized: 0"), "{said}");
    assert_eq!(undo_count(&app), before);
    assert!(!app.tabs[app.active_tab].dirty);
}

#[test]
fn a_size_that_is_not_positive_is_refused() {
    let mut app = app();
    let handle = place(&mut app, 1.0, "x");
    let old = notes::note_size(&note_at(&app, handle));
    for bad in ["0", "-2", "abc"] {
        let said = type_size(&mut app, bad);
        let asked = app.tabs[app.active_tab].active_cmd.is_some();
        assert!(asked, "{bad} ends the command: {said}");
        assert_eq!(notes::note_size(&note_at(&app, handle)), old, "{bad}");
        app.tabs[app.active_tab].active_cmd = None;
    }
}

/// The line can also come from a script, without the checks of the prompt.
#[test]
fn a_size_line_that_is_not_a_size_does_nothing() {
    let mut app = app();
    place(&mut app, 1.0, "x");
    let before = undo_count(&app);
    for bad in ["0", "-2", "inf", "x"] {
        let said = app.command_line.history.len();
        let _ = app.dispatch_command(&format!("REVIEWNOTE_SIZE {bad}"));
        let lines = &app.command_line.history[said..];
        assert!(
            !lines.iter().any(|line| line.text.contains("resized")),
            "{bad}"
        );
    }
    app.finish_all_pending_history();
    assert_eq!(undo_count(&app), before);
}

#[test]
fn notes_on_a_locked_layer_keep_their_size() {
    let mut app = app();
    let handle = place(&mut app, 1.0, "x");
    let old = notes::note_size(&note_at(&app, handle));
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .layers
        .get_mut(notes::LAYER_NAME)
        .unwrap()
        .flags
        .locked = true;
    let before = undo_count(&app);
    let said = type_size(&mut app, "7.5");
    assert!(said.contains("locked layer, not resized: 1"), "{said}");
    assert_eq!(notes::note_size(&note_at(&app, handle)), old);
    assert_eq!(undo_count(&app), before);
}

/// A layout is in paper units, so its notes do not share the size of the
/// notes in model space. Inside a viewport, the notes are in model space.
#[test]
fn each_space_has_a_marker_size_of_its_own() {
    use crate::app::Message;
    use crate::ui::messages::LayoutMsg;
    let mut app = app();
    let i = app.active_tab;
    let in_model = place(&mut app, 1.0, "x");
    type_size(&mut app, "50");
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    assert_eq!(app.review_note_space_size(i), None);
    let on_sheet = place(&mut app, 2.0, "x");
    type_size(&mut app, "5");
    assert!(notes::same_size(
        notes::note_size(&note_at(&app, on_sheet)),
        5.0
    ));
    assert!(notes::same_size(
        notes::note_size(&note_at(&app, in_model)),
        50.0
    ));
    let _ = app.run_command_line("MSPACE");
    assert!(app.tabs[i].scene.session.active_viewport.is_some());
    let inside = place(&mut app, 3.0, "x");
    assert!(notes::same_size(
        notes::note_size(&note_at(&app, inside)),
        50.0
    ));
}

/// The sample drawing for a check in other programs: its four notes are
/// described in `tests/fixtures/review-notes/sample.md`.
fn sample_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("review-notes")
        .join("sample.dwg")
}

fn set_note(app: &mut OpenCADStudio, index: usize, change: impl FnOnce(&mut Insert)) {
    let i = app.active_tab;
    let handle = {
        let doc = &app.tabs[i].scene.session.document;
        let mut found: Vec<_> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Insert(insert) if notes::is_note(doc, insert) => {
                    Some((insert.insert_point.x, insert.common.handle))
                }
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found[index].1
    };
    if let Some(EntityType::Insert(insert)) =
        app.tabs[i].scene.session.document.get_entity_mut(handle)
    {
        change(insert);
    }
}

#[test]
#[ignore = "writes the sample drawing: OCS_REVIEW_NOTES_SAMPLE=<path>"]
fn write_review_notes_sample() {
    let path = std::env::var_os("OCS_REVIEW_NOTES_SAMPLE")
        .expect("OCS_REVIEW_NOTES_SAMPLE names the file to write");
    let mut app = app();
    for x in [0.0, 5.0, 10.0, 15.0] {
        start_note(&mut app, x, 0.0);
        type_text(&mut app, "Wall thickness does not match section A-A.");
        let _ = app.on_review_note(ReviewNoteMsg::Commit);
    }
    let first = notes::note_comment(&notes_in(&app)[0]);
    let reply = notes::thread::append(
        &first,
        "Drafter",
        "2026-12-18",
        "Fixed in rev C, see detail 4.",
    );
    set_note(&mut app, 1, |n| notes::set_note_comment(n, &reply));
    set_note(&mut app, 2, |n| {
        notes::set_note_comment(n, &reply);
        notes::set_note_status(n, notes::NoteStatus::Resolved);
    });
    // As another program's attribute editor may leave it: loose text before
    // the first header and a colour code.
    set_note(&mut app, 3, |n| {
        let comment = n
            .attributes
            .iter_mut()
            .find(|a| a.tag == notes::TAG_COMMENT)
            .unwrap();
        let coded = "Checked on site.\\P\\PReviewer, 2026-12-17:\\P{\\C1;Grid line B} is missing.";
        comment.value = coded.into();
        comment.embedded_mtext.as_mut().unwrap().value = coded.into();
    });
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let bytes = crate::io::save_to_bytes(doc, "dwg", document::DxfVersion::AC1032).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn sample_fixture_reads_as_documented() {
    let bytes = std::fs::read(sample_path()).expect("the sample drawing");
    let doc = crate::io::load_bytes("sample.dwg", bytes).unwrap();
    let mut found: Vec<&Insert> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(insert) if notes::is_note(&doc, insert) => Some(insert.as_ref()),
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.insert_point.x.total_cmp(&b.insert_point.x));
    assert_eq!(found.len(), 4);
    let entries = |n: &Insert| notes::thread::parse(&notes::note_comment(n));
    assert_eq!(entries(found[0]).len(), 1);
    assert_eq!(notes::note_status(found[0]), notes::NoteStatus::Open);
    assert_eq!(entries(found[1]).len(), 2);
    assert_eq!(entries(found[1])[1].author.as_deref(), Some("Drafter"));
    assert_eq!(notes::note_status(found[2]), notes::NoteStatus::Resolved);
    let edited = entries(found[3]);
    assert_eq!(edited[0].author, None);
    assert_eq!(edited[0].body, "Checked on site.");
    assert_eq!(edited[1].author.as_deref(), Some("Reviewer"));
    assert_eq!(edited[1].body, "Grid line B is missing.");
}

#[test]
fn an_r14_dxf_save_lists_the_review_notes() {
    let mut app = app();
    let i = app.active_tab;
    assert!(app
        .conversion_losses_to_confirm(i, "dxf", document::DxfVersion::AC1014)
        .is_none());
    start_note(&mut app, 1.0, 1.0);
    type_text(&mut app, "x");
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    let losses = app
        .conversion_losses_to_confirm(i, "dxf", document::DxfVersion::AC1014)
        .unwrap();
    assert_eq!(losses.len(), 1);
    assert!(losses[0].contains("review note"), "{losses:?}");
    // An older DWG keeps the conversation as one attribute per line.
    assert!(app
        .conversion_losses_to_confirm(i, "dwg", document::DxfVersion::AC1027)
        .is_none());
    assert!(app
        .conversion_losses_to_confirm(i, "dxf", document::DxfVersion::AC1015)
        .is_none());
}

// ── Existing notes: replies, status, raw text, double-click ─────────────

/// Places a note through the dialog and gives its handle.
fn place(app: &mut OpenCADStudio, x: f64, text: &str) -> document::Handle {
    start_note(app, x, 0.0);
    type_text(app, text);
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    app.finish_all_pending_history();
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .find_map(|e| match e {
            EntityType::Insert(insert)
                if notes::is_note(doc, insert) && insert.insert_point.x == x =>
            {
                Some(insert.common.handle)
            }
            _ => None,
        })
        .unwrap()
}

fn note_at(app: &OpenCADStudio, handle: document::Handle) -> Insert {
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
    {
        Some(EntityType::Insert(insert)) => insert.as_ref().clone(),
        _ => panic!("no note"),
    }
}

fn open(app: &mut OpenCADStudio, handle: document::Handle) {
    app.open_review_note(crate::ui::window::review_note::ReviewNoteTarget::Existing(
        handle,
    ));
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ReviewNote));
}

fn commit(app: &mut OpenCADStudio) {
    let _ = app.on_review_note(ReviewNoteMsg::Commit);
    app.finish_all_pending_history();
}

#[test]
fn opening_a_note_shows_its_entries_and_status() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    open(&mut app, note);
    let state = app.dialogs.review_note.as_ref().unwrap();
    assert_eq!(state.entries.len(), 1);
    assert!(state.entries[0].header.contains("Tester"));
    assert_eq!(state.entries[0].body, "First.");
    assert!(!state.status_resolved);
}

#[test]
fn reply_appends_one_entry_in_one_undo_step() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let before = undo_count(&app);
    open(&mut app, note);
    type_text(&mut app, "Second.");
    commit(&mut app);
    assert_eq!(app.active_modal, None);
    let entries = notes::thread::parse(&notes::note_comment(&note_at(&app, note)));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].body, "Second.");
    assert_eq!(undo_count(&app), before + 1);
}

#[test]
fn undo_reply_restores_the_thread() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let first = notes::note_comment(&note_at(&app, note));
    open(&mut app, note);
    type_text(&mut app, "Second.");
    commit(&mut app);
    app.undo_active_tab();
    assert_eq!(notes::note_comment(&note_at(&app, note)), first);
}

#[test]
fn empty_reply_changes_nothing() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    app.tabs[app.active_tab].dirty = false;
    let before = undo_count(&app);
    open(&mut app, note);
    type_text(&mut app, "  \n");
    commit(&mut app);
    assert_eq!(app.active_modal, None);
    assert_eq!(undo_count(&app), before);
    assert!(!app.tabs[app.active_tab].dirty);
}

#[test]
fn resolve_sets_status_and_reopen_clears_it() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let before = undo_count(&app);
    open(&mut app, note);
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    commit(&mut app);
    assert_eq!(
        notes::note_status(&note_at(&app, note)),
        notes::NoteStatus::Resolved
    );
    assert_eq!(undo_count(&app), before + 1);
    open(&mut app, note);
    assert!(app.dialogs.review_note.as_ref().unwrap().status_resolved);
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    commit(&mut app);
    assert_eq!(
        notes::note_status(&note_at(&app, note)),
        notes::NoteStatus::Open
    );
    assert_eq!(undo_count(&app), before + 2);
}

#[test]
fn resolve_commits_at_once_and_closes_the_dialog() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let before = undo_count(&app);
    open(&mut app, note);
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    app.finish_all_pending_history();
    assert_eq!(app.active_modal, None);
    assert_eq!(
        notes::note_status(&note_at(&app, note)),
        notes::NoteStatus::Resolved
    );
    assert_eq!(undo_count(&app), before + 1);
}

#[test]
fn cancel_on_an_existing_note_changes_nothing() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let first = notes::note_comment(&note_at(&app, note));
    app.tabs[app.active_tab].dirty = false;
    let before = undo_count(&app);
    open(&mut app, note);
    type_text(&mut app, "Second.");
    let _ = app.update(crate::app::Message::CloseModal);
    app.finish_all_pending_history();
    assert_eq!(notes::note_comment(&note_at(&app, note)), first);
    assert_eq!(undo_count(&app), before);
    assert!(!app.tabs[app.active_tab].dirty);
}

#[test]
fn redo_brings_back_a_reply_and_a_resolve() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    open(&mut app, note);
    type_text(&mut app, "Second.");
    commit(&mut app);
    let replied = notes::note_comment(&note_at(&app, note));
    app.undo_active_tab();
    app.redo_active_tab();
    assert_eq!(notes::note_comment(&note_at(&app, note)), replied);
    open(&mut app, note);
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    app.finish_all_pending_history();
    app.undo_active_tab();
    assert_eq!(
        notes::note_status(&note_at(&app, note)),
        notes::NoteStatus::Open
    );
    app.redo_active_tab();
    assert_eq!(
        notes::note_status(&note_at(&app, note)),
        notes::NoteStatus::Resolved
    );
}

#[test]
fn a_reply_keeps_other_programs_formatting() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let coded = "Reviewer, 2026-12-17:\\P{\\C1;red} at 90\\U+00B0";
    if let Some(EntityType::Insert(insert)) = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity_mut(note)
    {
        for comment in insert
            .attributes
            .iter_mut()
            .filter(|a| a.tag == notes::TAG_COMMENT)
        {
            comment.value = coded.into();
            comment.embedded_mtext.as_mut().unwrap().value = coded.into();
        }
    }
    open(&mut app, note);
    type_text(&mut app, "Done.");
    commit(&mut app);
    let placed = note_at(&app, note);
    let comment = placed
        .attributes
        .iter()
        .find(|a| a.tag == notes::TAG_COMMENT)
        .unwrap();
    assert!(comment
        .embedded_mtext
        .as_ref()
        .unwrap()
        .value
        .starts_with(coded));
    assert_eq!(notes::thread::parse(&notes::note_comment(&placed)).len(), 2);
}

#[test]
fn reply_and_resolve_in_one_commit_is_one_undo_step() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let before = undo_count(&app);
    open(&mut app, note);
    type_text(&mut app, "Done.");
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    commit(&mut app);
    let placed = note_at(&app, note);
    assert_eq!(notes::thread::parse(&notes::note_comment(&placed)).len(), 2);
    assert_eq!(notes::note_status(&placed), notes::NoteStatus::Resolved);
    assert_eq!(undo_count(&app), before + 1);
}

#[test]
fn a_reply_needs_no_name_when_nothing_is_appended() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    app.prefs.review_note_name = String::new();
    super::review_notes::SYSTEM_NAME.with(|name| *name.borrow_mut() = Some(None));
    open(&mut app, note);
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    commit(&mut app);
    assert_eq!(
        notes::note_status(&note_at(&app, note)),
        notes::NoteStatus::Resolved
    );
}

#[test]
fn edit_text_saves_the_raw_text_as_typed() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    open(&mut app, note);
    let _ = app.on_review_note(ReviewNoteMsg::EditText(true));
    assert!(app.dialogs.review_note.as_ref().unwrap().raw.is_some());
    // Select all, then type text that has no header.
    let _ = app.on_review_note(ReviewNoteMsg::Raw(Action::SelectAll));
    for c in "free text, no header".chars() {
        let _ = app.on_review_note(ReviewNoteMsg::Raw(Action::Edit(Edit::Insert(c))));
    }
    commit(&mut app);
    assert_eq!(
        notes::note_comment(&note_at(&app, note)),
        "free text, no header"
    );
}

#[test]
fn edit_text_then_back_shows_the_edited_entries() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    open(&mut app, note);
    let _ = app.on_review_note(ReviewNoteMsg::EditText(true));
    let _ = app.on_review_note(ReviewNoteMsg::Raw(Action::SelectAll));
    for c in "A, 2026-12-01:\nx\n\nB, 2026-12-02:\ny".chars() {
        let _ = app.on_review_note(ReviewNoteMsg::Raw(Action::Edit(Edit::Insert(c))));
    }
    let _ = app.on_review_note(ReviewNoteMsg::EditText(false));
    let state = app.dialogs.review_note.as_ref().unwrap();
    assert!(state.raw.is_none());
    assert_eq!(state.entries.len(), 2);
}

#[test]
fn hand_edited_comment_is_shown_unchanged() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    if let Some(EntityType::Insert(insert)) = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity_mut(note)
    {
        let comment = insert
            .attributes
            .iter_mut()
            .find(|a| a.tag == notes::TAG_COMMENT)
            .unwrap();
        comment.embedded_mtext.as_mut().unwrap().value =
            "Checked on site.\\P\\PReviewer, 2026-12-17:\\Pok".into();
    }
    open(&mut app, note);
    let state = app.dialogs.review_note.as_ref().unwrap();
    assert_eq!(state.entries.len(), 2);
    assert_eq!(state.entries[0].body, "Checked on site.");
    assert!(!state.entries[0].header.contains("Tester"));
}

fn select_only(app: &mut OpenCADStudio, handle: document::Handle) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
    app.tabs[i].selected_handle = Some(handle);
}

#[test]
fn reviewnote_with_one_selected_note_opens_it() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    select_only(&mut app, note);
    let _ = app.dispatch_command("REVIEWNOTE");
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ReviewNote));
    assert!(matches!(
        app.dialogs.review_note.as_ref().unwrap().target,
        crate::ui::window::review_note::ReviewNoteTarget::Existing(h) if h == note
    ));
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

/// A double-click on the left edge of the marker of `handle`.
fn double_click_note(
    app: &mut OpenCADStudio,
    handle: document::Handle,
) -> Option<iced::Task<crate::app::Message>> {
    let i = app.active_tab;
    let insert = note_at(app, handle);
    let (width, height) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width,
        height,
    };
    let edge = glam::DVec3::new(
        insert.insert_point.x,
        insert.insert_point.y + 0.5 * insert.y_scale(),
        0.0,
    );
    let at = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(edge, bounds)
        .unwrap();
    app.double_click_edit(i, iced::Point::new(at.x, at.y), &None, bounds)
}

#[test]
fn double_click_on_a_note_opens_the_note_dialog() {
    for attedit in [true, false] {
        let mut app = app();
        app.prefs.double_click_block_attedit = attedit;
        let note = place(&mut app, 0.0, "First.");
        assert!(double_click_note(&mut app, note).is_some());
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::ReviewNote),
            "ATTEDIT double-click {attedit}"
        );
    }
}

#[test]
fn double_click_on_another_attributed_block_still_opens_the_attribute_editor() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    // The same block, without the tag: an ordinary attributed block.
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    let record = notes::note_block(doc).unwrap().0;
    doc.remove_object_xdata_record(record, notes::APP_NAME);
    assert!(double_click_note(&mut app, note).is_some());
    assert_ne!(app.active_modal, Some(crate::app::ModalKind::ReviewNote));
}

// ── The selection card ──────────────────────────────────────────────────

#[test]
fn card_shows_for_one_selected_note() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    assert!(app.review_note_card(i).is_none());
    select_only(&mut app, note);
    let (handle, entries, resolved) = app.review_note_card_content(i).unwrap();
    assert_eq!(handle, note);
    assert_eq!(entries.len(), 1);
    assert!(!resolved);
    assert!(app.review_note_card(i).is_some());
}

#[test]
fn no_card_for_two_selected_objects() {
    let mut app = app();
    let first = place(&mut app, 0.0, "First.");
    let second = place(&mut app, 5.0, "Second.");
    let i = app.active_tab;
    select_only(&mut app, first);
    // Added to the selection, not in place of it.
    app.tabs[i].scene.select_entity(second, false);
    assert_eq!(app.tabs[i].scene.session.selection_set.selected.len(), 2);
    assert!(app.review_note_card(i).is_none());
}

#[test]
fn no_card_while_a_command_runs_or_the_dialog_is_open() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    select_only(&mut app, note);
    let _ = app.dispatch_command("LINE");
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.review_note_card(i).is_none());
    app.tabs[i].active_cmd = None;
    open(&mut app, note);
    assert!(app.review_note_card(i).is_none());
}

#[test]
fn no_card_for_a_selection_that_is_not_a_note() {
    let mut app = app();
    let i = app.active_tab;
    let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
    let handle = app.tabs[i].scene.add_entity(EntityType::Line(line));
    select_only(&mut app, handle);
    assert!(app.review_note_card(i).is_none());
}

#[test]
fn selecting_a_note_does_not_dirty_the_tab_or_add_undo() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let before = undo_count(&app);
    select_only(&mut app, note);
    let _ = app.review_note_card(i);
    app.finish_all_pending_history();
    assert_eq!(undo_count(&app), before);
    assert!(!app.tabs[i].dirty);
}

#[test]
fn the_card_edit_button_opens_the_dialog() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let _ = app.on_review_note(ReviewNoteMsg::Open(note));
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ReviewNote));
}

// ── The card folds away on a click outside it ──────────────────────────

/// A press on the canvas at the screen point of `world`.
fn press_at(app: &mut OpenCADStudio, world: glam::DVec3) {
    let i = app.active_tab;
    let (width, height) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width,
        height,
    };
    let at = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(world, bounds)
        .unwrap();
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos =
        Some(iced::Point::new(at.x, at.y));
    let _ = app.on_viewport_left_press();
}

/// The middle of the marker of `handle`.
fn marker_middle(app: &OpenCADStudio, handle: document::Handle) -> glam::DVec3 {
    let note = note_at(app, handle);
    glam::DVec3::new(
        note.insert_point.x + 0.5 * note.x_scale(),
        note.insert_point.y + 0.5 * note.y_scale(),
        0.0,
    )
}

#[test]
fn a_click_outside_folds_the_card_and_keeps_the_selection() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    select_only(&mut app, note);
    assert!(app.review_note_card(i).is_some());
    let far =
        marker_middle(&app, note) + glam::DVec3::new(note_at(&app, note).x_scale() * 4.0, 0.0, 0.0);
    press_at(&mut app, far);
    assert!(app.review_note_card(i).is_none());
    assert!(app.tabs[i]
        .scene
        .session
        .selection_set
        .selected
        .contains(&note));
    // The click only folds the card: no selection starts, and its release
    // finishes nothing.
    assert!(app.tabs[i]
        .scene
        .selection
        .borrow()
        .input
        .left_press_pos
        .is_none());
    let _ = app.on_viewport_left_release();
    assert!(
        !app.tabs[i]
            .scene
            .selection
            .borrow()
            .input
            .click_window_first_press
    );
    assert!(app.tabs[i]
        .scene
        .session
        .selection_set
        .selected
        .contains(&note));
}

#[test]
fn the_next_click_outside_works_as_usual() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    select_only(&mut app, note);
    let far =
        marker_middle(&app, note) + glam::DVec3::new(note_at(&app, note).x_scale() * 4.0, 0.0, 0.0);
    press_at(&mut app, far);
    press_at(&mut app, far);
    assert!(app.tabs[i]
        .scene
        .selection
        .borrow()
        .input
        .left_press_pos
        .is_some());
}

#[test]
fn a_click_on_the_marker_opens_the_card_again() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    select_only(&mut app, note);
    let far =
        marker_middle(&app, note) + glam::DVec3::new(note_at(&app, note).x_scale() * 4.0, 0.0, 0.0);
    press_at(&mut app, far);
    assert!(app.review_note_card(i).is_none());
    let middle = marker_middle(&app, note);
    press_at(&mut app, middle);
    assert!(app.review_note_card(i).is_some());
}

#[test]
fn a_click_on_the_marker_keeps_the_card_open() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    select_only(&mut app, note);
    let middle = marker_middle(&app, note);
    press_at(&mut app, middle);
    assert!(app.review_note_card(i).is_some());
}

#[test]
fn selecting_the_note_again_opens_the_card() {
    let mut app = app();
    let note = place(&mut app, 0.0, "First.");
    let i = app.active_tab;
    select_only(&mut app, note);
    let far =
        marker_middle(&app, note) + glam::DVec3::new(note_at(&app, note).x_scale() * 4.0, 0.0, 0.0);
    press_at(&mut app, far);
    assert!(app.review_note_card(i).is_none());
    app.tabs[i].scene.session.deselect_all();
    select_only(&mut app, note);
    assert!(app.review_note_card(i).is_some());
}

// ── Resolved notes: dimmed, and hidden on request ──────────────────────

/// The colour the marker of `handle` draws in.
fn marker_color(app: &OpenCADStudio, handle: document::Handle) -> [f32; 4] {
    let scene = &app.tabs[app.active_tab].scene;
    scene
        .entity_wires()
        .iter()
        .find(|w| crate::scene::Scene::handle_from_wire_name(&w.name) == Some(handle))
        .map(|w| w.color)
        .expect("the marker draws")
}

fn resolve(app: &mut OpenCADStudio, handle: document::Handle) {
    open(app, handle);
    let _ = app.on_review_note(ReviewNoteMsg::ToggleStatus);
    commit(app);
}

#[test]
fn resolved_note_is_dimmed() {
    let mut app = app();
    let open_note = place(&mut app, 0.0, "Open.");
    let resolved = place(&mut app, 5.0, "Resolved.");
    let bright = marker_color(&app, open_note);
    assert_eq!(marker_color(&app, resolved), bright);
    resolve(&mut app, resolved);
    assert_ne!(marker_color(&app, resolved), bright);
    assert_eq!(marker_color(&app, open_note), bright);
}

#[test]
fn undo_resolve_restores_the_marker() {
    let mut app = app();
    let note = place(&mut app, 0.0, "Note.");
    let bright = marker_color(&app, note);
    resolve(&mut app, note);
    assert_ne!(marker_color(&app, note), bright);
    app.undo_active_tab();
    assert_eq!(marker_color(&app, note), bright);
}

#[test]
fn status_changed_by_any_edit_updates_the_dim() {
    let mut app = app();
    let note = place(&mut app, 0.0, "Note.");
    let bright = marker_color(&app, note);
    let i = app.active_tab;
    // As the attribute editor or a script changes it: an undo step of its own.
    app.push_undo_snapshot(i, "ATTEDIT");
    if let Some(EntityType::Insert(insert)) =
        app.tabs[i].scene.session.document.get_entity_mut(note)
    {
        notes::set_note_status(insert, notes::NoteStatus::Resolved);
    }
    app.tabs[i]
        .scene
        .bump_entities(&[(note, crate::scene::ChangeKind::Modified)]);
    app.finish_all_pending_history();
    assert_ne!(marker_color(&app, note), bright);
}

#[test]
fn hide_toggle_hides_resolved_notes_from_draw_and_pick() {
    let mut app = app();
    let open_note = place(&mut app, 0.0, "Open.");
    let resolved = place(&mut app, 5.0, "Resolved.");
    resolve(&mut app, resolved);
    let i = app.active_tab;
    app.set_hide_resolved_review_notes(true);
    assert!(app.prefs.hide_resolved_review_notes);
    assert!(app.tabs[i].scene.entity_temporarily_hidden(resolved));
    assert!(!app.tabs[i].scene.entity_temporarily_hidden(open_note));
    let _ = double_click_note(&mut app, resolved);
    // The click may land on the open note beside it, never on the hidden one.
    let opened = app.dialogs.review_note.as_ref().map(|state| state.target);
    assert_ne!(
        opened,
        Some(crate::ui::window::review_note::ReviewNoteTarget::Existing(
            resolved
        ))
    );
    app.close_active_modal();
    app.set_hide_resolved_review_notes(false);
    assert!(!app.tabs[i].scene.entity_temporarily_hidden(resolved));
}

#[test]
fn a_note_resolved_while_hidden_disappears_and_reopened_comes_back() {
    let mut app = app();
    let note = place(&mut app, 0.0, "Note.");
    let i = app.active_tab;
    app.set_hide_resolved_review_notes(true);
    assert!(!app.tabs[i].scene.entity_temporarily_hidden(note));
    resolve(&mut app, note);
    assert!(app.tabs[i].scene.entity_temporarily_hidden(note));
    app.undo_active_tab();
    assert!(!app.tabs[i].scene.entity_temporarily_hidden(note));
}

#[test]
fn hide_toggle_does_not_touch_the_file() {
    let mut app = app();
    let note = place(&mut app, 0.0, "Note.");
    resolve(&mut app, note);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let before = undo_count(&app);
    app.set_hide_resolved_review_notes(true);
    app.finish_all_pending_history();
    assert_eq!(undo_count(&app), before);
    assert!(!app.tabs[i].dirty);
}

#[test]
fn the_resolved_keyword_toggles_hiding() {
    let mut app = app();
    assert!(!app.prefs.hide_resolved_review_notes);
    let _ = app.dispatch_command("REVIEWNOTE_RESOLVED");
    assert!(app.prefs.hide_resolved_review_notes);
    let _ = app.dispatch_command("REVIEWNOTE_RESOLVED");
    assert!(!app.prefs.hide_resolved_review_notes);
}

#[test]
fn a_drawing_without_notes_has_no_resolved_set() {
    let mut app = app();
    let i = app.active_tab;
    app.tabs[i].scene.refresh_review_notes(true);
    assert!(app.tabs[i]
        .scene
        .session
        .visibility
        .resolved_notes
        .is_empty());
}

/// The sample drawing opened through the real open path (read and prepared
/// off the UI thread), with the hide option as given.
fn open_sample(hide: bool) -> (OpenCADStudio, Vec<document::Handle>) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sample.dwg");
    std::fs::copy(sample_path(), &path).unwrap();
    let mut app = app();
    app.prefs.hide_resolved_review_notes = hide;
    let task = app.update(crate::app::Message::FileOpen(
        crate::ui::messages::FileOpenMsg::OpenRecent(path.clone()),
    ));
    app.drive_headless_task(task).unwrap();
    assert_eq!(
        app.tabs[app.active_tab].current_path.as_deref(),
        Some(path.as_path())
    );
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let mut found: Vec<(f64, document::Handle)> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(insert) if notes::is_note(doc, insert) => {
                Some((insert.insert_point.x, insert.common.handle))
            }
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    (app, found.into_iter().map(|(_, h)| h).collect())
}

#[test]
fn an_opened_drawing_shows_its_resolved_notes_dimmed() {
    let (app, found) = open_sample(false);
    // The third note of the sample is resolved.
    assert_ne!(marker_color(&app, found[2]), marker_color(&app, found[0]));
}

#[test]
fn an_opened_drawing_hides_its_resolved_notes_when_asked() {
    let (app, found) = open_sample(true);
    let scene = &app.tabs[app.active_tab].scene;
    assert!(scene.entity_temporarily_hidden(found[2]));
    let drawn = scene
        .entity_wires()
        .iter()
        .filter(|w| crate::scene::Scene::handle_from_wire_name(&w.name) == Some(found[2]))
        .count();
    assert_eq!(drawn, 0);
}

#[test]
fn a_note_hidden_by_its_resolve_is_deselected() {
    let mut app = app();
    let note = place(&mut app, 0.0, "Note.");
    app.set_hide_resolved_review_notes(true);
    select_only(&mut app, note);
    resolve(&mut app, note);
    let i = app.active_tab;
    assert!(app.tabs[i].scene.entity_temporarily_hidden(note));
    assert!(!app.tabs[i]
        .scene
        .session
        .selection_set
        .selected
        .contains(&note));
    assert!(app.review_note_card(i).is_none());
}
