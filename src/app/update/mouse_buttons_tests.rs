use iced::Point;

use crate::app::OpenCADStudio;
use crate::ui::cui::{mouse, CuiFile};
use crate::ui::dock::PanelId;
use crate::ui::message::Message;
use crate::ui::messages::ViewportMsg;
use crate::ui::window::cui_editor::mouse::{MouseEdit, Place};
use crate::ui::window::cui_editor::{Dialog, Msg, Node, ToolDraft, TreeTarget};

/// An app with an empty drawing, the user's own customizations put aside.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.cui.set_user(CuiFile::default());
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[0].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    move_to(&mut app, 200.0, 150.0);
    app
}

fn move_to(app: &mut OpenCADStudio, x: f32, y: f32) {
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(x, y))));
}

fn press(app: &mut OpenCADStudio, msg: ViewportMsg) {
    let _ = app.update(Message::Viewport(msg));
}

fn menu(app: &OpenCADStudio) -> (bool, bool) {
    let selection = app.tabs[0].scene.selection.borrow();
    (selection.menu.open_at.is_some(), selection.menu.snap)
}

fn give(app: &mut OpenCADStudio, alias: &str, button: usize, command: &str) {
    let mut user = app.cui.user().clone();
    mouse::put_button(&mut user, alias, button, command);
    app.cui.set_user(user);
}

/// Shift and the right button open the snap menu as OCS comes; the plain
/// right button its shortcut menu.
#[test]
fn shift_and_the_right_button_open_the_snap_menu() {
    let mut app = app();
    press(&mut app, ViewportMsg::RightPress);
    press(&mut app, ViewportMsg::RightRelease);
    assert_eq!(menu(&app), (true, false));
    app.tabs[0].scene.selection.borrow_mut().menu.open_at = None;
    app.keys.shift_down = true;
    press(&mut app, ViewportMsg::RightPress);
    assert_eq!(menu(&app), (true, true));
}

/// A command on the plain right button runs when it is let go, not after a
/// drag.
#[test]
fn a_command_on_the_right_button_does_not_run_after_a_drag() {
    let mut app = app();
    give(&mut app, "AUX1", mouse::RIGHT, "line");
    let running = |app: &OpenCADStudio| app.tabs[0].active_cmd.is_some();
    press(&mut app, ViewportMsg::RightPress);
    assert!(!running(&app));
    move_to(&mut app, 320.0, 260.0);
    press(&mut app, ViewportMsg::RightRelease);
    assert!(!running(&app));
    press(&mut app, ViewportMsg::RightPress);
    press(&mut app, ViewportMsg::RightRelease);
    assert!(running(&app));
    assert_eq!(menu(&app), (false, false));
}

/// The middle button pans with MBUTTONPAN 1, whatever command it has.
#[test]
fn the_middle_button_runs_its_command_only_without_panning() {
    let mut app = app();
    app.prefs.mbutton_pan = true;
    press(&mut app, ViewportMsg::MiddlePress);
    press(&mut app, ViewportMsg::MiddleRelease);
    assert_eq!(menu(&app), (false, false));
    app.prefs.mbutton_pan = false;
    press(&mut app, ViewportMsg::MiddlePress);
    assert_eq!(menu(&app), (true, true));
}

/// What the settings kept of the double-click and of a right-click key
/// moves into the customization file, once.
#[test]
fn older_settings_move_into_the_customization_file() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = app();
    app.prefs.double_click_block_refedit = Some(true);
    app.prefs.double_click_block_attedit = Some(false);
    app.shortcut_editor
        .shortcut_bindings
        .insert("CTRL+RIGHTCLICK".into(), "LINE".into());
    app.migrate_mouse();
    let runs = |app: &OpenCADStudio, kind: &str| {
        let resolved = app.cui.resolved();
        let id = &resolved.double_click(kind).unwrap().command;
        resolved.command(id).unwrap().macro_.clone()
    };
    assert!(runs(&app, "BLOCKREF").contains("REFEDIT"));
    assert!(runs(&app, "ATTBLOCKREF").contains("REFEDIT"));
    let slot = app.cui.resolved().mouse_button("AUX3", mouse::RIGHT);
    assert_eq!(slot.unwrap().command, "line");
    assert_eq!(app.prefs.double_click_block_refedit, None);
    assert!(!app
        .shortcut_editor
        .shortcut_bindings
        .contains_key("CTRL+RIGHTCLICK"));
    let _ = crate::ui::cui::store::save_user(&CuiFile::default());
}

/// A double-click on a line shows its properties, and a second one does not
/// hide them; "do nothing" does nothing.
#[test]
fn a_double_click_on_a_line_shows_its_properties() {
    let mut app = app();
    let line = document::EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(-5.0, 0.0, 0.0),
        document::types::Vector3::new(5.0, 0.0, 0.0),
    ));
    let handle = app.tabs[0].scene.add_entity(line);
    app.tabs[0]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .fit_to_bounds_f64(
            glam::DVec3::new(-10.0, -10.0, 0.0),
            glam::DVec3::new(10.0, 10.0, 0.0),
            800.0 / 600.0,
        );
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let at = app.tabs[0]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(2.0, 0.0, 0.0), bounds)
        .unwrap();
    let at = Point::new(at.x, at.y);
    let _ = app.dock_set_open(PanelId::Properties, false);
    for _ in 0..2 {
        assert!(app.double_click_edit(0, at, &None, bounds).is_some());
        assert!(app.quick_box(0).is_some());
        // The setting stays as it is.
        assert!(!app.prefs.quick_properties);
        assert_eq!(app.tabs[0].selected_handle, Some(handle));
    }
    // What else is selected stays so, and Shift only picks.
    let other = document::EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(-5.0, 5.0, 0.0),
        document::types::Vector3::new(5.0, 5.0, 0.0),
    ));
    let other = app.tabs[0].scene.add_entity(other);
    let selected = |app: &OpenCADStudio| app.tabs[0].scene.selected_handles_in_order();
    app.tabs[0].scene.select_entity(other, true);
    app.keys.shift_down = true;
    assert!(app.double_click_edit(0, at, &None, bounds).is_none());
    assert_eq!(selected(&app), [other]);
    app.keys.shift_down = false;
    assert!(app.double_click_edit(0, at, &None, bounds).is_some());
    assert_eq!(selected(&app), [other, handle]);
    app.quick_properties_for = None;
    let user = CuiFile {
        double_clicks: vec![mouse::DoubleClick {
            kind: "LINE".into(),
            ..mouse::DoubleClick::default()
        }],
        ..CuiFile::default()
    };
    app.cui.set_user(user);
    assert!(app.double_click_edit(0, at, &None, bounds).is_some());
    assert!(app.quick_box(0).is_none());
}

/// The Mouse page: the dialog adds an action, a dragged tool changes it, a
/// name is kept, and Revert puts back what OCS has.
#[test]
fn the_mouse_page_changes_a_double_click() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = app();
    let _ = app.open_customize_at(Node::DoubleClick);
    let send = |app: &mut OpenCADStudio, msg: Msg| {
        let _ = app.update_cui_editor(msg);
    };
    let runs = |app: &OpenCADStudio, kind: &str| {
        let draft = app.cui_editor.as_ref().unwrap().draft.as_ref().unwrap();
        let action = draft.cui.resolved().double_click(kind);
        action.map(|a| (a.name.clone(), a.command.clone()))
    };
    let tool = |app: &OpenCADStudio, id: &str| {
        let command = app.cui.resolved().command(id).unwrap();
        crate::ui::window::cui_editor::tools::command_draft(command)
    };
    let shipped = runs(&app, "CIRCLE").unwrap();
    let target = TreeTarget::DoubleClick("CIRCLE".into());

    let (line, erase) = (tool(&app, "line"), tool(&app, "erase_2"));
    send(&mut app, Msg::DragTool(line));
    send(&mut app, Msg::DropOn(target.clone()));
    assert_eq!(runs(&app, "CIRCLE").unwrap().1, "line");
    send(&mut app, Msg::Mouse(MouseEdit::Name("Round".into())));
    assert_eq!(runs(&app, "CIRCLE").unwrap().0, "Round");
    let _ = app.view_main();
    send(&mut app, Msg::Mouse(MouseEdit::Revert(target)));
    assert_eq!(runs(&app, "CIRCLE").unwrap(), shipped);

    send(
        &mut app,
        Msg::Dialog(Some(Dialog::Mouse {
            place: Place::DoubleClick {
                file: None,
                kind: String::new(),
                name: String::new(),
                other: false,
                fixed: false,
            },
            create: false,
            picked: Some(erase),
            draft: ToolDraft::default(),
        })),
    );
    // No kind of object yet: the dialog stays.
    send(&mut app, Msg::DialogOk);
    assert!(app.cui_editor.as_ref().unwrap().dialog.is_some());
    send(&mut app, Msg::Mouse(MouseEdit::Kind("AECC_POINT".into())));
    let _ = app.view_main();
    send(&mut app, Msg::DialogOk);
    assert_eq!(runs(&app, "AECC_POINT").unwrap().1, "erase_2");
    send(&mut app, Msg::Delete);
    assert_eq!(runs(&app, "AECC_POINT"), None);
}

/// Every command OCS's own double-clicks run is one it has, also those only
/// the application knows (VPMAX).
#[test]
fn the_shipped_double_clicks_can_run() {
    crate::app::commands::publish_runnable();
    let main = crate::ui::cui::main_cui();
    for action in &main.double_clicks {
        let command = main.command(&action.command).unwrap();
        let runs = crate::ui::runnable::is_command(&command.macro_);
        assert!(runs, "{}: {}", action.kind, command.macro_);
    }
}
