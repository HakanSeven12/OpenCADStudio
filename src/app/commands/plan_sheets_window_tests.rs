use super::*;
use crate::modules::layout::plan_sheets::Settings;
use crate::ui::command_line::CommandLineMsg;
use document::entities::Viewport;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_session::view_templates as templates;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    app
}

/// A new drawing with the window open.
fn app() -> OpenCADStudio {
    let mut app = new_app();
    open_window(&mut app);
    app
}

fn open_window(app: &mut OpenCADStudio) {
    let _ = app.run_command_line("PLANSHEETS");
    assert_eq!(app.active_modal, Some(ModalKind::PlanSheets));
}

fn send(app: &mut OpenCADStudio, message: PlanSheetsMsg) {
    let _ = app.update(Message::PlanSheets(message));
}

fn point(app: &mut OpenCADStudio, answer: &str) {
    app.command_line.input = answer.to_string();
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn pick(app: &mut OpenCADStudio, first: &str, opposite: &str) {
    send(app, PlanSheetsMsg::PickArea);
    assert_eq!(app.active_modal, None, "the drawing is free for the pick");
    point(app, first);
    point(app, opposite);
}

/// Fills in a set of 2 x 2 sheets over 700 x 500 mm at 1:1.
fn fill(app: &mut OpenCADStudio) {
    pick(app, "0,0", "700,500");
    for message in [
        PlanSheetsMsg::Width("420".into()),
        PlanSheetsMsg::Height("297".into()),
        PlanSheetsMsg::Scale("1:1".into()),
        PlanSheetsMsg::Margin(0, "10".into()),
        PlanSheetsMsg::Margin(1, "10".into()),
        PlanSheetsMsg::Margin(2, "10".into()),
        PlanSheetsMsg::Margin(3, "10".into()),
        PlanSheetsMsg::Overlap("20".into()),
    ] {
        send(app, message);
    }
}

fn state(app: &OpenCADStudio) -> &State {
    &app.dialogs.plan_sheets.as_ref().expect("no window").state
}

fn doc_mut(app: &mut OpenCADStudio) -> &mut document::Document {
    let i = app.active_tab;
    &mut app.tabs[i].scene.session.document
}

/// The name of each set and its settings, as the drawing has them.
fn sets(app: &OpenCADStudio) -> Vec<(String, Settings)> {
    drawing(&app.tabs[app.active_tab].scene).sets
}

/// The viewports of the sheets, in the order they were made.
fn viewports(app: &OpenCADStudio) -> Vec<Viewport> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let mut found: Vec<Viewport> = doc
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport) if viewport.status.locked => Some((**viewport).clone()),
            _ => None,
        })
        .collect();
    found.sort_by_key(|viewport| viewport.common.handle);
    found
}

/// A template with the scale `scale`, by its id.
fn template(app: &mut OpenCADStudio, name: &str, scale: Option<&str>) -> i64 {
    let id = templates::new_id();
    let doc = doc_mut(app);
    let mut all = templates::templates(doc);
    all.push(templates::ViewTemplate {
        id,
        name: name.into(),
        scale: scale.map(str::to_string),
        rules: Vec::new(),
    });
    templates::store(doc, &all);
    id
}

fn followed(app: &OpenCADStudio, viewport: Handle) -> Option<i64> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    templates::link_of(doc, viewport).map(|link| link.template)
}

#[test]
fn the_window_makes_a_new_set() {
    let mut app = app();
    let missing = state(&app).request().unwrap_err();
    assert!(missing.contains("Pick the plan area"), "{missing}");
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::Name("  Ground ".into()));
    let (_, grid) = state(&app).request().unwrap();
    assert_eq!((grid.columns, grid.rows), (2, 2));

    send(&mut app, PlanSheetsMsg::Apply);

    assert_eq!(app.active_modal, None);
    assert!(app.dialogs.plan_sheets.is_none());
    let sets = sets(&app);
    let (name, settings) = &sets[0];
    assert_eq!((sets.len(), name.as_str()), (1, "Ground"));
    assert_eq!(settings.paper, DVec2::new(420.0, 297.0));
    assert_eq!(settings.margins.sides(), [10.0; 4]);
    assert_eq!(settings.overlap, 20.0);
    assert_eq!(settings.scale, "1:1");
    assert_eq!(viewports(&app).len(), 4);
    let history = app.command_line.history_plain_text();
    assert!(history.contains("Ground 01 to Ground 04"), "{history}");
}

#[test]
fn the_window_has_a_margin_for_each_side() {
    let mut app = app();
    fill(&mut app);
    let sides = [21.0, 12.0, 5.0, 60.0];
    for (side, margin) in sides.iter().enumerate() {
        send(&mut app, PlanSheetsMsg::Margin(side, margin.to_string()));
    }
    send(&mut app, PlanSheetsMsg::Apply);
    assert_eq!(sets(&app)[0].1.margins.sides(), sides);
    // It shows them again for a change.
    open_window(&mut app);
    let name = sets(&app)[0].0.clone();
    send(&mut app, PlanSheetsMsg::Set(Some(name)));
    let (request, _) = state(&app).request().unwrap();
    assert_eq!(request.settings.margins.sides(), sides);
}

#[test]
fn a_set_made_in_the_window_is_one_undo_step() {
    let mut app = app();
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::Apply);
    assert_eq!(viewports(&app).len(), 4);
    app.undo_active_tab();
    assert!(viewports(&app).is_empty() && sets(&app).is_empty());
}

#[test]
fn a_picked_area_comes_back_and_a_cancelled_pick_keeps_the_one_before() {
    let mut app = app();
    send(&mut app, PlanSheetsMsg::Name("Ground".into()));
    pick(&mut app, "100,200", "500,800");
    let picked = |app: &OpenCADStudio| {
        assert_eq!(app.active_modal, Some(ModalKind::PlanSheets));
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let settings = state(app).settings();
        (settings.centre, settings.size)
    };
    let area = (DVec2::new(300.0, 500.0), DVec2::new(400.0, 600.0));
    assert_eq!(picked(&app), area);

    // Escape after the first corner, then Enter in place of a corner.
    send(&mut app, PlanSheetsMsg::PickArea);
    point(&mut app, "0,0");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert_eq!(picked(&app), area);
    send(&mut app, PlanSheetsMsg::PickArea);
    point(&mut app, "");
    assert_eq!(picked(&app), area);

    send(&mut app, PlanSheetsMsg::Scale("1:5".into()));
    assert_eq!(state(&app).request().unwrap().0.set, "Ground");
}

/// The turn belongs to the corners, not to the view the window comes back in.
#[test]
fn the_area_has_the_turn_of_the_view_it_was_picked_in() {
    let mut command = PlanSheetsCommand::pick_area(std::f64::consts::FRAC_PI_2);
    let _ = command.on_point(DVec3::ZERO);
    let crate::command::CmdResult::Dispatch(line) =
        command.on_point(DVec3::new(-200.0, 100.0, 0.0))
    else {
        panic!("not handed back");
    };
    let mut app = app();
    let _ = app.run_command_line(&line);
    let settings = state(&app).settings();
    assert_eq!(settings.twist, std::f64::consts::FRAC_PI_2);
    assert!((settings.size - DVec2::new(100.0, 200.0)).length() < 1e-9);
}

#[test]
fn an_area_picked_in_another_drawing_is_not_taken() {
    let mut app = app();
    let other = crate::app::tab_document::DocumentTab::new_drawing(99);
    app.tabs.push(other);
    app.active_tab = app.tabs.len() - 1;
    let _ = app.run_command_line(&format!("{AREA_PICKED}1 2 3 4 0"));
    assert_eq!(state(&app).settings().size, DVec2::ZERO);
    send(&mut app, PlanSheetsMsg::Name("Other".into()));
    app.active_tab = 0;
    fill(&mut app);
    assert_eq!(state(&app).request().unwrap().0.set, "Plan");
}

#[test]
fn the_window_changes_a_set() {
    let mut app = app();
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::Apply);
    let first = viewports(&app)[0].common.handle;

    open_window(&mut app);
    send(&mut app, PlanSheetsMsg::Set(Some("Plan".into())));
    let (request, grid) = state(&app).request().unwrap();
    assert!(request.change);
    assert_eq!(request.settings, sets(&app)[0].1, "it shows the set");
    assert_eq!(grid.centres.len(), 4);
    send(&mut app, PlanSheetsMsg::Scale("1:2".into()));
    send(&mut app, PlanSheetsMsg::Apply);

    let after = viewports(&app);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].common.handle, first);
    assert_eq!(sets(&app).len(), 1);
}

#[test]
fn a_new_set_after_a_look_at_another_has_no_area_and_an_unused_name() {
    let mut app = app();
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::Apply);
    open_window(&mut app);
    send(&mut app, PlanSheetsMsg::Set(Some("Plan".into())));
    send(&mut app, PlanSheetsMsg::Set(None));
    assert_eq!(state(&app).settings().size, DVec2::ZERO);
    fill(&mut app);
    // Choosing "new" again is no other set: the picked area stays.
    send(&mut app, PlanSheetsMsg::Set(None));
    send(&mut app, PlanSheetsMsg::Scale("1:2".into()));
    let request = state(&app).request().unwrap().0;
    assert_eq!((request.set.as_str(), request.change), ("Plan 2", false));
}

#[test]
fn what_is_wrong_with_a_field_is_said_and_makes_nothing() {
    use PlanSheetsMsg::*;
    for (message, expected) in [
        (Name("  ".into()), "Enter a name"),
        (Name("a/b".into()), "cannot be part of a layout name"),
        (Width("0".into()), "is not a paper size"),
        (Height("tall".into()), "is not a paper size"),
        (Scale(" ".into()), "Enter a scale"),
        (Scale("big".into()), "is not a scale"),
        (Margin(3, "-1".into()), "is not a distance"),
        (Overlap("x".into()), "is not a distance"),
        (Margin(2, "290".into()), "no room"),
        (Scale("100:1".into()), "the most is"),
    ] {
        let mut app = app();
        fill(&mut app);
        let what = format!("{message:?}");
        send(&mut app, message);
        let error = state(&app).request().unwrap_err();
        assert!(error.contains(expected), "{what}: {error}");
        send(&mut app, Apply);
        assert_eq!(app.active_modal, Some(ModalKind::PlanSheets), "{what}");
        assert_eq!(
            app.dialog_enter_answer(ModalKind::PlanSheets).map(drop),
            None
        );
        assert!(sets(&app).is_empty(), "{what}");
    }
}

#[test]
fn an_error_of_the_drawing_stays_in_the_window_until_a_field_changes() {
    let mut app = app();
    fill(&mut app);
    let i = app.active_tab;
    app.tabs[i].scene.add_layout("Plan 03").unwrap();
    send(&mut app, PlanSheetsMsg::Apply);
    assert_eq!(app.active_modal, Some(ModalKind::PlanSheets));
    let error = state(&app).error.clone().unwrap();
    assert!(error.contains("Plan 03"), "{error}");
    assert!(viewports(&app).is_empty());
    send(&mut app, PlanSheetsMsg::Name("Ground".into()));
    assert_eq!(state(&app).error, None);
    send(&mut app, PlanSheetsMsg::Apply);
    assert_eq!(viewports(&app).len(), 4);
}

#[test]
fn a_paper_of_the_list_keeps_the_turn_and_turn_changes_it() {
    let mut app = app();
    fill(&mut app);
    let paper = |app: &OpenCADStudio| state(app).request().unwrap().0.settings.paper;
    let a1 = ocs_model::catalog::paper_catalog::resolve("A1")
        .unwrap()
        .display();
    send(&mut app, PlanSheetsMsg::Paper(a1.clone()));
    assert_eq!(paper(&app), DVec2::new(841.0, 594.0));
    send(&mut app, PlanSheetsMsg::Turn);
    assert_eq!(paper(&app), DVec2::new(594.0, 841.0));
    send(&mut app, PlanSheetsMsg::Width("300".into()));
    send(&mut app, PlanSheetsMsg::Paper(a1));
    assert_eq!(paper(&app), DVec2::new(594.0, 841.0));
}

/// The paper decides the unit of the fields, and the lengths stay.
#[test]
fn the_fields_are_in_the_unit_of_the_paper() {
    use ocs_model::catalog::paper_catalog::resolve;
    let mut app = app();
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::Margin(3, "50.8".into()));
    let read = |app: &OpenCADStudio| state(app).request().unwrap().0.settings;
    let list = |name: &str| PlanSheetsMsg::Paper(resolve(name).unwrap().display());
    send(&mut app, list("ANSI_D_(22.00_x_34.00_Inches)"));
    assert!(read(&app).paper.abs_diff_eq(DVec2::new(863.6, 558.8), 1e-6));
    // The usual 10 mm is half an inch here; the others are as long as before.
    assert!(near(read(&app).margins.sides(), [12.7, 12.7, 12.7, 50.8]));
    assert!((read(&app).overlap - 20.0).abs() < 0.01);
    send(&mut app, PlanSheetsMsg::Margin(3, "2.5".into()));
    assert!(near(read(&app).margins.sides(), [12.7, 12.7, 12.7, 63.5]));
    send(&mut app, list("A1"));
    assert_eq!(read(&app).paper, DVec2::new(841.0, 594.0));
    assert!(near(read(&app).margins.sides(), [10.0, 10.0, 10.0, 63.5]));

    // A typed unit changes it too, and leaves the field as it was typed.
    for text in ["3", "36", "36i", "36in"] {
        send(&mut app, PlanSheetsMsg::Width(text.into()));
    }
    send(&mut app, PlanSheetsMsg::Height("24".into()));
    assert!(read(&app).paper.abs_diff_eq(DVec2::new(914.4, 609.6), 1e-6));
    assert!(near(read(&app).margins.sides(), [12.7, 12.7, 12.7, 63.5]));
    // A field that does not read stays for the user.
    send(&mut app, PlanSheetsMsg::Margin(0, "a".into()));
    send(&mut app, list("A1"));
    assert!(state(&app).request().is_err());
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

/// Layout1 has the A4 page the program gives it: the drawing's unit chooses the
/// paper until the user does.
#[test]
fn a_new_drawing_in_inches_starts_on_a_paper_in_inches() {
    for (units, paper, margin) in [(1, (279.4, 215.9), 12.7), (4, (297.0, 210.0), 10.0)] {
        let mut app = new_app();
        doc_mut(&mut app).header.insertion_units = units;
        assert!(!drawing(&app.tabs[app.active_tab].scene).pages.is_empty());
        open_window(&mut app);
        pick(&mut app, "0,0", "7,5");
        send(&mut app, PlanSheetsMsg::Scale("1:1".into()));
        let settings = state(&app).request().unwrap().0.settings;
        assert!(settings.paper.abs_diff_eq(paper.into(), 1e-6), "{units}");
        assert!(near(settings.margins.sides(), [margin; 4]), "{units}");
    }
}

/// The program's page setup of the sheets is in the drawing's unit, so the
/// paper size alone brings the inches back.
#[test]
fn a_set_on_a_paper_in_inches_is_changed_in_inches() {
    use ocs_model::catalog::paper_catalog::resolve;
    let mut app = app();
    fill(&mut app);
    let ansi = resolve("ANSI_B_(11.00_x_17.00_Inches)").unwrap().display();
    send(&mut app, PlanSheetsMsg::Paper(ansi));
    send(&mut app, PlanSheetsMsg::Apply);
    let made = sets(&app);
    assert_eq!(made.len(), 1);
    open_window(&mut app);
    send(&mut app, PlanSheetsMsg::Set(Some("Plan".into())));
    let same = state(&app).request().unwrap().0.settings;
    assert!(same.paper.abs_diff_eq(made[0].1.paper, 1e-2));
    assert!(near(same.margins.sides(), made[0].1.margins.sides()));
    send(&mut app, PlanSheetsMsg::Margin(0, "1".into()));
    let changed = state(&app).request().unwrap().0.settings;
    assert_eq!(changed.margins.left, 25.4);
}

/// The usual margins change with the paper only in a new set: those of a set
/// that was made are its own.
#[test]
fn a_set_that_is_changed_keeps_its_margins_on_a_paper_in_inches() {
    use ocs_model::catalog::paper_catalog::resolve;
    let mut app = app();
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::Apply);
    let made = sets(&app)[0].1.margins.sides();
    assert!(near(made, [10.0; 4]), "{made:?}");
    open_window(&mut app);
    send(&mut app, PlanSheetsMsg::Set(Some("Plan".into())));
    let ansi = resolve("ANSI_B_(11.00_x_17.00_Inches)").unwrap().display();
    send(&mut app, PlanSheetsMsg::Paper(ansi));
    let settings = state(&app).request().unwrap().0.settings;
    assert!((settings.paper.max_element() - 431.8).abs() < 0.01);
    assert!(near(settings.margins.sides(), made));
}

/// A page of no catalogue has the unit of its page setup, whatever the drawing.
#[test]
fn an_odd_page_has_the_unit_of_its_page_setup() {
    for (code, margin) in [(0, 12.7), (1, 10.0)] {
        let mut app = new_app();
        for object in doc_mut(&mut app).objects.values_mut() {
            if let document::objects::ObjectType::Layout(layout) = object {
                if layout.name != "Model" {
                    (layout.paper_width, layout.paper_height) = (500.0, 1300.0);
                    layout.plot_paper_units = code;
                }
            }
        }
        open_window(&mut app);
        pick(&mut app, "0,0", "7,5");
        send(&mut app, PlanSheetsMsg::Scale("1:1".into()));
        let settings = state(&app).request().unwrap().0.settings;
        assert!((settings.paper.max_element() - 1300.0).abs() < 0.01);
        assert!(near(settings.margins.sides(), [margin; 4]), "{code}");
    }
}

/// With no size to read, the paper of the set says which way it is turned.
#[test]
fn a_paper_chosen_with_an_empty_width_is_turned_as_the_set() {
    for (width, height, turned) in [
        ("420", "297", (841.0, 594.0)),
        ("297", "420", (594.0, 841.0)),
    ] {
        let mut app = app();
        fill(&mut app);
        send(&mut app, PlanSheetsMsg::Width(width.into()));
        send(&mut app, PlanSheetsMsg::Height(height.into()));
        send(&mut app, PlanSheetsMsg::Apply);
        open_window(&mut app);
        send(&mut app, PlanSheetsMsg::Set(Some("Plan".into())));
        send(&mut app, PlanSheetsMsg::Width(String::new()));
        let a1 = ocs_model::catalog::paper_catalog::resolve("A1").unwrap();
        send(&mut app, PlanSheetsMsg::Paper(a1.display()));
        let paper = state(&app).request().unwrap().0.settings.paper;
        assert_eq!(paper, DVec2::from(turned));
    }
}

#[test]
fn the_viewports_follow_the_view_template_and_keep_the_scale_of_the_set() {
    let mut app = new_app();
    let plan = template(&mut app, "Floor plan", Some("1:50"));
    let free = template(&mut app, "Any scale", None);
    open_window(&mut app);
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::ViewTemplate(Some(free)));
    let scale = |app: &OpenCADStudio| state(app).request().unwrap().0.settings.scale;
    assert_eq!(scale(&app), "1:1", "a template without a scale leaves it");
    send(&mut app, PlanSheetsMsg::ViewTemplate(Some(plan)));
    assert_eq!(scale(&app), "1:50", "the scale of the template is offered");
    send(&mut app, PlanSheetsMsg::Scale("1:1".into()));
    send(&mut app, PlanSheetsMsg::Apply);

    let made = viewports(&app);
    assert_eq!(made.len(), 4);
    let i = app.active_tab;
    app.tabs[i].scene.update_view_template(plan);
    for viewport in viewports(&app) {
        assert_eq!(followed(&app, viewport.common.handle), Some(plan));
        assert!(
            (viewport.custom_scale - 1.0).abs() < 1e-9,
            "the sheets fit together at 1:1 only: {}",
            viewport.custom_scale
        );
    }
}

#[test]
fn change_gives_a_new_template_to_every_viewport_and_leaves_one_of_the_users_choice() {
    let mut app = new_app();
    let plan = template(&mut app, "Floor plan", None);
    let own = template(&mut app, "Own", None);
    open_window(&mut app);
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::ViewTemplate(Some(plan)));
    send(&mut app, PlanSheetsMsg::Apply);
    let handles: Vec<Handle> = viewports(&app).iter().map(|v| v.common.handle).collect();
    let i = app.active_tab;
    app.tabs[i].scene.link_view_template(&handles[3..], own);

    let change = |app: &mut OpenCADStudio, message| {
        open_window(app);
        send(app, PlanSheetsMsg::Set(Some("Plan".into())));
        send(app, message);
        send(app, PlanSheetsMsg::Apply);
        let follows = |handle: &Handle| followed(app, *handle);
        handles.iter().map(follows).collect::<Vec<_>>()
    };
    // The same template: only the viewport the user changed is different.
    let after = change(&mut app, PlanSheetsMsg::Margin(0, "11".into()));
    assert_eq!(after, [Some(plan), Some(plan), Some(plan), Some(own)]);
    let after = change(&mut app, PlanSheetsMsg::ViewTemplate(Some(own)));
    assert_eq!(after, [Some(own); 4]);
    let after = change(&mut app, PlanSheetsMsg::ViewTemplate(None));
    assert_eq!(after, [None; 4]);
}

/// The prompts have no question about a template: they keep the one there is.
#[test]
fn a_change_with_the_prompts_keeps_the_view_template() {
    let mut app = new_app();
    let plan = template(&mut app, "Floor plan", None);
    open_window(&mut app);
    fill(&mut app);
    send(&mut app, PlanSheetsMsg::ViewTemplate(Some(plan)));
    send(&mut app, PlanSheetsMsg::Overlap("150".into()));
    send(&mut app, PlanSheetsMsg::Apply);
    let before = viewports(&app).len();
    let _ = app.run_command_line("-PLANSHEETS");
    for answer in ["C", "Plan", "300,200", "", "", ""] {
        point(&mut app, answer);
    }
    let after = viewports(&app);
    assert!(after.len() > before, "{} sheets", after.len());
    for viewport in after {
        assert_eq!(followed(&app, viewport.common.handle), Some(plan));
    }
}

#[test]
fn in_a_layout_no_window_opens() {
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Layout1".into();
    let _ = app.run_command_line("PLANSHEETS");
    assert_eq!(app.active_modal, None);
    let history = app.command_line.history_plain_text();
    assert!(history.contains("switch to model space first"), "{history}");
}

#[test]
fn enter_makes_the_sheets_only_when_nothing_is_missing() {
    let mut app = app();
    let answer = |app: &OpenCADStudio| {
        app.dialog_enter_answer(ModalKind::PlanSheets)
            .map(|message| format!("{message:?}"))
    };
    assert_eq!(answer(&app), None);
    fill(&mut app);
    assert_eq!(answer(&app).as_deref(), Some("PlanSheets(Apply)"));
}

#[test]
fn closing_the_window_forgets_what_was_typed() {
    let mut app = app();
    fill(&mut app);
    let _ = app.update(Message::CloseModal);
    assert_eq!(app.active_modal, None);
    assert!(app.dialogs.plan_sheets.is_none());
}

// ── Title blocks of plugins ──

use crate::app::plugin_host::plugin_host_tests::sheet_setup::{
    TEST_SHEETS_MADE, TEST_SHEET_PLUGINS,
};
use crate::modules::layout::plan_sheets::TitleBlock;
use crate::ui::messages::PluginMsg;
use serde_json::{json, Value};

/// The window of a new drawing, with a plugin "one" that offers title blocks.
fn app_with_plugin() -> OpenCADStudio {
    TEST_SHEET_PLUGINS.with(|own| {
        let mut own = own.borrow_mut();
        *own = Default::default();
        own.plugins = Some(vec![("one".into(), "Plugin One".into())]);
    });
    app()
}

fn wake(app: &mut OpenCADStudio) {
    let _ = app.update(Message::Plugin(PluginMsg::SheetSetupsWake));
}

/// The plugin answers with title blocks of these ids.
fn answers(app: &mut OpenCADStudio, ids: &[&str]) {
    let one = |id: &&str| {
        json!({ "id": id, "label": id, "margins":
            { "left": 25, "right": 15, "top": 15, "bottom": 60 } })
    };
    let list = Value::Array(ids.iter().map(one).collect());
    TEST_SHEET_PLUGINS.with(|own| own.borrow_mut().answers.insert("one".into(), Ok(list)));
    wake(app);
}

/// The papers that the plugin was asked about.
fn asked() -> Vec<DVec2> {
    TEST_SHEET_PLUGINS.with(|own| own.borrow().begun.iter().map(|(_, paper)| *paper).collect())
}

fn title_block(id: &str) -> Option<TitleBlock> {
    Some(TitleBlock {
        plugin: "one".into(),
        id: id.into(),
    })
}

/// Picks "a3" for the A3 sheets of [`fill`].
fn pick_a3(app: &mut OpenCADStudio) {
    fill(app);
    answers(app, &[]);
    answers(app, &["a3"]);
    send(app, PlanSheetsMsg::TitleBlock(title_block("a3")));
    let settings = state(app).request().expect("ready").0.settings;
    assert_eq!(settings.title_block, title_block("a3"));
    assert_eq!(settings.margins.sides(), [25.0, 15.0, 15.0, 60.0]);
}

/// What the plugin was told, once it was.
type Told = std::rc::Rc<std::cell::RefCell<Option<Value>>>;

/// The plugin draws a line on each new sheet, and then answers `answer`.
fn draws(answer: Result<(), String>) -> Told {
    let told = Told::default();
    let own = told.clone();
    TEST_SHEETS_MADE.with(|act| {
        *act.borrow_mut() = Some(Box::new(move |host, plugin, request| {
            assert_eq!(plugin, "one");
            for sheet in request["sheets"].as_array().unwrap() {
                let name = sheet["layout"].as_str().unwrap().to_string();
                host.table_operation(ocs_plugin_api::host::TableOperation::LayoutSetCurrent {
                    name,
                })
                .unwrap();
                host.add_entity(EntityType::Line(document::entities::Line::from_coords(
                    0.0, 0.0, 0.0, 7.0, 7.0, 0.0,
                )));
            }
            *own.borrow_mut() = Some(request.clone());
            answer
        }));
    });
    told
}

/// The lines that [`draws`] made.
fn drawn(app: &OpenCADStudio) -> usize {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let own = |entity: &&EntityType| matches!(entity, EntityType::Line(line) if line.end.x == 7.0);
    doc.entities().filter(own).count()
}

fn layout_of(app: &OpenCADStudio, viewport: Handle) -> String {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let owner = doc.get_entity(viewport).unwrap().common().owner_handle;
    doc.objects
        .values()
        .find_map(|object| match object {
            document::objects::ObjectType::Layout(own) if own.block_record == owner => {
                Some(own.name.clone())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn an_answer_for_an_older_paper_is_dropped_and_the_plugin_is_asked_again() {
    let mut app = app_with_plugin();
    let first = asked();
    assert_eq!(first.len(), 1, "asked when the window opens");
    fill(&mut app);
    assert_eq!(asked().len(), 1, "one question at a time");
    answers(&mut app, &["old"]);
    assert_eq!(asked(), [first[0], DVec2::new(420.0, 297.0)]);
    assert!(app.sheet_setups_asked());
    send(&mut app, PlanSheetsMsg::TitleBlock(title_block("old")));
    let error = state(&app).request().unwrap_err();
    assert!(error.contains("being read"), "{error}");
    answers(&mut app, &["a3"]);
    assert!(!app.sheet_setups_asked());
    let settings = state(&app).request().unwrap().0.settings;
    assert_eq!(settings.title_block, None, "it does not fit this paper");
    // Another field asks nothing.
    send(&mut app, PlanSheetsMsg::Scale("1:2".into()));
    assert_eq!(asked().len(), 2);
}

#[test]
fn a_late_answer_is_not_shown_and_the_plugin_is_asked_again() {
    let mut app = app_with_plugin();
    fill(&mut app);
    answers(&mut app, &[]);
    send(&mut app, PlanSheetsMsg::TitleBlock(title_block("a3")));
    assert!(state(&app).request().is_err());
    let _ = app.update(Message::Plugin(PluginMsg::SheetSetupsLate(1)));
    assert!(state(&app).request().is_err(), "of an older question");
    let last = asked_number(&app);
    let _ = app.update(Message::Plugin(PluginMsg::SheetSetupsLate(last)));
    assert!(state(&app).request().is_ok());
    assert!(app.sheet_setups_asked(), "the plugin still works");
    answers(&mut app, &[]);
    assert_eq!(
        state(&app).request().unwrap().0.settings.title_block,
        title_block("a3"),
        "what came too late changes nothing"
    );
    send(&mut app, PlanSheetsMsg::Turn);
    assert_eq!(asked().last(), Some(&DVec2::new(297.0, 420.0)));
}

fn asked_number(app: &OpenCADStudio) -> u64 {
    app.plugins.sheet_questions.asked_last()
}

#[test]
fn a_closed_drawing_ends_its_question() {
    let mut app = app_with_plugin();
    let i = app.active_tab;
    app.close_active_modal();
    app.tabs[i].id = 777_777;
    answers(&mut app, &["a3"]);
    assert!(!app.sheet_setups_asked());
    open_window(&mut app);
    assert_eq!(asked().len(), 2);
}

#[test]
fn a_busy_plugin_offers_nothing_and_one_that_fails_is_named() {
    let mut app = new_app();
    TEST_SHEET_PLUGINS.with(|own| {
        let mut own = own.borrow_mut();
        *own = Default::default();
        own.plugins = Some(vec![("one".into(), "Plugin One".into())]);
        own.busy = true;
    });
    open_window(&mut app);
    fill(&mut app);
    assert!(asked().is_empty() && !app.sheet_setups_asked());
    assert!(state(&app).request().is_ok());
    let history = app.command_line.history_plain_text();
    assert!(!history.contains("error"), "{history}");

    TEST_SHEET_PLUGINS.with(|own| own.borrow_mut().busy = false);
    send(&mut app, PlanSheetsMsg::Turn);
    TEST_SHEET_PLUGINS.with(|own| {
        own.borrow_mut()
            .answers
            .insert("one".into(), Err("no folder".into()))
    });
    wake(&mut app);
    assert!(!app.sheet_setups_asked());
    let history = app.command_line.history_plain_text();
    assert!(
        history.contains("'one'") && history.contains("no folder"),
        "{history}"
    );
}

#[test]
fn the_plugin_gets_the_sheets_and_one_undo_removes_all() {
    let mut app = app_with_plugin();
    pick_a3(&mut app);
    let told = draws(Ok(()));
    send(&mut app, PlanSheetsMsg::Apply);

    assert_eq!(app.active_modal, None);
    let told = told.take().expect("the plugin was told");
    assert_eq!((&told["id"], &told["set"]), (&json!("a3"), &json!("Plan")));
    assert_eq!(told["kept"], json!([]));
    let made = viewports(&app);
    let sheets = told["sheets"].as_array().unwrap();
    assert_eq!(sheets.len(), made.len());
    for (n, (sheet, viewport)) in sheets.iter().zip(&made).enumerate() {
        let handle = viewport.common.handle;
        assert_eq!(sheet["number"], json!(n + 1));
        assert_eq!(sheet["layout"], json!(layout_of(&app, handle)));
        assert_eq!(sheet["viewport"], json!(format!("{:X}", handle.value())));
    }
    assert_eq!(drawn(&app), made.len());
    let i = app.active_tab;
    assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
    assert_eq!(sets(&app)[0].1.title_block, title_block("a3"));

    app.undo_active_tab();
    assert!(viewports(&app).is_empty() && drawn(&app) == 0);
    assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
    app.redo_active_tab();
    assert_eq!(
        (viewports(&app).len(), drawn(&app)),
        (made.len(), made.len())
    );
}

#[test]
fn a_change_tells_the_new_and_the_kept_sheets() {
    let mut app = app_with_plugin();
    pick_a3(&mut app);
    let _told = draws(Ok(()));
    send(&mut app, PlanSheetsMsg::Apply);
    let before: Vec<Handle> = viewports(&app)
        .iter()
        .map(|own| own.common.handle)
        .collect();

    open_window(&mut app);
    send(&mut app, PlanSheetsMsg::Set(Some("Plan".into())));
    answers(&mut app, &[]);
    answers(&mut app, &["a3"]);
    assert_eq!(
        state(&app).request().unwrap().0.settings.title_block,
        title_block("a3")
    );
    send(&mut app, PlanSheetsMsg::Scale("2:1".into()));
    let told = draws(Ok(()));
    send(&mut app, PlanSheetsMsg::Apply);
    let told = told.take().expect("the plugin was told");
    let numbers = |list: &Value| -> Vec<u64> {
        let list = list.as_array().unwrap().iter();
        list.map(|sheet| sheet["number"].as_u64().unwrap())
            .collect()
    };
    let (kept, all) = (before.len() as u64, viewports(&app).len() as u64);
    assert!(all > kept);
    assert_eq!(numbers(&told["kept"]), (1..=kept).collect::<Vec<_>>());
    assert_eq!(
        numbers(&told["sheets"]),
        (kept + 1..=all).collect::<Vec<_>>()
    );
    assert_eq!(
        told["kept"][0]["viewport"],
        json!(format!("{:X}", before[0].value()))
    );
}

#[test]
fn a_plugin_that_fails_leaves_the_sheets_and_is_named() {
    let mut app = app_with_plugin();
    pick_a3(&mut app);
    let _told = draws(Err("the layer is locked".into()));
    send(&mut app, PlanSheetsMsg::Apply);
    assert!(!viewports(&app).is_empty());
    let history = app.command_line.history_plain_text();
    assert!(
        history.contains("\"one\"") && history.contains("the layer is locked"),
        "{history}"
    );
    app.undo_active_tab();
    assert!(viewports(&app).is_empty() && drawn(&app) == 0);
}

#[test]
fn without_a_title_block_no_plugin_is_told() {
    let mut app = app_with_plugin();
    fill(&mut app);
    let told = draws(Ok(()));
    send(&mut app, PlanSheetsMsg::Apply);
    assert!(!viewports(&app).is_empty() && told.take().is_none());
    TEST_SHEETS_MADE.with(|act| act.borrow_mut().take());
}

/// A plugin takes one call at a time, and the window stops to wait after a
/// while: the sheets still get their title blocks.
#[test]
fn a_question_that_still_runs_ends_before_the_plugin_draws() {
    let mut app = app_with_plugin();
    pick_a3(&mut app);
    send(&mut app, PlanSheetsMsg::Turn);
    send(&mut app, PlanSheetsMsg::Turn);
    assert!(app.sheet_setups_asked());
    let asked = app.plugins.sheet_questions.asked_last();
    let _ = app.update(Message::Plugin(PluginMsg::SheetSetupsLate(asked)));
    TEST_SHEET_PLUGINS.with(|own| own.borrow_mut().answers.insert("one".into(), Ok(json!([]))));
    TEST_SHEETS_MADE.with(|act| {
        *act.borrow_mut() = Some(Box::new(|_, _, _| {
            let left = TEST_SHEET_PLUGINS.with(|own| own.borrow().answers.len());
            assert_eq!(left, 0, "the plugin is free");
            Ok(())
        }));
    });
    send(&mut app, PlanSheetsMsg::Apply);
    assert!(app.dialogs.plan_sheets.is_none());
    TEST_SHEETS_MADE.with(|act| assert!(act.borrow().is_none(), "the plugin was told"));
    assert!(!app.sheet_setups_asked());
}

#[test]
fn an_answer_for_another_drawing_is_dropped() {
    let mut app = app_with_plugin();
    fill(&mut app);
    answers(&mut app, &[]);
    app.dialogs.plan_sheets.as_mut().unwrap().tab += 1000;
    answers(&mut app, &["a3"]);
    app.dialogs.plan_sheets.as_mut().unwrap().tab -= 1000;
    send(&mut app, PlanSheetsMsg::TitleBlock(title_block("a3")));
    let error = state(&app).request().unwrap_err();
    assert!(error.contains("being read"), "{error}");
}
