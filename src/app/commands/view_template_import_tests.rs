//! Import of view templates: what comes into the window, and what Apply brings.

use super::view_templates_tests::*;
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::window::view_templates::{State, ViewTemplatesMsg as Msg};
use document::tables::LineType;
use document::{Document, DxfVersion, Handle};
use ocs_session::view_template_import::Import;
use ocs_session::view_templates::{self as templates, ViewTemplate};
use std::sync::Arc;

fn send(app: &mut OpenCADStudio, message: Msg) {
    let _ = app.update(Message::ViewTemplates(message));
}

fn state(app: &OpenCADStudio) -> &State {
    &app.dialogs.view_templates.as_ref().unwrap().state
}

fn names(all: &[ViewTemplate]) -> Vec<&str> {
    all.iter().map(|template| template.name.as_str()).collect()
}

/// [`linked`] in millimetres with the window open.
fn opened() -> (OpenCADStudio, [Handle; 2]) {
    let (mut app, viewports) = linked();
    doc_mut(&mut app).header.insertion_units = 4;
    run(&mut app, "VIEWTEMPLATE");
    assert!(app.dialog_open(ModalKind::ViewTemplates));
    (app, viewports)
}

/// A drawing in metres with two templates: "PLAN", at the scale "Site" of
/// 1:250, freezes A-WALL and gives A-FURN the linetype HEDGE and E-LITE the
/// linetype FENCE; "Roof" has no rules.
fn source() -> Document {
    let (mut app, _) = linked();
    let mut hedge = LineType::new("HEDGE");
    hedge.handle = doc_mut(&mut app).allocate_handle();
    let hedge_handle = hedge.handle;
    doc_mut(&mut app).line_types.add(hedge).unwrap();
    let fence = doc(&app).line_types.get("FENCE").unwrap().handle;
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.session.document.header.insertion_units = 6;
    scene.ensure_real_scale_list();
    assert!(scene.add_scale("Site", 1.0, 0.25));

    let doc = doc_mut(&mut app);
    let mut all = templates::templates(doc);
    let mut rule = all[0].rules[0].clone();
    rule.settings = templates::Settings::default();
    let rules = ["A-WALL", "A-FURN", "E-LITE"].map(|pattern| {
        let mut rule = rule.clone();
        rule.pattern = pattern.into();
        match pattern {
            "A-WALL" => rule.settings.frozen = Some(true),
            "A-FURN" => rule.settings.linetype = Some(hedge_handle),
            _ => rule.settings.linetype = Some(fence),
        }
        rule
    });
    all[0].name = "PLAN".into();
    all[0].scale = Some("Site".into());
    all[0].rules = rules.into();
    all.push(ViewTemplate {
        id: templates::new_id(),
        name: "Roof".into(),
        scale: None,
        rules: Vec::new(),
    });
    templates::store(doc, &all);
    doc.clone()
}

/// The number of an import that the window now waits for.
fn picking(app: &mut OpenCADStudio) -> i64 {
    send(app, Msg::Import);
    let dialog = app.dialogs.view_templates.as_ref().unwrap();
    dialog.importing.unwrap()
}

fn import(app: &mut OpenCADStudio, from: &Document) {
    let number = picking(app);
    let read = Ok(Arc::new(Import::read(from)));
    send(app, Msg::ImportRead(number, "site.dwg".into(), read));
}

fn has_linetype(app: &OpenCADStudio, name: &str) -> bool {
    doc(app).line_types.contains(name)
}

#[test]
fn an_import_waits_for_apply_and_the_linked_viewports_follow() {
    let (mut app, [first, second]) = opened();
    let before = templates::templates(doc(&app));
    let (steps, scales) = (undo_steps(&app), scale(&app, first));
    import(&mut app, &source());
    assert_eq!(names(state(&app).templates()), ["Plan", "Roof"]);
    assert_eq!(state(&app).selected(), Some(0));
    let said = "site.dwg: 1 new, 1 replaced, 0 the same.";
    assert_eq!(state(&app).note(), Some(said));
    assert!(output(&app).contains(said));
    assert!(state(&app).changed());
    assert_eq!(templates::templates(doc(&app)), before);
    assert_eq!(undo_steps(&app), steps);
    assert!(!has_linetype(&app, "HEDGE"));
    assert!(app
        .modal_content_for(ModalKind::ViewTemplates, iced::Vector::ZERO)
        .is_some());

    send(&mut app, Msg::Apply);
    let i = app.active_tab;
    app.finish_pending_history(i);
    assert_eq!(undo_steps(&app), steps + 1);
    let after = templates::templates(doc(&app));
    assert_eq!(names(&after), ["Plan", "Roof"]);
    assert_eq!(after[0].id, before[0].id, "the links stay");
    let linetype = |name: &str| Some(doc(&app).line_types.get(name).unwrap().handle);
    assert_eq!(after[0].rules[1].settings.linetype, linetype("HEDGE"));
    assert_eq!(after[0].rules[2].settings.linetype, linetype("FENCE"));
    for handle in [first, second] {
        let wall = layer(&app, "A-WALL");
        assert!(viewport(&app, handle).frozen_layers.contains(&wall));
        let now = scale(&app, handle);
        assert!((now - 1.0 / 250.0).abs() < 1.0e-9, "1:250, not {now}");
    }
    assert!(!state(&app).changed());

    // Once more, the drawing has it all.
    import(&mut app, &source());
    let said = "site.dwg: 0 new, 0 replaced, 2 the same.";
    assert_eq!(state(&app).note(), Some(said));
    assert!(!state(&app).changed());

    app.undo_active_tab();
    let _ = app.update(Message::Noop);
    assert_eq!(templates::templates(doc(&app)), before);
    assert!(!has_linetype(&app, "HEDGE"));
    assert_eq!(scale(&app, first), scales);
}

/// A linetype and a scale of the drawing's own stay as they are.
#[test]
fn an_import_uses_the_linetypes_and_scales_that_are_there() {
    let (mut app, [first, _]) = opened();
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.ensure_real_scale_list();
    assert!(scene.add_scale("SITE", 1.0, 500.0));
    let count = doc(&app).line_types.iter().count();
    let mut from = source();
    let mut all = templates::templates(&from);
    all[0].rules.remove(1);
    templates::store(&mut from, &all);
    import(&mut app, &from);
    send(&mut app, Msg::Apply);
    assert_eq!(doc(&app).line_types.iter().count(), count);
    let now = scale(&app, first);
    assert!((now - 1.0 / 500.0).abs() < 1.0e-9, "1:500, not {now}");
}

/// A drawing in metres, whose own scales are in metres too.
#[test]
fn an_imported_scale_is_stored_in_the_unit_of_the_drawing() {
    let (mut app, [first, _]) = opened();
    doc_mut(&mut app).header.insertion_units = 6;
    import(&mut app, &source());
    send(&mut app, Msg::Apply);
    let now = scale(&app, first);
    assert!((now - 1.0 / 0.25).abs() < 1.0e-9, "1 = 0.25, not {now}");
}

/// The templates of a copy of the drawing have the IDs of this one's.
#[test]
fn a_renamed_template_of_a_copy_gets_an_id_of_its_own() {
    let (mut app, [first, _]) = opened();
    let before = templates::templates(doc(&app));
    let mut copy = doc(&app).clone();
    let mut all = before.clone();
    all[0].name = "Copy".into();
    templates::store(&mut copy, &all);
    import(&mut app, &copy);
    send(&mut app, Msg::Apply);
    let after = templates::templates(doc(&app));
    assert_eq!(names(&after), ["Plan", "Copy"]);
    assert_eq!(after[0], before[0]);
    assert_ne!(after[1].id, before[0].id);
    let link = templates::link_of(doc(&app), first).unwrap();
    assert_eq!(link.template, before[0].id);
}

/// Of two drawings with a linetype of the same name, the one read last counts.
#[test]
fn the_newest_import_gives_the_linetype() {
    let (mut app, _) = opened();
    for text in ["old", "new"] {
        let mut from = source();
        let hedge = from.line_types.get_mut("HEDGE").unwrap();
        hedge.description = text.into();
        import(&mut app, &from);
    }
    send(&mut app, Msg::Apply);
    let hedge = doc(&app).line_types.get("HEDGE").unwrap();
    assert_eq!(hedge.description, "new");
}

/// The message gives way to the buttons beside it.
#[test]
fn a_long_file_name_leaves_room_for_the_buttons() {
    let (mut app, _) = opened();
    let mut close = |name: String| {
        let number = picking(&mut app);
        let read = Ok(Arc::new(Import::read(&source())));
        send(&mut app, Msg::ImportRead(number, name, read));
        let content = app.modal_content_for(ModalKind::ViewTemplates, iced::Vector::ZERO);
        let size = iced::Size::new(900.0, 640.0);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), size, content.unwrap());
        ui.find("Close").unwrap().bounds()
    };
    let short = close("site.dwg".into());
    assert_eq!(close("A long name ".repeat(20)), short);
}

/// What the user takes out of the window before Apply brings nothing.
#[test]
fn a_template_deleted_before_apply_leaves_nothing_behind() {
    let (mut app, _) = opened();
    let mut from = source();
    let mut all = templates::templates(&from);
    all[0].name = "Site plan".into();
    templates::store(&mut from, &all);
    import(&mut app, &from);
    assert_eq!(
        names(state(&app).templates()),
        ["Plan", "Site plan", "Roof"]
    );
    assert_eq!(state(&app).selected(), Some(1), "the first that came in");
    send(&mut app, Msg::Select(2));
    send(&mut app, Msg::Select(1));
    assert!(state(&app).note().is_some(), "a look around keeps it");
    send(&mut app, Msg::Delete);
    assert_eq!(state(&app).note(), None, "an edit does not");
    send(&mut app, Msg::Apply);
    let after = templates::templates(doc(&app));
    assert_eq!(names(&after), ["Plan", "Roof"]);
    assert!(!has_linetype(&app, "HEDGE"));
    let i = app.active_tab;
    let scales = app.tabs[i].scene.scale_list();
    assert!(!scales.iter().any(|(name, ..)| name == "Site"));
}

/// A drawing without scale objects names a standard scale of the other system.
#[test]
fn a_standard_scale_of_the_other_unit_system_comes_along() {
    let (mut app, [first, _]) = opened();
    let name = "1/4\" = 1'-0\"";
    let mut from = Document::new();
    let mut all = templates::templates(doc(&app));
    all[0].scale = Some(name.into());
    templates::store(&mut from, &all);
    import(&mut app, &from);
    send(&mut app, Msg::Apply);
    let now = scale(&app, first);
    assert!((now - 1.0 / 48.0).abs() < 1.0e-9, "1:48, not {now}");
}

#[test]
fn an_answer_that_the_window_does_not_wait_for_is_dropped() {
    let (mut app, _) = opened();
    let read = || Ok(Arc::new(Import::read(&source())));
    let answer = |number| Msg::ImportRead(number, "site.dwg".into(), read());
    let old = picking(&mut app);
    let new = picking(&mut app);
    send(&mut app, answer(old));
    assert_eq!(names(state(&app).templates()), ["Plan"], "an older pick");
    app.active_modal = Some(ModalKind::ViewTemplates);
    app.close_active_modal();
    run(&mut app, "VIEWTEMPLATE");
    send(&mut app, answer(new));
    assert_eq!(names(state(&app).templates()), ["Plan"], "a closed window");
    let new = picking(&mut app);
    send(&mut app, answer(new));
    send(&mut app, Msg::Delete);
    send(&mut app, answer(new));
    assert_eq!(names(state(&app).templates()), ["Roof"], "only once");
}

/// The file itself, read beside the window: both formats, one without
/// templates and one that is no drawing.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_picked_file_is_read() {
    let dir = std::env::temp_dir().join(format!("ocs_view_template_import_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, _) = opened();
    let mut read = |file: &str, bytes: &[u8]| {
        let path = dir.join(file);
        std::fs::write(&path, bytes).unwrap();
        let number = picking(&mut app);
        let task = app.update(Message::ViewTemplates(Msg::ImportPicked(number, path)));
        app.drive_headless_task(task).unwrap();
        let shown = names(state(&app).templates()).join(", ");
        (state(&app).note().unwrap().to_string(), shown)
    };
    let save =
        |doc: &Document, format| crate::io::save_to_bytes(doc, format, DxfVersion::AC1032).unwrap();
    let none = read("none.dxf", &save(&Document::new(), "dxf"));
    let plan = "Plan".to_string();
    assert_eq!(
        none,
        ("No view templates in none.dxf.".into(), plan.clone())
    );
    let (note, shown) = read("broken.dwg", b"no drawing");
    assert!(note.starts_with("Import view templates: "), "{note}");
    assert_eq!(shown, plan);
    let both = "Plan, Roof".to_string();
    let dwg = read("site.dwg", &save(&source(), "dwg"));
    let said = "site.dwg: 1 new, 1 replaced, 0 the same.";
    assert_eq!(dwg, (said.into(), both.clone()));
    let dxf = read("site.dxf", &save(&source(), "dxf"));
    let said = "site.dxf: 0 new, 0 replaced, 2 the same.";
    assert_eq!(dxf, (said.into(), both));
    send(&mut app, Msg::Apply);
    assert!(has_linetype(&app, "HEDGE"));
    let _ = std::fs::remove_dir_all(&dir);
}
