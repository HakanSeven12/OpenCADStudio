use super::*;
use document::entities::{Viewport, ViewportStatusFlags};

/// A millimetre drawing with one viewport of 200 by 100 at 1:100 on a layout.
fn sheet() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.session.document.header.insertion_units = 4;
    let layout = scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name != "Model" => {
                Some(layout.name.clone())
            }
            _ => None,
        })
        .unwrap();
    for object in scene.session.document.objects.values_mut() {
        if let document::objects::ObjectType::Layout(one) = object {
            one.plot_paper_units = 1;
        }
    }
    scene.session.current_layout = layout;
    let viewport = add_viewport(&mut app, i, 150.0);
    (app, i, viewport)
}

fn add_viewport(app: &mut OpenCADStudio, i: usize, x: f64) -> Handle {
    let scene = &mut app.tabs[i].scene;
    let mut viewport = Viewport::new();
    viewport.id = scene.next_viewport_id();
    viewport.status = ViewportStatusFlags::default_on();
    viewport.center = Vector3::new(x, 100.0, 0.0);
    viewport.width = 200.0;
    viewport.height = 100.0;
    viewport.view_direction = Vector3::new(0.0, 0.0, 1.0);
    viewport.view_height = 10000.0;
    viewport.custom_scale = 0.01;
    let layout = scene.session.current_layout.clone();
    let handle = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), &layout)
        .unwrap();
    scene.bump_entities(&[(handle, ChangeKind::Added)]);
    handle
}

fn insert(app: &OpenCADStudio, i: usize, handle: Handle) -> Insert {
    match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::Insert(insert)) => insert.as_ref().clone(),
        other => panic!("{other:?}"),
    }
}

fn value(app: &OpenCADStudio, i: usize, handle: Handle, tag: &str) -> String {
    let insert = insert(app, i, handle);
    view_mark::attribute_value(&insert, tag)
        .unwrap()
        .to_string()
}

fn title(app: &mut OpenCADStudio, i: usize, viewport: Handle, name: &str) -> Handle {
    place(app, i, TITLE, viewport, Units::Metric, None, name).unwrap()
}

fn bar(app: &mut OpenCADStudio, i: usize, viewport: Handle) -> Handle {
    place(app, i, BAR, viewport, Units::Metric, None, "").unwrap()
}

fn set_scale(app: &mut OpenCADStudio, i: usize, viewport: Handle, factor: f64) {
    assert!(app.tabs[i]
        .scene
        .set_viewport_scale_factor_for(viewport, factor));
}

fn marks(app: &OpenCADStudio, i: usize) -> Vec<(Handle, Mark)> {
    let entities = app.tabs[i].scene.session.document.entities();
    entities
        .filter_map(|entity| match entity {
            EntityType::Insert(one) => Some((one.common.handle, Mark::of(one)?)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_title_and_a_bar_follow_the_scale() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Ground floor");
    let bar = bar(&mut app, i, viewport);
    assert_eq!(value(&app, i, title, "TITLE"), "Ground floor");
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    assert_eq!(value(&app, i, bar, "END"), "6 m");
    assert!((insert(&app, i, bar).x_scale() - 60.0).abs() < 1e-6);

    set_scale(&mut app, i, viewport, 0.02);
    assert_eq!(value(&app, i, title, "SCALE"), "1:50");
    assert_eq!(value(&app, i, bar, "MIDDLE"), "2");
    assert_eq!(value(&app, i, bar, "END"), "4 m");
    let drawn = insert(&app, i, bar);
    assert!((drawn.x_scale() - 80.0).abs() < 1e-6);
    // The last number is still over the end of the bar.
    let end = drawn.attributes.iter().find(|a| a.tag == "END").unwrap();
    assert!((end.alignment_point.x - (drawn.insert_point.x + 80.0)).abs() < 1e-6);
    assert!(
        (end.height - 2.5).abs() < 1e-9,
        "the number is not stretched"
    );
}

#[test]
fn a_scale_that_is_not_listed_shows_its_ratio() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    set_scale(&mut app, i, viewport, 1.0 / 137.0);
    assert_eq!(value(&app, i, title, "SCALE"), "1:137");
}

#[test]
fn a_metre_drawing_shows_the_ratio_on_paper() {
    let (mut app, i, viewport) = sheet();
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    let title = title(&mut app, i, viewport, "Plan");
    let bar = bar(&mut app, i, viewport);
    // A metre is 10 mm on paper: 1:100.
    set_scale(&mut app, i, viewport, 10.0);
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    assert_eq!(value(&app, i, bar, "END"), "6 m");
    set_scale(&mut app, i, viewport, 1000.0 / 137.0);
    assert_eq!(value(&app, i, title, "SCALE"), "1:137");
}

#[test]
fn a_run_of_scales_ends_with_the_bar_it_began_with() {
    let (mut app, i, viewport) = sheet();
    let bar = bar(&mut app, i, viewport);
    let first = insert(&app, i, bar);
    for factor in [0.02, 0.013, 0.004, 0.11, 0.0007, 0.01] {
        set_scale(&mut app, i, viewport, factor);
    }
    let last = insert(&app, i, bar);
    assert!((first.x_scale() - last.x_scale()).abs() < 1e-6);
    assert!(
        (first.attributes[1].alignment_point.x - last.attributes[1].alignment_point.x).abs() < 1e-6
    );
}

#[test]
fn a_bar_that_the_user_scales_stays_true() {
    let (mut app, i, viewport) = sheet();
    let bar = bar(&mut app, i, viewport);
    let scene = &mut app.tabs[i].scene;
    if let Some(EntityType::Insert(one)) = scene.session.document.get_entity_mut(bar) {
        view_mark::stretch_bar(one, 130.0);
    }
    scene.bump_entities(&[(bar, ChangeKind::Modified)]);
    // 130 mm at 1:100 is 13 m; the nearest round distance is 10 m.
    assert_eq!(value(&app, i, bar, "END"), "10 m");
    assert!((insert(&app, i, bar).x_scale() - 100.0).abs() < 1e-6);
    // The size it aims at is the user's now.
    set_scale(&mut app, i, viewport, 0.02);
    assert_eq!(value(&app, i, bar, "END"), "6 m");
}

#[test]
fn a_name_goes_both_ways_between_the_title_and_the_viewport() {
    let (mut app, i, viewport) = sheet();
    let first = title(&mut app, i, viewport, "Plan");
    let second = title(&mut app, i, viewport, "");
    assert_eq!(value(&app, i, second, "TITLE"), "Plan");
    app.rename_viewports(i, &[viewport], "Roof");
    assert_eq!(value(&app, i, first, "TITLE"), "Roof");

    // Typed into one title: the viewport and its other title take it.
    let _ = app.dispatch_command(&format!("_VIEWMARKFOR VIEWTITLE {:X}", first.value()));
    let scene = &mut app.tabs[i].scene;
    if let Some(EntityType::Insert(one)) = scene.session.document.get_entity_mut(first) {
        view_mark::set_attribute(one, "TITLE", "Attic");
    }
    scene.bump_entities(&[(first, ChangeKind::Modified)]);
    assert_eq!(
        view_mark::viewport_name(&app.tabs[i].scene.session.document, viewport),
        "Attic"
    );
    assert_eq!(value(&app, i, second, "TITLE"), "Attic");
}

#[test]
fn a_perspective_view_shows_no_scale_and_gets_no_bar() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "View");
    let bar = bar(&mut app, i, viewport);
    let turn = |app: &mut OpenCADStudio, direction: Vector3, perspective: bool| {
        let scene = &mut app.tabs[i].scene;
        if let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(viewport) {
            vp.view_direction = direction;
            vp.status.perspective = perspective;
        }
        scene.bump_entities(&[(viewport, ChangeKind::Modified)]);
    };
    turn(&mut app, Vector3::new(1.0, 1.0, 1.0), false);
    assert_eq!(value(&app, i, title, "SCALE"), "Not to scale");
    assert_eq!(value(&app, i, bar, "END"), "");
    assert_eq!(value(&app, i, bar, "MIDDLE"), "Not to scale");
    // An elevation is as true as a plan.
    turn(&mut app, Vector3::new(1.0, 1.0, 0.0), false);
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    assert_eq!(value(&app, i, bar, "END"), "6 m");
    turn(&mut app, Vector3::new(0.0, 0.0, 1.0), true);
    assert_eq!(value(&app, i, title, "SCALE"), "Not to scale");
    let before = marks(&app, i).len();
    let _ = app.dispatch_command("SCALEBAR");
    assert!(
        app.tabs[i].active_cmd.is_none(),
        "it does not ask where the bar goes"
    );
    assert_eq!(marks(&app, i).len(), before);
}

#[test]
fn undo_takes_the_title_and_the_bar_back_with_the_scale() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    let bar = bar(&mut app, i, viewport);
    app.apply_property_op(i, "CHPROP", &[viewport], |app, handle| {
        app.tabs[i]
            .scene
            .set_viewport_scale_factor_for(handle, 0.02);
    });
    assert_eq!(value(&app, i, title, "SCALE"), "1:50");
    app.undo_active_tab();
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    assert_eq!(value(&app, i, bar, "END"), "6 m");
    assert!((insert(&app, i, bar).x_scale() - 60.0).abs() < 1e-6);
}

/// A zoom in a viewport is no undo step. The title of a step before it comes
/// back with the scale from before the zoom, which is not the scale any more.
#[test]
fn undo_past_a_zoom_does_not_bring_an_old_scale_back() {
    for whole_drawing in [false, true] {
        let (mut app, i, viewport) = sheet();
        let title = title(&mut app, i, viewport, "Plan");
        let bar = bar(&mut app, i, viewport);
        app.push_undo_snapshot(i, "MOVE");
        let scene = &mut app.tabs[i].scene;
        for handle in [title, bar] {
            let before = scene.session.document.get_entity_arc(handle);
            scene.record_undo_before(handle, before);
            if let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(handle)
            {
                insert.insert_point.y -= 5.0;
            }
        }
        if whole_drawing {
            scene.session.document.header.text_height += 1.0;
        }
        scene.bump_entities(&[(title, ChangeKind::Modified), (bar, ChangeKind::Modified)]);
        // The step ends here, as it does in the app before the next input.
        app.finish_pending_history(i);
        let moved = insert(&app, i, title).insert_point.y;
        let scene = &mut app.tabs[i].scene;
        scene.session.active_viewport = Some(viewport);
        scene.zoom_active_viewport(2.0, None);
        let (words, end) = (value(&app, i, title, "SCALE"), value(&app, i, bar, "END"));
        assert_ne!(words, "1:100");
        assert_ne!(end, "6 m");

        app.undo_active_tab();

        assert_eq!(insert(&app, i, title).insert_point.y, moved + 5.0);
        let shown = app.tabs[i].scene.viewport_scale_words(viewport);
        assert_eq!(shown, words, "the undo leaves the zoom alone");
        assert_eq!(value(&app, i, title, "SCALE"), words, "{whole_drawing}");
        assert_eq!(value(&app, i, bar, "END"), end, "{whole_drawing}");
    }
}

#[test]
fn a_zoom_in_the_viewport_updates_both() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    let bar = bar(&mut app, i, viewport);
    let scene = &mut app.tabs[i].scene;
    scene.session.active_viewport = Some(viewport);
    scene.zoom_active_viewport(1.0, None);
    let words = value(&app, i, title, "SCALE");
    assert_ne!(words, "1:100");
    let scale = app.tabs[i].scene.viewport_true_scale(viewport).unwrap();
    let drawn = insert(&app, i, bar);
    let label = value(&app, i, bar, "END");
    let metres: f64 = label.strip_suffix(" m").unwrap().parse().unwrap();
    assert!((drawn.x_scale() / scale / 1000.0 - metres).abs() < 1e-6 * metres);
}

#[test]
fn erasing_the_viewport_leaves_both_and_says_so() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    bar(&mut app, i, viewport);
    app.tabs[i].scene.view_marks.notices.clear();
    app.push_undo_snapshot(i, "ERASE");
    app.tabs[i].scene.erase_entities(&[viewport]);
    assert_eq!(app.tabs[i].scene.view_marks.notices.len(), 1);
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    // Back again, the viewport has its title again.
    app.undo_active_tab();
    set_scale(&mut app, i, viewport, 0.02);
    assert_eq!(value(&app, i, title, "SCALE"), "1:50");
}

#[test]
fn a_copied_layout_has_marks_that_follow_its_own_viewport() {
    let (mut app, i, viewport) = sheet();
    title(&mut app, i, viewport, "Plan");
    bar(&mut app, i, viewport);
    let source = app.tabs[i].scene.session.current_layout.clone();
    let _ = app.on_layout_copy(source);
    let all = marks(&app, i);
    assert_eq!(all.len(), 4);
    let copies: Vec<_> = all
        .iter()
        .filter(|(_, mark)| mark.viewport != viewport)
        .collect();
    assert_eq!(copies.len(), 2);
    let copy = copies[0].1.viewport;
    assert!(copies.iter().all(|(_, mark)| mark.viewport == copy));
    set_scale(&mut app, i, copy, 0.02);
    for (handle, mark) in &all {
        if mark.kind == Kind::Title {
            let expected = if mark.viewport == copy {
                "1:50"
            } else {
                "1:100"
            };
            assert_eq!(value(&app, i, *handle, "SCALE"), expected);
        }
    }
}

#[test]
fn a_viewport_copied_with_its_title_gets_a_title_of_its_own() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    let up = crate::command::EntityTransform::Translate(glam::DVec3::new(0.0, 150.0, 0.0));
    let scene = &mut app.tabs[i].scene;
    scene.copy_entities(&[viewport, title], &up);
    // On its own it is one more title of the same viewport.
    scene.copy_entities(&[title], &up);
    let mut followed: Vec<_> = marks(&app, i)
        .iter()
        .map(|(_, mark)| mark.viewport)
        .collect();
    followed.retain(|one| *one != viewport);
    assert_eq!(marks(&app, i).len(), 3);
    assert_eq!(followed.len(), 1);
    set_scale(&mut app, i, followed[0], 0.02);
    for (handle, mark) in marks(&app, i) {
        let expected = if mark.viewport == viewport {
            "1:100"
        } else {
            "1:50"
        };
        assert_eq!(value(&app, i, handle, "SCALE"), expected);
    }
}

/// The viewport it names may be another object in the drawing it goes to.
#[test]
fn a_title_pasted_without_its_viewport_follows_nothing() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    app.tabs[i].scene.select_entity(title, true);
    let _ = app.dispatch_command("COPYCLIP");
    app.tabs[i].scene.session.deselect_all();
    let _ = app.run_command_line("PASTECLIP 300,20");
    let titles = app.tabs[i].scene.session.document.entities().filter(
        |entity| matches!(entity, EntityType::Insert(one) if one.block_name == view_mark::TITLE_BLOCK),
    );
    assert_eq!(titles.count(), 2);
    assert_eq!(marks(&app, i).len(), 1);
}

#[test]
fn a_title_keeps_its_words_after_its_viewport_is_gone() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    let bar = bar(&mut app, i, viewport);
    let scene = &mut app.tabs[i].scene;
    scene.erase_entities(&[viewport]);
    scene.bump_entities(&[(title, ChangeKind::Modified), (bar, ChangeKind::Modified)]);
    assert_eq!(value(&app, i, title, "TITLE"), "Plan");
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    assert_eq!(value(&app, i, bar, "END"), "6 m");
}

#[test]
fn the_commands_ask_for_what_they_need() {
    let (mut app, i, first) = sheet();
    // The only viewport needs no pick; it has no name yet.
    let _ = app.dispatch_command("VIEWTITLE");
    let asks = |app: &OpenCADStudio| {
        app.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.prompt())
            .unwrap_or_default()
    };
    assert!(asks(&app).contains("View 1"), "{}", asks(&app));
    app.tabs[i].active_cmd = None;
    let _ = app.dispatch_command(&format!(
        "_VIEWMARKPLACE VIEWTITLE {:X} M - Ground floor plan",
        first.value()
    ));
    let all = marks(&app, i);
    assert_eq!(value(&app, i, all[0].0, "TITLE"), "Ground floor plan");
    let at = insert(&app, i, all[0].0).insert_point;
    assert_eq!((at.x, at.y), (50.0, 41.0), "below the lower left corner");
    // Two viewports: which one.
    add_viewport(&mut app, i, 400.0);
    let _ = app.dispatch_command("SCALEBAR");
    assert!(app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());
    // The title stands for its viewport, and the bar goes to a typed point.
    let _ = app.dispatch_command(&format!("_VIEWMARKFOR SCALEBAR {:X}", all[0].0.value()));
    assert!(!app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());
    app.tabs[i].active_cmd = None;
    let _ = app.dispatch_command(&format!(
        "_VIEWMARKPLACE SCALEBAR {:X} FT 7,8 ",
        first.value()
    ));
    let bar = marks(&app, i)
        .into_iter()
        .find(|(_, mark)| mark.kind != Kind::Title)
        .unwrap();
    assert!(value(&app, i, bar.0, "END").ends_with(" ft"));
    let at = insert(&app, i, bar.0).insert_point;
    assert_eq!((at.x, at.y), (7.0, 8.0));
}

#[test]
fn a_block_of_that_name_without_the_attributes_is_refused() {
    let (mut app, i, viewport) = sheet();
    app.tabs[i]
        .scene
        .define_block_raw(view_mark::TITLE_BLOCK, Vector3::ZERO, Vec::new());
    assert_eq!(
        place(&mut app, i, TITLE, viewport, Units::Metric, None, "Plan"),
        None
    );
    assert!(marks(&app, i).is_empty());
    // The bar's own block is fine, for a second bar too.
    bar(&mut app, i, viewport);
    bar(&mut app, i, viewport);
    assert_eq!(marks(&app, i).len(), 2);
}

#[test]
fn both_follow_after_a_save_and_a_reopen() {
    for (extension, save) in [("dwg", "dwg"), ("dxf", "dxf")] {
        let (mut app, i, viewport) = sheet();
        let title = title(&mut app, i, viewport, "Plan");
        let bar = bar(&mut app, i, viewport);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(format!("marks.{extension}"));
        crate::io::save(&app.tabs[i].scene.session.document, &path).unwrap();
        let document = crate::io::load_file(&path).unwrap();
        let read = |handle| match document.get_entity(handle) {
            Some(EntityType::Insert(one)) => Mark::of(one),
            _ => None,
        };
        assert_eq!(
            read(title).map(|mark| mark.viewport),
            Some(viewport),
            "{save}"
        );
        assert!(
            matches!(read(bar).map(|mark| mark.kind), Some(Kind::Bar { .. })),
            "{save}"
        );
        assert_eq!(
            view_mark::viewport_name(&document, viewport),
            "Plan",
            "{save}"
        );
    }
}

#[test]
fn a_view_of_a_sheet_set_gets_a_notice_and_another_view_does_not() {
    let (mut app, i, viewport) = sheet();
    let mut view = document::tables::View::new("Plan");
    view.paper_space = true;
    view.center = Vector3::new(150.0, 100.0, 0.0);
    view.width = 200.0;
    view.height = 100.0;
    app.tabs[i].scene.session.document.views.add(view).unwrap();
    let other = add_viewport(&mut app, i, 400.0);
    let mut told = |viewport: Handle| {
        let from = app.command_line.history.len();
        let _ = ask(&mut app, i, TITLE, viewport);
        let lines = &app.command_line.history[from..];
        lines.iter().any(|line| line.text.contains("sheet set"))
    };
    assert!(told(viewport));
    assert!(!told(other));
}

/// Another program knows nothing of the link, so its new scale is in the
/// file and the title still shows the old one.
#[test]
fn a_regen_reads_a_scale_that_another_program_changed() {
    let (mut app, i, viewport) = sheet();
    let title = title(&mut app, i, viewport, "Plan");
    let bar = bar(&mut app, i, viewport);
    let document = &mut app.tabs[i].scene.session.document;
    if let Some(EntityType::Viewport(vp)) = document.get_entity_mut(viewport) {
        vp.view_height = 5000.0;
        vp.custom_scale = 0.02;
    }
    assert_eq!(value(&app, i, title, "SCALE"), "1:100");
    let _ = app.dispatch_command("REGEN");
    assert_eq!(value(&app, i, title, "SCALE"), "1:50");
    assert_eq!(value(&app, i, title, "TITLE"), "Plan");
    let label = value(&app, i, bar, "END");
    let metres: f64 = label.strip_suffix(" m").unwrap().parse().unwrap();
    assert!((insert(&app, i, bar).x_scale() - metres * 20.0).abs() < 1e-6);
}

#[test]
fn a_script_that_names_another_object_places_nothing() {
    let (mut app, i, _) = sheet();
    let line = document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    let line = app.tabs[i].scene.add_entity(EntityType::Line(line));
    let errors = app.command_line.error_revision;
    let _ = app.dispatch_command(&format!(
        "_VIEWMARKPLACE VIEWTITLE {:X} M - Plan",
        line.value()
    ));
    assert!(marks(&app, i).is_empty());
    assert_ne!(app.command_line.error_revision, errors);
}
