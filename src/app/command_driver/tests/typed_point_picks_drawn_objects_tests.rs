use super::super::*;

fn left_after(lines: &[&str]) -> (usize, String) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
    }
    // The lines of a table's picture sit in a block of their own.
    let scene = &app.tabs[app.active_tab].scene;
    let space = scene.model_space_block_handle();
    let left = scene
        .session
        .document
        .entities()
        .filter(|entity| entity.common().owner_handle == space)
        .count();
    (left, app.command_line.history_plain_text())
}

#[test]
fn a_point_on_what_an_object_draws_selects_it() {
    for lines in [
        &["BOX 0,0 10,10 5", "ERASE 5,0 \"\""][..],
        &["CIRCLE 0,0 5", "REGION L \"\"", "ERASE 5,0 \"\""],
        &["SOLID 0,0 10,0 0,10 10,10 \"\"", "ERASE 5,0 \"\""],
        &["3DFACE 0,0 10,0 10,10 0,10 \"\"", "ERASE 5,0 \"\""],
        &["MLINE J Z S 1 0,0 10,0 \"\"", "ERASE 5,0.5 \"\""],
        &["WIPEOUT 0,0 10,0 10,10 \"\"", "ERASE 5,0 \"\""],
        &["TABLE 2 2 0,0", "ERASE 0,0 \"\""],
        &["HELIX 0,0 10 10 T 3 30", "ERASE 10,0 \"\""],
        &["HELIX 0,0 10 10 T 3 30", "ERASE 0,10 \"\""],
        // Splines out of plane.
        &["SPLINE 0,0,0 20,10,5 40,-10,20 60,0,0 \"\" \"\" \"\"", "ERASE 0,0 \"\""],
        &["SPLINE 0,0,0 20,10,5 40,-10,20 60,0,0 \"\" \"\" \"\"", "ERASE 20,10 \"\""],
        // On the band, off the centre line.
        &["PLINE 0,0 W 4 4 50,0 \"\"", "ERASE 25,1.5 \"\""],
        &["DONUT 5 10 0,0 \"\"", "ERASE 4.5,0 \"\""],
        &["-ATTDEF \"\" TAG prompt val 0,0 2 0", "ERASE 1,1 \"\""],
    ] {
        let (left, said) = left_after(lines);
        assert_eq!(left, 0, "{lines:?}: {said}");
    }
}

/// A miss would leave the path prompt without a word.
#[test]
fn sweep_takes_a_typed_point_on_a_helix() {
    let (volume, said) =
        volume_after(&["CIRCLE 150,0 1", "HELIX 0,0 10 10 T 3 30", "SWEEP 151,0 \"\" 10,0"]);
    // The circle's area times the length of three turns, about 191.
    let length = (3.0 * std::f64::consts::TAU * 10.0_f64).hypot(30.0);
    assert!((volume / (std::f64::consts::PI * length) - 1.0).abs() < 0.02, "{volume}: {said}");
}

#[test]
fn a_point_inside_a_donut_hole_finds_nothing() {
    let (left, _) = left_after(&["DONUT 5 10 0,0 \"\"", "ERASE 0,0 1,1 \"\""]);
    assert_eq!(left, 1);
}

#[test]
fn a_point_beside_them_still_opens_a_window() {
    let (left, _) = left_after(&["BOX 0,0 10,10 5", "ERASE -3,-3 12,12 \"\""]);
    assert_eq!(left, 0, "the window takes the box");
    let (left, _) = left_after(&["BOX 0,0 10,10 5", "ERASE 20,20 30,30 \"\""]);
    assert_eq!(left, 1, "an empty window takes nothing");
}

#[test]
fn a_command_ended_with_enter_is_not_reported_as_cancelled() {
    let said = |lines: &[&str]| {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let task = app.run_command_line(line);
            app.drive_headless_task(task).unwrap();
        }
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{lines:?} has ended");
        app.command_line.history_plain_text()
    };
    for lines in [
        &["LINE 0,0 10,0 \"\""][..],
        &["LINE 0,0 10,0 X"],
        &["RAY 0,0 10,0 \"\""],
        &["XLINE 0,0 10,0 \"\""],
        &["LINE 0,0 10,0 \"\"", "LINE 5,-5 5,5 \"\"", "TRIM 9,0 \"\""],
    ] {
        assert!(!said(lines).contains("Command cancelled."), "{lines:?}: {}", said(lines));
    }
    // Nothing was drawn yet: still a cancellation.
    assert!(said(&["LINE 0,0 \"\""]).contains("Command cancelled."));
}

#[test]
fn a_line_over_a_solid_is_still_found_first() {
    let (left, _) = left_after(&["LINE 0,0 10,0 \"\"", "BOX 0,0 10,10 5", "ERASE 5,0 \"\""]);
    assert_eq!(left, 1);
}
/// The solids after `lines`: handle, layer, colour and box of each.
fn solids_after(lines: &[&str]) -> Vec<(document::Handle, String, document::Color, [[f64; 3]; 2])> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let i = app.active_tab;
    let found: Vec<_> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| matches!(entity, document::EntityType::Solid3D(_)))
        .map(|entity| (entity.common().handle, entity.common().layer.clone(), entity.common().color))
        .collect();
    found
        .into_iter()
        .map(|(handle, layer, color)| {
            app.tabs[i].scene.restore_solid_models(&[handle]);
            let body = &app.tabs[i].scene.models.solid_models[&handle];
            let (low, high) = crate::scene::model::solid_model::extent(body).expect("an extent");
            (handle, layer, color, [low, high])
        })
        .collect()
}

#[test]
fn the_3d_transforms_keep_the_solid_and_its_layer() {
    let drawn = ["-LAYER N Walls S Walls \"\"", "COLOR 1", "BOX 0,0,0 10,20,0 30", "-LAYER S 0 \"\"", "COLOR BYLAYER"];
    let after = |last: &str| solids_after(&[&drawn[..], &["SELECT ALL \"\"", last][..]].concat());
    let near = |got: [[f64; 3]; 2], want: [[f64; 3]; 2]| {
        got.iter().flatten().zip(want.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6)
    };
    let before = solids_after(&drawn);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].1, "Walls");
    assert_eq!(before[0].2, document::Color::Index(1));

    for (line, extent) in [
        // About X through the middle (5,10,15): Y and Z change places.
        ("3DROTATE X 90", [[0.0, -5.0, 5.0], [10.0, 25.0, 25.0]]),
        ("ROTATE3D 90", [[-5.0, 5.0, 0.0], [15.0, 15.0, 30.0]]),
        // X goes to Y and Y to -X, from the origin to (100,0,0).
        (
            "3DALIGN 0 0 0 1 0 0 0 1 0 100 0 0 100 1 0 99 0 0",
            [[80.0, 0.0, 0.0], [100.0, 10.0, 30.0]],
        ),
        (
            "3DALIGN 0,0,0 1,0,0 0,1,0 100,0,0 100,1,0 99,0,0",
            [[80.0, 0.0, 0.0], [100.0, 10.0, 30.0]],
        ),
    ] {
        let solids = after(line);
        assert_eq!(solids.len(), 1, "{line}");
        assert_eq!(solids[0].0, before[0].0, "{line}: the same object");
        assert_eq!(solids[0].1, "Walls", "{line}");
        assert_eq!(solids[0].2, document::Color::Index(1), "{line}");
        assert!(near(solids[0].3, extent), "{line}: {:?}", solids[0].3);
    }

    for axis in ["X", "Y", "Z"] {
        let solids = after(&format!("3DMIRROR {axis}"));
        assert_eq!(solids.len(), 2, "{axis}");
        for (_, layer, color, extent) in &solids {
            assert_eq!(layer, "Walls", "{axis}");
            assert_eq!(*color, document::Color::Index(1), "{axis}");
            assert!(near(*extent, before[0].3), "{axis}: {extent:?}");
        }
    }
}

#[test]
fn a_3d_mirror_copy_is_reflected() {
    // The low edge of the wedge changes ends across X only.
    let share = |line: &str| {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for line in ["WEDGE 0,0,0 10,20,0 30", "SELECT ALL \"\"", line, "UNION ALL \"\""] {
            let task = app.run_command_line(line);
            app.drive_headless_task(task).unwrap();
            // The copy stays selected, and UNION would take it alone.
            if line.starts_with("3DMIRROR") {
                app.tabs[i].scene.session.deselect_all();
            }
        }
        let handle = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|entity| matches!(entity, document::EntityType::Solid3D(_)))
            .map(|entity| entity.common().handle)
            .expect("the union");
        app.tabs[i].scene.restore_solid_models(&[handle]);
        ocs_solid::model::volume(&app.tabs[i].scene.models.solid_models[&handle]).expect("a volume")
    };
    // Half of the box, and with its mirror image three quarters of it.
    assert!((share("3DMIRROR X") - 4500.0).abs() < 1e-3);
    assert!((share("3DMIRROR Z") - 4500.0).abs() < 1e-3);
}

#[test]
fn a_3d_mirror_takes_any_objects_and_any_plane() {
    use document::EntityType;
    // The ends of the lines, sorted, after `last`.
    let ends = |last: &str| {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in ["LINE 1,2,3 4,6,8 \"\"", last] {
            let task = app.run_command_line(line);
            app.drive_headless_task(task).unwrap();
        }
        let i = app.active_tab;
        assert!(app.tabs[i].active_cmd.is_none(), "{last}: finished");
        let mut ends: Vec<[i64; 3]> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Line(line) => Some([line.start, line.end]),
                _ => None,
            })
            .flatten()
            .map(|p| [p.x, p.y, p.z].map(|v| (v * 1e6).round() as i64 / 1_000_000))
            .collect();
        ends.sort();
        ends
    };
    let source = [[1, 2, 3], [4, 6, 8]];
    for (line, copy) in [
        ("3DMIRROR ALL \"\" XY 0,0,10 N", [[1, 2, 17], [4, 6, 12]]),
        ("3DMIRROR ALL \"\" YZ 10,0,0 N", [[19, 2, 3], [16, 6, 8]]),
        ("MIRROR3D ALL \"\" ZX 0,0,0 N", [[1, -2, 3], [4, -6, 8]]),
        ("3DMIRROR ALL \"\" ZA 0,0,1 0,0,7 N", [[1, 2, -1], [4, 6, -6]]),
        // The plane z = x.
        ("3DMIRROR ALL \"\" 0,0,0 0,1,0 1,0,1 N", [[3, 2, 1], [8, 6, 4]]),
    ] {
        let mut want = [source, copy].concat();
        want.sort();
        assert_eq!(ends(line), want, "{line}");
        // Yes leaves the mirrored object alone.
        let mut moved = copy.to_vec();
        moved.sort();
        let erased = format!("{}Y", line.strip_suffix('N').unwrap());
        assert_eq!(ends(&erased), moved, "{erased}");
    }
}

/// The volume of the only solid, and what the command line said.
fn volume_after(lines: &[&str]) -> (f64, String) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
    }
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find(|entity| matches!(entity, document::EntityType::Solid3D(_)))
        .map(|entity| entity.common().handle)
        .expect("the solid");
    app.tabs[i].scene.restore_solid_models(&[handle]);
    let volume = ocs_solid::model::volume(&app.tabs[i].scene.models.solid_models[&handle]).expect("a volume");
    (volume, app.command_line.history_plain_text())
}

#[test]
fn chamferedge_takes_two_edges_of_either_face() {
    // Both edges meet at a corner of the solid; what the two bevels take
    // away overlaps by a third there.
    for picks in ["5,0,5 10,5,5", "10,5,5 5,0,5", "5,0,5 0,0,2", "0,0,2 5,0,5", "10,5,5 10,0,2", "10,0,2 10,5,5"] {
        let line = format!("CHAMFEREDGE D 1 1 {picks} \"\" \"\"");
        let (volume, said) = volume_after(&["BOX 0,0 10,10 5", &line]);
        let taken = if picks.contains(",2") { 5.0 * 0.5 + 5.0 } else { 10.0 } - 1.0 / 3.0;
        assert!((volume - (500.0 - taken)).abs() < 1.0e-6, "{picks}: {volume}: {said}");
    }
    // No face has both of these.
    let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "CHAMFEREDGE D 1 1 5,0,5 5,10,0 \"\" \"\""]);
    assert!(said.contains("The edge is not on the same face as the edges already selected."), "{said}");
    assert!((volume - 495.0).abs() < 1.0e-6, "{volume}: {said}");
}

#[test]
fn sweep_says_why_a_path_is_refused() {
    let said = |pick: &str| {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in ["CIRCLE 0,0 2", "POINT 30,30", &format!("SWEEP 2,0 \"\" {pick}")] {
            let task = app.run_command_line(line);
            app.drive_headless_task(task).unwrap();
        }
        app.command_line.history_plain_text()
    };
    for (pick, expected) in [
        ("50,50", "Nothing found at that point."),
        ("30,30", "The selected path curve is not valid."),
        ("2,0", "The selected path curve is not valid."),
    ] {
        assert!(said(pick).contains(expected), "{pick}: {}", said(pick));
    }
}

#[test]
fn a_point_on_a_face_picks_that_face() {
    let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F E 5,5,5 \"\" 3"]);
    assert!((volume - 800.0).abs() < 1.0e-6, "{volume}: {said}");
}

#[test]
fn deleting_a_face_closes_the_solid_or_leaves_it_alone() {
    let hole = ["BOX 0,0 10,10 5", "CYLINDER 5,5 2 8", "SUBTRACT 10,10,5 \"\" 7,5,8 \"\""];
    let (volume, said) = volume_after(&hole);
    assert!((volume - (500.0 - 20.0 * std::f64::consts::PI)).abs() < 1.0e-3, "{volume}: {said}");
    let (volume, said) = volume_after(&[&hole[..], &["SOLIDEDIT F D 7,5,2 \"\""]].concat());
    assert!((volume - 500.0).abs() < 1.0e-6, "{volume}: {said}");
    let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F D 5,5,5 \"\""]);
    assert!((volume - 500.0).abs() < 1.0e-6, "{volume}: {said}");
    assert!(said.contains("it was left unchanged"), "{said}");
}

#[test]
fn a_miss_at_a_face_prompt_is_reported() {
    let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F E 5,5,40"]);
    assert!((volume - 500.0).abs() < 1.0e-6);
    assert!(said.contains("Nothing found at that point."), "{said}");
    let (_, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F E ALL"]);
    assert!(said.contains("Select a 3D solid."), "{said}");
}

#[test]
fn setvar_inline_sets_variable_without_two_step_prompts() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let t1 = app.run_script_command_line("SETVAR DIMZIN 0", true, true);
    app.drive_headless_task(t1).unwrap();
    let t2 = app.run_script_command_line("SETVAR LTSCALE 2.5", true, true);
    app.drive_headless_task(t2).unwrap();
    let said = app.command_line.history_plain_text();
    assert!(
        (app.tabs[app.active_tab].scene.session.document.header.linetype_scale - 2.5).abs() < 1e-9,
        "LTSCALE should be updated to 2.5: {said}"
    );
    assert!(
        !said.contains("SETVAR  variable name:") && !said.contains("new value (blank to read)"),
        "inline SETVAR must not print interactive two-step prompts: {said}"
    );
}

#[test]
fn the_words_after_an_inline_setvar_value_are_the_next_command() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let task = app.run_command_line("SETVAR LTSCALE 2.5 SETVAR USERS1 \"<> mm\" CIRCLE 0,0 5");
    app.drive_headless_task(task).unwrap();
    let document = &app.tabs[app.active_tab].scene.session.document;
    assert_eq!(document.header.linetype_scale, 2.5);
    assert_eq!(document.model_space_entities().count(), 1);
    let _ = app.run_command_line("SETVAR USERS1");
    let said = app.command_line.history_plain_text();
    assert!(said.contains("<> mm") && !said.contains("\"<> mm\""), "{said}");
}
