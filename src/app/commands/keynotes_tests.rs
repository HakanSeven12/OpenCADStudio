//! KEYNOTE: the list, its tags, the conversion of leaders and the legends.

use crate::app::{Message, OpenCADStudio};
use crate::command::StepInput;
use crate::ui::window::keynotes::KeynotesMsg as Msg;
use document::entities::multileader::MultiLeaderBuilder;
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_session::keynotes as notes;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.dispatch_command(line);
}

fn list(app: &OpenCADStudio) -> Vec<(String, String, bool)> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    notes::list(doc).into_iter().map(|note| (note.key, note.text, note.not_used)).collect()
}

/// A multileader with `text` at `x`.
fn leader(app: &mut OpenCADStudio, text: &str, x: f64) -> Handle {
    let leader = MultiLeaderBuilder::new()
        .text(text, Vector3::new(x, 5.0, 0.0))
        .leader_line(vec![Vector3::new(x - 5.0, 0.0, 0.0), Vector3::new(x - 1.0, 5.0, 0.0)])
        .build();
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::MultiLeader(Box::new(leader)))
}

fn text(app: &OpenCADStudio, handle: Handle) -> String {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::MultiLeader(leader)) => leader.text().unwrap_or_default().to_string(),
        other => panic!("no multileader: {other:?}"),
    }
}

/// The rows of every legend of the drawing, without the header.
fn legends(app: &OpenCADStudio) -> Vec<Vec<(String, String)>> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .filter_map(|entity| match entity {
            EntityType::Table(table) if notes::is_legend(&table.common) => {
                let cell = |row, column| table.cell_text(row, column).unwrap_or_default().to_string();
                Some((1..table.rows.len()).map(|row| (cell(row, 0), cell(row, 1))).collect())
            }
            _ => None,
        })
        .collect()
}

fn pair(key: &str, text: &str) -> (String, String) {
    (key.to_string(), text.to_string())
}

#[test]
fn leaders_become_numbered_tags_and_keep_their_numbers() {
    let mut app = new_app();
    let i = app.active_tab;
    let first = leader(&mut app, "Gypsum \\fArial|b1;board", 0.0);
    let same = leader(&mut app, "GYPSUM board", 50.0);
    let other = leader(&mut app, "Stud wall", 100.0);
    for handle in [first, same, other] {
        app.tabs[i].scene.select_entity(handle, false);
    }
    run(&mut app, "KEYNOTE CONVERT");
    let taken = |key: &str, text: &str, unused| (key.to_string(), text.to_string(), unused);
    assert_eq!(list(&app).len(), 2, "{:?}", list(&app));
    assert_eq!([text(&app, first), text(&app, same), text(&app, other)], ["1", "1", "2"]);

    // A note still on a tag is not deleted, and the next one gets number 3.
    run(&mut app, "KEYNOTE DELETE 2");
    assert_eq!(list(&app)[1], taken("2", "Stud wall", true));
    run(&mut app, "KEYNOTE ADD \"3 A\" Concrete slab");
    assert_eq!(list(&app)[2], taken("3 A", "Concrete slab", false));
    run(&mut app, "KEYNOTE DELETE \"3 A\"");
    assert_eq!(list(&app).len(), 2);

    app.undo_active_tab();
    assert_eq!(list(&app).len(), 3, "one undo step brings the note back");
}

#[test]
fn an_edited_note_reaches_every_tag() {
    let mut app = new_app();
    let i = app.active_tab;
    let tag = leader(&mut app, "Stud wall", 0.0);
    app.tabs[i].scene.select_entity(tag, false);
    run(&mut app, "KEYNOTE CONVERT");
    run(&mut app, "KEYNOTE");
    let _ = app.update(Message::Noop);
    assert_eq!((app.palettes.keynotes.rows.len(), app.palettes.keynotes.tags.count), (1, 1));

    let _ = app.update(Message::Keynotes(Msg::ShowText(true)));
    let _ = app.update(Message::Keynotes(Msg::Qualifier("2 LAYERS".into())));
    let _ = app.update(Message::Keynotes(Msg::QualifierSubmit));
    assert_eq!(text(&app, tag), "1 - Stud wall (2 LAYERS)");

    let _ = app.update(Message::Keynotes(Msg::Pick("1".into())));
    let _ = app.update(Message::Keynotes(Msg::Edit));
    let _ = app.update(Message::Keynotes(Msg::EditKey("09 22 16".into())));
    let _ = app.update(Message::Keynotes(Msg::EditText("Metal {stud}".into())));
    let _ = app.update(Message::Keynotes(Msg::EditSubmit));
    assert_eq!(text(&app, tag), "09 22 16 - Metal \\{stud\\} (2 LAYERS)");
    assert_eq!(list(&app).len(), 1, "the note was renamed, not copied");
    app.undo_active_tab();
    assert_eq!(text(&app, tag), "1 - Stud wall (2 LAYERS)");
}

#[test]
fn a_placed_note_is_a_leader_with_its_key() {
    let mut app = new_app();
    run(&mut app, "KEYNOTE ADD A1 Handrail");
    run(&mut app, "KEYNOTE PLACE A1");
    let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 20.0, 0.0)));
    let i = app.active_tab;
    let doc = &app.tabs[i].scene.session.document;
    let tags: Vec<_> = doc.entities().filter_map(|entity| Some((entity.common().handle, notes::tag(entity.common())?))).collect();
    assert_eq!(tags.len(), 1);
    assert_eq!((text(&app, tags[0].0), tags[0].1.key.as_str()), ("A1".to_string(), "A1"));
}

#[test]
fn a_sheets_legend_lists_the_notes_its_viewports_show() {
    let mut app = new_app();
    let i = app.active_tab;
    for (note, x) in [("Near", 0.0), ("Far", 5000.0)] {
        let handle = leader(&mut app, note, x);
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(handle, false);
        run(&mut app, "KEYNOTE CONVERT");
    }
    run(&mut app, "KEYNOTE ADD 3 Unplaced");
    let sheet = app.tabs[i].scene.layout_names().into_iter().find(|name| name != "Model").unwrap();
    let _ = app.on_layout_switch(sheet.clone());
    // The sheet opens with a viewport of the whole model; it goes.
    let first = app.tabs[i].scene.layout_content_viewports();
    assert_eq!(first.len(), 1);
    app.tabs[i].scene.erase_entities(&first);
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.center = Vector3::new(100.0, 100.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_center = Vector3::new(0.0, 0.0, 0.0);
    viewport.view_target = Vector3::new(0.0, 0.0, 0.0);
    viewport.view_direction = Vector3::new(0.0, 0.0, 1.0);
    viewport.view_height = 100.0;
    app.tabs[i].scene.add_entity(EntityType::Viewport(Box::new(viewport)));

    run(&mut app, "KEYNOTE LEGENDAT 200,200,0");
    assert_eq!(legends(&app), [vec![pair("1", "Near")]]);

    // A withdrawn note keeps its line, and an edit reaches the legend.
    run(&mut app, "KEYNOTE NOTUSED 3");
    let rows = legends(&app).remove(0);
    assert_eq!((rows.len(), rows[1].0.as_str()), (2, "3"));
    assert_ne!(rows[1].1, "Unplaced");

    // A tag placed in the model shows on the legend when the sheet opens.
    let _ = app.on_layout_switch("Model".to_string());
    let handle = leader(&mut app, "Later", 10.0);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, false);
    run(&mut app, "KEYNOTE CONVERT");
    assert_eq!(legends(&app)[0].len(), 2);
    let _ = app.on_layout_switch(sheet);
    assert_eq!(legends(&app)[0].last(), Some(&pair("4", "Later")));
}
