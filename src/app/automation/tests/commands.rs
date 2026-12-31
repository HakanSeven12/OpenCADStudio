//! Commands with inline arguments, picks and property matching.

use super::*;

#[test]
fn block_define_creates_a_definition_with_an_insert() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,0 2"}"#);
    let q = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
        .collect();

    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"b1","document_id":{{doc}},"name":"MARK","base":[0,0,0],"handles":[{}]}}"#,
            handles.join(",")
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let insert = r["result"]["insert"].as_str().unwrap().to_owned();
    assert_eq!(r["result"]["block"], "MARK");

    // The definition consumed the sources; one Insert stands in the model
    // (document-level queries still see the block-owned content, so the
    // meaningful check is the Insert plus the save/open round trip).
    assert_eq!(count_type(&mut app, "Insert"), 1);
    let q = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
    assert_eq!(q["entities"][0]["block"], "MARK");
    assert_eq!(q["entities"][0]["handle"], insert.as_str());

    // The definition survives a save → open round trip.
    let path = std::env::temp_dir().join(format!("ocs_block_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#))["ok"],
        true
    );
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#))["ok"],
        true
    );
    assert_eq!(count_type(&mut app, "Insert"), 1);
    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn view_focus_requires_the_editor_window() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let handle =
        app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)["entities"]
            [0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"view_focus","request_id":"v1","document_id":{{doc}},"handles":["{handle}"]}}"#
        ),
    );
    // Headless has no camera: the client gets a clear refusal.
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "gui_required");
}

#[test]
fn ucs_interactive_inline_args() {
    // `UCS Z 90` must drive the interactive UCS command step-by-step (option
    // "Z" then value "90") and rotate the active UCS 90° about Z. (#169)
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"UCS Z 90"}"#);
    let i = app.active_tab;
    let ucs = app.tabs[i]
        .active_ucs
        .as_ref()
        .expect("UCS Z 90 should set an active UCS");
    // 90° about Z sends the X axis (1,0,0) → (0,1,0).
    assert!(
        ucs.x_axis.x.abs() < 1e-6 && (ucs.x_axis.y - 1.0).abs() < 1e-6,
        "x_axis after UCS Z 90 = ({}, {})",
        ucs.x_axis.x,
        ucs.x_axis.y
    );
}

#[test]
fn translated_and_rotated_ucs_resolves_absolute_relative_and_polar_input() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"UCS ORIGIN 100,200,300"}"#);
    app.automation_op(r#"{"op":"run","cmd":"UCS Z 90"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 2,3 @5<0"}"#);

    let line = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Line(line) => Some(line),
            _ => None,
        })
        .expect("LINE should create one segment");
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(line.start.x, 97.0));
    assert!(close(line.start.y, 202.0));
    assert!(close(line.start.z, 300.0));
    assert!(close(line.end.x, 97.0));
    assert!(close(line.end.y, 207.0));
    assert!(close(line.end.z, 300.0));
}

#[test]
fn tilted_ucs_places_planar_entities_with_the_plane_normal() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"UCS 3POINT 0,0,0 1,0,0 0,0,1"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 2,3 1"}"#);

    let circle = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Circle(circle) => Some(circle),
            _ => None,
        })
        .expect("CIRCLE should create one entity");
    let center = circle.center_wcs();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(center.x, 2.0));
    assert!(close(center.y, 0.0));
    assert!(close(center.z, 3.0));
    assert!(close(circle.normal.x, 0.0));
    assert!(close(circle.normal.y, -1.0));
    assert!(close(circle.normal.z, 0.0));
}

#[test]
fn msltscale_command_reads_and_writes_the_drawing_variable() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    assert!(app.tabs[i].scene.model_linetype_scaling());

    app.automation_op(r#"{"op":"run","cmd":"MSLTSCALE 0"}"#);
    assert!(!app.tabs[i].scene.model_linetype_scaling());
    assert_eq!(
        app.tabs[i].scene.session.document.drawing_variable("MSLTSCALE"),
        Some("0")
    );

    app.automation_op(r#"{"op":"run","cmd":"SETVAR MSLTSCALE 1"}"#);
    assert!(app.tabs[i].scene.model_linetype_scaling());

    // Anything else leaves it alone.
    app.automation_op(r#"{"op":"run","cmd":"MSLTSCALE 2"}"#);
    assert!(app.tabs[i].scene.model_linetype_scaling());
    assert!(
        app.tabs[i].active_cmd.is_none(),
        "command must have finished"
    );
}

#[test]
fn value_prompt_commands_inline_args() {
    // A single-value setting command entered with its value on one line
    // drives the interactive front-end (start + value step) and applies via
    // the inline handler. (F4)
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"PDMODE 3"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LTSCALE 2.5"}"#);
    let i = app.active_tab;
    let h = &app.tabs[i].scene.session.document.header;
    assert_eq!(h.point_display_mode, 3, "PDMODE 3 should set point mode");
    assert!(
        (h.linetype_scale - 2.5).abs() < 1e-9,
        "LTSCALE 2.5 should set scale, got {}",
        h.linetype_scale
    );
    // No command should be left dangling.
    assert!(
        app.tabs[i].active_cmd.is_none(),
        "command must have finished"
    );
}

#[test]
fn rotate_by_typed_angle_after_center() {
    // ROTATE: after picking the centre, typing the angle directly must
    // rotate the selection (the reference point is optional, as the prompt
    // says). Before the fix this did nothing and the command cancelled, so
    // the objects never rotated. Regression for #159.
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"select","type":"Line"}"#);
    // Centre (0,0) then 90° — no reference point.
    app.automation_op(r#"{"op":"run","cmd":"ROTATE 0,0 90"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line"}"#);
    assert_eq!(q["count"], 1, "the line must survive the rotate");
    let ex = q["entities"][0]["end"][0].as_f64().unwrap();
    let ey = q["entities"][0]["end"][1].as_f64().unwrap();
    // (10,0) rotated 90° about the origin → (0,10).
    assert!(
        ex.abs() < 1e-3 && (ey - 10.0).abs() < 1e-3,
        "line end after ROTATE 90 = ({ex}, {ey})"
    );
}

#[test]
fn start_page_runs_tools_that_need_no_drawing_but_still_refuses_the_rest() {
    // App-wide commands remain available on the welcome page; drawing
    // commands and scene tools do not. (#388, #389)
    use crate::app::Message;
    use crate::modules::ModuleEvent;
    use crate::ui::command_line::EntryKind;

    // Fresh app = welcome tab, no drawing.
    let mut app = OpenCADStudio::new_for_test();
    assert!(
        app.tabs[app.active_tab].is_start,
        "test needs the welcome tab"
    );

    // ABOUT schedules its modal; it must pass the welcome-page gate.
    let start = app.command_line.history.len();
    let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: "ABOUT".to_string(),
        event: ModuleEvent::Command("ABOUT".to_string()),
    }));
    assert_eq!(
        app.command_line.history.len(),
        start,
        "ABOUT must not be refused on the welcome page"
    );

    // …but a tool that does need a drawing is still turned away (#299).
    let start = app.command_line.history.len();
    let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: "LINE".to_string(),
        event: ModuleEvent::Command("LINE".to_string()),
    }));
    let refusal = &app.command_line.history[start..];
    assert_eq!(refusal.len(), 1, "LINE must emit one refusal");
    assert_eq!(refusal[0].kind, EntryKind::Error);
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "LINE must not have started"
    );

    // A non-command tool event touches the scene, so it stays inert too.
    let start = app.command_line.history.len();
    let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: "LAYERS".to_string(),
        event: ModuleEvent::ToggleLayers,
    }));
    let refusal = &app.command_line.history[start..];
    assert_eq!(refusal.len(), 1, "scene tools must emit one refusal");
    assert_eq!(refusal[0].kind, EntryKind::Info);

    // Check link commands in source without launching them.
    let dispatch_src = include_str!("../../commands/mod.rs");
    // Extract the `start_allowed` match body.
    let gate = dispatch_src
        .split("pub fn start_allowed")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .expect("the start_allowed gate moved — re-point this test");
    // Welcome-page links plus app-wide configuration commands.
    let standalone = [
        "DONATE",
        "REPORT",
        "WEBVERSION",
        "ABOUT",
        "CHANGELOG",
        "CUI",
        "ALIASEDIT",
    ];
    for cmd in standalone {
        assert!(
            gate.contains(&format!("\"{cmd}\"")),
            "{cmd} needs no drawing but is missing from dispatch's standalone \
             list, so it is refused on the welcome page"
        );
    }
    // Every allowed command needs a dispatch arm or a registration.
    let view_src = include_str!("../../commands/view.rs");
    for cmd in standalone {
        assert!(
            view_src.contains(&format!("\"{cmd}\" =>"))
                || view_src.contains(&format!("\"{cmd}\" |"))
                || view_src.contains(&format!("\"{cmd}\"]"))
                || view_src.contains(&format!("\"{cmd}\", ")),
            "{cmd} has no dispatch arm or registration"
        );
    }
}

#[test]
fn lasso_press_drag_selects() {
    use crate::app::Message;
    for (add, rect) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.prefs.pick_add = add;
        app.pick_drag_mode = if rect { 1 } else { 2 };
        app.prefs.pick_auto = if rect { 1 } else { 5 };
        let _ = app.run_command_line("LINE 0,0 10,10");
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.run_command_line("ZOOM EXTENTS");
        // Extents leave a 3-pixel border, so the window paths run 1 px
        // inside the view edge to enclose the line.
        // Both directions. Crossing = a right → left diagonal sweep (the
        // freeform path may be degenerate — crossing counts hits).
        // Window = a left → right perimeter walk so the freeform ring
        // actually ENCLOSES the line (a diagonal has no area).
        let path: Vec<(f32, f32)> = if !add && rect {
            // Rectangle window: a simple left → right diagonal spans it.
            (0..=10)
                .map(|k| {
                    let t = k as f32 / 10.0;
                    (1.0 + t * 798.0, 1.0 + t * 598.0)
                })
                .collect()
        } else if add {
            let (sx, sy, ex, ey) = (799.0f32, 599.0f32, 1.0f32, 1.0f32);
            (0..=10)
                .map(|k| {
                    let t = k as f32 / 10.0;
                    (sx + t * (ex - sx), sy + t * (ey - sy))
                })
                .collect()
        } else {
            vec![
                (1.0, 1.0),
                (400.0, 1.0),
                (799.0, 1.0),
                (799.0, 300.0),
                (799.0, 599.0),
                (400.0, 599.0),
                (1.0, 599.0),
                (1.0, 300.0),
            ]
        };
        let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(
            path[0].0, path[0].1,
        ))));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        // An intentional hold-to-lasso: a fast click and move alone must
        // not start a lasso while a click can also arm a window.
        let held_since = iced::time::Instant::now() - std::time::Duration::from_millis(260);
        app.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .input
            .left_press_time = Some(held_since);
        for &(x, y) in &path {
            // A slow machine holds moves back while one is answered.
            app.pointer_pulses.move_pass_due = None;
            let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(x, y))));
        }
        {
            let sel = app.tabs[i].scene.selection.borrow();
            assert!(
                sel.input.left_dragging,
                "drag must start (add={add} rect={rect})"
            );
            if rect {
                // Rectangle mode drives the box machinery, not the lasso.
                assert!(
                    sel.gesture.box_anchor.is_some()
                        && sel.gesture.box_current.is_some()
                        && !sel.gesture.poly_active,
                    "rect marquee must arm the box (add={add})"
                );
            } else {
                assert!(sel.gesture.poly_active, "lasso must start (add={add})");
                assert!(
                    sel.gesture.poly_points.len() >= 3,
                    "lasso points (add={add})"
                );
            }
        }
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        assert!(
            !app.tabs[i].scene.session.selection_set.selected.is_empty(),
            "marquee must select the line (add={add} rect={rect})"
        );
    }
}

#[test]
fn click_only_mode_arms_a_box_at_the_actual_press_location() {
    use crate::app::Message;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.pick_drag_mode = 0;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);

    let pressed = iced::Point::new(100.0, 180.0);
    let moved = iced::Point::new(450.0, 350.0);
    let _ = app.update(Message::Viewport(ViewportMsg::Move(pressed)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let _ = app.update(Message::Viewport(ViewportMsg::Move(moved)));
    {
        let sel = app.tabs[i].scene.selection.borrow();
        assert!(
            !sel.input.left_dragging,
            "the click-only mode keeps the press classified as a click"
        );
        assert!(!sel.gesture.poly_active, "the lasso must not arm");
    }
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    let sel = app.tabs[i].scene.selection.borrow();
    assert_eq!(sel.gesture.box_anchor, Some(pressed));
    assert!(!sel.gesture.poly_active);
}

#[test]
fn pickadd_command_flips_flag() {
    let mut app = OpenCADStudio::new_for_test();
    // The Start tab blocks drawing commands — open a drawing first.
    app.automation_op(r#"{"op":"new"}"#);
    // The boot path may have restored a persisted value — normalize.
    app.prefs.pick_add = true;
    app.pick_drag_mode = 0;
    let _ = app.run_command_line("PICKADD 0");
    assert!(!app.prefs.pick_add, "PICKADD 0 must switch to replace mode");
    let _ = app.run_command_line("PICKADD 1");
    assert!(app.prefs.pick_add);
    let _ = app.run_command_line("PICKDRAG");
    assert_eq!(app.pending.pending_setvar.as_deref(), Some("PICKDRAG"));
    app.command_line.input = "1".into();
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(app.pick_drag_mode, 1);
}

#[test]
fn matchprop_uses_single_preselected_source_for_successive_destinations() {
    use crate::command::StepInput;
    use document::{EntityType, entities::Line, types::Vector3};

    for command in ["MA", "MATCHPROP"] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handles: Vec<_> = (0..3)
            .map(|n| {
                let mut line = Line::new();
                line.start = Vector3::new(n as f64 * 30.0, 0.0, 0.0);
                line.end = Vector3::new(n as f64 * 30.0 + 20.0, 10.0, 0.0);
                line.common.linetype_scale = if n == 0 { 2.5 } else { 1.0 };
                app.tabs[i].scene.add_entity(EntityType::Line(line))
            })
            .collect();
        let source = handles[0];
        app.tabs[i].scene.select_entity(source, true);

        let _ = app.run_command_line(command);
        let cmd = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("MATCHPROP must start");
        assert!(
            !cmd.needs_entity_pick(),
            "preselection must supply the source"
        );
        assert!(cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()), "must ask for destinations");
        assert!(app.tabs[i].scene.session.selection_set.selected.is_empty());
        assert!(
            !app.tabs[i].scene.previews.preview_wires.is_empty(),
            "source must glow"
        );
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handles[1])
                .unwrap()
                .common()
                .linetype_scale,
            1.0,
            "starting the command must not modify destinations"
        );

        for &destination in &handles[1..] {
            let _ = app.feed_command(StepInput::SelectionComplete(vec![destination]));
            assert_eq!(
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(destination)
                    .unwrap()
                    .common()
                    .linetype_scale,
                2.5,
                "destination must take the preselected source's properties"
            );
            assert!(
                app.tabs[i].active_cmd.is_some(),
                "must accept more destinations"
            );
        }
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.tabs[i].active_cmd.is_none(), "Enter must end MATCHPROP");

        app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handles[2])
                .unwrap()
                .common()
                .linetype_scale,
            1.0,
            "undo must restore the last destination"
        );
        app.automation_op(r#"{"op":"redo"}"#);
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handles[2])
                .unwrap()
                .common()
                .linetype_scale,
            2.5
        );
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(source)
                .unwrap()
                .common()
                .linetype_scale,
            2.5,
            "the source must remain unchanged"
        );
    }
}

#[test]
fn matchprop_requests_source_without_a_single_preselected_object() {
    use crate::command::StepInput;
    use document::{EntityType, entities::Line};

    for preselect in [false, true] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handles: Vec<_> = [2.5, 4.0, 1.0]
            .into_iter()
            .map(|scale| {
                let mut line = Line::new();
                line.common.linetype_scale = scale;
                app.tabs[i].scene.add_entity(EntityType::Line(line))
            })
            .collect();
        if preselect {
            app.tabs[i].scene.select_entities(&handles[..2]);
        }

        let _ = app.run_command_line("MA");
        let cmd = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("MATCHPROP must start");
        assert!(
            cmd.needs_entity_pick(),
            "must ask for an unambiguous source"
        );
        assert!(!cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        assert!(app.tabs[i].scene.session.selection_set.selected.is_empty());

        let _ = app.feed_command(StepInput::EntityPick(handles[1], glam::DVec3::ZERO));
        let _ = app.feed_command(StepInput::SelectionComplete(vec![handles[2]]));
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handles[2])
                .unwrap()
                .common()
                .linetype_scale,
            4.0,
            "the explicitly picked source must supply the properties"
        );
        let _ = app.feed_command(StepInput::Escape);
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "Escape must end MATCHPROP"
        );
    }
}

#[test]
fn matchprop_matches_text_style_and_height() {
    // MATCHPROP between text objects must carry the text-specific
    // properties (style, height) to TEXT and MTEXT destinations, not just
    // the generic layer/color/linetype set. Regression for #361.
    use crate::command::StepInput;
    use document::{EntityType, MText, Text};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let mut src = Text::new();
    src.value = "SRC".into();
    src.height = 5.0;
    src.style = "BIG".into();
    let src_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(src)));

    let mut dst_text = Text::new();
    dst_text.value = "DST".into();
    dst_text.height = 1.0;
    let dst_text_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(dst_text)));

    let mut dst_mtext = MText::new();
    dst_mtext.value = "DSTM".into();
    dst_mtext.height = 2.0;
    let dst_mtext_h = app.tabs[i]
        .scene
        .add_entity(EntityType::MText(Box::new(dst_mtext)));

    // Drive the interactive command exactly as the viewport does:
    // phase 1 source pick, phase 2 destination selection.
    let _ = app.run_command_line("MATCHPROP");
    assert!(app.tabs[i].active_cmd.is_some(), "MATCHPROP must start");
    let _ = app.feed_command(StepInput::EntityPick(src_h, glam::DVec3::ZERO));
    let _ = app.feed_command(StepInput::SelectionComplete(vec![dst_text_h, dst_mtext_h]));

    let doc = &app.tabs[i].scene.session.document;
    match doc.get_entity(dst_text_h) {
        Some(EntityType::Text(t)) => {
            assert_eq!(t.style, "BIG", "TEXT destination must take source style");
            assert!(
                (t.height - 5.0).abs() < 1e-9,
                "TEXT destination must take source height, got {}",
                t.height
            );
        }
        other => panic!("dest TEXT missing: {other:?}"),
    }
    match doc.get_entity(dst_mtext_h) {
        Some(EntityType::MText(m)) => {
            assert_eq!(m.style, "BIG", "MTEXT destination must take source style");
            assert!(
                (m.height - 5.0).abs() < 1e-9,
                "MTEXT destination must take source height, got {}",
                m.height
            );
        }
        other => panic!("dest MTEXT missing: {other:?}"),
    }
}

#[test]
fn matchprop_matches_text_justification_without_moving_the_text() {
    // Finding 197: MATCHPROP carries a TEXT's alignment (72/73) and an
    // MTEXT's attachment point (71) to the targets, re-anchored so the
    // drawn glyphs stay where they were.
    use crate::command::StepInput;
    use document::entities::{
        AttachmentPoint, TextHorizontalAlignment as HA, TextVerticalAlignment as VA,
    };
    use document::types::Vector3;
    use document::{EntityType, MText, Text};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let mut src_text = Text::new();
    src_text.value = "SRC".into();
    src_text.height = 2.5;
    src_text.horizontal_alignment = HA::Center;
    src_text.vertical_alignment = VA::Middle;
    src_text.alignment_point = Some(Vector3::new(0.0, 0.0, 0.0));
    let src_text_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(src_text)));
    let mut dst_text = Text::new();
    dst_text.value = "Target".into();
    dst_text.height = 2.5;
    dst_text.insertion_point = Vector3::new(10.0, 20.0, 0.0);
    let dst_text_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(dst_text)));

    let mut src_mtext = MText::new();
    src_mtext.value = "SRC".into();
    src_mtext.height = 2.5;
    src_mtext.attachment_point = AttachmentPoint::MiddleCenter;
    let src_mtext_h = app.tabs[i]
        .scene
        .add_entity(EntityType::MText(Box::new(src_mtext)));
    let mut dst_mtext = MText::new();
    dst_mtext.value = "Two\\Plines".into();
    dst_mtext.height = 2.5;
    dst_mtext.attachment_point = AttachmentPoint::TopLeft;
    dst_mtext.insertion_point = Vector3::new(30.0, 40.0, 0.0);
    let dst_mtext_h = app.tabs[i]
        .scene
        .add_entity(EntityType::MText(Box::new(dst_mtext)));

    // The box the glyphs occupy (JUSTIFYTEXT's own measure): its top
    // left and bottom right corners in the drawing.
    let drawn = |app: &mut OpenCADStudio, h| {
        use crate::modules::annotate::text_edit::{Justify, TextFrame};
        let doc = &app.tabs[i].scene.session.document;
        let frame = TextFrame::of(doc.get_entity(h).expect("text"), doc).expect("frame");
        (frame.anchor(Justify::TL), frame.anchor(Justify::BR))
    };
    let close = |a: ([f64; 2], [f64; 2]), b: ([f64; 2], [f64; 2])| {
        [
            a.0[0] - b.0[0],
            a.0[1] - b.0[1],
            a.1[0] - b.1[0],
            a.1[1] - b.1[1],
        ]
        .iter()
        .all(|d| d.abs() < 1e-6)
    };
    let text_before = drawn(&mut app, dst_text_h);
    let mtext_before = drawn(&mut app, dst_mtext_h);

    for (src_h, dst_h) in [(src_text_h, dst_text_h), (src_mtext_h, dst_mtext_h)] {
        let _ = app.run_command_line("MATCHPROP");
        assert!(app.tabs[i].active_cmd.is_some(), "MATCHPROP must start");
        let _ = app.feed_command(StepInput::EntityPick(src_h, glam::DVec3::ZERO));
        let _ = app.feed_command(StepInput::SelectionComplete(vec![dst_h]));
        app.tabs[i].active_cmd = None;
    }

    match app.tabs[i].scene.session.document.get_entity(dst_text_h) {
        Some(EntityType::Text(t)) => assert_eq!(
            (t.horizontal_alignment, t.vertical_alignment),
            (HA::Center, VA::Middle),
            "TEXT target must take the source's middle-centre alignment"
        ),
        other => panic!("dest TEXT missing: {other:?}"),
    }
    match app.tabs[i].scene.session.document.get_entity(dst_mtext_h) {
        Some(EntityType::MText(m)) => assert_eq!(
            m.attachment_point,
            AttachmentPoint::MiddleCenter,
            "MTEXT target must take the source's attachment point"
        ),
        other => panic!("dest MTEXT missing: {other:?}"),
    }
    let text_after = drawn(&mut app, dst_text_h);
    assert!(
        close(text_before, text_after),
        "TEXT must not move: {text_before:?} -> {text_after:?}"
    );
    let mtext_after = drawn(&mut app, dst_mtext_h);
    assert!(
        close(mtext_before, mtext_after),
        "MTEXT must not move: {mtext_before:?} -> {mtext_after:?}"
    );
}

#[test]
fn matchprop_source_glow_survives_preview_refresh_and_destination_apply() {
    use crate::command::StepInput;
    use document::{EntityType, entities::Line, types::Vector3};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let mut source = Line::new();
    source.start = Vector3::new(0.0, 0.0, 0.0);
    source.end = Vector3::new(20.0, 10.0, 0.0);
    let source_h = app.tabs[i].scene.add_entity(EntityType::Line(source));

    let mut destination = Line::new();
    destination.start = Vector3::new(30.0, 0.0, 0.0);
    destination.end = Vector3::new(40.0, 10.0, 0.0);
    let destination_h = app.tabs[i].scene.add_entity(EntityType::Line(destination));

    let _ = app.run_command_line("MATCHPROP");
    let _ = app.feed_command(StepInput::EntityPick(source_h, glam::DVec3::ZERO));

    app.refresh_active_cmd_preview(i);
    assert!(
        !app.tabs[i].scene.previews.preview_wires.is_empty(),
        "a generic preview refresh must seed the selected source glow"
    );

    let _ = app.feed_command(StepInput::SelectionComplete(vec![destination_h]));
    assert!(
        app.tabs[i].active_cmd.is_some(),
        "MATCHPROP should remain active for additional destinations"
    );
    assert!(
        !app.tabs[i].scene.previews.preview_wires.is_empty(),
        "applying one destination must immediately restore the source glow"
    );

    app.refresh_active_cmd_preview(i);
    assert!(
        !app.tabs[i].scene.previews.preview_wires.is_empty(),
        "later generic refreshes must not erase the source glow"
    );
}
