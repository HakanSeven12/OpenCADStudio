//! The visibility manager, its ribbon buttons and commands.

use super::*;

#[test]
fn visibility_ribbon_manager_cancel_validation_and_single_undo() {
    use crate::ui::window::block_visibility::Action as A;
    let (mut app, target) = visibility_editor();
    let i = app.active_tab;
    let before = app.tabs[i].scene.session.document.clone();
    let depth = app.tabs[i].history.undo_stack.len();
    visibility_action(&mut app, A::Open(target));
    visibility_action(&mut app, A::Name("Alternate".into()));
    visibility_action(&mut app, A::New);
    assert_eq!(app.tabs[i].scene.session.document, before, "dialog is staged");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.block_dialogs.block_visibility.is_none());
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
    assert_eq!(app.tabs[i].scene.session.document, before);
    visibility_action(&mut app, A::Open(target));
    visibility_action(&mut app, A::Name("visibilitystate0".into()));
    visibility_action(&mut app, A::New);
    assert!(app.block_dialogs.block_visibility.as_ref().unwrap().error.is_some());
    visibility_action(&mut app, A::Delete);
    assert_eq!(
        app.block_dialogs.block_visibility.as_ref().unwrap().edited.states.len(),
        1
    );
    visibility_action(&mut app, A::Name("Alternate".into()));
    visibility_action(&mut app, A::New);
    visibility_action(&mut app, A::SetCurrent);
    visibility_action(&mut app, A::Name("Alternate renamed".into()));
    visibility_action(&mut app, A::Rename);
    visibility_action(&mut app, A::Move(true));
    visibility_action(&mut app, A::Apply);
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
    assert_eq!(
        app.block_visibility_context().unwrap().current.as_deref(),
        Some("Alternate renamed")
    );
    app.undo_steps(1);
    assert_eq!(
        app.block_visibility_context().unwrap().names,
        ["VisibilityState0"]
    );
    app.redo_steps(1);
    assert_eq!(
        app.block_visibility_context().unwrap().names,
        ["Alternate renamed", "VisibilityState0"]
    );
    assert_eq!(
        app.block_visibility_context().unwrap().current.as_deref(),
        Some("Alternate renamed")
    );
}

/// The dialog carries a Help control that explains itself on the command
/// line; it must not close the dialog or disturb the staged edits.
#[test]
fn visibility_dialog_help_explains_itself_without_touching_the_staged_edits() {
    use crate::ui::window::block_visibility::Action as A;
    let (mut app, target) = visibility_editor();
    let i = app.active_tab;
    visibility_action(&mut app, A::Open(target));
    visibility_action(&mut app, A::Name("Alternate".into()));
    visibility_action(&mut app, A::New);
    let staged = app.block_dialogs.block_visibility.as_ref().unwrap().edited.states.len();
    let selected = app.block_dialogs.block_visibility.as_ref().unwrap().selected;
    let before = app.tabs[i].scene.session.document.clone();
    let depth = app.tabs[i].history.undo_stack.len();
    visibility_action(&mut app, A::Help);
    assert_eq!(
        app.active_modal,
        Some(ModalKind::BlockVisibility),
        "Help must leave the dialog open"
    );
    let help = app.command_line.history.last().unwrap().text.clone();
    assert!(
        help.contains("visibility state"),
        "Help should explain what the dialog does, got {help:?}"
    );
    assert_eq!(
        app.block_dialogs.block_visibility.as_ref().unwrap().edited.states.len(),
        staged,
        "Help must not change the staged state list"
    );
    assert_eq!(
        app.block_dialogs.block_visibility.as_ref().unwrap().selected,
        selected,
        "Help must not change the selection"
    );
    assert_eq!(app.tabs[i].scene.session.document, before, "Help must not apply");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
}

/// Creating a state from the command line offers the same three visibility
/// choices as the dialog; the default leaves the current state's set alone.
#[test]
fn visibility_creation_from_the_command_line_asks_about_existing_objects() {
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let _ = app.run_command_line("BPARAMETER VISIBILITY 0,0");
    let _ = app.dispatch_command("BVSTATE");
    feed(&mut app, "N");
    feed(&mut app, "Solo");
    let prompt = app.tabs[i]
        .active_cmd
        .as_ref()
        .map(|command| command.prompt())
        .unwrap_or_default();
    assert!(
        prompt.contains("Show all objects") && prompt.contains("Hide all objects"),
        "the name should be followed by the visibility choice, got {prompt:?}"
    );
    feed(&mut app, "");
    let block = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let parameter =
        crate::scene::block_visibility::parameter(&app.tabs[i].scene.session.document, block).unwrap();
    let created = parameter
        .states
        .iter()
        .find(|state| state.name == "Solo")
        .expect("the default choice still creates the state");
    assert_eq!(
        created.visible_blocks, parameter.states[0].visible_blocks,
        "Enter keeps what the current state shows"
    );
    let _ = parameter;
    let member = members(&app)[0];
    let _ = app.dispatch_command("BVSTATE");
    feed(&mut app, "N");
    feed(&mut app, "Loud");
    feed(&mut app, "S");
    let parameter =
        crate::scene::block_visibility::parameter(&app.tabs[i].scene.session.document, block).unwrap();
    let loud = parameter
        .states
        .iter()
        .find(|state| state.name == "Loud")
        .expect("the Show keyword creates the state");
    assert!(
        loud.visible_blocks.contains(&member),
        "the Show keyword shows the members in the new state"
    );
}

/// `Show` and `Hide` govern every member and set the new state's set.
#[test]
fn visibility_state_created_with_show_or_hide_sets_the_new_states_visibility() {
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let member = members(&app)[0];
    let _ = app.run_command_line("BPARAMETER VISIBILITY 0,0");
    let _ = app.dispatch_command("_BVSTATE\u{1f}NEW\u{1f}Shown\u{1f}SHOW");
    let _ = app.dispatch_command("_BVSTATE\u{1f}NEW\u{1f}Hidden\u{1f}HIDE");
    let block = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let parameter =
        crate::scene::block_visibility::parameter(&app.tabs[i].scene.session.document, block).unwrap();
    let state = |name: &str| {
        parameter
            .states
            .iter()
            .find(|state| state.name == name)
            .unwrap_or_else(|| panic!("state {name} was created"))
    };
    assert!(
        state("Shown").visible_blocks.contains(&member),
        "Show all objects shows the members in the new state"
    );
    assert!(
        state("Hidden").visible_blocks.is_empty(),
        "Hide all objects hides the members in the new state"
    );
    assert!(parameter.all_blocks.contains(&member));
}

/// The underscore-prefixed forms create, hide and show through the selection.
#[test]
fn underscore_visibility_commands_act_on_states_and_the_selection() {
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let member = members(&app)[0];
    let _ = app.run_command_line("BPARAMETER VISIBILITY 0,0");
    let _ = app.dispatch_command("_BVSTATE\u{1f}NEW\u{1f}Other");
    assert_eq!(
        app.block_visibility_context().unwrap().current.as_deref(),
        Some("Other"),
        "_BVSTATE NEW switches to the new state like the plain form"
    );
    assert!(
        !app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible,
        "the member starts visible"
    );
    app.tabs[i].scene.select_entity(member, true);
    let _ = app.dispatch_command("_BVHIDE");
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible,
        "_BVHIDE hides the selection like the plain form"
    );
    app.tabs[i].scene.select_entity(member, true);
    let _ = app.dispatch_command("_BVSHOW");
    assert!(
        !app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible,
        "_BVSHOW restores it"
    );
}

/// BVMODE 1 draws state-hidden members dimmed; BVMODE 0 hides them.
#[test]
fn visibility_mode_dims_the_hidden_members_it_reveals() {
    use crate::ui::window::block_visibility::{Action as A, NewVisibility as V};
    let (mut app, target) = visibility_editor();
    let i = app.active_tab;
    let member = members(&app)[0];
    visibility_action(&mut app, A::Open(target));
    visibility_action(&mut app, A::Name("Hidden".into()));
    visibility_action(&mut app, A::NewVisibility(V::Hide));
    visibility_action(&mut app, A::New);
    visibility_action(&mut app, A::Apply);
    visibility_action(&mut app, A::Current(target, "Hidden".into()));
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible,
        "the Hidden state hid the member"
    );
    let wire_color = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .model_tile_wires_arc(
                0,
                &crate::scene::view::camera::Camera::default(),
                1.0,
                800.0,
            )
            .wires
            .iter()
            .find(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name) == Some(member))
            .map(|wire| wire.color)
    };
    let _ = app.run_command_line("BVMODE 0");
    assert!(wire_color(&app).is_none(), "hidden geometry is not drawn");
    let _ = app.run_command_line("BVMODE 1");
    let dimmed = wire_color(&app).expect("visibility mode draws the hidden member");
    let _ = app.run_command_line("BVMODE 0");
    visibility_action(&mut app, A::Current(target, "VisibilityState0".into()));
    let plain = wire_color(&app).expect("the first state shows the member");
    assert_ne!(
        dimmed, plain,
        "the revealed member is drawn dimmed, not in its usual colour"
    );
}

#[test]
fn visibility_ribbon_new_modes_state_selection_and_native_roundtrip() {
    use crate::ui::window::block_visibility::{Action as A, NewVisibility as V};
    let (mut app, target) = visibility_editor();
    let i = app.active_tab;
    let member = members(&app)[0];
    visibility_action(&mut app, A::Open(target));
    for (name, mode) in [("Hidden", V::Hide), ("Shown", V::Show), ("Copy", V::Keep)] {
        visibility_action(&mut app, A::Name(name.into()));
        visibility_action(&mut app, A::NewVisibility(mode));
        visibility_action(&mut app, A::New);
    }
    visibility_action(&mut app, A::Apply);
    let parameter =
        crate::scene::block_visibility::parameter(&app.tabs[i].scene.session.document, target.definition)
            .unwrap();
    assert!(parameter.states[0].visible_blocks.contains(&member));
    assert!(parameter.states[1].visible_blocks.is_empty());
    assert!(parameter.states[2].visible_blocks.contains(&member));
    assert!(parameter.states[3].visible_blocks.contains(&member));
    visibility_action(&mut app, A::Current(target, "Hidden".into()));
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible
    );
    visibility_action(&mut app, A::Current(target, "Shown".into()));
    visibility_action(&mut app, A::Current(target, "Copy".into()));
    app.undo_steps(1);
    assert_eq!(
        app.block_visibility_context().unwrap().current.as_deref(),
        Some("Shown"),
        "identical states retain their identity in history"
    );
    app.redo_steps(1);
    assert_eq!(
        app.block_visibility_context().unwrap().current.as_deref(),
        Some("Copy")
    );
    app.save_block_edit(i);
    for ext in ["dwg", "dxf"] {
        let document = &app.tabs[i].scene.session.document;
        let bytes = crate::io::save_to_bytes(document, ext, document.version).unwrap();
        let loaded = crate::io::load_bytes(&format!("visibility.{ext}"), bytes).unwrap();
        let parameter =
            crate::scene::block_visibility::parameter(&loaded, target.definition).unwrap();
        assert_eq!(
            parameter
                .states
                .iter()
                .map(|state| state.name.as_str())
                .collect::<Vec<_>>(),
            ["VisibilityState0", "Hidden", "Shown", "Copy"]
        );
        assert!(parameter.states[1].visible_blocks.is_empty());
        assert!(parameter.states[2].visible_blocks.contains(&member));
    }
}

#[test]
fn visibility_ribbon_mode_and_make_visible_cancel_do_not_change_saved_flags() {
    use crate::ui::window::block_visibility::Action as A;
    let (mut app, target) = visibility_editor();
    let i = app.active_tab;
    let member = members(&app)[0];
    app.tabs[i].scene.select_entity(member, true);
    let _ = app.run_command_line("BVHIDE");
    app.finish_pending_history(i);
    let before = app.tabs[i].scene.session.document.clone();
    let depth = app.tabs[i].history.undo_stack.len();
    let dirty = app.tabs[i].dirty;
    let wires = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .entity_wires()
            .iter()
            .filter(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name) == Some(member))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(wires(&app).is_empty());
    visibility_action(&mut app, A::Mode(target));
    assert!(
        !wires(&app).is_empty(),
        "hidden member is rendered for picking"
    );
    assert_eq!(app.tabs[i].scene.session.document, before);
    visibility_action(&mut app, A::Mode(target));
    assert!(wires(&app).is_empty());
    let _ = app.run_command_line("BVSHOW");
    app.sync_block_visibility_display();
    assert!(!wires(&app).is_empty());
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(wires(&app).is_empty());
    assert_eq!(app.tabs[i].scene.session.document, before);
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
    assert_eq!(app.tabs[i].dirty, dirty);
    let _ = app.run_command_line("BVMODE 1");
    assert!(app.block_dialogs.block_visibility_mode);
    let _ = app.run_command_line("SETVAR BVMODE 2");
    assert!(app.block_dialogs.block_visibility_mode);
    let _ = app.run_command_line("BVMODE 0");
    assert!(!app.block_dialogs.block_visibility_mode);
    assert!(
        app.pending.pending_setvar.is_none(),
        "inline variable must close its probe prompt"
    );
    let _ = app.run_command_line("BVSHOW");
    app.tabs[i].scene.select_entity(member, true);
    let result = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .selection_gathering_mut().map_or(crate::command::CmdResult::Cancel, |cap| cap.on_selection_complete(vec![member]));
    let _ = app.apply_cmd_result(result);
    feed(&mut app, "");
    assert!(
        !app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible
    );
    app.undo_steps(1);
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(member)
            .unwrap()
            .common()
            .invisible,
        "undo uses the hidden flags from before picking"
    );
}

#[test]
fn visibility_ribbon_manager_rejects_stale_target_and_stale_document() {
    use crate::ui::window::block_visibility::Action as A;
    let (mut app, target) = visibility_editor();
    visibility_action(&mut app, A::Open(target));
    visibility_action(&mut app, A::Name("Alternate".into()));
    visibility_action(&mut app, A::New);
    app.tabs[app.active_tab].scene.bump_geometry();
    visibility_action(&mut app, A::Apply);
    assert!(app.block_dialogs.block_visibility.as_ref().unwrap().error.is_some());
    assert_eq!(
        app.block_visibility_context().unwrap().names,
        ["VisibilityState0"]
    );
    let _ = app.update(Message::CloseModal);
    let mut stale = target;
    stale.document += 1;
    visibility_action(&mut app, A::Open(stale));
    assert!(app.block_dialogs.block_visibility.is_none());
    assert!(app.active_modal.is_none());
    let _ = app.run_command_line("BVSTATE DIALOG");
    assert_eq!(app.active_modal, Some(ModalKind::BlockVisibility));
}
