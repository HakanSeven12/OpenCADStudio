//! The block authoring palettes through the real view.

use super::*;
use crate::ui::messages::BlockEditMsg;
use crate::ui::messages::ViewportMsg;

#[test]
fn point_parameter_placement_starts_from_the_actual_palette_row() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let point = authoring_control(&app, "authoring-tool-point");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().unwrap().name(),
            "BPARAMETER"
        );
        let _ = app.update(Message::CommandInput("0.25,0.25".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(app.tabs[i].scene.session.document, before);
        let _ = app.update(Message::CommandInput("0.65,0.15".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(
            app.tabs[i].scene.previews.preview_wires.is_empty(),
            "placement clears its rubber-band preview"
        );
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        assert_eq!(
            crate::scene::block_point_parameter::parameters(
                &app.tabs[i].scene.session.document,
                definition
            )
            .len(),
            1
        );
        assert!(
            app.visibility_placement_error().is_none(),
            "Visibility can join the Point graph"
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
        authoring_capture(&app, "point-parameter-placed");
        let point = authoring_control(&app, "authoring-tool-point");
        authoring_click(&mut app, point);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
    });
}

#[test]
fn distance_parameter_batch_starts_from_actual_palette_rows() {
    with_stack(|| {
        for (id, name) in [
            ("authoring-tool-linear", "linear"),
            ("authoring-tool-polar", "polar"),
            ("authoring-tool-xy", "xy"),
        ] {
            let mut app = authoring_app();
            let _ = app.dispatch_command("BAUTHORPALETTE");
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            let i = app.active_tab;
            let before = app.tabs[i].scene.session.document.clone();
            for text in ["0.25,-0.15", "0.65,0.15"] {
                let _ = app.update(Message::CommandInput(text.into()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
                assert_eq!(app.tabs[i].scene.session.document, before);
            }
            // XY asks for its grip count and labels itself; Polar takes the
            // label point; Linear takes the label point and then its grip count.
            let last = if name == "xy" { "1" } else { "0.3,0.2" };
            let _ = app.update(Message::CommandInput(last.into()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            if name == "linear" {
                let _ = app.update(Message::CommandInput(String::new()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            }
            let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
            let found = crate::scene::block_distance_parameter::parameters(
                &app.tabs[i].scene.session.document,
                definition,
            );
            assert_eq!(found.len(), 1);
            assert!(found[0].kind.name().eq_ignore_ascii_case(name));
            assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
            assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
            let _ = app.run_command_line("ZOOM E");
            authoring_capture(&app, &format!("{name}-parameter-placed"));
        }
    });
}

#[test]
fn orientation_parameter_batch_starts_from_actual_palette_rows() {
    with_stack(|| {
        for (id, name, inputs) in [
            (
                "authoring-tool-rotation",
                "rotation",
                vec!["0.35,-0.12", "0.65,-0.12", "0.35,0.2", "0.3,0.35", ""],
            ),
            (
                "authoring-tool-alignment",
                "alignment",
                vec!["0.25,-0.1", "0.6,0.15"],
            ),
            (
                "authoring-tool-flip",
                "flip",
                vec!["0.35,-0.15", "0.35,0.15", "0.6,0.15"],
            ),
        ] {
            let mut app = authoring_app();
            let _ = app.dispatch_command("BAUTHORPALETTE");
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            let i = app.active_tab;
            let before = app.tabs[i].scene.session.document.clone();
            for text in &inputs[..inputs.len() - 1] {
                let _ = app.update(Message::CommandInput((*text).into()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
                assert_eq!(app.tabs[i].scene.session.document, before);
            }
            let _ = app.update(Message::CommandInput(inputs.last().unwrap().to_string()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
            let found = crate::scene::block_orientation_parameter::parameters(
                &app.tabs[i].scene.session.document,
                definition,
            );
            assert_eq!(found.len(), 1);
            assert!(found[0].kind.name().eq_ignore_ascii_case(name));
            assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
            assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
            let _ = app.run_command_line("ZOOM E");
            authoring_capture(&app, &format!("{name}-parameter-placed"));
        }
    });
}

pub(in crate::app) fn authoring_app() -> OpenCADStudio {
    use document::{
        entities::{Insert, Line},
        types::Vector3,
        EntityType,
    };
    let mut app = dock_app();
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "AUTHOR",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session
        .document
        .add_entity(EntityType::Insert(Box::new(Insert::new("AUTHOR", Vector3::ZERO))))
        .unwrap();
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    app
}

#[test]
fn block_actions_palette_controls_require_compatible_parameters_and_start_commands() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        for id in ["authoring-tool-move-action", "authoring-tool-scale-action"] {
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            assert!(app.tabs[app.active_tab].active_cmd.is_none());
        }
        let _ = app.run_command_line("BPARAMETER POINT 0.5,0.5 0.7,0.7");
        let point = authoring_control(&app, "authoring-tool-scale-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let point = authoring_control(&app, "authoring-tool-move-action");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "BACTION"
        );
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0.5,0.3 1");
        let point = authoring_control(&app, "authoring-tool-scale-action");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "BACTION"
        );
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        authoring_capture(&app, "move-scale-actions-enabled");
        let i = app.active_tab;
        let targets = app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("AUTHOR")
            .unwrap()
            .entity_handles
            .clone();
        let point = authoring_control(&app, "authoring-tool-scale-action");
        authoring_click(&mut app, point);
        let _ = app.feed_command(crate::command::StepInput::Point(glam::DVec3::X));
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .unwrap()
                .selection_gathering()
                .is_some_and(|cap| cap.is_selection_gathering()),
            "picking the parameter endpoint starts object selection"
        );
        let _ = app.feed_command(crate::command::StepInput::SelectionComplete(targets));
        let _ = app.feed_command(crate::command::StepInput::Enter);
        let _ = app.update(Message::CommandInput("0.8,0.5".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(app.tabs[i].active_cmd.is_none());
        let _ = app.run_command_line("ZOOM E");
        authoring_capture(&app, "scale-action-placed");
        let _ = app.dispatch_command("BTESTBLOCK");
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600., 900.);
        app.tabs[i]
            .scene
            .view_state
            .camera
            .borrow_mut()
            .fit_to_bounds_f64(
                glam::DVec3::new(-0.2, -0.4, 0.),
                glam::DVec3::new(1.2, 0.6, 0.),
                1600. / 900.,
            );
        let insert = app.tabs[i].block_test.as_ref().unwrap().insert;
        app.tabs[i].scene.select_entity(insert, true);
        app.refresh_properties();
        assert!(app.tabs[i]
            .selected_grips
            .iter()
            .any(|g| crate::app::block_actions::is_test_grip(g.id)));
        authoring_capture(&app, "scale-action-test-grip");
        // Drawing a software snapshot updates the canvas size. Use the same
        // current tile as the viewport input path, including when captures run.
        let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
        let tile = app.tabs[i].scene.active_model_tile_bounds(vw, vh);
        let bounds = iced::Rectangle {
            x: 0.,
            y: 0.,
            width: tile.width,
            height: tile.height,
        };
        let grip = app.tabs[i]
            .selected_grips
            .iter()
            .find(|g| crate::app::block_actions::is_test_grip(g.id))
            .unwrap();
        let screen = app.tabs[i]
            .scene
            .view_state
            .camera
            .borrow()
            .project(grip.world, bounds)
            .unwrap();
        app.cursor_pos = iced::Point::new(screen.x + tile.x, screen.y + tile.y);
        app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(app.cursor_pos);
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "a running command consumes the test grip"
        );
        let hit = crate::scene::pick::grip::find_hit_grip(
            iced::Point::new(screen.x, screen.y),
            &app.tabs[i].selected_grips,
            &app.tabs[i].scene.view_state.camera.borrow(),
            bounds,
        );
        assert!(
            hit.is_some_and(|(_, id, _, _)| crate::app::block_actions::is_test_grip(id)),
            "test grip hit failed: {hit:?}; bounds={bounds:?}, cursor={:?}",
            app.cursor_pos
        );
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(app.cursor_pos)));
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().map(|c|c.name()),
            Some("BTESTBLOCK"),
            "viewport click routes the parameter grip to the test command: modal={:?}, active grip={:?}, selected={:?}, navigation={:?}, ucs={}",app.active_modal,app.tabs[i].active_grip,app.tabs[i].selected_handle,(app.tabs[i].orbit_mode,app.tabs[i].pan_mode,app.tabs[i].zoom_dynamic_mode),app.ucs_icon_ui.ucs_icon_selected
        );
        let _ = app.update(Message::CommandInput("2,0".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        let line = app.tabs[i]
            .scene
            .session
            .document
            .entities_in_block("AUTHOR")
            .find_map(|e| {
                if let document::EntityType::Line(l) = e {
                    Some(l)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(line.end, document::types::Vector3::new(2., 0., 0.));
    });
}

#[test]
fn block_actions_set_ribbon_flyout_starts_action_selection_and_uses_preselected_marker() {
    with_stack(|| {
        use crate::scene::block_actions::{self as actions, Kind};
        let mut app = authoring_app();
        let _ = app.dispatch_command("BACTIONBARMODE 0");
        let i = app.active_tab;
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
        let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let p = actions::parameters(&app.tabs[i].scene.session.document, def, Kind::Move)[0].handle;
        let targets = app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("AUTHOR")
            .unwrap()
            .entity_handles
            .clone();
        let a = actions::create(
            &mut app.tabs[i].scene.session.document,
            def,
            Kind::Move,
            p,
            &targets,
            glam::DVec3::new(3., 4., 0.),
        )
        .unwrap();
        app.tabs[i].selected_authoring = Some(a);
        app.ribbon
            .set_collapse_mode(crate::ui::ribbon::CollapseMode::Collapsed);
        // The top-level Manage tab has the same label as this panel opener.
        // Open the existing panel, then click the new command in its real flyout.
        let _ = app.update(Message::Panels(PanelsMsg::ToggleRibbonPanel(
            "Manage".into(),
        )));
        assert_eq!(app.ribbon.collapsed_open.as_deref(), Some("Manage"));
        // The command is among the panel's extra tools.
        let _ = app.update(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            "uslide:ribbon/rpBlockEditorManage".into(),
        )));
        let messages = {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            simulator
                .click("Action Selection")
                .expect("action selection in Manage flyout");
            simulator.into_messages().collect::<Vec<_>>()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().unwrap().name(),
            "BACTIONSET"
        );
        assert!(app.tabs[i]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("New/Add/Remove"));
        let _ = app.feed_command(crate::command::StepInput::Enter);
        assert!(app.tabs[i]
            .active_cmd
            .as_ref()
            .unwrap()
            .selection_gathering()
            .is_some_and(|cap| cap.is_selection_gathering()));
        let before = app.tabs[i].scene.session.document.clone();
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert_eq!(app.tabs[i].scene.session.document, before);
    });
}

#[test]
fn block_actions_stretch_palette_requires_distance_parameter() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = crate::ui::window::authoring_palettes::Tab::Actions;
        let point = authoring_control(&app, "authoring-tool-stretch-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
        let point = authoring_control(&app, "authoring-tool-stretch-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Stretch"));
    });
}

#[test]
fn block_actions_array_palette_requires_distance_parameter() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = crate::ui::window::authoring_palettes::Tab::Actions;
        let point = authoring_control(&app, "authoring-tool-array-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.run_command_line("BPARAMETER POINT 0.5,0.5 0.7,0.7");
        let point = authoring_control(&app, "authoring-tool-array-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
        let point = authoring_control(&app, "authoring-tool-array-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Array"));
    });
}

/// The Actions tab's Lookup row asks which lookup parameter to edit and opens
/// that parameter's table only once the choice is made.
#[test]
fn block_actions_lookup_palette_asks_for_the_parameter_before_the_table() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = Tab::Actions;
        let _ = app.run_command_line("BPARAMETER LOOKUP 0,0");
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let placed = |app: &OpenCADStudio| {
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                .into_iter()
                .map(|(handle, _)| handle)
                .collect::<Vec<_>>()
        };
        let first = placed(&app)[0];
        let _ = app.run_command_line("BPARAMETER LOOKUP 4,0");
        let all = placed(&app);
        assert_eq!(all.len(), 2, "the fixture places two lookup parameters");
        let second = *all.iter().find(|handle| **handle != first).unwrap();
        let name =
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                .into_iter()
                .find(|(handle, _)| *handle == second)
                .map(|(_, parameter)| parameter.lookup_name.clone())
                .expect("the second lookup parameter");
        let _ = app.dispatch_command("BACTIONBARMODE 1");
        let point = authoring_control(&app, "authoring-tool-lookup-table");
        authoring_click(&mut app, point);
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "with action bars on the row defers to the bar"
        );
        let _ = app.dispatch_command("BACTIONBARMODE 0");
        let point = authoring_control(&app, "authoring-tool-lookup-table");
        authoring_click(&mut app, point);
        assert!(
            app.command_line.last_error.is_none(),
            "the row is not refused: {:?}",
            app.command_line.last_error
        );
        assert!(
            app.block_dialogs.block_lookup.is_none(),
            "the row asks for the parameter first"
        );
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the row waits for a parameter");
        assert!(
            command.prompt().contains("Select a parameter"),
            "{}",
            command.prompt()
        );
        let _ = app.update(Message::CommandInput(name));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        let state = app
            .block_dialogs
            .block_lookup
            .as_ref()
            .expect("the chosen parameter's table opens");
        assert_eq!(state.drafts.len(), 2, "both tables are listed");
        assert_eq!(
            state.drafts[state.selected].parameter, second,
            "the table of the parameter that was named"
        );
    });
}

#[test]
fn block_actions_rotate_flip_palette_requires_matching_parameters() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        for id in ["authoring-tool-rotate-action", "authoring-tool-flip-action"] {
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            assert!(app.tabs[app.active_tab].active_cmd.is_none());
        }
        let _ = app.run_command_line("BPARAMETER ROTATION 0,0 2 0 5,5");
        let point = authoring_control(&app, "authoring-tool-flip-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let point = authoring_control(&app, "authoring-tool-rotate-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Rotate"));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let _ = app.run_command_line("BPARAMETER FLIP 0,0 2,0 -1,1");
        let point = authoring_control(&app, "authoring-tool-flip-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Flip"));
    });
}

#[test]
fn block_properties_table_offers_to_discard_and_close_on_an_unusable_cell() {
    with_stack(|| {
        use crate::ui::window::block_properties_table::Action as A;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        assert!(
            app.block_dialogs.block_properties_table.is_some(),
            "the dialog is open before the refusal"
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Property(0),
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddProperty,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddRow,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Cell(0, 0, "wide".into()),
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        let state = app
            .block_dialogs
            .block_properties_table
            .as_ref()
            .expect("an unusable cell is refused");
        assert_eq!(
            state.error.as_deref(),
            Some("Each cell must be a finite number."),
            "the refusal says why"
        );
        assert!(state.confirm_close, "and offers a way out");
        assert!(
            try_find_in_view(&app, "Discard & close").is_some(),
            "the offer is on screen, not only in the state"
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::KeepEditing,
        )));
        let state = app
            .block_dialogs
            .block_properties_table
            .as_ref()
            .expect("keeping editing leaves the work in place");
        assert!(!state.confirm_close, "the offer is gone");
        assert!(
            state.error.is_some(),
            "the diagnosis stays where it was read"
        );
        assert_eq!(state.rows[0][0], "wide");
        assert!(
            try_find_in_view(&app, "Discard & close").is_none(),
            "and the screen agrees"
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(
            app.block_dialogs
                .block_properties_table
                .as_ref()
                .expect("the refusal offers the way out again")
                .confirm_close
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::DiscardClose,
        )));
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert!(app.active_modal.is_none(), "the dialog actually leaves");
        assert!(
            app.tabs[i].scene.session.document == before,
            "nothing was applied"
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), history);
    });
}

#[test]
fn lookup_basepoint_palette_and_table_dialog_real_controls() {
    with_stack(|| {
        use crate::ui::window::{authoring_palettes::Tab, block_lookup::Action as A};
        let mut app = authoring_app();
        // The palette's lookup-table tool is for palette mode; with action
        // bars on it points to the Lookup parameter's bar instead.
        let _ = app.dispatch_command("BACTIONBARMODE 0");
        let _ = app.dispatch_command("BAUTHORPALETTE");
        for (id, point_text) in [
            ("authoring-tool-basepoint", "0.2,0.1"),
            ("authoring-tool-lookup", "0.5,0.2"),
        ] {
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            assert_eq!(
                app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
                "BPARAMETER"
            );
            let _ = app.update(Message::CommandInput(point_text.into()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            if id == "authoring-tool-lookup" {
                let _ = app.update(Message::CommandInput(String::new()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            }
        }
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        authoring_capture(&app, "lookup-basepoint-placed");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        let point = authoring_control(&app, "authoring-tool-lookup-table");
        authoring_click(&mut app, point);
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let name =
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                .into_iter()
                .next()
                .map(|(_, parameter)| parameter.lookup_name.clone())
                .expect("the placed lookup parameter");
        let _ = app.update(Message::CommandInput(name));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::BlockLookup));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Lookup(A::Property(
            0,
        ))));
        let point = find_in_view(&app, "Add Property");
        authoring_click(&mut app, point);
        let point = find_in_view(&app, "Add Row");
        authoring_click(&mut app, point);
        assert_eq!(
            app.block_dialogs.block_lookup.as_ref().unwrap().drafts[0]
                .edited
                .row_count,
            1
        );
        find_in_view(&app, "<Unmatched>");
        find_in_view(&app, "Custom");
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Lookup(A::Cell(
            0,
            0,
            "20".into(),
        ))));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Lookup(A::Cell(
            0,
            1,
            "Small".into(),
        ))));
        let point = find_in_view(&app, "Audit");
        authoring_click(&mut app, point);
        assert!(
            app.block_dialogs
                .block_lookup
                .as_ref()
                .unwrap()
                .notice
                .is_some(),
            "audit should pass with a notice: {:?}",
            app.block_dialogs.block_lookup.as_ref().unwrap().error
        );
        authoring_capture(&app, "lookup-property-table");
        let point = find_in_view(&app, "OK");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_lookup.is_none());
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let parameter =
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                [0]
            .0;
        assert!(crate::scene::block_lookup::table(
            &app.tabs[i].scene.session.document,
            definition,
            parameter
        )
        .unwrap()
        .is_some());
    });
}

#[test]
fn block_properties_table_palette_dialog_authors_rows() {
    with_stack(|| {
        use crate::ui::window::{authoring_palettes::Tab, block_properties_table::Action as A};
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        let point = authoring_control(&app, "authoring-tool-properties-table");
        authoring_click(&mut app, point);
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::BlockPropertiesTable)
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Property(0),
        )));
        let point = find_in_view(&app, "Add Property");
        authoring_click(&mut app, point);
        let point = find_in_view(&app, "Add Row");
        authoring_click(&mut app, point);
        assert_eq!(
            app.block_dialogs
                .block_properties_table
                .as_ref()
                .unwrap()
                .rows
                .len(),
            1
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Cell(0, 0, "2.5".into()),
        )));
        let point = find_in_view(&app, "OK");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert!(app.active_modal.is_none());
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let view = crate::scene::block_properties_table::table(
            &app.tabs[i].scene.session.document,
            definition,
        )
        .unwrap()
        .expect("the table was written");
        assert_eq!(view.columns.len(), 1);
        assert_eq!(view.rows, vec![vec![2.5]]);
    });
}

#[test]
fn block_properties_table_apply_writes_undo_once_and_stale_edits_stay_open() {
    with_stack(|| {
        use crate::ui::window::block_properties_table::Action as A;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        let i = app.active_tab;
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::BlockPropertiesTable)
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Property(0),
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddProperty,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddRow,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert_eq!(app.tabs[i].history.undo_stack.len(), history + 1);
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        assert!(app.block_dialogs.block_properties_table.is_some());
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert_eq!(app.tabs[i].history.undo_stack.len(), history + 1);
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        app.tabs[i].scene.bump_geometry();
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddRow,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(app.block_dialogs.block_properties_table.is_some());
        assert!(app
            .block_dialogs
            .block_properties_table
            .as_ref()
            .unwrap()
            .error
            .is_some());
        let _ = app.update(Message::CloseModal);
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert!(app.active_modal.is_none());
    });
}

#[test]
fn authoring_palettes_ribbon_toggle_and_dock_close_leave_document_and_history_unchanged() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = authoring_app();
    let i = app.active_tab;
    let before = app.tabs[i].scene.session.document.clone();
    let history = app.tabs[i].history.undo_stack.len();
    let click = || {
        Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "BAUTHORPALETTE".into(),
            event: crate::modules::ModuleEvent::Command("BAUTHORPALETTE".into()),
        })
    };
    let _ = app.update(click());
    assert!(app.dock_panel_visible(PanelId::AuthoringPalettes));
    assert!(app.ribbon.show_authoring_palettes);
    assert!(app.dock_ui.dock.is_placed(PanelId::AuthoringPalettes));
    let _ = app.update(click());
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    assert!(!app.ribbon.show_authoring_palettes);
    let _ = app.dispatch_command("BAUTHORPALETTE");
    // The command line changes state without a frame; the light follows on the
    // frame that renders it.
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(app.ribbon.show_authoring_palettes);
    let _ = app.on_dock(DockMsg::Close(PanelId::AuthoringPalettes));
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(!app.panels_shown.show_authoring_palettes);
    assert!(!app.ribbon.show_authoring_palettes);
    assert_eq!(app.tabs[i].scene.session.document, before);
    assert_eq!(app.tabs[i].history.undo_stack.len(), history);
    assert!(!app.block_edit_dirty(i));
}

#[test]
fn the_authoring_palettes_light_goes_out_with_the_session() {
    use crate::ui::dock::PanelId;
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(app.ribbon.show_authoring_palettes, "the pane is open");
    let _ = app.dispatch_command("BEDIT_DISCARD");
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(
        !app.dock_panel_visible(PanelId::AuthoringPalettes),
        "the discarded session has no palette to show"
    );
    assert!(
        app.panels_shown.show_authoring_palettes,
        "the user never closed the pane, so it is still wanted"
    );
    assert!(
        !app.ribbon.show_authoring_palettes,
        "but with no session the pane prints nothing, so its tool is dark"
    );
}

#[test]
fn authoring_palettes_follow_editor_context_and_keep_the_docked_placement() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.on_dock(DockMsg::DockTo(PanelId::AuthoringPalettes, DockSide::Left));
    let placement = app.dock_ui.dock.location(PanelId::AuthoringPalettes);
    let _ = app.dispatch_command("BTESTBLOCK");
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BCLOSETESTBLOCK");
    assert!(app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BTESTBLOCK");
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(!app.panels_shown.show_authoring_palettes);
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BCLOSETESTBLOCK");
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(app.dock_panel_visible(PanelId::AuthoringPalettes));
    assert_eq!(
        app.dock_ui.dock.location(PanelId::AuthoringPalettes),
        placement
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(!app.panels_shown.show_authoring_palettes);
}

#[test]
fn authoring_palettes_toggle_keeps_the_running_drawing_command() {
    let mut app = authoring_app();
    let _ = app.dispatch_command("LINE");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: "BAUTHORPALETTE".into(),
        event: crate::modules::ModuleEvent::Command("BAUTHORPALETTE".into()),
    }));
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
}

#[test]
fn authoring_palettes_unwired_move_action_does_not_start_a_command() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = crate::ui::window::authoring_palettes::Tab::Actions;
        // The ribbon has a Move of its own.
        app.prefs.ribbon_closed = true;
        let point = find_in_view(&app, "Move");
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        drive_view(
            &mut app,
            point,
            &[
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
            ],
        );
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    });
}

/// Locate rotated category controls by their stable widget IDs.
pub(super) fn authoring_control(app: &OpenCADStudio, id: &'static str) -> iced::Point {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut renderer = headless_renderer();
    let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, Cache::default(), &mut renderer);
    let mut find = widget::Id::new(id).find();
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    match widget::Operation::finish(&find) {
        widget::operation::Outcome::Some(Some(target)) => {
            target.visible_bounds().expect("visible").center()
        }
        _ => panic!("{id} not found"),
    }
}

/// An empty name has to be answered by clicking `OK`: while the button is
/// disabled for an empty field the dialog's own refusal is unreachable.
#[test]
fn block_edit_entry_dialog_answers_an_empty_name_when_ok_is_clicked() {
    use crate::app::ModalKind;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].scene.session.deselect_all();
    let _ = app.dispatch_command("BEDIT");
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditPicker));
    let _ = app.update(Message::BlockEdit(BlockEditMsg::PickerName(String::new())));
    assert!(app
        .block_dialogs
        .block_edit_picker
        .as_ref()
        .unwrap()
        .error
        .is_none());
    assert!(
        try_find_in_view(&app, "The name must be at least one character long.").is_none(),
        "nothing is said before the button is pressed"
    );
    let point = find_in_view(&app, "OK");
    drive_view(
        &mut app,
        point,
        &[
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ],
    );
    assert_eq!(
        app.block_dialogs
            .block_edit_picker
            .as_ref()
            .unwrap()
            .error
            .as_deref(),
        Some("The name must be at least one character long."),
        "the click reached the dialog"
    );
    assert!(
        try_find_in_view(&app, "The name must be at least one character long.").is_some(),
        "the reason is on screen"
    );
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditPicker));
    assert!(app.tabs[tab].active_block_edit.is_none());
}

pub(super) fn authoring_click(app: &mut OpenCADStudio, point: iced::Point) {
    drive_view(
        app,
        point,
        &[
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ],
    );
}

#[test]
fn authoring_palettes_real_tabs_start_supported_rows_without_placing_until_picked() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("LINE");
        for (tab, row) in [
            (Tab::Actions, "Block Properties Table"),
            (Tab::ParameterSets, "Point Move"),
            (Tab::Parameters, "Basepoint"),
        ] {
            let point = authoring_control(&app, tab.widget_id());
            authoring_click(&mut app, point);
            assert_eq!(app.palettes.authoring_palette_tab, tab);
            authoring_capture(&app, tab.widget_id());
            let point = find_in_view(&app, row);
            authoring_click(&mut app, point);
            if tab == Tab::ParameterSets {
                let mut simulator = iced_test::Simulator::with_size(
                    iced::Settings::default(),
                    VIEW_SIZE,
                    app.view_main(),
                );
                simulator.point_at(point);
                simulator.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -100.0 },
                })]);
                simulator
                    .click("Lookup Set")
                    .expect("last set is reachable by scrolling");
                authoring_snapshot(
                    &mut simulator,
                    &app.theme.active_theme,
                    "parameter-sets-bottom",
                );
                let messages = simulator.into_messages().collect::<Vec<_>>();
                for message in messages {
                    let _ = app.update(message);
                }
            }
            assert_eq!(
                app.tabs[i]
                    .active_cmd
                    .as_ref()
                    .map(|command| command.name()),
                Some(if matches!(tab, Tab::Parameters | Tab::ParameterSets) {
                    "BPARAMETER"
                } else {
                    "LINE"
                })
            );
        }
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), history);
        assert!(!app.block_edit_dirty(i));
    });
}

#[test]
fn authoring_palettes_constraints_start_the_existing_commands_from_real_rows() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let point = authoring_control(&app, Tab::Constraints.widget_id());
        authoring_click(&mut app, point);
        assert_eq!(app.palettes.authoring_palette_tab, Tab::Constraints);
        authoring_capture(&app, Tab::Constraints.widget_id());
        // The palette row is distinct from the ribbon's Coincident button.
        let point = authoring_control(&app, "authoring-tool-CCONSTRAINT");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .map(|command| command.name()),
            Some("GCCOINCIDENT")
        );
        let messages = {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            simulator.point_at(point);
            simulator.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -100.0 },
            })]);
            simulator
                .click(iced_test::core::widget::Id::new(
                    "authoring-tool-DCDIAMETER",
                ))
                .expect("last dimensional constraint is reachable by scrolling");
            authoring_snapshot(
                &mut simulator,
                &app.theme.active_theme,
                "constraints-bottom",
            );
            simulator.into_messages().collect::<Vec<_>>()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .map(|command| command.name()),
            Some("DCDIAMETER")
        );
        assert!(!app.block_edit_dirty(app.active_tab));
    });
}

#[test]
fn authoring_palettes_selected_page_survives_test_block_and_close_and_ignores_hidden_input() {
    use crate::ui::window::authoring_palettes::Tab;
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.update(Message::BlockWindows(
        BlockWindowsMsg::AuthoringPaletteTabSelected(Tab::ParameterSets),
    ));
    let _ = app.dispatch_command("BTESTBLOCK");
    let _ = app.update(Message::BlockWindows(
        BlockWindowsMsg::AuthoringPaletteTabSelected(Tab::Constraints),
    ));
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
    let _ = app.dispatch_command("BCLOSETESTBLOCK");
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    let _ = app.update(Message::BlockWindows(
        BlockWindowsMsg::AuthoringPaletteTabSelected(Tab::Actions),
    ));
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
}

/// Optional rendered evidence when reviewing palette layout changes.
pub(super) fn authoring_capture(app: &OpenCADStudio, name: &str) {
    if std::env::var_os("OCS_AUTHORING_PALETTE_CAPTURES").is_none() {
        return;
    }
    let mut simulator =
        iced_test::Simulator::with_size(iced::Settings::default(), VIEW_SIZE, app.view_main());
    authoring_snapshot(&mut simulator, &app.theme.active_theme, name);
}

pub(super) fn authoring_snapshot(
    simulator: &mut iced_test::Simulator<'_, Message>,
    theme: &iced::Theme,
    name: &str,
) {
    let Some(directory) = std::env::var_os("OCS_AUTHORING_PALETTE_CAPTURES") else {
        return;
    };
    let path = std::path::PathBuf::from(directory).join(format!("{name}.png"));
    assert!(simulator
        .snapshot(theme)
        .expect("render palette")
        .matches_image(path)
        .expect("write palette evidence"));
}

#[test]
fn visibility_parameter_placement_starts_from_the_actual_palette_row() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        let point = authoring_control(&app, "authoring-tool-visibility");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "BPARAMETER"
        );
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
        let _ = app.update(Message::CommandInput("0.25,0.25,0".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(app
            .visibility_placement_error()
            .unwrap()
            .contains("already"));
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        let _ = app.dispatch_command("LINE");
        let point = authoring_control(&app, "authoring-tool-visibility");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "LINE"
        );
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
        authoring_capture(&app, "visibility-parameter-placed");
    });
}

/// The manager sits above the authoring palettes on the right edge, as the
/// pane does when the editor opens with both surfaces up. A panel docked last
/// would land below whichever palette got there first.
#[test]
fn the_parameters_manager_docks_above_the_authoring_palettes() {
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.dispatch_command("PARAMETERS");
    let palettes = app
        .dock_ui
        .dock
        .location(crate::ui::dock::PanelId::AuthoringPalettes)
        .expect("the palettes are placed");
    let manager = app
        .dock_ui
        .dock
        .location(crate::ui::dock::PanelId::ParametersManager)
        .expect("the manager is placed");
    assert!(app.panels_shown.show_authoring_palettes && app.panels_shown.show_parameters_manager);
    assert_eq!(
        palettes.0,
        crate::app::config::DockSide::Right,
        "the palettes dock on the right"
    );
    assert_eq!(
        manager.0,
        crate::app::config::DockSide::Right,
        "the manager docks on the right"
    );
    assert!(
        manager.1 < palettes.1,
        "the manager is above the palettes: manager group {}, palettes group {}",
        manager.1,
        palettes.1
    );
}

#[test]
fn parameters_command_reopens_the_manager_in_clean_screen() {
    with_stack(|| authoring_clean_screen("PARAMETERS", "PARAMETERSCLOSE", true));
}

#[test]
fn bparameters_command_reopens_the_manager_in_clean_screen() {
    with_stack(|| authoring_clean_screen("BPARAMETERS", "BPARAMETERSCLOSE", true));
}

#[test]
fn authoring_palette_command_reopens_the_palettes_in_clean_screen() {
    with_stack(|| authoring_clean_screen("BAUTHORPALETTE", "BAUTHORPALETTECLOSE", false));
}

fn authoring_clean_screen(open: &str, close: &str, manager: bool) {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let (id, label, other, other_open) = if manager {
        (
            PanelId::ParametersManager,
            "PARAMETERS MANAGER",
            PanelId::AuthoringPalettes,
            "BAUTHORPALETTE",
        )
    } else {
        (
            PanelId::AuthoringPalettes,
            "AUTHORING PALETTES",
            PanelId::ParametersManager,
            "PARAMETERS",
        )
    };
    for initially_open in [false, true] {
        let mut app = authoring_app();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command(other_open);
        if initially_open {
            let _ = app.dispatch_command(open);
            let _ = app.on_dock(DockMsg::DockTo(id, DockSide::Left));
        }
        let placement = app.dock_ui.dock.location(id);
        assert!(try_find_in_view(&app, "Parametric").is_some());
        let _ = app.update(Message::Panels(PanelsMsg::ToggleCleanScreen));
        assert!(app.clean_screen_saved.clean_screen);
        assert!(try_find_in_view(&app, "Parametric").is_none());
        assert!(!app.dock_panel_visible(id));
        assert!(!app.dock_panel_visible(other));
        assert!(try_find_in_view(&app, label).is_none());

        let _ = app.dispatch_command(open);
        assert!(
            app.dock_panel_visible(id),
            "{open} reopens its pane in clean screen (initially open: {initially_open})"
        );
        assert!(try_find_in_view(&app, label).is_some());
        assert!(
            app.clean_screen_saved.clean_screen,
            "opening a pane keeps clean screen active"
        );
        assert!(try_find_in_view(&app, "Parametric").is_none());
        assert!(!app.dock_panel_visible(other));
        assert!(!app.dock_panel_visible(PanelId::Properties));
        if initially_open {
            assert_eq!(app.dock_ui.dock.location(id), placement);
        } else {
            assert!(app.dock_ui.dock.is_placed(id));
        }
        authoring_capture(&app, &format!("cleanscreen-{open}-{initially_open}"));

        let _ = app.dispatch_command(open);
        assert!(
            !app.dock_panel_visible(id),
            "a visible pane still toggles off"
        );
        let _ = app.dispatch_command(open);
        assert!(app.dock_panel_visible(id));
        let _ = app.dispatch_command(other_open);
        assert!(app.dock_panel_visible(other));
        let _ = app.dispatch_command(close);
        assert!(!app.dock_panel_visible(id));
        assert!(
            app.dock_panel_visible(other),
            "close affects only its own pane"
        );

        let _ = app.update(Message::Panels(PanelsMsg::ToggleCleanScreen));
        assert!(!app.clean_screen_saved.clean_screen);
        assert!(try_find_in_view(&app, "Parametric").is_some());
        assert!(
            !app.dock_panel_visible(id),
            "an explicit close survives clean-screen exit"
        );
        assert!(app.dock_panel_visible(other));
        assert!(app.dock_panel_visible(PanelId::Properties));
        let _ = app.update(Message::Panels(PanelsMsg::ToggleCleanScreen));
        assert!(!app.dock_panel_visible(id));
        assert!(
            !app.dock_panel_visible(other),
            "a new clean-screen session hides reopened panes"
        );
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), history);
        assert!(!app.block_edit_dirty(i));
    }
}
