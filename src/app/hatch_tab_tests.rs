//! The ribbon's Hatch tab, and the switches for the floating Hatch and Table
//! Cell panels.
use super::OpenCADStudio;
use crate::modules::draw::draw::hatch::HatchFill;
use crate::ui::messages::PanelsMsg;
use crate::ui::ribbon::hatch_tab::lit;
use crate::ui::window::hatch_panel::kind_code;

fn hatching() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update(super::Message::Command("HATCH".into()));
    app.sync_hatch_ribbon(false);
    app
}

fn tool(app: &mut OpenCADStudio, action: &str) {
    let _ = app.dispatch_command(&format!("_HATCHTAB {action}"));
    app.sync_hatch_ribbon(false);
}

fn shown(app: &OpenCADStudio) -> bool {
    app.ribbon.tab_state("hatch_editor") == ("hatch_editor", true)
}

#[test]
fn the_hatch_tab_shows_while_a_hatch_is_made() {
    let mut app = hatching();
    assert!(shown(&app));
    tool(&mut app, "CANCEL");
    assert!(app.running_hatch_settings().is_none(), "Cancel ends HATCH");
    assert!(!shown(&app));
}

#[test]
fn the_hatch_tab_tools_change_the_running_hatch() {
    let mut app = hatching();
    for kind in [0u8, 1, 2, 3] {
        tool(&mut app, &format!("KIND {kind}"));
        let settings = app.running_hatch_settings().expect("HATCH still runs");
        assert_eq!(kind_code(&settings.fill), kind);
        for other in [0u8, 1, 2, 3] {
            assert_eq!(lit(&format!("_HATCHTAB KIND {other}")), other == kind);
        }
    }
    assert!(!lit("_HATCHTAB DOUBLE"));
    tool(&mut app, "DOUBLE");
    assert!(lit("_HATCHTAB DOUBLE"));
    assert!(matches!(
        app.running_hatch_settings().unwrap().fill,
        HatchFill::User { double: true, .. }
    ));
    for action in ["ANNOTATIVE", "ASSOCIATIVE", "SEPARATE", "KEEP"] {
        let id = format!("_HATCHTAB {action}");
        let before = lit(&id);
        tool(&mut app, action);
        assert_eq!(lit(&id), !before, "{action}");
    }
}

/// The picker opens under the ribbon's swatch or in the floating panel, never
/// in both, and a picked pattern closes it.
#[test]
fn the_tab_opens_its_own_pattern_picker() {
    use crate::ui::window::hatch_panel::HatchPanelMsg as M;
    let mut app = hatching();
    tool(&mut app, "KIND 2");
    let _ = app.update(super::Message::HatchPanel(M::TabPatternPicker));
    let drafts = &app.hatch_ui.hatch_drafts;
    assert!(drafts.pattern_picker.is_some() && drafts.picker_on_tab);
    let _ = app.update(super::Message::HatchPanel(M::Pattern("ANSI37".into())));
    assert!(app.hatch_ui.hatch_drafts.pattern_picker.is_none());
    assert!(matches!(
        app.running_hatch_settings().unwrap().fill,
        HatchFill::Pattern(name) if name == "ANSI37"
    ));
    let _ = app.update(super::Message::HatchPanel(M::PatternPicker));
    let drafts = &app.hatch_ui.hatch_drafts;
    assert!(drafts.pattern_picker.is_some() && !drafts.picker_on_tab);
}

#[test]
fn the_floating_hatch_panel_stands_in_for_a_hatch_tab_that_does_not_show() {
    let mut app = hatching();
    assert!(!app.hatch_panel_visible(), "the tab has the same settings (#6243)");
    app.prefs.ribbon_closed = true;
    assert!(app.hatch_panel_visible());
    app.prefs.ribbon_closed = false;
    app.clean_screen_saved.clean_screen = true;
    assert!(app.hatch_panel_visible());
    app.clean_screen_saved.clean_screen = false;
    app.theme.model_space.hatch_dialog_mode = 1;
    assert!(app.hatch_panel_visible());
}

#[test]
fn the_hatch_panel_button_hides_and_shows_the_floating_panel() {
    let mut app = hatching();
    assert!(!app.hatch_panel_visible() && !lit("_HATCHTAB PANEL"));
    tool(&mut app, "PANEL");
    assert!(app.hatch_panel_visible() && lit("_HATCHTAB PANEL"));
    tool(&mut app, "PANEL");
    assert!(!app.hatch_panel_visible() && !lit("_HATCHTAB PANEL"));
    assert!(app.running_hatch_settings().is_some(), "HATCH still runs");
    assert!(shown(&app), "the tab stays");
    tool(&mut app, "PANEL");
    assert!(app.hatch_panel_visible() && lit("_HATCHTAB PANEL"));
}

#[test]
fn the_table_cell_panel_is_off_until_switched_on_and_is_remembered() {
    let mut app = OpenCADStudio::new_for_test();
    assert!(!app.panels_shown.show_table_cell_panel);
    let _ = app.update(super::Message::Panels(PanelsMsg::ToggleTableCellPanel));
    assert!(app.panels_shown.show_table_cell_panel);
    let config = app.current_config();
    let mut next = OpenCADStudio::new_for_test();
    next.apply_config(config);
    assert!(next.panels_shown.show_table_cell_panel);
}

/// Two closed squares side by side, seen from above in an 800 x 600 view.
fn two_squares() -> (OpenCADStudio, Vec<document::Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.snapper.snap_enabled = false;
    app.snapper.grid_snap_on = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let squares = [0.0, 20.0].map(|x| {
        let mut square = document::entities::LwPolyline::new();
        for (dx, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
            square.add_point(document::types::Vector2::new(x + dx, y));
        }
        square.is_closed = true;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::LwPolyline(square))
    });
    let _ = app.dispatch_command("ZOOM");
    let _ = app.automation_op(r#"{"op":"run","cmd":"ZOOM E"}"#);
    (app, squares.to_vec())
}

pub(in crate::app) fn click(app: &mut OpenCADStudio, x: f64, y: f64) {
    hover(app, x, y);
    let _ = app.on_viewport_left_press();
    let _ = app.on_viewport_left_release();
    app.sync_hatch_ribbon(false);
}

fn hover(app: &mut OpenCADStudio, x: f64, y: f64) {
    let i = app.active_tab;
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let at = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(x, y, 0.0), bounds)
        .expect("in view");
    let _ = app.on_viewport_move(iced::Point::new(at.x, at.y));
}

fn hatches(app: &OpenCADStudio) -> Vec<document::entities::Hatch> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Hatch(hatch) => Some((**hatch).clone()),
            _ => None,
        })
        .collect()
}

/// The handles of the objects that bound `hatch`.
fn bounded_by(hatch: &document::entities::Hatch) -> Vec<document::Handle> {
    hatch
        .paths
        .iter()
        .flat_map(|path| path.boundary_handles.iter().copied())
        .collect()
}

#[test]
fn pick_points_hatches_the_area_clicked() {
    for first in ["METHOD 0", "METHOD 1"] {
        let (mut app, squares) = two_squares();
        let _ = app.dispatch_command("HATCH");
        app.sync_hatch_ribbon(false);
        tool(&mut app, first);
        tool(&mut app, "METHOD 0");
        click(&mut app, 25.0, 5.0);
        tool(&mut app, "OK");
        let made = hatches(&app);
        assert_eq!(made.len(), 1, "{first}");
        assert_eq!(bounded_by(&made[0]), vec![squares[1]], "{first}");
    }
}

/// Pick Points and Select did nothing while a hatch was edited; they add
/// the areas picked to the hatch, which keeps its own (#5376). The tab stays
/// with what was changed on it, the way of picking stays until another is
/// chosen, and the area shows before it is added (#6410).
#[test]
fn pick_points_and_select_add_a_boundary_to_an_edited_hatch() {
    use crate::ui::window::hatch_panel::HatchPanelMsg as M;
    for method in ["METHOD 0", "METHOD 1"] {
        let (mut app, squares) = two_squares();
        let handle = first_square_hatched(&mut app);
        let i = app.active_tab;
        let _ = app.dispatch_command("HATCHEDIT");
        app.sync_hatch_ribbon(false);
        let on = |method: &str| lit(&format!("_HATCHTAB {method}"));
        assert!(shown(&app) && !on("METHOD 0"));
        let _ = app.update(super::Message::HatchPanel(M::Pattern("ANSI37".into())));
        tool(&mut app, method);
        assert!(shown(&app) && on(method), "{method}");
        let area = |app: &OpenCADStudio| {
            let fills = &app.tabs[i].scene.previews.preview_hatches;
            fills.iter().map(|fill| fill.boundary.len()).sum::<usize>()
        };
        let before = area(&app);
        let at = if method == "METHOD 0" { 25.0 } else { 20.0 };
        click(&mut app, at, 5.0);
        assert!(shown(&app) && on(method), "{method} stays chosen");
        assert!(area(&app) > before, "{method}: the picked area shows");
        assert_eq!(bounded_by(&hatches(&app)[0]), vec![squares[0]], "{method}: not written yet");
        let _ = app.on_command_submit();
        let made = hatches(&app);
        assert_eq!((made.len(), made[0].common.handle), (1, handle), "{method}");
        assert_eq!(bounded_by(&made[0]), vec![squares[0], squares[1]], "{method}");
        assert_eq!(made[0].pattern.name, "ANSI37", "{method}");
        assert!(app.tabs[i].active_cmd.is_none(), "{method}");
        // The settings and the area are one step to undo.
        let _ = app.dispatch_command("U");
        assert_eq!(bounded_by(&hatches(&app)[0]), vec![squares[0]], "{method}");
        assert_ne!(hatches(&app)[0].pattern.name, "ANSI37", "{method}");
    }
}

/// A pick with no boundary around it shows the warning HATCH shows, and the
/// pick goes on (#6410). Remove boundaries keeps the tab too, and what was
/// added before.
#[test]
fn a_missed_pick_warns_and_removing_goes_with_adding() {
    let (mut app, squares) = two_squares();
    first_square_hatched(&mut app);
    let i = app.active_tab;
    let _ = app.dispatch_command("HATCHEDIT");
    app.sync_hatch_ribbon(false);
    tool(&mut app, "METHOD 0");
    click(&mut app, 15.0, 5.0);
    if app.lifecycle.headless {
        assert!(app.hatch_ui.hatch_boundary_warning.is_none());
    } else {
        assert!(app.hatch_ui.hatch_boundary_warning.is_some());
        app.close_active_modal();
    }
    assert!(shown(&app) && lit("_HATCHTAB METHOD 0"));
    click(&mut app, 25.0, 5.0);
    tool(&mut app, "REMOVE");
    assert!(shown(&app) && !lit("_HATCHTAB METHOD 0"));
    click(&mut app, 0.0, 5.0);
    tool(&mut app, "OK");
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(bounded_by(&hatches(&app)[0]), vec![squares[1]]);
}

/// The hatch keeps its last boundary, and the pick that asked for it says so
/// at once (#6513); it takes no boundary added later either.
#[test]
fn a_pick_of_the_last_boundary_says_why_it_stays() {
    let (mut app, squares) = two_squares();
    first_square_hatched(&mut app);
    let _ = app.dispatch_command("HATCHEDIT");
    app.sync_hatch_ribbon(false);
    tool(&mut app, "REMOVE");
    app.command_line.last_error = None;
    click(&mut app, 0.0, 5.0);
    let error = app.command_line.last_error.clone().unwrap_or_default();
    assert!(error.contains("keeps at least one boundary"), "{error}");
    tool(&mut app, "METHOD 0");
    click(&mut app, 25.0, 5.0);
    tool(&mut app, "OK");
    assert_eq!(bounded_by(&hatches(&app)[0]), squares);
}

/// A hatch in the first square, selected.
fn first_square_hatched(app: &mut OpenCADStudio) -> document::Handle {
    let _ = app.dispatch_command("HATCH");
    app.sync_hatch_ribbon(false);
    tool(app, "METHOD 0");
    click(app, 5.0, 5.0);
    tool(app, "OK");
    let i = app.active_tab;
    let handle = hatches(app)[0].common.handle;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
    handle
}

/// A selected hatch shows the tab with its own values; the first change
/// starts its edit, and Cancel or another selection takes the tab away (#6173).
#[test]
fn a_selected_hatch_shows_the_tab_and_a_change_edits_it() {
    let (mut app, squares) = two_squares();
    let _ = app.dispatch_command("HATCH");
    app.sync_hatch_ribbon(false);
    tool(&mut app, "KIND 2");
    tool(&mut app, "METHOD 0");
    click(&mut app, 5.0, 5.0);
    tool(&mut app, "OK");
    let i = app.active_tab;
    let made = hatches(&app)[0].clone();
    app.tabs[i].scene.session.deselect_all();
    app.sync_hatch_ribbon(false);
    assert!(!shown(&app));
    app.tabs[i].scene.select_entity(made.common.handle, true);
    app.sync_hatch_ribbon(false);
    assert!(shown(&app) && app.tabs[i].active_cmd.is_none());
    app.sync_hatch_ribbon(true);
    assert!(!shown(&app), "an editor of its own holds the ribbon");
    // Two objects are no hatch to edit.
    app.tabs[i].scene.select_entity(squares[1], false);
    app.sync_hatch_ribbon(false);
    assert!(!shown(&app));
    app.tabs[i].scene.select_entity(made.common.handle, true);
    app.sync_hatch_ribbon(false);
    tool(&mut app, "CANCEL");
    assert!(app.tabs[i].scene.session.selection_set.selected.is_empty() && !shown(&app));
    // A change starts HATCHEDIT with that change; OK writes it.
    app.tabs[i].scene.select_entity(made.common.handle, true);
    app.sync_hatch_ribbon(false);
    use crate::ui::window::hatch_panel::HatchPanelMsg as M;
    let _ = app.update(super::Message::HatchPanel(M::Pattern("ANSI37".into())));
    assert!(app.running_hatch_settings().is_some() && shown(&app));
    tool(&mut app, "OK");
    assert_eq!(hatches(&app)[0].pattern.name, "ANSI37");
    // What was typed for a cancelled edit does not stay in the boxes (#6370).
    app.tabs[i].scene.select_entity(made.common.handle, true);
    let _ = app.update(super::Message::HatchPanel(M::Scale("7".into())));
    assert!(app.hatch_ui.hatch_drafts.scale.is_some());
    let _ = app.feed_command(crate::command::StepInput::Escape);
    app.sync_hatch_ribbon(false);
    assert!(app.hatch_ui.hatch_drafts.scale.is_none());
}

/// The options of the grip in the middle of a hatch follow the cursor, as
/// those of other grips do (#6176).
#[test]
fn the_middle_grip_of_a_hatch_sets_origin_angle_and_scale_with_the_cursor() {
    use crate::entities::traits::EntityTypeOps;
    use crate::scene::model::object::GripMenuAction as A;
    for (action, at) in [(A::OriginPoint, [7.0, 6.0]), (A::HatchAngle, [5.0, 9.0]), (A::HatchScale, [7.5, 7.5])] {
        let (mut app, _) = two_squares();
        let _ = app.dispatch_command("HATCH");
        app.sync_hatch_ribbon(false);
        tool(&mut app, "KIND 2");
        tool(&mut app, "METHOD 0");
        click(&mut app, 5.0, 5.0);
        tool(&mut app, "OK");
        let i = app.active_tab;
        let before = hatches(&app)[0].clone();
        let handle = before.common.handle;
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(handle, true);
        app.refresh_selected_grips();
        let items = document::EntityType::Hatch(Box::new(before.clone())).grip_menu(0);
        let index = items.iter().position(|item| item.action == action).unwrap();
        app.grip_edit.grip_popup = Some(crate::app::GripPopup {
            handle,
            grip_id: 0,
            anchor: iced::Point::ORIGIN,
            items,
            selected: index,
            pinned: true,
        });
        let _ = app.on_grip_menu_pick(index);
        assert!(app.tabs[i].active_grip.is_some(), "{action:?}");
        // The fill drawn while the cursor moves is the one a click makes.
        let families = |app: &OpenCADStudio| -> Vec<String> {
            let fills = &app.tabs[i].scene.previews.preview_hatches;
            fills.iter().map(|fill| format!("{:?} {:?}", fill.pattern, (fill.angle_offset, fill.scale))).collect()
        };
        hover(&mut app, 6.0, 7.0);
        let first = families(&app);
        hover(&mut app, at[0], at[1]);
        let shown = families(&app);
        assert_eq!((first.len(), shown.len()), (1, 1), "{action:?}: one fill follows");
        assert_ne!(first, shown, "{action:?}: it changes with the cursor");
        click(&mut app, at[0], at[1]);
        assert!(app.tabs[i].active_grip.is_none(), "{action:?}: one click sets it");
        let after = hatches(&app)[0].clone();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
        let origin = after.pattern_origin();
        match action {
            A::OriginPoint => assert!(near(origin.x, 7.0) && near(origin.y, 6.0), "{origin:?}"),
            A::HatchAngle => assert!(near(after.pattern_angle.to_degrees(), 90.0)),
            // Half way to the corner: half the scale.
            _ => assert!(near(after.pattern_scale, before.pattern_scale * 0.5)),
        }
        app.undo_active_tab();
        assert_eq!(hatches(&app)[0].pattern, before.pattern, "{action:?}: one undo");
    }
}

/// The second square hatched on its own, with lines no catalogue has, on
/// layer 0 in red.
fn second_square_hatched(app: &mut OpenCADStudio) -> document::Handle {
    let i = app.active_tab;
    let first = hatches(app)[0].common.handle;
    app.tabs[i].scene.session.deselect_all();
    let _ = app.dispatch_command("HATCH");
    app.sync_hatch_ribbon(false);
    tool(app, "METHOD 0");
    click(app, 25.0, 5.0);
    tool(app, "OK");
    let mut second = hatches(app).into_iter().find(|hatch| hatch.common.handle != first).unwrap();
    let handle = second.common.handle;
    second.is_solid = false;
    second.pattern = document::entities::HatchPattern::new("SITE_ONLY");
    second.pattern.add_line(document::entities::HatchPatternLine {
        angle: 0.0,
        // A pattern is picked on its lines: one runs through (25, 5).
        base_point: document::types::Vector2::new(0.0, 5.0),
        offset: document::types::Vector2::new(0.0, 1.5),
        dash_lengths: Vec::new(),
    });
    second.common.color = document::types::Color::Index(1);
    app.tabs[i].scene.update_entity(document::EntityType::Hatch(Box::new(second)));
    handle
}

fn select(app: &mut OpenCADStudio, handles: &[document::Handle]) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    for handle in handles {
        app.tabs[i].scene.select_entity(*handle, false);
    }
    app.sync_hatch_ribbon(false);
}

/// Match Properties works on an existing hatch too, also with a pattern only
/// the other hatch knows; the boundary stays (#6522).
#[test]
fn match_properties_takes_the_look_of_another_hatch() {
    let (mut app, squares) = two_squares();
    let first = first_square_hatched(&mut app);
    let second = second_square_hatched(&mut app);
    select(&mut app, &[first]);
    assert!(crate::ui::ribbon::widgets::tool_enabled("_HATCHTAB INHERIT"));
    tool(&mut app, "INHERIT");
    click(&mut app, 25.0, 5.0);
    let picked_by_click = app.running_hatch_settings();
    tool(&mut app, "CANCEL");
    select(&mut app, &[first]);
    tool(&mut app, "INHERIT");
    let _ = app.feed_command(crate::command::StepInput::EntityPick(second, glam::DVec3::ZERO));
    app.sync_hatch_ribbon(false);
    assert_eq!(app.running_hatch_settings(), picked_by_click);
    assert!(shown(&app), "the edit goes on");
    tool(&mut app, "OK");
    let hatch = hatches(&app).into_iter().find(|hatch| hatch.common.handle == first).unwrap();
    assert_eq!(hatch.pattern.name, "SITE_ONLY");
    assert_eq!(hatch.pattern.lines.len(), 1);
    assert!(!hatch.is_solid);
    assert_eq!(hatch.common.color, document::types::Color::Index(1));
    assert_eq!(bounded_by(&hatch), vec![squares[0]], "it follows its own square");
}

/// Separate on an existing hatch splits it at once, and says so when there is
/// nothing to split; no command stays open (#6523).
#[test]
fn separate_splits_a_selected_hatch_at_once() {
    let (mut app, _) = two_squares();
    let first = first_square_hatched(&mut app);
    let i = app.active_tab;
    select(&mut app, &[first]);
    tool(&mut app, "SEPARATE");
    assert!(app.tabs[i].active_cmd.is_none(), "one area: nothing runs on");
    assert_eq!(hatches(&app).len(), 1);

    let second = second_square_hatched(&mut app);
    select(&mut app, &[first, second]);
    let _ = app.dispatch_command("HATCHMERGE");
    assert_eq!(hatches(&app).len(), 1);
    select(&mut app, &[first]);
    tool(&mut app, "SEPARATE");
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(hatches(&app).len(), 2);
}

/// The first hatch selected gives the properties, and one undo brings the
/// others back (#6524).
#[test]
fn hatchmerge_keeps_the_first_hatch_selected() {
    let (mut app, squares) = two_squares();
    let first = first_square_hatched(&mut app);
    let second = second_square_hatched(&mut app);
    let i = app.active_tab;
    select(&mut app, &[second, first]);
    let _ = app.dispatch_command("HATCHMERGE");
    let merged = hatches(&app);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].common.handle, second);
    assert_eq!(merged[0].pattern.name, "SITE_ONLY");
    let mut followed = bounded_by(&merged[0]);
    followed.sort();
    assert_eq!(followed, squares);
    assert!(app.tabs[i].active_cmd.is_none());
    app.undo_steps(1);
    assert_eq!(hatches(&app).len(), 2);
}
