//! Prompt commands read the values in their arguments with the typed-entry
//! reader: unit names, mixed units and arithmetic, in the drawing's unit.

use crate::app::{Message, OpenCADStudio};

/// A new drawing in millimetres, with this thread's unit context read from it.
fn millimetre_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

/// -STYLE's arguments: the height a length, the width a factor, the
/// obliquing angle an angle.
#[test]
fn style_arguments_read_with_their_kinds() {
    let mut app = millimetre_drawing();
    let _ =
        app.dispatch_command(r#"-STYLE ["T1","txt.shx","1cm","=3/2","10d","N","N","N","N","N"]"#);
    let i = app.active_tab;
    let style = app.tabs[i]
        .scene
        .session
        .document
        .text_styles
        .get("T1")
        .expect("the style is made")
        .clone();
    assert_eq!(style.height, 10.0);
    assert_eq!(style.width_factor, 1.5);
    assert!((style.oblique_angle - 10f64.to_radians()).abs() < 1e-12);
}

/// -LAYER's transparency is a factor: arithmetic works.
#[test]
fn layer_transparency_reads_a_factor() {
    let mut app = millimetre_drawing();
    let _ = app.dispatch_command(r#"-LAYER ["TRANSPARENCY","=100/4","0"]"#);
    let i = app.active_tab;
    let layer = app.tabs[i]
        .scene
        .session
        .document
        .layers
        .get("0")
        .expect("layer 0")
        .clone();
    assert_eq!(
        layer.transparency,
        document::types::Transparency::from_percent(0.25)
    );
}

/// CHPROP refuses a value the property cannot hold and leaves the object as
/// it was; a name is stored as its table spells it.
#[test]
fn chprop_refuses_impossible_values() {
    let mut app = millimetre_drawing();
    let _ = app.automation_op(r#"{"op":"run","cmd":"-LAYER NEW Walls"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);
    let i = app.active_tab;
    let line = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, document::EntityType::Line(_)))
            .expect("the line")
            .common()
            .clone()
    };
    let before = line(&app);
    for bad in [
        "LAYER NOPE",
        "LINETYPE NOPE",
        "LTSCALE 0",
        "LTSCALE -2",
        "LWEIGHT 0.26",
        "LWEIGHT -1",
        "LWEIGHT thick",
        "LWEIGHT nan",
        "TRANSPARENCY 200",
        "TRANSPARENCY -5",
        "COLOR 300",
        "THICKNESS thick",
        "MATERIAL NOPE",
    ] {
        let errors = app.command_line.error_revision;
        let _ = app.dispatch_command(&format!("CHPROP {bad}"));
        assert_ne!(app.command_line.error_revision, errors, "{bad} is refused");
        assert_eq!(line(&app), before, "{bad} changes nothing");
    }
    let _ = app.dispatch_command("CHPROP LAYER \"walls\"");
    let _ = app.dispatch_command("CHPROP LINETYPE bylayer");
    let _ = app.dispatch_command("CHPROP TRANSPARENCY 20");
    let after = line(&app);
    assert_eq!(after.layer, "Walls");
    assert!(after.linetype.eq_ignore_ascii_case("ByLayer"));
    assert_eq!(
        after.transparency,
        document::types::Transparency::from_percent_points(20.0)
    );
}

/// Thickness goes to the objects that carry one and is counted for them alone;
/// a material is a source or the name of one in the drawing.
#[test]
fn chprop_sets_thickness_and_material() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"ELLIPSE 0,0 10,0 5"}"#);
    let oak = {
        let document = &mut app.tabs[i].scene.session.document;
        let mut material = document::objects::Material::new();
        let handle = document.allocate_handle();
        material.handle = handle;
        material.name = "Oak".into();
        document.objects.insert(handle, document::objects::ObjectType::Material(Box::new(material)));
        handle
    };
    let set = |app: &mut OpenCADStudio, typed: &str| {
        app.tabs[i].scene.session.deselect_all();
        let _ = app.run_command_line(&format!("CHPROP ALL \"\" {typed}"));
    };
    let both = |app: &OpenCADStudio| {
        let mut materials: Vec<_> = Vec::new();
        let mut thickness = None;
        for entity in app.tabs[i].scene.session.document.entities() {
            if matches!(entity, document::EntityType::Line(_) | document::EntityType::Ellipse(_)) {
                materials.push((entity.common().material_flags, entity.common().material_handle));
            }
            if let document::EntityType::Line(line) = entity {
                thickness = Some(line.thickness);
            }
        }
        (thickness, materials)
    };
    set(&mut app, "TH 2.5");
    assert_eq!(both(&app).0, Some(2.5));
    let said = app.command_line.history_plain_text();
    assert!(said.contains("CHPROP: 1 "), "the ellipse has no thickness: {said}");
    set(&mut app, "MATERIAL oak");
    assert_eq!(both(&app).1, vec![(3, Some(oak)); 2]);
    set(&mut app, "MAT byblock");
    assert_eq!(both(&app), (Some(2.5), vec![(1, None); 2]));
}

/// A shortened property name means the same on one line as at the prompt, and
/// `LT` is the linetype in both.
#[test]
fn chprop_reads_short_property_names() {
    for asked in [false, true] {
        let mut app = millimetre_drawing();
        let i = app.active_tab;
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        for (typed, value) in [("C", "1"), ("LTS", "3"), ("LW", "0.5"), ("T", "20"), ("LT", "ByBlock")] {
            if asked {
                app.tabs[i].scene.session.deselect_all();
                let _ = app.run_command_line(&format!("CHPROP ALL \"\" {typed} {value}"));
            } else {
                let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);
                let _ = app.dispatch_command(&format!("CHPROP {typed} {value}"));
            }
        }
        let line = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, document::EntityType::Line(_)))
            .expect("the line")
            .common()
            .clone();
        assert_eq!(line.color, document::types::Color::from_index(1), "{asked}");
        assert_eq!(line.linetype_scale, 3.0, "{asked}");
        assert_eq!(line.line_weight, document::types::LineWeight::Value(50), "{asked}");
        assert!(line.linetype.eq_ignore_ascii_case("ByBlock"), "{asked}");
        assert_eq!(
            line.transparency,
            document::types::Transparency::from_percent_points(20.0),
            "{asked}"
        );
    }
}

/// COLOR takes 1-255, ByLayer and ByBlock; any other number is refused, not
/// taken as white.
#[test]
fn color_refuses_a_number_out_of_range() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    let current = |app: &OpenCADStudio| {
        app.tabs[i].scene.session.document.header.current_entity_color
    };
    let _ = app.dispatch_command("COLOR 5");
    assert_eq!(current(&app), document::types::Color::Index(5));
    for bad in ["COLOR 300", "COLOR -3", "COLOR 1.5"] {
        let _ = app.dispatch_command(bad);
        assert_eq!(current(&app), document::types::Color::Index(5), "{bad}");
    }
}

/// A note typed after the points of MLEADER or MTEXT is the text: it used to
/// be dropped, leaving an empty leader and the editor open.
#[test]
fn a_note_typed_after_the_points_is_written() {
    let notes = |app: &OpenCADStudio| -> Vec<String> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::MultiLeader(leader) => {
                    Some(leader.context.text_string.clone())
                }
                document::EntityType::MText(text) => Some(text.value.clone()),
                _ => None,
            })
            .collect()
    };
    for (line, expected) in [
        ("MLEADER 0,0 20,20 note", "note"),
        ("MLEADER 0,0 20,20 two words", "two words"),
        ("MLEADER 0,0 20,20 \"two  words\" \"\"", "two  words"),
        ("MTEXT 0,0 20,10 hello world", "hello world"),
    ] {
        let mut app = millimetre_drawing();
        let _ = app.run_command_line(line);
        assert_eq!(notes(&app), [expected], "{line}");
        assert!(app.mtext_editor.is_none(), "{line}: the editor is closed");
        assert!(app.command_line.unconsumed.is_empty(), "{line}");
    }
    // In a script the note stands on the rows that follow, to a blank one or
    // the end of the script.
    for (rows, expected) in [
        (&["MLEADER 0,0 20,20", "first line", "0,0 is second", "", "CIRCLE 0,0 5"][..], "first line\\P0,0 is second"),
        (&["MLEADER", "0,0", "20,20", "a note"][..], "a note"),
        (&["MTEXT 0,0 20,10", "hello", "world"][..], "hello\\Pworld"),
        (&["MLEADER 0,0 20,20 a note", "CIRCLE 0,0 5"][..], "a note"),
    ] {
        let mut app = millimetre_drawing();
        app.scripts.script_queue.extend(rows.iter().map(|row| row.to_string()));
        let task = app.update(crate::app::Message::Script(crate::ui::messages::ScriptMsg::Pump));
        app.drive_headless_task(task).unwrap();
        assert_eq!(notes(&app), [expected], "{rows:?}");
        assert!(app.mtext_editor.is_none(), "{rows:?}: the editor is closed");
        let count = app.tabs[app.active_tab].scene.session.document.entities().count();
        assert_eq!(count, 1 + usize::from(rows.contains(&"CIRCLE 0,0 5")), "{rows:?}");
    }
    // Without a note the editor opens for it, as before.
    let mut app = millimetre_drawing();
    let _ = app.run_command_line("MLEADER 0,0 20,20");
    assert!(app.mtext_editor.is_some());
}

/// A stretched dimension line is where the next dimension of the chain goes:
/// STRETCH moved the line but left the copy of its point DIMCONTINUE and
/// DIMBASELINE start from.
#[test]
fn a_chain_goes_on_from_a_stretched_dimension_line() {
    for (chain, expected) in [("DIMCONTINUE", 15.0), ("DIMBASELINE", 15.0)] {
        let mut app = millimetre_drawing();
        let i = app.active_tab;
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,5");
        let _ = app.run_command_line("STRETCH C -5,3 15,8 \"\" 0,0 0,10");
        let _ = app.run_command_line(&format!("{chain} 20,0 \"\" \"\""));
        let lines: Vec<(f64, f64)> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => match &**dimension {
                    document::entities::Dimension::Linear(linear) => {
                        Some((linear.definition_point.y, linear.base.definition_point.y))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 2, "{chain}: {lines:?}");
        assert_eq!(lines[0], (15.0, 15.0), "{chain}: the stretched one");
        assert!(lines[1].0 >= expected, "{chain}: the next one: {lines:?}");
    }
}

/// CHPROP asks for the next property until Enter; all of them are one step,
/// and a value a property cannot hold leaves the others alone.
#[test]
fn chprop_takes_several_properties() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    let _ = app.automation_op(r#"{"op":"run","cmd":"-LAYER NEW Walls"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let line = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, document::EntityType::Line(_)))
            .expect("the line")
            .common()
            .clone()
    };
    let before = line(&app);
    app.tabs[i].scene.session.deselect_all();
    let _ = app.run_command_line("CHPROP ALL \"\" C 1 LA walls LTS nought LT ByBlock \"\"");
    assert!(app.tabs[i].active_cmd.is_none(), "Enter ends it");
    let after = line(&app);
    assert_eq!(after.color, document::types::Color::from_index(1));
    assert_eq!(after.layer, "Walls");
    assert_eq!(after.linetype_scale, before.linetype_scale);
    assert!(after.linetype.eq_ignore_ascii_case("ByBlock"));

    let _ = app.run_command_line("U");
    let undone = line(&app);
    assert_eq!((undone.color, &undone.layer, &undone.linetype), (before.color, &before.layer, &before.linetype));
}
