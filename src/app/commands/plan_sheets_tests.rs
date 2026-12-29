use super::*;
use crate::ui::command_line::CommandLineMsg;
use document::entities::{Line, MText, Viewport};
use document::types::Vector3;

fn app(units: i16) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = units;
    app
}

/// Runs the command with `answers`, one for each prompt, typed as a user does.
fn run(app: &mut OpenCADStudio, answers: &[&str]) {
    let _ = app.run_command_line("-PLANSHEETS");
    for answer in answers {
        app.command_line.input = answer.to_string();
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    }
    let i = app.active_tab;
    assert!(
        app.tabs[i].active_cmd.is_none(),
        "still asking: {}",
        app.command_line.history_plain_text()
    );
}

fn doc(app: &OpenCADStudio) -> &Document {
    &app.tabs[app.active_tab].scene.session.document
}

/// The sheets of `set`: the layout and the viewport of each.
fn sheets(app: &OpenCADStudio, set: &str) -> Vec<(String, Viewport)> {
    let layouts = layouts(doc(app));
    sheets_of(doc(app), set)
        .into_values()
        .map(|(viewport, block)| match doc(app).get_entity(viewport) {
            Some(EntityType::Viewport(vp)) => (layouts[&block].clone(), (**vp).clone()),
            _ => unreachable!(),
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

/// Every unit, a named, an odd and a large paper, a listed and an odd scale.
#[test]
fn sheets_have_the_typed_paper_and_the_exact_scale() {
    // INSUNITS, millimetres in a drawing unit, millimetres in a paper unit.
    for (units, unit_mm, paper_mm) in [
        (4, 1.0, 1.0),
        (6, 1000.0, 1.0),
        (1, 25.4, 25.4),
        (2, 304.8, 25.4),
    ] {
        for (paper, w, h) in [
            ("A3", 420.0, 297.0),
            ("333mm,1500mm", 333.0, 1500.0),
            ("36in,24in", 914.4, 609.6),
        ] {
            for (scale, ratio) in [("1:50", 50.0), ("1:73.5", 73.5), ("2:1", 0.5)] {
                let mut app = app(units);
                // An area of 1000 x 600 mm on the paper.
                let size = |mm: f64| mm * ratio / unit_mm;
                let corner = format!("{},{}", 100.0 + size(1000.0), 200.0 + size(600.0));
                run(
                    &mut app,
                    &["100,200", &corner, paper, scale, "15mm", "25mm", "Plan"],
                );
                let what = format!("{units} {paper} {scale}");
                let sheets = sheets(&app, "Plan");
                assert!(
                    !sheets.is_empty(),
                    "{what}: {}",
                    app.command_line.history_plain_text()
                );
                let scene = &app.tabs[app.active_tab].scene;
                for (name, vp) in &sheets {
                    let page = scene.layout_page_mm(name).unwrap();
                    assert!(near(page.x, w) && near(page.y, h), "{what}: {page}");
                    assert!(near(vp.width * paper_mm, w - 30.0), "{what}: {}", vp.width);
                    assert!(
                        near(vp.height * paper_mm, h - 30.0),
                        "{what}: {}",
                        vp.height
                    );
                    assert!(near(vp.center.x * paper_mm, w / 2.0), "{what}");
                    assert!(near(vp.center.y * paper_mm, h / 2.0), "{what}");
                    // Paper over model, both in millimetres.
                    let shown = vp.height * paper_mm / (vp.view_height * unit_mm);
                    assert!(near(shown * ratio, 1.0), "{what}: 1:{}", 1.0 / shown);
                    assert!(near(vp.custom_scale, vp.height / vp.view_height), "{what}");
                    assert!(vp.status.locked, "{what}");
                    assert_eq!(vp.id, 2, "{what}: 1 is the sheet's own viewport");
                }
            }
        }
    }
}

/// A 2 x 2 set over 700 x 500 mm at 1:1.
fn small_set() -> OpenCADStudio {
    let mut app = app(4);
    run(
        &mut app,
        &["0,0", "700,500", "420,297", "1:1", "10", "20", "Plan"],
    );
    assert_eq!(sheets(&app, "Plan").len(), 4);
    app
}

/// The left, right, top and bottom room around `viewport` on a 420 x 297 page.
fn room(viewport: &Viewport) -> [f64; 4] {
    let (x, y) = (viewport.center.x, viewport.center.y);
    let (w, h) = (viewport.width / 2.0, viewport.height / 2.0);
    [x - w, 420.0 - x - w, 297.0 - y - h, y - h]
}

#[test]
fn a_set_leaves_room_for_a_title_block_and_keeps_it_when_it_is_changed() {
    let sides = [20.0, 10.0, 5.0, 60.0];
    for format in ["dwg", "dxf"] {
        let mut app = app(4);
        run(
            &mut app,
            &[
                "0,0",
                "700,400",
                "420,297",
                "1:1",
                "20,10,5,60",
                "20",
                "Plan",
            ],
        );
        let made = sheets(&app, "Plan");
        assert_eq!(made.len(), 4);
        for (name, viewport) in &made {
            for (own, side) in room(viewport).iter().zip(sides) {
                assert!(near(*own, side), "{name}: {:?}", room(viewport));
            }
        }
        let bytes = crate::io::save_to_bytes(doc(&app), format, doc(&app).version).unwrap();
        let opened = crate::io::load_bytes(&format!("plan.{format}"), bytes).unwrap();
        let i = app.active_tab;
        app.tabs[i].scene.session.document = opened;
        assert_eq!(sets(doc(&app))[0].1.margins.sides(), sides, "{format}");
        // Enter keeps all four.
        run(&mut app, &["C", "Plan", "", "1:2", "", ""]);
        for (_, viewport) in sheets(&app, "Plan") {
            for (own, side) in room(&viewport).iter().zip(sides) {
                assert!(near(*own, side), "{format}: {:?}", room(&viewport));
            }
        }
    }
}

/// Before each side had its own margin, a set kept 11 numbers.
#[test]
fn a_set_with_one_margin_has_it_on_all_sides() {
    let mut app = small_set();
    let i = app.active_tab;
    let handles: Vec<Handle> = sheets(&app, "Plan")
        .iter()
        .map(|(_, viewport)| viewport.common.handle)
        .collect();
    let before = sets(doc(&app));
    for (number, handle) in handles.into_iter().enumerate() {
        let mut old = marks("Plan", number + 1, &before[0].1);
        old.truncate(2 + 11);
        crate::entities::dispatch::set_entity_xdata(
            &mut app.tabs[i].scene.session.document,
            handle,
            APP,
            Some(old),
        );
    }
    assert_eq!(sets(doc(&app)), before);
    assert_eq!(before[0].1.margins.sides(), [10.0; 4]);
    // Also in a file, and Enter keeps it through a change.
    let bytes = crate::io::save_to_bytes(doc(&app), "dwg", doc(&app).version).unwrap();
    app.tabs[i].scene.session.document = crate::io::load_bytes("plan.dwg", bytes).unwrap();
    run(&mut app, &["C", "Plan", "", "", "", ""]);
    assert_eq!(sets(doc(&app)), before);
    for (_, viewport) in sheets(&app, "Plan") {
        assert!(room(&viewport).iter().all(|side| near(*side, 10.0)));
    }
}

fn layout_names(app: &OpenCADStudio) -> Vec<String> {
    let mut names: Vec<String> = layouts(doc(app)).into_values().collect();
    names.sort();
    names
}

#[test]
fn a_set_is_one_undo_step() {
    let mut app = app(4);
    let before = layout_names(&app);
    run(
        &mut app,
        &["0,0", "700,500", "420,297", "1:1", "10", "20", "Plan"],
    );
    assert_eq!(layout_names(&app).len(), before.len() + 4);
    app.undo_active_tab();
    assert_eq!(layout_names(&app), before);
    assert!(sets(doc(&app)).is_empty());
}

#[test]
fn a_layout_with_the_name_of_a_sheet_stops_the_run_with_nothing_changed() {
    let mut app = app(4);
    let i = app.active_tab;
    app.tabs[i].scene.add_layout("plan 03").unwrap();
    let before = layout_names(&app);
    run(
        &mut app,
        &["0,0", "700,500", "420,297", "1:1", "10", "20", "Plan"],
    );
    assert_eq!(layout_names(&app), before);
    assert!(app.command_line.history_plain_text().contains("Plan 03"));
}

#[test]
fn change_keeps_the_viewports_their_frozen_layers_and_the_names_of_the_user() {
    let mut app = small_set();
    let i = app.active_tab;
    let (first, viewport) = sheets(&app, "Plan").remove(0);
    let layer = doc(&app).layers.get("0").unwrap().handle;
    let handle = viewport.common.handle;
    if let Some(EntityType::Viewport(vp)) =
        app.tabs[i].scene.session.document.get_entity_mut(handle)
    {
        vp.frozen_layers.push(layer);
    }
    app.tabs[i].scene.rename_layout(&first, "A-101");

    run(&mut app, &["C", "Plan", "", "1:2", "", ""]);

    let sheets = sheets(&app, "Plan");
    assert_eq!(sheets.len(), 1, "350 x 250 mm fits one sheet");
    let (name, vp) = &sheets[0];
    assert_eq!(name, "A-101");
    assert_eq!(vp.common.handle, handle);
    assert!(vp.frozen_layers.contains(&layer));
    assert!(near(vp.custom_scale, 0.5) && vp.status.locked);
    assert!(
        !layout_names(&app)
            .iter()
            .any(|name| name.starts_with("Plan ")),
        "the empty sheets go"
    );
}

#[test]
fn change_keeps_a_sheet_with_objects_of_the_user_and_says_so() {
    let mut app = small_set();
    let i = app.active_tab;
    let (name, viewport) = sheets(&app, "Plan").remove(3);
    let line = Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
    let line = app.tabs[i]
        .scene
        .session
        .document
        .add_entity_to_layout(EntityType::Line(line), &name)
        .unwrap();

    run(&mut app, &["C", "", "", "1:2", "", ""]);

    assert!(layout_names(&app).contains(&name));
    assert!(doc(&app).get_entity(line).is_some());
    assert!(
        doc(&app).get_entity(viewport.common.handle).is_none(),
        "it showed the old part"
    );
    assert!(app
        .command_line
        .history_plain_text()
        .contains("other objects are on it: Plan 04"));
}

#[test]
fn a_copied_sheet_is_not_taken_for_a_sheet_of_the_set() {
    let mut app = small_set();
    let i = app.active_tab;
    let (_, viewport) = sheets(&app, "Plan").remove(0);
    let scene = &mut app.tabs[i].scene;
    scene.add_layout("Mine").unwrap();
    let mut copy = viewport.clone();
    copy.common.handle = Handle::NULL;
    copy.common.owner_handle = Handle::NULL;
    let copy = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(copy)), "Mine")
        .unwrap();

    run(&mut app, &["C", "Plan", "", "1:2", "", ""]);

    let Some(EntityType::Viewport(copy)) = doc(&app).get_entity(copy) else {
        panic!("the copy is gone");
    };
    assert!(
        near(copy.custom_scale, viewport.custom_scale),
        "the copy stays as it was"
    );
    assert_eq!(
        sheets(&app, "Plan")[0].1.common.handle,
        viewport.common.handle
    );
}

#[test]
fn an_odd_scale_does_not_keep_the_annotation_scale_of_the_listed_one_before() {
    let mut app = app(4);
    run(
        &mut app,
        &["0,0", "7000,5000", "420,297", "1:10", "10", "20", "Plan"],
    );
    let handle = sheets(&app, "Plan")[0].1.common.handle;
    let scale = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .viewport_annotation_scale_name(handle)
    };
    assert_eq!(scale(&app).as_deref(), Some("1:10"));
    run(&mut app, &["C", "Plan", "", "1:52", "", ""]);
    assert_eq!(
        scale(&app).as_deref(),
        Some("1:50"),
        "the nearest listed scale"
    );
}

#[test]
fn from_a_layout_it_asks_for_model_space() {
    let mut app = app(4);
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Layout1".to_string();
    let _ = app.run_command_line("-PLANSHEETS");
    assert!(app.tabs[i].active_cmd.is_none());
    assert!(app
        .command_line
        .history_plain_text()
        .contains("switch to model space first"));
}

#[test]
fn a_set_can_be_changed_after_the_drawing_is_saved_and_opened() {
    for format in ["dwg", "dxf"] {
        let mut app = small_set();
        let before = sets(doc(&app));
        let bytes = crate::io::save_to_bytes(doc(&app), format, doc(&app).version).unwrap();
        let opened = crate::io::load_bytes(&format!("plan.{format}"), bytes).unwrap();
        let i = app.active_tab;
        app.tabs[i].scene.session.document = opened;

        assert_eq!(sets(doc(&app)), before, "{format}");
        let sheets = sheets(&app, "Plan");
        assert_eq!(sheets.len(), 4, "{format}");
        for (name, vp) in &sheets {
            assert!(
                near(vp.height / vp.view_height, 1.0),
                "{format} {name}: the scale"
            );
            assert!(vp.status.locked, "{format} {name}");
            let page = app.tabs[i].scene.layout_page_mm(name).unwrap();
            assert!(
                near(page.x, 420.0) && near(page.y, 297.0),
                "{format} {name}"
            );
        }
    }
}

/// The user set one sheet's page to inches: its page setup stays, and the
/// viewport is placed in that unit at the same true scale.
#[test]
fn change_keeps_a_page_set_to_another_unit_and_the_scale_stays_true() {
    let mut app = small_set();
    let i = app.active_tab;
    let (name, _) = sheets(&app, "Plan").remove(0);
    for object in app.tabs[i].scene.session.document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            if layout.name == name {
                layout.plot_paper_units = 0;
                (layout.min_limits, layout.max_limits) = ((0.0, 0.0), (420.0 / 25.4, 297.0 / 25.4));
            }
        }
    }

    run(&mut app, &["C", "Plan", "", "1:2", "", ""]);

    let (_, vp) = sheets(&app, "Plan").remove(0);
    let layout = doc(&app).objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.name == name => Some(layout),
        _ => None,
    });
    assert_eq!(layout.unwrap().plot_paper_units, 0, "the page setup stays");
    assert!(near(vp.width, 400.0 / 25.4), "{}", vp.width);
    assert!(near(vp.center.x, 210.0 / 25.4), "{}", vp.center.x);
    assert!(near(vp.height * 25.4 / vp.view_height, 0.5));
}

#[test]
fn the_settings_of_a_set_are_those_of_its_own_sheets_not_of_a_later_copy() {
    let mut app = small_set();
    let i = app.active_tab;
    let before = sets(doc(&app));
    let (_, mut copy) = sheets(&app, "Plan").remove(0);
    copy.common.handle = Handle::NULL;
    let scene = &mut app.tabs[i].scene;
    // First and last in the order of the handles, whatever order they are read in.
    for name in ["Mine", "Mine too"] {
        scene.add_layout(name).unwrap();
        copy.common.owner_handle = Handle::NULL;
        let copy = EntityType::Viewport(Box::new(copy.clone()));
        let copy = scene
            .session
            .document
            .add_entity_to_layout(copy, name)
            .unwrap();
        let mut old = before[0].1.clone();
        old.scale = name.to_string();
        let values = Some(marks("Plan", 1, &old));
        crate::entities::dispatch::set_entity_xdata(&mut scene.session.document, copy, APP, values);
    }
    assert_eq!(sets(doc(&app)), before);
}

#[test]
fn the_paper_offered_is_the_page_of_the_first_layout() {
    let mut app = app(4);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let first = scene
        .layout_names()
        .into_iter()
        .find(|name| name != "Model")
        .unwrap();
    scene.set_sheet_page(&first, DVec2::new(500.0, 250.0), true);
    let _ = app.run_command_line("-PLANSHEETS");
    let _ = app.feed_active_cmd("0,0");
    let _ = app.feed_active_cmd("100,100");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("[Turn] <500,250 mm>"));
}

/// The list can give the name another value after the set was made.
#[test]
fn a_listed_scale_with_the_same_name_and_another_value_is_not_taken() {
    let mut app = small_set();
    let i = app.active_tab;
    let (name, viewport) = sheets(&app, "Plan").remove(0);
    let scene = &mut app.tabs[i].scene;
    let (scale, listed) = scene
        .mview_scales()
        .into_iter()
        .find(|(scale, _)| scale == "1:50")
        .unwrap();
    let view = SheetView {
        middle: DVec2::new(210.0, 148.5),
        size: DVec2::new(400.0, 277.0),
        target: DVec2::ZERO,
        twist: 0.0,
        factor: listed * 1.5,
        scale: &scale,
    };
    scene.place_sheet_viewport(&name, Some(viewport.common.handle), &view);
    let (_, viewport) = sheets(&app, "Plan").remove(0);
    let shown = viewport.height / viewport.view_height;
    assert!(near(shown, listed * 1.5), "{shown}");
}

/// The match lines and the labels on layout `name`.
fn marked_on(app: &OpenCADStudio, name: &str) -> (Vec<Line>, Vec<MText>) {
    let (mut lines, mut labels) = (Vec::new(), Vec::new());
    for handle in app.tabs[app.active_tab].scene.layout_paper_entities(name) {
        match doc(app).get_entity(handle) {
            Some(EntityType::Line(line)) => lines.push(line.clone()),
            Some(EntityType::MText(text)) => labels.push((**text).clone()),
            _ => {}
        }
    }
    (lines, labels)
}

fn labels_on(app: &OpenCADStudio, name: &str) -> Vec<String> {
    let mut labels: Vec<String> = marked_on(app, name)
        .1
        .into_iter()
        .map(|t| t.value)
        .collect();
    labels.sort();
    labels
}

#[test]
fn each_sheet_says_where_the_plan_goes_on() {
    let app = small_set();
    for (name, others) in [
        ("Plan 01", ["Plan 02", "Plan 03"]),
        ("Plan 02", ["Plan 01", "Plan 04"]),
        ("Plan 03", ["Plan 01", "Plan 04"]),
        ("Plan 04", ["Plan 02", "Plan 03"]),
    ] {
        let others = others.map(|other| format!("Continued on {other}"));
        assert_eq!(labels_on(&app, name), others, "{name}");
        let (lines, labels) = marked_on(&app, name);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.common.layer == "PLAN-SHEET-LINES"));
        assert!(labels.iter().all(|t| t.common.layer == "PLAN-SHEET-TEXT"));
    }
    let layer = |name| doc(&app).layers.get(name).unwrap();
    let (lines, text) = (layer("PLAN-SHEET-LINES"), layer("PLAN-SHEET-TEXT"));
    assert_eq!(lines.line_type, "PHANTOM2");
    assert_eq!(text.line_type, "Continuous");
    assert!(doc(&app).line_types.contains("PHANTOM2"));
}

/// A label reads the name of the layout, also after a save and an open.
#[test]
fn a_label_follows_the_new_name_of_a_sheet() {
    for format in ["", "dwg", "dxf"] {
        let mut app = small_set();
        let i = app.active_tab;
        if !format.is_empty() {
            let bytes = crate::io::save_to_bytes(doc(&app), format, doc(&app).version).unwrap();
            app.tabs[i].scene.session.document =
                crate::io::load_bytes(&format!("plan.{format}"), bytes).unwrap();
        }
        app.tabs[i].scene.rename_layout("Plan 02", "A-102");
        app.tabs[i].scene.update_fields(16, None);
        assert_eq!(
            labels_on(&app, "Plan 01"),
            ["Continued on A-102", "Continued on Plan 03"],
            "{format}"
        );
    }
}

#[test]
fn change_draws_the_match_lines_again_and_leaves_the_objects_of_the_user() {
    let mut app = small_set();
    let i = app.active_tab;
    let fields = doc(&app).fields.len();
    let scene = &mut app.tabs[i].scene;
    let mine = Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
    let mine = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Line(mine), "Plan 01")
        .unwrap();
    // A locked layer keeps no old match line.
    for layer in ["PLAN-SHEET-LINES", "PLAN-SHEET-TEXT"] {
        let layer = scene.session.document.layers.get_mut(layer).unwrap();
        layer.flags.locked = true;
    }
    scene.rename_layout("Plan 02", "A-102");

    run(&mut app, &["C", "Plan", "", "", "", ""]);
    assert_eq!(
        labels_on(&app, "Plan 01"),
        ["Continued on A-102", "Continued on Plan 03"]
    );
    assert_eq!(marked_on(&app, "Plan 01").0.len(), 3, "two, and the user's");
    assert_eq!(doc(&app).fields.len(), fields, "no field is left behind");

    // One sheet has no neighbour.
    run(&mut app, &["C", "Plan", "", "1:2", "", ""]);
    assert_eq!(layout_names(&app).len(), 2, "{:?}", layout_names(&app));
    let (lines, labels) = marked_on(&app, "Plan 01");
    assert_eq!((lines.len(), labels.len()), (1, 0));
    assert_eq!(lines[0].common.handle, mine);
}

/// On a page in inches, off the origin and at a large LTSCALE, the lines have
/// their place and their dashes on the paper.
#[test]
fn match_lines_are_true_to_the_paper_in_any_unit() {
    let mut app = app(2);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.linetype_scale = 48.0;
    run(
        &mut app,
        &["0,0", "60,10", "17in,11in", "1:24", "0.5in", "1in", "Plan"],
    );
    let (lines, labels) = marked_on(&app, "Plan 01");
    let line = &lines[0];
    assert!(near(line.start.x, 16.0) && near(line.end.x, 16.0));
    assert!(near(line.start.y, 0.5) && near(line.end.y, 10.5));
    assert!(near(labels[0].height, 3.0 / 25.4));
    let pattern = doc(&app).line_types.get("PHANTOM2").unwrap().pattern_length;
    let repeat = pattern * 48.0 * line.common.linetype_scale;
    assert!(near(repeat, 32.0 / 25.4), "{repeat}");
}

#[test]
fn a_layer_of_the_user_for_the_match_lines_stays_as_it_is() {
    let mut app = app(4);
    let i = app.active_tab;
    let mut layer = document::tables::Layer::new("PLAN-SHEET-LINES");
    layer.handle = app.tabs[i].scene.session.document.allocate_handle();
    layer.flags.off = true;
    let _ = app.tabs[i].scene.session.document.layers.add(layer);
    run(
        &mut app,
        &["0,0", "700,500", "420,297", "1:1", "10", "20", "Plan"],
    );
    let layer = doc(&app).layers.get("PLAN-SHEET-LINES").unwrap();
    assert!(layer.flags.off);
    assert_eq!(layer.line_type, "Continuous");
}

#[test]
fn one_sheet_brings_no_match_line_and_no_layer() {
    let mut app = app(4);
    run(
        &mut app,
        &["0,0", "300,200", "420,297", "1:1", "10", "20", "Plan"],
    );
    let (lines, labels) = marked_on(&app, "Plan 01");
    assert_eq!((lines.len(), labels.len()), (0, 0));
    assert!(!doc(&app).layers.contains("PLAN-SHEET-LINES"));
}

/// A sheet the user copied with its match lines, and a viewport of the set,
/// are not match lines to draw again.
#[test]
fn only_the_match_lines_on_the_sheets_of_the_set_are_drawn_again() {
    let mut app = small_set();
    let i = app.active_tab;
    let mut copy = marked_on(&app, "Plan 01").0.remove(0);
    copy.common.handle = Handle::NULL;
    copy.common.owner_handle = Handle::NULL;
    let scene = &mut app.tabs[i].scene;
    scene.add_layout("Mine").unwrap();
    let copy = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Line(copy), "Mine")
        .unwrap();
    let blocks: HashSet<Handle> = sheets_of(doc(&app), "Plan")
        .into_values()
        .map(|(_, block)| block)
        .collect();
    let drawn = drawn_for(doc(&app), "Plan", &blocks);
    assert_eq!(
        drawn.len(),
        20,
        "two lines, two labels and a key plan on four sheets"
    );
    assert!(!drawn.contains(&copy));
    assert!(drawn_for(doc(&app), "Other", &blocks).is_empty());
}

/// The key plans on layout `name`.
fn keys_on(app: &OpenCADStudio, name: &str) -> Vec<Insert> {
    let mut keys: Vec<Insert> = app.tabs[app.active_tab]
        .scene
        .layout_paper_entities(name)
        .into_iter()
        .filter_map(|handle| match doc(app).get_entity(handle) {
            Some(EntityType::Insert(insert)) => Some(insert.as_ref().clone()),
            _ => None,
        })
        .collect();
    keys.sort_by_key(|key| key.common.handle);
    keys
}

/// A name in a cell of a key plan and the middle of it.
type CellName = (String, f64, f64);

/// The middle of the mark of `key` and the names in its cells, in block units.
fn shown_by(app: &OpenCADStudio, key: &Insert) -> ((f64, f64), Vec<CellName>) {
    let mut mark = (0.0, 0.0);
    let mut names = Vec::new();
    for member in doc(app).entities_in_block(&key.block_name) {
        match member {
            EntityType::LwPolyline(frame) => {
                assert!(frame.is_closed && frame.constant_width > 0.0);
                let (a, b) = (frame.vertices[0].location, frame.vertices[2].location);
                mark = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            }
            EntityType::Insert(all) => {
                for text in doc(app).entities_in_block(&all.block_name) {
                    if let EntityType::MText(text) = text {
                        let at = text.insertion_point;
                        names.push((text.value.clone(), at.x, at.y));
                    }
                }
            }
            _ => {}
        }
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    (mark, names)
}

/// The name in the cell that `name`'s key plan marks.
fn marked_name(app: &OpenCADStudio, name: &str) -> String {
    let keys = keys_on(app, name);
    assert_eq!(keys.len(), 1, "{name}");
    let ((x, y), names) = shown_by(app, &keys[0]);
    let mut there = names
        .into_iter()
        .filter(|(_, tx, ty)| near(*tx, x) && near(*ty, y));
    let (found, ..) = there.next().expect("a name in the marked cell");
    assert!(there.next().is_none());
    found
}

fn blocks_in(app: &OpenCADStudio) -> usize {
    doc(app).block_records.iter().count()
}

#[test]
fn each_sheet_has_a_key_plan_that_marks_it() {
    let app = small_set();
    for name in ["Plan 01", "Plan 02", "Plan 03", "Plan 04"] {
        assert_eq!(marked_name(&app, name), name);
        assert_eq!(keys_on(&app, name)[0].common.layer, "PLAN-SHEET-KEY");
    }
    // The first sheet is the upper left one.
    let ((x, y), names) = shown_by(&app, &keys_on(&app, "Plan 01")[0]);
    assert_eq!(names.len(), 4);
    assert!(names
        .iter()
        .all(|(_, tx, ty)| *tx >= x - 1e-9 && *ty <= y + 1e-9));
    assert!(doc(&app).layers.contains("PLAN-SHEET-KEY"));
    // One block for the cells of all sheets, and one for each sheet.
    let anonymous = doc(&app)
        .block_records
        .iter()
        .filter(|record| record.name.starts_with("*U"))
        .count();
    assert_eq!(anonymous, 5);
}

/// The names in the key plans follow a layout, also after a save and an open.
#[test]
fn a_key_plan_follows_the_new_name_of_a_sheet() {
    for format in ["", "dwg", "dxf"] {
        let mut app = small_set();
        let i = app.active_tab;
        if !format.is_empty() {
            let bytes = crate::io::save_to_bytes(doc(&app), format, doc(&app).version).unwrap();
            app.tabs[i].scene.session.document =
                crate::io::load_bytes(&format!("plan.{format}"), bytes).unwrap();
        }
        app.tabs[i].scene.rename_layout("Plan 02", "A-102");
        app.tabs[i].scene.update_fields(16, None);
        assert_eq!(marked_name(&app, "A-102"), "A-102", "{format}");
        assert_eq!(marked_name(&app, "Plan 03"), "Plan 03", "{format}");
        let blocks = blocks_in(&app);
        run(&mut app, &["C", "Plan", "", "", "", ""]);
        assert_eq!(marked_name(&app, "A-102"), "A-102", "{format}");
        assert_eq!(blocks_in(&app), blocks, "{format}: no block is left behind");
    }
}

#[test]
fn change_moves_a_key_plan_only_from_where_it_put_it() {
    let mut app = small_set();
    let i = app.active_tab;
    let before = |app: &OpenCADStudio, name: &str| keys_on(app, name).remove(0);
    let (first, second) = (before(&app, "Plan 01"), before(&app, "Plan 02"));
    let edit = |app: &mut OpenCADStudio, handle, edit: fn(&mut Insert)| {
        let document = &mut app.tabs[i].scene.session.document;
        let Some(EntityType::Insert(insert)) = document.get_entity_mut(handle) else {
            unreachable!()
        };
        edit(insert);
    };
    edit(&mut app, second.common.handle, |insert| {
        insert.insert_point = Vector3::new(100.0, 90.0, 0.0);
    });
    // Scaled and turned where they are.
    let third = before(&app, "Plan 03").common.handle;
    edit(&mut app, third, |insert| {
        insert.set_scale_unchecked(2.0, 2.0, 2.0)
    });
    let fourth = before(&app, "Plan 04").common.handle;
    edit(&mut app, fourth, |insert| insert.rotation = 1.0);

    // Twice: a key plan that stayed still counts as moved.
    for margin in ["15", "20"] {
        run(&mut app, &["C", "Plan", "", "", margin, ""]);
        let key = before(&app, "Plan 01");
        assert_eq!(key.common.handle, first.common.handle);
        let moved = 10.0 - margin.parse::<f64>().unwrap();
        assert!(near(key.insert_point.x, first.insert_point.x + moved));
        assert!(near(key.insert_point.y, first.insert_point.y + moved));
        let key = before(&app, "Plan 02");
        assert_eq!(key.common.handle, second.common.handle);
        assert_eq!(key.insert_point, Vector3::new(100.0, 90.0, 0.0));
        assert_eq!(marked_name(&app, "Plan 02"), "Plan 02");
        assert!(near(before(&app, "Plan 03").x_scale(), 2.0));
        assert!(near(before(&app, "Plan 04").rotation, 1.0));
    }

    // On a smaller paper that place is no more.
    edit(&mut app, second.common.handle, |insert| {
        insert.insert_point = Vector3::new(400.0, 90.0, 0.0);
    });
    run(&mut app, &["C", "Plan", "300,200", "", "", ""]);
    let (key, first) = (before(&app, "Plan 02"), before(&app, "Plan 01"));
    assert_eq!(key.insert_point, first.insert_point);
}

/// The key plan of a sheet that goes is not left on a layout that stays, a
/// second one on a sheet goes, and one the user has elsewhere stays.
#[test]
fn change_leaves_one_key_plan_on_a_sheet_and_no_unused_block() {
    let mut app = small_set();
    let i = app.active_tab;
    let blocks = blocks_in(&app);
    let copy = |app: &mut OpenCADStudio, to: &str| {
        let mut copy = keys_on(app, "Plan 01").remove(0);
        copy.common.handle = Handle::NULL;
        copy.common.owner_handle = Handle::NULL;
        let document = &mut app.tabs[i].scene.session.document;
        document
            .add_entity_to_layout(EntityType::Insert(Box::new(copy)), to)
            .unwrap()
    };
    copy(&mut app, "Plan 01");
    let mine = Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
    let document = &mut app.tabs[i].scene.session.document;
    document
        .add_entity_to_layout(EntityType::Line(mine), "Plan 04")
        .unwrap();
    app.tabs[i].scene.add_layout("Mine").unwrap();
    copy(&mut app, "Mine");
    let fields = doc(&app).fields.len();
    run(&mut app, &["C", "Plan", "", "", "", ""]);
    assert_eq!(keys_on(&app, "Plan 01").len(), 1);
    assert_eq!(keys_on(&app, "Mine").len(), 1);
    assert_eq!(shown_by(&app, &keys_on(&app, "Mine")[0]).1.len(), 4);
    // Its own two blocks, its layout, and its four names.
    assert_eq!(blocks_in(&app), blocks + 3);
    assert_eq!(doc(&app).fields.len(), fields + 8);

    run(&mut app, &["C", "Plan", "", "1:2", "", ""]);
    assert!(keys_on(&app, "Plan 01").is_empty(), "one sheet needs none");
    assert!(keys_on(&app, "Plan 04").is_empty());
}

#[test]
fn a_key_plan_is_true_to_the_paper_in_inches() {
    let mut app = app(2);
    run(
        &mut app,
        &["0,0", "60,10", "17in,11in", "1:24", "0.5in", "1in", "Plan"],
    );
    let key = keys_on(&app, "Plan 01").remove(0);
    // Half an inch of margin, half of overlap, and 3 mm.
    let gap = 1.0 + 3.0 / 25.4;
    assert!(
        near(key.insert_point.x, 17.0 - gap),
        "{}",
        key.insert_point.x
    );
    assert!(near(key.insert_point.y, 11.0 - gap));
    assert!(near(key.x_scale(), 1.0 / 25.4));
}

#[test]
fn undo_takes_the_key_plans_and_their_blocks_back() {
    let mut app = app(4);
    let blocks = blocks_in(&app);
    run(
        &mut app,
        &["0,0", "700,500", "420,297", "1:1", "10", "20", "Plan"],
    );
    let (made, first) = (blocks_in(&app), keys_on(&app, "Plan 01").remove(0));
    run(&mut app, &["C", "Plan", "", "", "15", ""]);
    let _ = app.run_command_line("U");
    let key = keys_on(&app, "Plan 01").remove(0);
    assert_eq!(key.insert_point, first.insert_point);
    assert_eq!(marked_name(&app, "Plan 01"), "Plan 01");
    assert_eq!(blocks_in(&app), made);
    let _ = app.run_command_line("U");
    assert_eq!(blocks_in(&app), blocks);
}

/// A set that still has sheets takes the key plan off one that goes, also when
/// objects of the user keep its layout.
#[test]
fn a_sheet_that_goes_loses_its_key_plan() {
    let mut app = small_set();
    let i = app.active_tab;
    let mine = Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
    let document = &mut app.tabs[i].scene.session.document;
    document
        .add_entity_to_layout(EntityType::Line(mine), "Plan 04")
        .unwrap();
    let blocks = blocks_in(&app);
    run(&mut app, &["C", "Plan", "420,594", "", "", ""]);
    assert_eq!(sheets(&app, "Plan").len(), 2);
    assert!(layout_names(&app).contains(&"Plan 04".to_string()));
    assert!(keys_on(&app, "Plan 04").is_empty());
    assert_eq!(marked_name(&app, "Plan 01"), "Plan 01");
    assert_eq!(marked_name(&app, "Plan 02"), "Plan 02");
    // Two key plans and the layout of the third sheet.
    assert_eq!(blocks_in(&app), blocks - 3);
}

/// The frame of the current sheet stays in its cell, and is thinner in a
/// small one. A name has the width of its cell less 1 mm on each side.
#[test]
fn the_mark_and_the_name_stay_in_their_cell() {
    // Two sheets, and 30 in a row.
    for (area, width) in [("700,200", Some(0.7)), ("11400,200", None)] {
        let mut app = app(4);
        run(
            &mut app,
            &["0,0", area, "420,297", "1:1", "10", "20", "Plan"],
        );
        let key = keys_on(&app, "Plan 01").remove(0);
        let mut mark = None;
        let mut all = None;
        for member in doc(&app).entities_in_block(&key.block_name) {
            match member {
                EntityType::LwPolyline(frame) => mark = Some(frame.clone()),
                EntityType::Insert(insert) => all = Some(insert.block_name.clone()),
                _ => {}
            }
        }
        let (mark, all) = (mark.unwrap(), all.unwrap());
        // The first cell is the leftmost one.
        let mut cells = Vec::new();
        let mut names = Vec::new();
        for member in doc(&app).entities_in_block(&all) {
            match member {
                EntityType::LwPolyline(cell) => {
                    let (a, b) = (cell.vertices[0].location, cell.vertices[2].location);
                    cells.push((a.x, a.y, b.x, b.y));
                }
                EntityType::MText(text) => names.push(text.clone()),
                _ => {}
            }
        }
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        names.sort_by(|a, b| a.insertion_point.x.total_cmp(&b.insertion_point.x));
        let (x0, y0, x1, y1) = cells[0];
        let small = (x1 - x0).min(y1 - y0);
        let expected = width.unwrap_or(small / 4.0);
        assert!(expected <= 0.7);
        assert!(near(mark.constant_width, expected), "{area}");
        let corner = mark.vertices[0].location;
        assert!(near(corner.x - x0, expected / 2.0), "{area}");
        assert!(near(corner.y - y0, expected / 2.0), "{area}");
        for (name, cell) in names.iter().zip(&cells) {
            assert!(near(name.rectangle_width, cell.2 - cell.0 - 2.0));
        }
        assert_eq!(names.len(), if width.is_some() { 2 } else { 0 });
    }
}

/// Whether a moved key plan is on the paper is measured from the corner of the
/// paper and in the unit of the layout.
#[test]
fn a_moved_key_plan_stays_while_it_is_on_the_paper() {
    let put = |app: &mut OpenCADStudio, x: f64, y: f64| {
        let handle = keys_on(app, "Plan 01").remove(0).common.handle;
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let Some(EntityType::Insert(insert)) = document.get_entity_mut(handle) else {
            unreachable!()
        };
        insert.insert_point = Vector3::new(x, y, 0.0);
    };
    // Inches, on a page of 17 x 11.
    let mut app = app(2);
    run(
        &mut app,
        &["0,0", "60,10", "17in,11in", "1:24", "0.5in", "1in", "Plan"],
    );
    for (x, stays) in [(16.5, true), (20.0, false)] {
        put(&mut app, x, 5.0);
        run(&mut app, &["C", "Plan", "", "", "", ""]);
        let now = keys_on(&app, "Plan 01").remove(0).insert_point;
        assert_eq!(near(now.x, x) && near(now.y, 5.0), stays, "{x}");
    }

    // A window plot has the corner of its paper at the window.
    let mut app = small_set();
    let i = app.active_tab;
    for object in app.tabs[i].scene.session.document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            if layout.name == "Plan 01" {
                layout.plot_type = 4;
                (layout.plot_window_min_x, layout.plot_window_min_y) = (100.0, 100.0);
                (layout.plot_window_max_x, layout.plot_window_max_y) = (520.0, 397.0);
                (layout.plot_origin_x, layout.plot_origin_y) = (0.0, 0.0);
            }
        }
    }
    put(&mut app, 500.0, 380.0);
    run(&mut app, &["C", "Plan", "", "", "", ""]);
    let now = keys_on(&app, "Plan 01").remove(0).insert_point;
    assert!(near(now.x, 500.0) && near(now.y, 380.0), "{now:?}");
}

/// A set of before has no title block, one with it keeps it in a file, and the
/// command line changes the set with it.
#[test]
fn a_set_keeps_its_title_block_in_a_file_and_on_the_command_line() {
    use crate::app::plugin_host::plugin_host_tests::sheet_setup::TEST_SHEETS_MADE;
    let own = Some(TitleBlock {
        plugin: "test.sheets".into(),
        id: "drawing:A3 \"x\" \u{e9}".into(),
    });
    let mut app = small_set();
    let i = app.active_tab;
    assert_eq!(sets(doc(&app))[0].1.title_block, None);
    let mut settings = sets(doc(&app))[0].1.clone();
    settings.title_block = own.clone();
    let handles: Vec<Handle> = sheets(&app, "Plan")
        .iter()
        .map(|(_, viewport)| viewport.common.handle)
        .collect();
    for (number, handle) in handles.iter().enumerate() {
        crate::entities::dispatch::set_entity_xdata(
            &mut app.tabs[i].scene.session.document,
            *handle,
            APP,
            Some(marks("Plan", number + 1, &settings)),
        );
    }
    for format in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(doc(&app), format, doc(&app).version).unwrap();
        let name = format!("plan.{format}");
        app.tabs[i].scene.session.document = crate::io::load_bytes(&name, bytes).unwrap();
        assert_eq!(
            sets(doc(&app)),
            [("Plan".to_string(), settings.clone())],
            "{format}"
        );
    }
    let told = std::rc::Rc::new(std::cell::RefCell::new(None));
    let seen = told.clone();
    TEST_SHEETS_MADE.with(|act| {
        *act.borrow_mut() = Some(Box::new(move |_, plugin, request| {
            *seen.borrow_mut() = Some((plugin.to_string(), request.clone()));
            Ok(())
        }));
    });
    run(&mut app, &["C", "Plan", "", "", "", ""]);
    assert_eq!(sets(doc(&app))[0].1.title_block, own);
    let (plugin, request) = told.take().expect("the plugin was told");
    assert_eq!(plugin, "test.sheets");
    assert_eq!(request["id"], "drawing:A3 \"x\" \u{e9}");
    assert_eq!(request["kept"].as_array().map(Vec::len), Some(4));
}
