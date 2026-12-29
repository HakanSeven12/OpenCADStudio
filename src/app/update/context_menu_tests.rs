use super::*;
use crate::app::settings::RightClickMode;
use crate::command::StepInput;
use crate::ui::messages::ViewportMsg;
use crate::ui::popup::context_menu::MenuAction;
use glam::DVec3;
use iced::Point;

/// `update` recursion (right-click → CommandFinalize → CommandSubmit →
/// apply) is deeper than the default test-thread stack; production
/// threads are sized for it (see `.cargo/config.toml`), so tests get an
/// equivalent stack here.
fn with_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[0].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(
        200.0, 150.0,
    ))));
    app
}

fn start(app: &mut OpenCADStudio, cmd: &str, points: &[(f64, f64)]) {
    let _ = app.dispatch_command(cmd);
    for &(x, y) in points {
        let _ = app.feed_command(StepInput::Point(DVec3::new(x, y, 0.0)));
    }
}

fn right_click(app: &mut OpenCADStudio) {
    let _ = app.update(Message::Viewport(ViewportMsg::RightPress));
    let _ = app.update(Message::Viewport(ViewportMsg::RightRelease));
}

fn menu_open(app: &OpenCADStudio) -> bool {
    app.tabs[0].scene.selection.borrow().menu.open_at.is_some()
}

fn active(app: &OpenCADStudio) -> Option<&'static str> {
    app.tabs[0].active_cmd.as_ref().map(|c| c.name())
}

fn mspace_zoom_app() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let scene = &mut app.tabs[0].scene;
    scene.session.document.add_layout("Zoom").unwrap();
    scene.set_current_layout("Zoom".into());
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.center = document::types::Vector3::new(150.0, 100.0, 0.0);
    viewport.width = 200.0;
    viewport.height = 100.0;
    viewport.view_height = 200.0;
    viewport.custom_scale = 0.5;
    viewport.view_direction = document::types::Vector3::UNIT_Z;
    viewport.turn_on();
    let handle = scene.add_entity(document::EntityType::Viewport(Box::new(viewport)));
    scene.session.active_viewport = Some(handle);
    scene.normalize_active_viewport_view();
    (app, handle)
}

#[test]
fn mspace_zoom_window_preserves_paper_view() {
    with_stack(|| {
        // Bare ZOOM mouse corners, the Window prompt option, and the
        // ribbon/context-menu command all reach the same result handler.
        for command in ["ZOOM", "ZOOM W", "ZOOM WINDOW", "ZOOM prompt W"] {
            let (mut app, handle) = mspace_zoom_app();
            let paper = app.tabs[0].scene.view_state.camera.borrow().clone();
            let _ = app.dispatch_command(if command == "ZOOM prompt W" {
                "ZOOM"
            } else {
                command
            });
            if command == "ZOOM prompt W" {
                let _ = app.feed_active_cmd("W");
            }
            // A wide window must use the viewport's 2:1 aspect, not
            // the canvas's 4:3 aspect: width 80 needs view height 40.
            let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 20.0, 0.0)));
            let _ = app.feed_command(StepInput::Point(DVec3::new(90.0, 40.0, 0.0)));
            let scene = &app.tabs[0].scene;
            let camera = scene.view_state.camera.borrow();
            assert_eq!(camera.target, paper.target, "{command}: paper panned");
            assert_eq!(camera.distance, paper.distance, "{command}: paper zoomed");
            assert_eq!(camera.rotation, paper.rotation);
            assert_eq!(camera.projection, paper.projection);
            assert_eq!(camera.fov_y, paper.fov_y);
            assert_eq!(camera.lens, paper.lens);
            assert_eq!(camera.depth_half_range, paper.depth_half_range);
            assert_eq!(camera.model_bounds, paper.model_bounds);
            let Some(document::EntityType::Viewport(viewport)) =
                scene.session.document.get_entity(handle)
            else {
                panic!("missing viewport");
            };
            assert!((viewport.view_target.x - 50.0).abs() < 1e-5);
            assert!((viewport.view_target.y - 30.0).abs() < 1e-5);
            assert_eq!(viewport.view_center.x, 0.0);
            assert_eq!(viewport.view_center.y, 0.0);
            assert!((viewport.view_height - 40.0).abs() < 1e-4);
            assert!((viewport.custom_scale - 2.5).abs() < 1e-5);
            drop(camera);
            let _ = app.dispatch_command("ZOOM PREVIOUS");
            let camera = app.tabs[0].scene.view_state.camera.borrow();
            assert_eq!(camera.target, paper.target);
            assert_eq!(camera.distance, paper.distance);
            let Some(document::EntityType::Viewport(viewport)) =
                app.tabs[0].scene.session.document.get_entity(handle)
            else {
                panic!("missing viewport");
            };
            assert!((viewport.view_height - 200.0).abs() < 1e-4);
        }
    });
}

#[test]
fn mspace_zoom_factors_preserve_paper_view() {
    with_stack(|| {
        for (command, height) in [
            ("ZOOM SCALE 2", 100.0),
            ("ZOOM SCALE 2X", 100.0),
            ("ZOOM SCALE 100X", 2.0),
            ("ZOOM SCALE 2XP", 50.0),
            ("ZOOM IN", 200.0 / 1.5),
            ("ZOOM OUT", 300.0),
        ] {
            let (mut app, handle) = mspace_zoom_app();
            let paper = app.tabs[0].scene.view_state.camera.borrow().clone();
            let _ = app.dispatch_command(command);
            let scene = &app.tabs[0].scene;
            let camera = scene.view_state.camera.borrow();
            assert_eq!(camera.target, paper.target, "{command}: paper panned");
            assert_eq!(camera.distance, paper.distance, "{command}: paper zoomed");
            let Some(document::EntityType::Viewport(viewport)) =
                scene.session.document.get_entity(handle)
            else {
                panic!("missing viewport");
            };
            assert!((viewport.view_height - height).abs() < 1e-3, "{command}");
            assert!((viewport.custom_scale - 100.0 / height).abs() < 1e-5);
        }
    });
}

fn menu_actions(app: &OpenCADStudio) -> Vec<MenuAction> {
    app.current_context_menu()
        .selectable()
        .into_iter()
        .map(|s| s.action)
        .collect()
}

#[test]
fn shortcut_menu_mode_single_rmb_opens_menu_during_command() {
    with_stack(|| {
        let mut app = app();
        assert_eq!(app.prefs.right_click_mode, RightClickMode::ShortcutMenu);
        start(&mut app, "LINE", &[(0.0, 0.0), (10.0, 0.0)]);
        right_click(&mut app);
        assert!(menu_open(&app));
        assert_eq!(active(&app), Some("LINE"));
        let acts = menu_actions(&app);
        assert_eq!(acts[0], MenuAction::Enter);
        assert_eq!(acts[1], MenuAction::Cancel);
        assert!(acts.contains(&MenuAction::Option("C".into())));
        assert!(acts.contains(&MenuAction::Option("U".into())));
        assert!(acts.contains(&MenuAction::ToggleSubmenu(SubmenuId::SnapOverrides)));
        assert!(acts.contains(&MenuAction::Command("'PAN".into())));
    });
}

#[test]
fn enter_first_mode_first_rmb_is_enter_second_opens_menu() {
    with_stack(|| {
        let mut app = app();
        app.prefs.right_click_mode = RightClickMode::EnterFirst;
        start(&mut app, "LINE", &[(0.0, 0.0), (10.0, 0.0)]);
        right_click(&mut app);
        // Enter ends LINE.
        assert!(!menu_open(&app));
        assert_eq!(active(&app), None);
        // Idle: the next right-click opens the menu.
        right_click(&mut app);
        assert!(menu_open(&app));
        let acts = menu_actions(&app);
        assert_eq!(
            acts[0],
            MenuAction::Command("LINE".into()),
            "Repeat LINE first"
        );
    });
}

#[test]
fn time_sensitive_quick_click_is_enter_and_hold_opens_menu() {
    with_stack(|| {
        let mut app = app();
        app.prefs.right_click_mode = RightClickMode::TimeSensitive;
        app.prefs.right_click_hold_ms = 250;
        start(&mut app, "PLINE", &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        // Held: opens the menu, PLINE keeps running.
        let _ = app.update(Message::Viewport(ViewportMsg::RightPress));
        {
            let mut sel = app.tabs[0].scene.selection.borrow_mut();
            sel.input.right_press_time =
                iced::time::Instant::now().checked_sub(std::time::Duration::from_millis(400));
        }
        let _ = app.update(Message::Viewport(ViewportMsg::RightRelease));
        assert!(menu_open(&app));
        assert_eq!(active(&app), Some("PLINE"));
        // Dismiss, then a quick click finishes the polyline.
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), Some("PLINE"));
        right_click(&mut app);
        assert!(!menu_open(&app));
        assert_eq!(active(&app), None);
    });
}

#[test]
fn pending_text_runs_as_enter_in_all_modes() {
    with_stack(|| {
        for mode in RightClickMode::ALL {
            let mut app = app();
            app.prefs.right_click_mode = mode;
            start(&mut app, "LINE", &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
            app.command_line.input = "C".into();
            right_click(&mut app);
            assert!(!menu_open(&app), "{mode:?}");
            assert_eq!(active(&app), None, "{mode:?}: Close should end LINE");
            let lines = app.tabs[0]
                .scene
                .session
                .document
                .entities()
                .filter(|e| matches!(e, document::EntityType::Line(_)))
                .count();
            assert_eq!(lines, 3, "{mode:?}");
        }
    });
}

#[test]
fn context_menu_pick_option_feeds_keyword() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "PLINE", &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        right_click(&mut app);
        assert!(menu_open(&app));
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Option("C".into()),
        )));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), None);
        let closed = app.tabs[0].scene.session.document.entities().any(|e| {
            matches!(e, document::EntityType::LwPolyline(p) if p.is_closed && p.vertices.len() == 3)
        });
        assert!(closed, "PLINE should have been closed by the menu pick");
    });
}

#[test]
fn context_menu_pick_closes_menu_and_resets_enter_cycle() {
    with_stack(|| {
        let mut app = app();
        app.prefs.right_click_mode = RightClickMode::EnterFirst;
        start(&mut app, "LINE", &[(0.0, 0.0), (10.0, 0.0)]);
        right_click(&mut app); // Enter → LINE ends
        right_click(&mut app); // idle → menu
        assert!(menu_open(&app));
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Command("LINE".into()),
        )));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), Some("LINE"));
        assert!(
            !app.tabs[0]
                .scene
                .selection
                .borrow()
                .input
                .right_click_entered
        );
    });
}

#[test]
fn menu_enter_with_no_highlight_picks_default() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "PLINE", &[(0.0, 0.0), (10.0, 0.0)]);
        right_click(&mut app);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), None, "default row (Done) finishes PLINE");
    });
}

#[test]
fn menu_arrow_down_then_enter_picks_cancel() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "LINE", &[(0.0, 0.0), (10.0, 0.0)]);
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Navigate(
            ContextMenuNav::Down,
        ))); // Enter row
        assert_eq!(
            app.tabs[0].scene.selection.borrow().menu.ui.highlighted,
            Some(0)
        );
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Navigate(
            ContextMenuNav::Down,
        ))); // Cancel
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Navigate(
            ContextMenuNav::Enter,
        )));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), None);
    });
}

#[test]
fn menu_mnemonic_c_closes_pline() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "PLINE", &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        right_click(&mut app);
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("c".into())));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), None);
        let closed = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .any(|e| matches!(e, document::EntityType::LwPolyline(p) if p.is_closed));
        assert!(closed);
    });
}

#[test]
fn menu_unmatched_char_closes_menu_and_types() {
    with_stack(|| {
        let mut app = app();
        app.prefs.dyn_input = false;
        start(&mut app, "LINE", &[(0.0, 0.0)]);
        right_click(&mut app);
        assert!(menu_open(&app));
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("7".into())));
        assert!(!menu_open(&app));
        assert_eq!(active(&app), Some("LINE"));
        assert!(
            app.command_line.input.contains('7'),
            "{:?}",
            app.command_line.input
        );
    });
}

#[test]
fn recent_input_pick_refeeds_token() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "LINE", &[(0.0, 0.0)]);
        let _ = app.feed_active_cmd("10,10");
        assert_eq!(app.command_line.recent_inputs, vec!["10,10".to_string()]);
        let _ = app.feed_active_cmd("20,0");
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::SubmenuToggle(
            SubmenuId::RecentInput,
        )));
        let acts = menu_actions(&app);
        assert!(acts.contains(&MenuAction::FeedInput("10,10".into())));
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::FeedInput("10,10".into()),
        )));
        assert!(!menu_open(&app));
        let lines = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, document::EntityType::Line(_)))
            .count();
        assert_eq!(lines, 3);
    });
}

#[test]
fn idle_selection_menu_erase_deletes_selection() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "LINE", &[(0.0, 0.0), (10.0, 0.0)]);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let handle = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                document::EntityType::Line(l) => Some(l.common.handle),
                _ => None,
            })
            .expect("a line");
        app.tabs[0].scene.select_entities(&[handle]);
        right_click(&mut app);
        let acts = menu_actions(&app);
        assert!(acts.contains(&MenuAction::DeleteSelected));
        assert!(acts.contains(&MenuAction::Command("ROTATE".into())));
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::DeleteSelected,
        )));
        assert!(!menu_open(&app));
        let lines = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, document::EntityType::Line(_)))
            .count();
        assert_eq!(lines, 0);
    });
}

/// A selected polyline adds its object menu to the Edit menu; two lines
/// take no object menu
/// (none is shipped for lines).
#[test]
fn a_selected_polyline_adds_its_object_menu() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "PLINE", &[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)]);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let handle = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                document::EntityType::LwPolyline(p) => Some(p.common.handle),
                _ => None,
            })
            .expect("a polyline");
        app.tabs[0].scene.select_entities(&[handle]);
        assert_eq!(app.object_menus(), ["OBJECT_LWPOLYLINE"]);
        right_click(&mut app);
        let menu = app.current_context_menu();
        let sel = menu.selectable();
        assert!(sel
            .iter()
            .any(|s| s.action == MenuAction::Command("PEDIT".into()) && s.enabled));
        assert!(matches!(
            sel.last().map(|s| &s.action),
            Some(MenuAction::Customize)
        ));
    });
}

/// The handle of the last entity `is` holds for.
fn last_of(app: &OpenCADStudio, is: impl Fn(&document::EntityType) -> bool) -> Handle {
    let entities = app.tabs[0].scene.session.document.entities();
    let found = entities.filter(|e| is(e)).last();
    found.expect("the object is drawn").common().handle
}

/// The menu row for `command`, picked with `handle` selected.
fn pick_row(app: &mut OpenCADStudio, handle: Handle, command: &str) {
    app.tabs[0].scene.select_entities(&[handle]);
    right_click(app);
    let menu = app.current_context_menu();
    let row = menu.selectable().into_iter().find(|s| match &s.action {
        MenuAction::Command(line) | MenuAction::MenuLine(line) => line == command,
        _ => false,
    });
    let row = row.unwrap_or_else(|| panic!("no row {command}"));
    assert!(row.enabled, "{command}");
    let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(row.action)));
}

/// The rows of a spline's and an array's menu work on the selected object
/// without asking for it again.
#[test]
fn spline_and_array_rows_take_the_selected_object() {
    with_stack(|| {
        let mut app = app();
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.control_points = [(0.0, 0.0), (1.0, 2.0), (3.0, 2.0), (4.0, 0.0)]
            .map(|(x, y)| document::types::Vector3::new(x, y, 0.0))
            .to_vec();
        spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let handle = app.tabs[0]
            .scene
            .add_entity(document::EntityType::Spline(Box::new(spline)));
        let before = app.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle)
            .cloned();
        app.tabs[0].scene.select_entities(&[handle]);
        assert_eq!(app.object_menus(), ["OBJECT_SPLINE"]);
        pick_row(&mut app, handle, "SPLINEDIT E X");
        assert_eq!(active(&app), None);
        let first = |e: &document::EntityType| match e {
            document::EntityType::Spline(s) => s.control_points[0].x,
            other => panic!("{other:?}"),
        };
        let spline = last_of(&app, |e| matches!(e, document::EntityType::Spline(_)));
        let after = app.tabs[0]
            .scene
            .session
            .document
            .get_entity(spline)
            .cloned();
        assert_eq!(
            (first(&before.unwrap()), first(&after.unwrap())),
            (0.0, 4.0)
        );

        start(&mut app, "CIRCLE", &[(20.0, 0.0), (21.0, 0.0)]);
        let circle = last_of(&app, |e| matches!(e, document::EntityType::Circle(_)));
        app.tabs[0].scene.select_entities(&[circle]);
        let _ = app.run_command_line("ARRAYRECT");
        for answer in ["3", "2", "10", "5"] {
            let _ = app.feed_script_line(answer);
        }
        // The array's own reference, not one of an item in its block.
        let doc = &app.tabs[0].scene.session.document;
        let insert = last_of(&app, |e| array_kind(doc, e.common().handle).is_some());
        app.tabs[0].scene.select_entities(&[insert]);
        assert_eq!(app.object_menus(), ["OBJECT_ARRAY"]);
        pick_row(&mut app, insert, "ARRAYEDIT M");
        let command = app.tabs[0].active_cmd.as_ref().expect("ARRAYEDIT runs");
        assert_eq!(command.prompt(), crate::t!("ARRAYEDIT  Select item:"));
    });
}

/// Every row of the shipped object menus runs something.
#[test]
fn the_shipped_object_menus_run_commands_ocs_has() {
    use crate::ui::cui::MenuItem;
    fn commands(menu: &crate::ui::cui::Menu, out: &mut Vec<String>) {
        for item in &menu.items {
            match item {
                MenuItem::Item(tool) => out.push(tool.command.clone()),
                MenuItem::Sub(sub) => commands(sub, out),
                MenuItem::Separator | MenuItem::Kept(_) => {}
            }
        }
    }
    let _app = app();
    let mut lines = Vec::new();
    for menu in &crate::ui::cui::main_cui().shortcut_menus {
        let kinds = menu.answers();
        if kinds
            .iter()
            .any(|k| crate::ui::cui::shortcut::object_kind(k).is_some())
        {
            commands(menu, &mut lines);
        }
    }
    lines.retain(|line| !crate::ui::runnable::runs(line));
    assert!(lines.is_empty(), "{lines:?}");
}

/// Underlays, center marks and surfaces have menus of their kind.
#[test]
fn objects_name_the_menu_of_their_kind() {
    use document::entities::{Surface, SurfaceKind, Underlay, UnderlayType};
    use document::EntityType;
    with_stack(|| {
        let mut app = app();
        let doc = &app.tabs[0].scene.session.document;
        let underlay = |kind| EntityType::Underlay(Box::new(Underlay::new(kind)));
        let surface = |kind| EntityType::Surface(Box::new(Surface::new(kind)));
        for (entity, kind) in [
            (underlay(UnderlayType::Pdf), "PDFUNDERLAY"),
            (underlay(UnderlayType::Dwf), "DWFUNDERLAY"),
            (underlay(UnderlayType::Dgn), "DGNUNDERLAY"),
            (surface(SurfaceKind::Plane), "PLANESURF"),
            (surface(SurfaceKind::Nurb), "NURBSURFACE"),
        ] {
            assert_eq!(object_kind(doc, &entity), kind);
            let alias = crate::ui::cui::shortcut::object_alias(kind, false);
            let main = crate::ui::cui::main_cui();
            assert!(!main.shortcut_menus_for(&alias).is_empty(), "{alias}");
        }
        start(&mut app, "CIRCLE", &[(0.0, 0.0), (5.0, 0.0)]);
        let circle = last_of(&app, |e| matches!(e, EntityType::Circle(_)));
        let _ = app.run_command_line(&format!("CENTERMARK {:X}", circle.value()));
        let mark = last_of(&app, |e| matches!(e, EntityType::Line(_)));
        app.tabs[0].scene.select_entities(&[mark]);
        assert_eq!(app.object_menus(), ["OBJECT_CENTERMARK"]);
        pick_row(&mut app, mark, "CENTERRESET");
        assert_eq!(active(&app), None);
    });
}

/// Shift+right-click opens the Object Snap menu, also while a command
/// runs.
#[test]
fn shift_right_click_opens_the_object_snap_menu() {
    with_stack(|| {
        let mut app = app();
        start(&mut app, "LINE", &[(0.0, 0.0)]);
        let _ = app.run_action("SNAPMENU");
        assert!(menu_open(&app));
        let acts = menu_actions(&app);
        assert_eq!(acts[..2], [MenuAction::Mtp, MenuAction::From]);
        assert!(acts.contains(&MenuAction::SnapOverride(crate::snap::SnapType::Endpoint)));
    });
}

/// An object menu made in the Customize window, with a command dragged
/// in, shows in the Edit menu when such an object is selected.
#[test]
fn a_new_object_menu_shows_on_its_objects() {
    use crate::ui::window::cui_editor::{Dialog, Msg, ToolDraft, TreeTarget};
    with_stack(|| {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        start(&mut app, "CIRCLE", &[(0.0, 0.0), (5.0, 0.0)]);
        let _ = app.open_customize_at(crate::ui::window::cui_editor::Node::ShortcutMenus);
        use crate::ui::window::cui_editor::context_menu::{CtxDraft, CtxEdit};
        let _ = app.update_cui_editor(Msg::Dialog(Some(Dialog::ContextMenu(Box::new(
            CtxDraft::new(None),
        )))));
        for edit in [
            CtxEdit::Entities(true),
            CtxEdit::AddEntities,
            CtxEdit::Kind("CIRCLE".into(), true),
            CtxEdit::AddOk,
            CtxEdit::Title("Circles".into()),
            CtxEdit::Ok,
        ] {
            let _ = app.update_cui_editor(Msg::Ctx(edit));
        }
        let picked = app.cui_editor.as_ref().unwrap().menu.clone();
        assert_eq!(picked, Some(("cmCircles".to_string(), Vec::new())));
        let _ = app.update_cui_editor(Msg::DragTool(ToolDraft {
            title: "Offset".into(),
            command: "OFFSET".into(),
            ..ToolDraft::default()
        }));
        let _ = app.update_cui_editor(Msg::DropOn(TreeTarget::Menu((
            "cmCircles".into(),
            Vec::new(),
        ))));
        let _ = app.update_cui_editor(Msg::Ok);
        let circle = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                document::EntityType::Circle(c) => Some(c.common.handle),
                _ => None,
            })
            .expect("a circle");
        app.tabs[0].scene.select_entities(&[circle]);
        right_click(&mut app);
        assert!(menu_actions(&app).contains(&MenuAction::Command("OFFSET".into())));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    });
}

/// A second menu for the idle alias, made in the Customize window, shows
/// after the shipped Default menu: both their rows are there.
#[test]
fn two_menus_with_one_alias_both_show() {
    use crate::ui::window::cui_editor::context_menu::{CtxDraft, CtxEdit};
    use crate::ui::window::cui_editor::{Dialog, Msg, ToolDraft, TreeTarget};
    with_stack(|| {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        right_click(&mut app);
        let shipped = menu_actions(&app);
        let _ = app.close_context_menu();
        let _ = app.open_customize_at(crate::ui::window::cui_editor::Node::ShortcutMenus);
        let _ = app.update_cui_editor(Msg::Dialog(Some(Dialog::ContextMenu(Box::new(
            CtxDraft::new(None),
        )))));
        // The fixed aliases are listed A to Z.
        let mut sorted = crate::ui::cui::shortcut::FIXED.to_vec();
        sorted.sort_unstable();
        let fixed = sorted
            .iter()
            .position(|a| *a == crate::ui::cui::shortcut::DEFAULT)
            .expect("the idle alias");
        for edit in [
            CtxEdit::AddFixed,
            CtxEdit::FixedPick(fixed),
            CtxEdit::AddOk,
            CtxEdit::Title("More".into()),
            CtxEdit::Ok,
        ] {
            let _ = app.update_cui_editor(Msg::Ctx(edit));
        }
        let _ = app.update_cui_editor(Msg::DragTool(ToolDraft {
            title: "Offset".into(),
            command: "OFFSET".into(),
            ..ToolDraft::default()
        }));
        let _ = app.update_cui_editor(Msg::DropOn(TreeTarget::Menu(("cmMore".into(), Vec::new()))));
        let _ = app.update_cui_editor(Msg::Ok);
        right_click(&mut app);
        let now = menu_actions(&app);
        assert!(now.contains(&MenuAction::Command("OFFSET".into())));
        assert!(
            shipped.iter().all(|a| now.contains(a)),
            "the shipped rows stay"
        );
        let _ = crate::ui::cui::store::save_user(&Default::default());
    });
}

/// "Append context menu…" on a partial file's row puts the menu in that
/// file, not in the user's.
#[test]
fn a_context_menu_goes_into_its_partial_file() {
    use crate::ui::window::cui_editor::context_menu::{CtxDraft, CtxEdit};
    use crate::ui::window::cui_editor::{Dialog, Msg};
    let mut app = app();
    let _ = app.open_customize_at(crate::ui::window::cui_editor::Node::ShortcutMenus);
    if let Some(draft) = app.cui_editor.as_mut().and_then(|s| s.draft.as_mut()) {
        draft.cui.load_partial(crate::ui::cui::CuiFile {
            group: "MINE".into(),
            ..Default::default()
        });
    }
    let _ = app.update_cui_editor(Msg::Dialog(Some(Dialog::ContextMenu(Box::new(
        CtxDraft::new(Some("MINE".into())),
    )))));
    for edit in [
        CtxEdit::Entities(true),
        CtxEdit::AddCustom,
        CtxEdit::Custom("mine".into()),
        CtxEdit::AddOk,
        CtxEdit::Title("Mine".into()),
        CtxEdit::Ok,
    ] {
        let _ = app.update_cui_editor(Msg::Ctx(edit));
    }
    let draft = app
        .cui_editor
        .as_ref()
        .and_then(|s| s.draft.as_ref())
        .expect("open");
    let partial = &draft.cui.partials()[0];
    let menu = partial
        .shortcut_menu("cmMine")
        .expect("in the partial file");
    assert_eq!(menu.aliases, ["mine"]);
    assert!(draft.cui.user().shortcut_menu("cmMine").is_none());
    // Picked in the tree, under its file.
    let picked = app.cui_editor.as_ref().and_then(|s| s.menu.clone());
    assert_eq!(picked, Some(("MINE:cmMine".to_string(), Vec::new())));
}

// ── Grip menu ─────────────────────────────────────────────────────

/// A drawing with one line, selected, its start grip hot at the origin.
fn grip_app() -> (OpenCADStudio, Handle) {
    use document::{entities::Line, types::Vector3, EntityType};
    let mut app = app();
    app.snapper.snap_enabled = false;
    app.snapper.grid_snap_on = false;
    app.snapper.otrack_enabled = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;
    let handle = app.tabs[0]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        )));
    app.tabs[0]
        .scene
        .session
        .selection_set
        .selected
        .insert(handle);
    app.refresh_selected_grips();
    app.tabs[0].active_grip = Some(crate::scene::pick::grip::GripEdit::single(
        handle,
        0,
        false,
        DVec3::ZERO,
    ));
    (app, handle)
}

fn move_cursor_to(app: &mut OpenCADStudio, world: DVec3) {
    let cursor = app.tabs[0]
        .scene
        .view_state
        .camera
        .borrow()
        .project(
            world,
            iced::Rectangle::with_size(iced::Size::new(800.0, 600.0)),
        )
        .unwrap();
    let _ = app.on_viewport_move(Point::new(cursor.x, cursor.y));
}

fn line_start(app: &OpenCADStudio, handle: Handle) -> (f64, f64) {
    match app.tabs[0].scene.session.document.get_entity(handle) {
        Some(document::EntityType::Line(l)) => (l.start.x, l.start.y),
        other => panic!("{other:?}"),
    }
}

#[test]
fn rmb_on_hot_grip_opens_grip_menu() {
    with_stack(|| {
        let (mut app, _) = grip_app();
        right_click(&mut app);
        assert!(menu_open(&app));
        let acts = menu_actions(&app);
        assert_eq!(acts[0], MenuAction::Enter);
        assert!(acts.contains(&MenuAction::Grip(GripMenuCmd::Move)));
        assert!(acts.contains(&MenuAction::Grip(GripMenuCmd::Exit)));
        assert!(
            app.tabs[0].active_grip.is_some(),
            "the grip stays hot under the menu"
        );
    });
}

#[test]
fn grip_menu_move_dispatches_move_with_grip_base() {
    with_stack(|| {
        let (mut app, _) = grip_app();
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Grip(GripMenuCmd::Move),
        )));
        assert!(!menu_open(&app));
        assert!(app.tabs[0].active_grip.is_none());
        assert_eq!(active(&app), Some("MOVE"));
        let prompt = app.tabs[0]
            .active_cmd
            .as_ref()
            .map(|c| c.prompt())
            .unwrap_or_default();
        let base_prompt = crate::tr!("command-move", "base", count = 1i64);
        assert_ne!(prompt, base_prompt, "base already consumed");
        assert_eq!(app.point_input.last_point, Some(DVec3::ZERO));
    });
}

#[test]
fn grip_menu_exit_restores_original_geometry() {
    with_stack(|| {
        let (mut app, handle) = grip_app();
        move_cursor_to(&mut app, DVec3::new(3.0, 4.0, 0.0));
        let (x, y) = line_start(&app, handle);
        assert!(
            (x - 3.0).abs() < 1e-3 && (y - 4.0).abs() < 1e-3,
            "drag applied"
        );
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Grip(GripMenuCmd::Exit),
        )));
        assert!(app.tabs[0].active_grip.is_none());
        let (x, y) = line_start(&app, handle);
        assert!(
            x.abs() < 1e-9 && y.abs() < 1e-9,
            "Exit restores the original"
        );
    });
}

#[test]
fn grip_menu_undo_snaps_back_but_stays_hot() {
    with_stack(|| {
        let (mut app, handle) = grip_app();
        move_cursor_to(&mut app, DVec3::new(3.0, 4.0, 0.0));
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Grip(GripMenuCmd::Undo),
        )));
        let (x, y) = line_start(&app, handle);
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9);
        let grip = app.tabs[0].active_grip.as_ref().expect("grip still hot");
        assert_eq!(grip.last_world, grip.origin_world);
    });
}

#[test]
fn grip_menu_copy_leaves_original_and_adds_copy() {
    with_stack(|| {
        let (mut app, handle) = grip_app();
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Grip(GripMenuCmd::CopyToggle),
        )));
        assert!(app.tabs[0].grip_copy);
        move_cursor_to(&mut app, DVec3::new(3.0, 4.0, 0.0));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let lines: Vec<(f64, f64)> = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Line(l) => Some((l.start.x, l.start.y)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        let (x, y) = line_start(&app, handle);
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9, "original untouched");
        assert!(lines
            .iter()
            .any(|&(x, y)| (x - 3.0).abs() < 1e-3 && (y - 4.0).abs() < 1e-3));
        assert!(
            app.tabs[0].active_grip.is_some(),
            "grip re-armed for the next copy"
        );
        // One undo step removes the copy again.
        app.undo_steps(1);
        let count = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, document::EntityType::Line(_)))
            .count();
        assert_eq!(count, 1);
    });
}

#[test]
fn grip_menu_base_point_rebases_without_placing() {
    with_stack(|| {
        let (mut app, handle) = grip_app();
        right_click(&mut app);
        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(
            MenuAction::Grip(GripMenuCmd::BasePoint),
        )));
        assert!(app.tabs[0].grip_base_pending);
        move_cursor_to(&mut app, DVec3::new(1.0, 1.0, 0.0));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let grip = app.tabs[0].active_grip.as_ref().expect("grip still hot");
        assert_eq!(grip.origin_world, grip.last_world);
        assert!(!app.tabs[0].grip_base_pending);
        let (x, y) = line_start(&app, handle);
        assert!((x - 1.0).abs() < 1e-3 && (y - 1.0).abs() < 1e-3);
    });
}
