//! VISIBILITYSTATES typed at the command line on the BricsCAD drawing of five
//! lines in `tests/fixtures/bricscad` leaves what BricsCAD leaves, and each
//! step is one undo step.

use super::*;
use document::Handle;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;

fn opened(name: &str) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let path = format!(
        "{}/tests/fixtures/bricscad/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    app.automation_op(&serde_json::json!({"op": "open", "path": path}).to_string());
    app
}

fn feed(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// One run of the command: the lines by number are selected first, as an
/// operator picks them before or when the command asks.
fn visibility_states(
    app: &mut OpenCADStudio,
    parameter: &str,
    state: &str,
    action: &str,
    lines: &[usize],
) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    for (k, n) in lines.iter().enumerate() {
        let handle = Handle::from(crate::scene::bricscad_parameters::author_tests::LINES[n - 1]);
        app.tabs[i].scene.select_entity(handle, k == 0);
    }
    let _ = app.dispatch_command("VISIBILITYSTATES");
    feed(app, parameter);
    feed(app, state);
    feed(app, action);
    assert!(
        app.tabs[i].active_cmd.is_none(),
        "{parameter} {state} {action} left a step open"
    );
}

#[test]
fn typed_at_the_command_line_the_run_leaves_what_bricscad_leaves() {
    let mut app = opened("authoring-start.dwg");
    for (parameter, state, action, lines) in [
        ("P1", "S1", "A", &[1, 2][..]),
        ("P1", "S2", "I", &[1]),
        ("P1", "S3", "I", &[2]),
        ("P1", "S2", "V", &[1]),
        ("P1", "S1", "A", &[3]),
        ("P1", "S1", "R", &[3]),
        ("P2", "Sichtbar", "A", &[4]),
        ("P2", "Unsichtbar", "I", &[4]),
        ("P2", "Sichtbar", "A", &[2]),
        ("P1", "S4", "V", &[1]),
        ("P1", "S2", "S", &[]),
        ("P1", "S3", "S", &[]),
    ] {
        visibility_states(&mut app, parameter, state, action, lines);
    }
    let ours = crate::scene::bricscad_parameters::author_tests::describe(
        &app.tabs[app.active_tab].scene.session.document,
    );
    let theirs = crate::scene::bricscad_parameters::author_tests::describe(
        &opened("authoring-select.dwg").tabs[0].scene.session.document,
    );
    // The test runs in English; BricsCAD named them in German.
    let ours: Vec<String> = ours
        .into_iter()
        .map(|line| {
            line.replace("Suppress_", "Unterdrücken_")
                .replace(
                    "controlling visibility of entities in ",
                    "Steuerung der Sichtbarkeit von Objekten in ",
                )
                .replace("Entity_", "Objekt_")
        })
        .collect();
    assert_eq!(ours, theirs);
}

#[test]
fn each_run_is_one_undo_step_and_a_refusal_changes_nothing() {
    let mut app = opened("authoring-start.dwg");
    let i = app.active_tab;
    let start = app.tabs[i].scene.session.document.clone();
    visibility_states(&mut app, "P1", "S1", "A", &[1, 2]);
    assert_ne!(app.tabs[i].scene.session.document, start);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(
        crate::scene::bricscad_parameters::parameter_states(
            &app.tabs[i].scene.session.document,
            app.tabs[i].scene.session.document.header.model_space_block_handle
        )
        .is_empty(),
        "undo takes the parameter away"
    );
    let _ = app.update(Message::History(HistoryMsg::Redo));
    assert_eq!(
        crate::scene::bricscad_parameters::parameter_states(
            &app.tabs[i].scene.session.document,
            app.tabs[i].scene.session.document.header.model_space_block_handle
        ),
        [("P1".to_string(), vec!["S1".to_string()])],
        "redo brings it back"
    );
    let _ = app.update(Message::History(HistoryMsg::Undo));
    // A state to select that does not exist is refused, the drawing unchanged.
    let before = app.tabs[i].scene.session.document.clone();
    let undo = app.tabs[i].history.undo_stack.len();
    visibility_states(&mut app, "P9", "S1", "S", &[]);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
    assert!(app.tabs[i].scene.session.document == before);
}

#[test]
fn in_the_block_editor_the_command_changes_nothing() {
    let mut app = opened("visibility-states.dwg");
    let i = app.active_tab;
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", 0xEE));
    assert!(app.tabs[i].active_block_edit.is_some());
    let before = app.tabs[i].scene.session.document.clone();
    let _ = app.dispatch_command("VISIBILITYSTATES");
    assert!(app.tabs[i].active_cmd.is_none());
    assert!(app.tabs[i].scene.session.document == before);
}

#[test]
fn objects_picked_when_the_command_asks_are_the_ones_it_takes() {
    let mut app = opened("authoring-start.dwg");
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    let _ = app.dispatch_command("VISIBILITYSTATES");
    feed(&mut app, "P1");
    feed(&mut app, "S1");
    feed(&mut app, "A");
    let lines = crate::scene::bricscad_parameters::author_tests::LINES;
    for handle in [lines[0], lines[1]] {
        let command = app.tabs[i]
            .active_cmd
            .as_mut()
            .expect("the command asks for objects");
        let _ = command.on_entity_pick(Handle::from(handle), glam::DVec3::ZERO);
    }
    feed(&mut app, "");
    assert!(app.tabs[i].active_cmd.is_none());

    let path = format!(
        "{}/tests/fixtures/bricscad/authoring-start.dwg",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("read {path}"));
    let document = crate::io::load_bytes_finalized(std::path::Path::new("authoring-start.dwg"), bytes)
        .expect("open authoring-start.dwg");
    let mut scene = crate::scene::bricscad_parameters::author_tests::scene_for(document);
    let model = scene.session.document.header.model_space_block_handle;
    scene
        .edit_bricscad_visibility(
            model,
            "P1",
            "S1",
            crate::scene::bricscad_parameters::Action::Add,
            &[Handle::from(lines[0]), Handle::from(lines[1])],
        )
        .unwrap();
    assert_eq!(
        crate::scene::bricscad_parameters::author_tests::describe(&app.tabs[i].scene.session.document),
        crate::scene::bricscad_parameters::author_tests::describe(&scene.session.document)
    );
}

mod palette {
    use super::*;
    use crate::scene::bricscad_parameters::author_tests::LINES;
    use crate::ui::window::bricscad_visibility::VisMsg;

    fn send(app: &mut OpenCADStudio, message: VisMsg) {
        let _ = app.update(Message::BricscadVisibility(message));
    }

    fn states(app: &OpenCADStudio) -> Vec<(String, Vec<String>, usize)> {
        let i = app.active_tab;
        let model = app
            .bricscad_visibility_model(&app.tabs[i])
            .expect("model space");
        model
            .parameters
            .as_ref()
            .expect("the parameters can be edited")
            .iter()
            .map(|p| (p.name.clone(), p.states.clone(), p.current))
            .collect()
    }

    fn shown_in(app: &OpenCADStudio, parameter: &str, state: &str) -> Vec<u64> {
        let i = app.active_tab;
        let model = app.bricscad_visibility_model(&app.tabs[i]).unwrap();
        let p = model
            .parameters
            .as_ref()
            .unwrap()
            .iter()
            .find(|p| p.name == parameter)
            .unwrap()
            .clone();
        let s = p.states.iter().position(|x| x == state).unwrap();
        p.objects
            .iter()
            .filter(|(_, pattern)| pattern[s])
            .map(|(h, _)| h.value())
            .collect()
    }

    #[test]
    fn the_palette_switches_moves_adds_and_each_step_undoes() {
        let mut app = opened("authoring-select.dwg");
        let i = app.active_tab;
        let _ = app.dispatch_command("VISIBILITYSTATESPANELOPEN");
        assert!(app.palettes.bricscad_visibility.show);
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            states(&app)[0],
            ("P1".into(), s(&["S1", "S2", "S3", "S4"]), 2)
        );

        // A click on a state shows it.
        send(&mut app, VisMsg::Select("P1".into(), "S1".into()));
        assert_eq!(states(&app)[0].2, 0);

        // Up and down: the order Properties lists them in.
        send(&mut app, VisMsg::Move("P1".into(), "S4".into(), true));
        assert_eq!(
            states(&app)[0],
            ("P1".into(), s(&["S1", "S2", "S4", "S3"]), 0)
        );
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(states(&app)[0].1, s(&["S1", "S2", "S3", "S4"]));

        // A new state opens its page; a tick shows an object in it.
        send(&mut app, VisMsg::NewState("P1".into()));
        send(&mut app, VisMsg::NewStateName("Leer".into()));
        send(&mut app, VisMsg::NewStateCommit);
        assert_eq!(
            app.palettes.bricscad_visibility.page,
            Some(("P1".into(), "Leer".into()))
        );
        assert_eq!(shown_in(&app, "P1", "Leer"), Vec::<u64>::new());
        send(&mut app, VisMsg::Show(Handle::from(LINES[0]), true));
        assert_eq!(shown_in(&app, "P1", "Leer"), vec![LINES[0]]);

        // Add objects: picked in the drawing, they show in this state only.
        send(&mut app, VisMsg::AddObjects);
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "the palette asks for objects"
        );
        let _ = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_entity_pick(Handle::from(LINES[4]), glam::DVec3::ZERO);
        feed(&mut app, "");
        assert!(app.tabs[i].active_cmd.is_none());
        assert_eq!(shown_in(&app, "P1", "Leer"), vec![LINES[0], LINES[4]]);
        assert_eq!(shown_in(&app, "P1", "S1"), vec![LINES[0], LINES[1]]);

        // Removed from the parameter: no state rules it any more.
        send(&mut app, VisMsg::Remove(Handle::from(LINES[4])));
        assert_eq!(shown_in(&app, "P1", "Leer"), vec![LINES[0]]);
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(shown_in(&app, "P1", "Leer"), vec![LINES[0], LINES[4]]);
    }

    #[test]
    fn a_new_parameter_starts_with_the_objects_picked() {
        let mut app = opened("authoring-start.dwg");
        let i = app.active_tab;
        let _ = app.dispatch_command("VISIBILITYSTATESPANELOPEN");
        assert_eq!(states(&app), vec![]);
        send(&mut app, VisMsg::NewParameter);
        send(&mut app, VisMsg::NewParameterName("LAMPE".into()));
        send(&mut app, VisMsg::NewParameterState("An".into()));
        send(&mut app, VisMsg::NewParameterPick);
        for handle in [LINES[1], LINES[2]] {
            let _ = app.tabs[i]
                .active_cmd
                .as_mut()
                .expect("the palette asks for objects")
                .on_entity_pick(Handle::from(handle), glam::DVec3::ZERO);
        }
        feed(&mut app, "");
        assert_eq!(states(&app), vec![("LAMPE".into(), vec!["An".into()], 0)]);
        assert_eq!(shown_in(&app, "LAMPE", "An"), vec![LINES[1], LINES[2]]);
        assert_eq!(
            app.palettes.bricscad_visibility.page,
            Some(("LAMPE".into(), "An".into()))
        );
    }

    #[test]
    fn the_palette_renames_clones_deletes_and_fades() {
        let mut app = opened("authoring-select.dwg");
        let i = app.active_tab;
        let _ = app.dispatch_command("VISIBILITYSTATESPANELOPEN");
        let names = |app: &OpenCADStudio| -> Vec<String> {
            states(app).into_iter().map(|(name, ..)| name).collect()
        };
        send(&mut app, VisMsg::Name("P2".into(), None, true));
        send(&mut app, VisMsg::NameCommit);
        assert_eq!(names(&app), ["P1", "P2", "P2_2"]);
        // A refused name stays in the field.
        send(&mut app, VisMsg::Name("P2_2".into(), None, false));
        send(&mut app, VisMsg::NameTyped("P1".into()));
        send(&mut app, VisMsg::NameCommit);
        assert!(app.palettes.bricscad_visibility.naming.is_some());
        send(&mut app, VisMsg::NameTyped("Tuer".into()));
        send(&mut app, VisMsg::NameCommit);
        assert!(app.palettes.bricscad_visibility.naming.is_none());
        assert_eq!(names(&app), ["P1", "P2", "Tuer"]);

        send(&mut app, VisMsg::Name("P1".into(), Some("S1".into()), false));
        send(&mut app, VisMsg::NameTyped("Wand".into()));
        send(&mut app, VisMsg::NameCommit);
        assert_eq!(states(&app)[0].1, ["Wand", "S2", "S3", "S4"]);

        // L2 is hidden in S3: faded while the switch is on.
        let hidden = Handle::from(LINES[1]);
        assert!(!app.tabs[i].scene.session.is_revealed(hidden));
        send(&mut app, VisMsg::ShowHidden(true));
        assert!(app.tabs[i].scene.reveal_only(hidden));
        send(&mut app, VisMsg::Select("P1".into(), "Wand".into()));
        assert!(!app.tabs[i].scene.session.is_revealed(hidden));
        send(&mut app, VisMsg::Select("P1".into(), "S3".into()));
        let _ = app.dispatch_command("VISIBILITYSTATESPANELCLOSE");
        assert!(!app.tabs[i].scene.session.is_revealed(hidden));

        send(&mut app, VisMsg::Delete("Tuer".into(), None));
        assert_eq!(names(&app), ["P1", "P2"]);
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(names(&app), ["P1", "P2", "Tuer"]);
    }

    /// The states each reference shows, by its handle.
    fn shown(document: &document::Document, reference: Handle) -> Vec<(String, String)> {
        crate::scene::bricscad_parameters::reference_parameters(document, reference)
            .into_iter()
            .map(|p| (p.name, p.states[p.current.unwrap()].clone()))
            .collect()
    }

    /// Pasted into another drawing, each reference shows the states it had and
    /// goes on taking others; a second paste makes no second block.
    #[test]
    fn references_pasted_into_another_drawing_keep_their_parameters() {
        let (mut app, references) = cabinets();
        let from = app.active_tab;
        let states: Vec<_> = references
            .iter()
            .map(|r| shown(&app.tabs[from].scene.session.document, *r))
            .collect();
        // The copied references show copies only: the block itself comes along.
        assert_eq!(app.copy_entities_to_clipboard(from, &references, glam::DVec3::ZERO), 3);
        app.tabs.push(crate::app::tab_document::DocumentTab::new_drawing(99));
        let to = app.tabs.len() - 1;
        app.active_tab = to;
        app.push_undo_snapshot(to, "PASTECLIP");
        let pasted = app.finalize_paste(to, None);
        let document = &app.tabs[to].scene.session.document;
        assert_eq!(pasted.iter().map(|r| shown(document, *r)).collect::<Vec<_>>(), states);
        let blocks = document.block_records.len();
        let done = app.tabs[to].scene.set_bricscad_visibility(pasted[0], "P1", "S2");
        assert_eq!(done, Ok(true));
        let document = &app.tabs[to].scene.session.document;
        assert_eq!(shown(document, pasted[0])[0], ("P1".to_string(), "S2".to_string()));
        assert_eq!(shown(document, pasted[1]), states[1]);
        let records = document.block_records.len();
        assert!(records <= blocks + 1);
        let again = app.finalize_paste(to, None);
        let document = &app.tabs[to].scene.session.document;
        assert_eq!(shown(document, again[1]), states[1]);
        assert!(document.block_records.contains("CABINET"));

        let scene = &mut app.tabs[to].scene;
        scene.sync_native_parametric_graph();
        let version = scene.session.document.version;
        let saved = crate::io::save_to_bytes(&scene.session.document, "dwg", version).unwrap();
        let reopened =
            crate::io::load_bytes_finalized(std::path::Path::new("saved.dwg"), saved).unwrap();
        assert_eq!(shown(&reopened, pasted[1]), states[1]);
    }

    /// A drawing with three references to a block of three parameters, the last
    /// one a copy of the second, each in states of its own.
    fn cabinets() -> (OpenCADStudio, [Handle; 3]) {
        let mut file = opened("authoring-select.dwg");
        send(&mut file, VisMsg::Name("P2".into(), None, true));
        send(&mut file, VisMsg::NameTyped("P3".into()));
        send(&mut file, VisMsg::NameCommit);
        let file = file.tabs[file.active_tab].scene.session.document.clone();

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        assert_eq!(app.import_document_block(file, "CABINET".into(), false).unwrap(), "CABINET");
        let place = |app: &mut OpenCADStudio, x: f64| {
            let at = document::types::Vector3::new(x, 0.0, 0.0);
            let insert = document::entities::Insert::new("CABINET".to_string(), at);
            app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert)))
        };
        let (first, second) = (place(&mut app, 0.0), place(&mut app, 100.0));
        let set = |app: &mut OpenCADStudio, insert, parameter: &str, state: &str| {
            let done = app.tabs[i].scene.set_bricscad_visibility(insert, parameter, state);
            assert_eq!(done, Ok(true), "{parameter} {state}");
        };
        set(&mut app, first, "P1", "S1");
        set(&mut app, second, "P2", "Unsichtbar");
        set(&mut app, first, "P3", "Unsichtbar");
        let copy = app.tabs[i].scene.copy_entities(
            &[second],
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(0.0, 50.0, 0.0)),
        )[0];
        set(&mut app, copy, "P1", "S2");
        (app, [first, second, copy])
    }

    /// #6318: the drawing inserted as a block keeps its parameters, every
    /// reference its own states, also copied, saved and opened again.
    #[test]
    fn an_inserted_block_keeps_its_parameters_and_each_reference_its_states() {
        let (mut app, [first, second, copy]) = cabinets();
        let i = app.active_tab;
        let pairs = |list: [&str; 3]| -> Vec<(String, String)> {
            ["P1", "P2", "P3"].iter().zip(list).map(|(p, s)| (p.to_string(), s.to_string())).collect()
        };
        let expected = [
            (first, pairs(["S1", "Sichtbar", "Unsichtbar"])),
            (second, pairs(["S3", "Unsichtbar", "Sichtbar"])),
            (copy, pairs(["S2", "Unsichtbar", "Sichtbar"])),
        ];
        let scene = &mut app.tabs[i].scene;
        scene.sync_native_parametric_graph();
        let version = scene.session.document.version;
        let saved = crate::io::save_to_bytes(&scene.session.document, "dwg", version).unwrap();
        let again =
            crate::io::load_bytes_finalized(std::path::Path::new("saved.dwg"), saved).unwrap();
        for document in [&app.tabs[i].scene.session.document, &again] {
            for (reference, states) in &expected {
                assert_eq!(&shown(document, *reference), states);
            }
        }
    }

    #[test]
    fn outside_model_space_the_palette_shows_nothing_to_edit() {
        let mut app = opened("visibility-states.dwg");
        let i = app.active_tab;
        assert!(app.bricscad_visibility_model(&app.tabs[i]).is_some());
        let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", 0xEE));
        assert!(app.bricscad_visibility_model(&app.tabs[i]).is_none());
    }
}
