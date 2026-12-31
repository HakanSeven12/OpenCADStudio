//! ARRAY's type, ARRAYRECT's levels and ARRAYEDIT's counts and Replace
//! (#6443); VPLAYER from the sheet and LAYVPI (#6437); SPACETRANS (#6445);
//! BREAKLINE (#6438).

use super::*;
use crate::scene::assoc_array;
use document::entities::{Circle, Line, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn select(app: &mut OpenCADStudio, handles: &[Handle]) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    for handle in handles {
        app.tabs[i].scene.select_entity(*handle, false);
    }
}

fn type_all(app: &mut OpenCADStudio, words: &[&str]) {
    for word in words {
        let _ = app.feed_active_cmd(word);
    }
}

/// The only array of the drawing: its reference and how many items show.
fn array(app: &OpenCADStudio) -> (Handle, Vec<String>) {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let (handle, array) = document
        .entities()
        .find_map(|e| {
            let handle = e.common().handle;
            Some((handle, assoc_array::array_of_insert(document, handle)?))
        })
        .expect("an associative array");
    let blocks = document
        .entities()
        .filter(|e| e.common().owner_handle == array.array_block)
        .filter_map(|e| match e {
            EntityType::Insert(insert) => Some(insert.block_name.clone()),
            _ => None,
        })
        .collect();
    (handle, blocks)
}

#[test]
fn array_asks_for_the_type_and_arrayrect_takes_levels() {
    let mut app = new_app();
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0))));
    select(&mut app, &[line]);
    let _ = app.run_command_line("ARRAY");
    let options = app.tabs[i].active_cmd.as_ref().unwrap().options();
    assert_eq!(options.len(), 3, "the three types");
    type_all(&mut app, &["PO"]);
    assert_eq!(app.tabs[i].active_cmd.as_ref().unwrap().name(), "ARRAYPOLAR");
    let _ = app.feed_command(crate::command::StepInput::Escape);

    select(&mut app, &[line]);
    let _ = app.run_command_line("ARRAY");
    type_all(&mut app, &["R", "2", "L", "3", "5", "2", "10", "10"]);
    let (_, items) = array(&app);
    assert_eq!(items.len(), 12, "2 rows, 2 columns, 3 levels");
}

#[test]
fn arrayedit_changes_counts_and_replaces_items() {
    let mut app = new_app();
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0))));
    select(&mut app, &[line]);
    let _ = app.run_command_line("ARRAYRECT");
    type_all(&mut app, &["2", "2", "10", "10"]);
    let (insert, items) = array(&app);
    let source = items[0].clone();
    assert_eq!(items.len(), 4);

    select(&mut app, &[insert]);
    let _ = app.run_command_line("ARRAYEDIT");
    type_all(&mut app, &["RO", "3", "20"]);
    assert_eq!(array(&app).1.len(), 6);

    let circle = app.tabs[i]
        .scene
        .add_entity(EntityType::Circle(Circle::from_center_radius(Vector3::new(100.0, 0.0, 0.0), 2.0)));
    select(&mut app, &[insert]);
    let _ = app.run_command_line("ARRAYEDIT");
    type_all(&mut app, &["REP"]);
    let _ = app.feed_command(crate::command::StepInput::SelectionComplete(vec![circle]));
    let _ = app.feed_command(crate::command::StepInput::Enter);
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(100.0, 0.0, 0.0)));
    // The item in the last row, first column.
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(0.0, 40.0, 0.0)));
    let _ = app.feed_command(crate::command::StepInput::Enter);
    let others = |app: &OpenCADStudio| array(app).1.iter().filter(|name| **name != source).count();
    assert_eq!((array(&app).1.len(), others(&app)), (6, 1));
    assert!(app.tabs[i].scene.session.document.get_entity(circle).is_some(), "the circle stays");

    // A later change keeps the replaced item, Reset takes it back.
    select(&mut app, &[insert]);
    let _ = app.run_command_line("ARRAYEDIT");
    type_all(&mut app, &["C", "3", ""]);
    assert_eq!((array(&app).1.len(), others(&app)), (9, 1));
    select(&mut app, &[insert]);
    let _ = app.run_command_line("ARRAYEDIT");
    type_all(&mut app, &["R"]);
    assert_eq!((array(&app).1.len(), others(&app)), (9, 0));
}

/// A layout with two viewports at 1:50, and the layer FURNITURE.
fn sheet(app: &mut OpenCADStudio) -> (Handle, [Handle; 2]) {
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let mut layer = document::tables::Layer::new("FURNITURE");
    layer.handle = document.allocate_handle();
    let furniture = layer.handle;
    document.layers.add(layer).unwrap();
    let _ = app.run_command_line("LAYOUT SET Layout1");
    let scene = &mut app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        scene.session.current_layout = "Layout1".into();
    }
    let before = scene.layout_viewport_handles();
    scene.erase_entities(&before);
    let viewports = [0.0, 200.0].map(|x| {
        let mut viewport = Viewport::new();
        viewport.id = 2 + x as i16;
        viewport.center = Vector3::new(x, 0.0, 0.0);
        (viewport.width, viewport.height) = (100.0, 100.0);
        viewport.view_height = 5000.0;
        viewport.custom_scale = 0.02;
        scene.add_entity(EntityType::Viewport(Box::new(viewport)))
    });
    assert_eq!(scene.layout_viewport_handles().len(), 2, "{}", scene.session.current_layout);
    (furniture, viewports)
}

fn frozen(app: &OpenCADStudio, viewport: Handle, layer: Handle) -> bool {
    let document = &app.tabs[app.active_tab].scene.session.document;
    matches!(document.get_entity(viewport), Some(EntityType::Viewport(vp)) if vp.frozen_layers.contains(&layer))
}

#[test]
fn vplayer_works_from_the_sheet_and_resets_and_layvpi_isolates() {
    let mut app = new_app();
    let (furniture, [first, second]) = sheet(&mut app);
    let _ = app.run_command_line("VPLAYER");
    type_all(&mut app, &["F", "FURNITURE", "S"]);
    let _ = app.feed_command(crate::command::StepInput::EntityPick(second, DVec3::ZERO));
    let _ = app.feed_command(crate::command::StepInput::Enter);
    assert_eq!([first, second].map(|vp| frozen(&app, vp, furniture)), [false, true]);
    // Reset goes back to what the layer has for new viewports: thawed.
    type_all(&mut app, &["R", "FURNITURE", "A"]);
    assert_eq!([first, second].map(|vp| frozen(&app, vp, furniture)), [false, false]);
    let _ = app.feed_command(crate::command::StepInput::Escape);

    app.isolate_layer_in_viewport("FURNITURE", first);
    assert_eq!([first, second].map(|vp| frozen(&app, vp, furniture)), [false, true]);
}

#[test]
fn spacetrans_converts_with_the_viewport_scale() {
    let mut app = new_app();
    let i = app.active_tab;
    let (_, [first, _]) = sheet(&mut app);
    // On the sheet: a length of the model, in the viewport picked.
    let _ = app.run_command_line("SPACETRANS");
    let _ = app.feed_command(crate::command::StepInput::EntityPick(first, DVec3::ZERO));
    let mut answer = |app: &mut OpenCADStudio, text: &str| {
        let result = app.tabs[i].active_cmd.as_mut().unwrap().on_text_input(text);
        match result {
            Some(crate::command::CmdResult::Request(crate::command::result::HostRequest::ReturnLength(v))) => v,
            _ => panic!("expected a length"),
        }
    };
    assert!((answer(&mut app, "150") - 3.0).abs() < 1e-9);
    let _ = app.feed_command(crate::command::StepInput::Escape);

    // Inside another command: the length answers its prompt.
    let _ = app.run_command_line("CIRCLE");
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::ZERO));
    let _ = app.run_command_line("'SPACETRANS");
    assert_eq!(app.tabs[i].active_cmd.as_ref().unwrap().name(), "SPACETRANS");
    let _ = app.feed_command(crate::command::StepInput::EntityPick(first, DVec3::ZERO));
    type_all(&mut app, &["150"]);
    let radius = app.tabs[i].scene.session.document.entities().find_map(|e| match e {
        EntityType::Circle(circle) => Some(circle.radius),
        _ => None,
    });
    assert!(radius.is_some_and(|r| (r - 3.0).abs() < 1e-9), "{radius:?}");
}

#[test]
fn breakline_draws_one_polyline_past_both_points() {
    let mut app = new_app();
    let _ = app.run_command_line("BREAKLINE");
    type_all(&mut app, &["S", "4", "E", "1", "0,0", "20,0", ""]);
    let lines: Vec<_> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::LwPolyline(line) => Some(line.vertices.iter().map(|v| v.location.x).collect::<Vec<_>>()),
            _ => None,
        })
        .collect();
    assert_eq!(lines, [vec![-1.0, 8.0, 9.0, 11.0, 12.0, 21.0]]);
}
