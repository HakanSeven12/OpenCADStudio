//! VIEWDETAIL of a viewport and of the model.

use super::*;
use crate::entities::view_mark::{Kind, Mark};
use document::entities::{Insert, Line, ViewportStatusFlags};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

/// A millimetre drawing with a line, on a layout that has one viewport of 200
/// by 100 round (150, 100), at 1:100 with model point (5000, 3000) in its middle.
fn sheet() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.session.document.header.insertion_units = 4;
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10000.0, 6000.0, 0.0),
    )));
    for object in scene.session.document.objects.values_mut() {
        if let document::objects::ObjectType::Layout(one) = object {
            one.plot_paper_units = 1;
        }
    }
    let mut layouts = scene.layout_names();
    layouts.retain(|name| name != "Model");
    for name in layouts.drain(1..) {
        assert!(scene.delete_layout(&name));
    }
    let layout = layouts.remove(0);
    let _ = app.on_layout_switch(layout.clone());
    let scene = &mut app.tabs[i].scene;
    let old = scene.layout_viewport_handles();
    scene.erase_entities(&old);
    let mut viewport = Viewport::new();
    viewport.id = scene.next_viewport_id();
    viewport.status = ViewportStatusFlags::default_on();
    viewport.center = Vector3::new(150.0, 100.0, 0.0);
    viewport.width = 200.0;
    viewport.height = 100.0;
    viewport.view_direction = Vector3::new(0.0, 0.0, 1.0);
    viewport.view_center.x = 5000.0;
    viewport.view_center.y = 3000.0;
    viewport.view_height = 10000.0;
    viewport.custom_scale = 0.01;
    let handle = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), &layout)
        .unwrap();
    scene.bump_entities(&[(handle, ChangeKind::Added)]);
    (app, i, handle)
}

fn viewport(app: &OpenCADStudio, i: usize, handle: Handle) -> Viewport {
    match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::Viewport(vp)) => (**vp).clone(),
        other => panic!("{other:?}"),
    }
}

/// The only viewport besides `parent`.
fn detail(app: &OpenCADStudio, i: usize, parent: Handle) -> Handle {
    let mut found = app.tabs[i].scene.layout_viewport_handles();
    found.retain(|one| *one != parent);
    let said = app.command_line.history_plain_text();
    assert_eq!(found.len(), 1, "one detail: {said}");
    found[0]
}

fn marks(app: &OpenCADStudio, i: usize) -> Vec<(Insert, Mark)> {
    let entities = app.tabs[i].scene.session.document.entities();
    entities
        .filter_map(|entity| match entity {
            EntityType::Insert(one) => Some((one.as_ref().clone(), Mark::of(one)?)),
            _ => None,
        })
        .collect()
}

fn title(app: &OpenCADStudio, i: usize) -> Insert {
    let mut found = marks(app, i);
    found.retain(|(_, mark)| mark.kind == Kind::Title);
    assert_eq!(found.len(), 1);
    found.remove(0).0
}

fn circle(app: &OpenCADStudio, i: usize) -> (Insert, Mark) {
    let mut found = marks(app, i);
    found.retain(|(_, mark)| matches!(mark.kind, Kind::Detail { .. }));
    assert_eq!(found.len(), 1);
    found.remove(0)
}

fn feed(app: &mut OpenCADStudio, words: &[&str]) {
    for word in words {
        let _ = app.feed_active_cmd(word);
    }
}

/// The model point a viewport shows in its middle.
fn middle(app: &OpenCADStudio, i: usize, handle: Handle) -> DVec2 {
    let frame = app.tabs[i].scene.viewport_frame(handle).unwrap();
    let at = frame.paper_center.extend(0.0);
    frame.paper_to_model(at).truncate()
}

#[test]
fn a_circle_in_a_viewport_becomes_a_round_viewport_at_the_typed_scale() {
    let (mut app, i, parent) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    // (180, 110) shows the model point (8000, 4000); 10 on paper is 1000.
    feed(&mut app, &["180,110", "190,110", "S", "1:20", "300,100"]);
    assert!(app.tabs[i].active_cmd.is_none());

    let detail = detail(&app, i, parent);
    let vp = viewport(&app, i, detail);
    assert!(near(vp.center.x, 300.0) && near(vp.center.y, 100.0));
    assert!(near(vp.width, 100.0) && near(vp.height, 100.0));
    assert!(near(vp.custom_scale, 0.05) && near(vp.view_height, 2000.0));
    assert!(vp.status.locked && vp.status.non_rectangular_clipping);
    let shown = middle(&app, i, detail);
    assert!(shown.distance(DVec2::new(8000.0, 4000.0)) < 1e-3, "{shown}");
    match app.tabs[i]
        .scene
        .session
        .document
        .get_entity(vp.clip_boundary_handle)
    {
        Some(EntityType::Circle(circle)) => assert!(near(circle.radius, 50.0)),
        other => panic!("{other:?}"),
    }

    let title = title(&app, i);
    let value = |tag| view_mark::attribute_value(&title, tag).unwrap();
    assert_eq!(value(view_mark::TITLE_TAG), "DETAIL A");
    assert_eq!(value(view_mark::SCALE_TAG), "1:20");
    let (circle, mark) = circle(&app, i);
    assert_eq!(mark.viewport, detail);
    assert_eq!(
        mark.kind,
        Kind::Detail {
            parent: Some(parent)
        }
    );
    assert!(near(circle.insert_point.x, 180.0) && near(circle.insert_point.y, 110.0));
    assert!(near(circle.x_scale(), 10.0));
    let letter = view_mark::attribute_value(&circle, view_mark::DETAIL_TAG);
    assert_eq!(letter, Some("A"));

    // The parent is as it was.
    let parent = viewport(&app, i, parent);
    assert!(near(parent.custom_scale, 0.01) && !parent.status.locked);
}

#[test]
fn without_a_scale_a_detail_is_at_least_twice_its_parent() {
    let (mut app, i, parent) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["180,110", "10", "300,100"]);
    let vp = viewport(&app, i, detail(&app, i, parent));
    assert!(near(vp.custom_scale, 0.02), "{}", vp.custom_scale);
    assert!(near(vp.width, 40.0));
}

#[test]
fn a_scale_can_be_typed_at_the_location() {
    let (mut app, i, parent) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    // Not a scale of the list.
    feed(&mut app, &["180,110", "10", "1:35", "300,100"]);
    let vp = viewport(&app, i, detail(&app, i, parent));
    assert!(near(vp.custom_scale, 1.0 / 35.0), "{}", vp.custom_scale);
    let title = title(&app, i);
    let scale = view_mark::attribute_value(&title, view_mark::SCALE_TAG);
    assert_eq!(scale, Some("1:35"));
}

#[test]
fn the_circle_follows_the_scale_and_the_view_of_its_parent() {
    let (mut app, i, parent) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["180,110", "10", "1:20", "300,100"]);
    let letter = |app: &OpenCADStudio| {
        let (insert, _) = circle(app, i);
        let at = insert.attributes[0].alignment_point;
        let centre = insert.insert_point;
        (
            DVec2::new(at.x - centre.x, at.y - centre.y).length(),
            insert.attributes[0].height,
        )
    };
    let (away, height) = letter(&app);

    app.tabs[i].scene.select_entity(parent, true);
    let _ = app.run_command_line("VPSCALE 1:50");
    // Twice as large, and twice as far from the middle (150, 100).
    let (drawn, _) = circle(&app, i);
    assert!(near(drawn.x_scale(), 20.0), "{}", drawn.x_scale());
    assert!(near(drawn.insert_point.x, 210.0) && near(drawn.insert_point.y, 120.0));
    let (now, same) = letter(&app);
    assert!(near(now, away + 10.0) && near(same, height));

    // The parent moves on the sheet with what it shows.
    let scene = &mut app.tabs[i].scene;
    if let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(parent) {
        vp.center.x += 30.0;
    }
    scene.bump_entities(&[(parent, ChangeKind::Modified)]);
    let (drawn, _) = circle(&app, i);
    assert!(near(drawn.insert_point.x, 240.0));
}

#[test]
fn the_circle_and_the_title_follow_a_new_scale_of_the_detail() {
    let (mut app, i, parent) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["180,110", "10", "1:20", "300,100"]);
    let detail = detail(&app, i, parent);
    let scene = &mut app.tabs[i].scene;
    if let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(detail) {
        vp.status.locked = false;
    }
    assert!(scene.set_viewport_scale_named_for(detail, "1:10").is_some());
    // The same round viewport now shows half as much.
    let (drawn, _) = circle(&app, i);
    assert!(near(drawn.x_scale(), 5.0), "{}", drawn.x_scale());
    let title = title(&app, i);
    let scale = view_mark::attribute_value(&title, view_mark::SCALE_TAG);
    assert_eq!(scale, Some("1:10"));
}

#[test]
fn one_undo_takes_the_whole_detail_back() {
    let (mut app, i, parent) = sheet();
    let count = |app: &OpenCADStudio| app.tabs[i].scene.session.document.entities().count();
    let before = count(&app);
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["180,110", "10", "1:20", "300,100"]);
    assert!(
        count(&app) >= before + 4,
        "viewport, boundary, title, circle"
    );
    let _ = app.run_command_line("UNDO 1");
    assert_eq!(app.tabs[i].scene.layout_viewport_handles(), [parent]);
    assert!(marks(&app, i).is_empty());
    assert_eq!(count(&app), before);
}

#[test]
fn a_second_detail_gets_the_next_letter() {
    let (mut app, i, _) = sheet();
    for place in ["300,100", "300,220"] {
        let _ = app.run_command_line("VIEWDETAIL");
        feed(&mut app, &["180,110", "10", "1:50", place]);
    }
    let mut letters = view_marks::detail_letters(&app.tabs[i].scene);
    letters.sort();
    assert_eq!(letters, ["A", "B"]);
}

#[test]
fn a_circle_in_the_model_goes_to_the_layout_and_marks_the_viewport_there() {
    let (mut app, i, parent) = sheet();
    let _ = app.on_layout_switch("Model".to_string());
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["8000,4000", "1000"]);
    assert_ne!(app.tabs[i].scene.session.current_layout, "Model");
    feed(&mut app, &["1:20", "300,100"]);
    let detail = detail(&app, i, parent);
    let vp = viewport(&app, i, detail);
    assert!(near(vp.width, 100.0) && near(vp.custom_scale, 0.05));
    let shown = middle(&app, i, detail);
    assert!(shown.distance(DVec2::new(8000.0, 4000.0)) < 1e-3, "{shown}");
    let (drawn, _) = circle(&app, i);
    assert!(near(drawn.insert_point.x, 180.0) && near(drawn.x_scale(), 10.0));
}

#[test]
fn a_circle_no_viewport_shows_is_marked_in_the_model() {
    let (mut app, i, parent) = sheet();
    let _ = app.on_layout_switch("Model".to_string());
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["90000,4000", "1000", "1:20", "300,100"]);
    let detail = detail(&app, i, parent);
    let (drawn, mark) = circle(&app, i);
    assert_eq!(mark.kind, Kind::Detail { parent: None });
    let scene = &app.tabs[i].scene;
    assert_eq!(drawn.common.owner_handle, scene.model_space_block_handle());
    assert!(near(drawn.insert_point.x, 90000.0) && near(drawn.x_scale(), 1000.0));
    assert_eq!(mark.viewport, detail);
}

#[test]
fn leaving_the_placement_of_a_model_detail_goes_back_to_the_model() {
    let (mut app, i, parent) = sheet();
    let _ = app.on_layout_switch("Model".to_string());
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["8000,4000", "1000", ""]);
    let scene = &app.tabs[i].scene;
    assert_eq!(scene.session.current_layout, "Model");
    assert!(app.tabs[i].active_cmd.is_none());
    let viewports = scene.session.document.entities();
    let left = viewports.filter(|e| {
        matches!(e, EntityType::Viewport(_)) && !scene.is_sheet_viewport_handle(e.common().handle)
    });
    assert!(left.map(|e| e.common().handle).eq([parent]));
}

#[test]
fn a_center_outside_every_viewport_is_refused() {
    let (mut app, i, parent) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["20,20"]);
    let said = app.command_line.history_plain_text();
    assert!(
        said.contains("Pick the center inside a viewport."),
        "{said}"
    );
    assert!(app.tabs[i].active_cmd.is_some(), "it asks again");
    assert_eq!(app.tabs[i].scene.layout_viewport_handles(), [parent]);
}

#[test]
fn a_detail_of_a_turned_view_keeps_its_turn_and_its_center() {
    let (mut app, i, parent) = sheet();
    let scene = &mut app.tabs[i].scene;
    if let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(parent) {
        vp.twist_angle = 0.5;
    }
    scene.bump_entities(&[(parent, ChangeKind::Modified)]);
    let frame = scene.viewport_frame(parent).unwrap();
    let wanted = frame
        .paper_to_model(DVec3::new(180.0, 110.0, 0.0))
        .truncate();
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["180,110", "10", "1:20", "300,100"]);
    let detail = detail(&app, i, parent);
    let shown = middle(&app, i, detail);
    assert!(shown.distance(wanted) < 1e-3, "{shown} {wanted}");
    assert!(near(viewport(&app, i, detail).twist_angle, 0.5));
    let (drawn, _) = circle(&app, i);
    assert!(near(drawn.insert_point.x, 180.0) && near(drawn.insert_point.y, 110.0));
}

#[test]
fn a_copied_circle_does_not_jump_back_onto_the_first() {
    let (mut app, i, _) = sheet();
    let _ = app.run_command_line("VIEWDETAIL");
    feed(&mut app, &["180,110", "10", "1:20", "300,100"]);
    let (drawn, _) = circle(&app, i);
    let scene = &mut app.tabs[i].scene;
    let by = crate::command::EntityTransform::Translate(DVec3::new(0.0, -40.0, 0.0));
    let copies = scene.copy_entities(&[drawn.common.handle], &by);
    assert_eq!(copies.len(), 1);
    let Some(EntityType::Insert(copy)) = scene.session.document.get_entity(copies[0]) else {
        panic!("a copy");
    };
    assert!(near(copy.insert_point.y, 70.0) && Mark::of(copy).is_none());
}
