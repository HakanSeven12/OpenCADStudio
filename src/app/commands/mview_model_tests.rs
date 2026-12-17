//! MVIEW started in model space: an area picked in the model becomes a locked
//! viewport at a listed scale on a layout.

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use document::entities::Viewport;
use document::EntityType;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn paper_layouts(app: &OpenCADStudio) -> Vec<String> {
    let mut names = app.tabs[app.active_tab].scene.layout_names();
    names.retain(|name| name != "Model");
    names
}

/// A drawing in model space whose only layout is `Layout1`.
fn one_layout_app() -> OpenCADStudio {
    let mut app = new_app();
    for name in paper_layouts(&app).into_iter().skip(1) {
        let i = app.active_tab;
        assert!(app.tabs[i].scene.delete_layout(&name));
    }
    assert_eq!(paper_layouts(&app).len(), 1);
    app
}

fn layout(app: &OpenCADStudio) -> String {
    app.tabs[app.active_tab]
        .scene
        .session
        .current_layout
        .clone()
}

/// The viewports onto the model, on every layout.
fn viewports(app: &OpenCADStudio) -> Vec<Viewport> {
    let scene = &app.tabs[app.active_tab].scene;
    scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(vp) if !scene.is_sheet_viewport_handle(vp.common.handle) => {
                Some((**vp).clone())
            }
            _ => None,
        })
        .collect()
}

fn only_viewport(app: &OpenCADStudio) -> Viewport {
    let found = viewports(app);
    assert_eq!(
        found.len(),
        1,
        "one viewport: {}",
        app.command_line.history_plain_text()
    );
    found.into_iter().next().unwrap()
}

fn active(app: &OpenCADStudio) -> Option<&'static str> {
    app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .map(|command| command.name())
}

/// MVIEW in model space, up to the second corner.
fn pick_area(app: &mut OpenCADStudio, first: &str, second: &str) {
    let _ = app.run_command_line("MVIEW");
    let _ = app.feed_active_cmd(first);
    let _ = app.feed_active_cmd(second);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

#[test]
fn an_area_picked_in_the_model_is_placed_at_the_largest_listed_scale_that_fits() {
    let mut app = one_layout_app();
    let sheet = paper_layouts(&app).remove(0);

    pick_area(&mut app, "100,200", "200,250");

    assert_eq!(layout(&app), sheet, "the only layout opens unasked");
    let scene = &app.tabs[app.active_tab].scene;
    let ((x0, y0), (x1, y1)) = scene.printable_area_limits().unwrap();
    let fits = |factor: f64| 100.0 * factor <= x1 - x0 && 50.0 * factor <= y1 - y0;
    let expected = scene
        .scale_picker_list()
        .into_iter()
        .map(|(_, _, factor)| factor)
        .filter(|factor| fits(*factor))
        .fold(0.0, f64::max);
    assert!(expected > 0.0, "a listed scale fits");

    let _ = app.feed_active_cmd("5,4");

    let vp = only_viewport(&app);
    assert!(near(vp.custom_scale, expected), "{}", vp.custom_scale);
    assert!(near(vp.width, 100.0 * expected), "{}", vp.width);
    assert!(near(vp.height, 50.0 * expected), "{}", vp.height);
    assert!(near(vp.view_height, 50.0));
    assert!(near(vp.center.x, 5.0) && near(vp.center.y, 4.0));
    assert!(near(vp.view_target.x + vp.view_center.x, 150.0));
    assert!(near(vp.view_target.y + vp.view_center.y, 225.0));
    assert!(vp.status.locked, "a later zoom cannot change the scale");
    assert_eq!(active(&app), None);
}

#[test]
fn an_area_too_large_for_every_listed_scale_just_fits_the_sheet() {
    let mut app = one_layout_app();
    pick_area(&mut app, "0,0", "100000,100");
    let ((x0, _), (x1, _)) = app.tabs[app.active_tab]
        .scene
        .printable_area_limits()
        .unwrap();

    let _ = app.feed_active_cmd("5,4");

    let vp = only_viewport(&app);
    assert!(near(vp.width, x1 - x0), "{}", vp.width);
    assert!(near(vp.custom_scale, (x1 - x0) / 100_000.0));
}

/// A layout opening for the first time gets a viewport of its own. Here the
/// user is placing one, and a second under it would show the model twice.
#[test]
fn a_layout_opened_by_mview_gets_no_viewport_of_its_own() {
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].scene.add_layout("Plans").expect("a new layout");
    assert!(app.tabs[i].scene.layout_setup.create_viewport);

    pick_area(&mut app, "0,0", "100,50");
    let _ = app.feed_active_cmd("Plans");
    assert_eq!(layout(&app), "Plans");
    assert!(viewports(&app).is_empty());
    let _ = app.feed_active_cmd("5,4");

    only_viewport(&app);
    assert!(
        app.tabs[i].scene.layout_setup.create_viewport,
        "LAYOUTCREATEVIEWPORT is as it was"
    );
}

#[test]
fn with_several_layouts_the_name_is_asked() {
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].scene.add_layout("Plans").expect("a new layout");

    pick_area(&mut app, "0,0", "100,50");
    assert_eq!(layout(&app), "Model", "nothing opens before the answer");
    let _ = app.feed_active_cmd("Elsewhere");
    assert_eq!(layout(&app), "Model", "an unknown name asks again");
    assert_eq!(active(&app), Some("MVIEW"));
    let _ = app.feed_active_cmd("plans");
    assert_eq!(layout(&app), "Plans");
}

#[test]
fn enter_takes_the_first_layout() {
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].scene.add_layout("Plans").expect("a new layout");
    let first = paper_layouts(&app).remove(0);

    pick_area(&mut app, "0,0", "100,50");
    let _ = app.feed_active_cmd("");

    assert_eq!(layout(&app), first);
}

#[test]
fn a_listed_scale_is_the_viewports_annotation_scale_too() {
    let mut app = one_layout_app();
    pick_area(&mut app, "0,0", "100,50");
    let scene = &app.tabs[app.active_tab].scene;
    let (name, _, factor) = scene.scale_picker_list().remove(0);

    let _ = app.feed_active_cmd(&name);
    assert_eq!(active(&app), Some("MVIEW"), "the point is still asked");
    let _ = app.feed_active_cmd("5,4");

    let vp = only_viewport(&app);
    assert!(near(vp.custom_scale, factor));
    assert!(near(vp.width, 100.0 * factor));
    assert!(vp.status.locked);
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(
        scene.viewport_display_scale_name(vp.common.handle),
        Some(name)
    );
}

#[test]
fn a_ratio_that_is_not_listed_is_taken_as_a_sheet_scale() {
    let mut app = one_layout_app();
    pick_area(&mut app, "0,0", "100,50");
    let unit = app.tabs[app.active_tab].scene.default_scale_unit_factor();

    // Through the command line's own box, which reads numbers and sums first.
    let _ = app.update(Message::CommandInput("1:37".to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert_eq!(active(&app), Some("MVIEW"), "the point is still asked");
    let _ = app.feed_active_cmd("5,4");

    assert!(near(only_viewport(&app).custom_scale, unit / 37.0));
}

/// The layout was opened, so it has what a first opening gives it.
#[test]
fn escape_at_the_sheet_goes_back_to_the_model() {
    for create_viewport in [true, false] {
        let mut app = one_layout_app();
        let i = app.active_tab;
        app.tabs[i].scene.layout_setup.create_viewport = create_viewport;
        pick_area(&mut app, "0,0", "100,50");
        assert_ne!(layout(&app), "Model");
        assert!(viewports(&app).is_empty());

        let _ = app.feed_command(crate::command::StepInput::Escape);

        assert_eq!(layout(&app), "Model");
        assert_eq!(active(&app), None);
        assert_eq!(viewports(&app).len(), usize::from(create_viewport));
    }
}

/// A layout opened before keeps no viewport when it has none.
#[test]
fn escape_adds_nothing_to_a_layout_opened_before() {
    let mut app = one_layout_app();
    let i = app.active_tab;
    let sheet = paper_layouts(&app).remove(0);
    app.tabs[i].scene.layout_setup.create_viewport = false;
    let _ = app.on_layout_switch(sheet);
    let _ = app.on_layout_switch("Model".to_string());
    app.tabs[i].scene.layout_setup.create_viewport = true;

    pick_area(&mut app, "0,0", "100,50");
    let _ = app.feed_command(crate::command::StepInput::Escape);

    assert_eq!(layout(&app), "Model");
    assert!(viewports(&app).is_empty());
}

#[test]
fn the_viewport_is_one_undo_step() {
    let mut app = one_layout_app();
    pick_area(&mut app, "0,0", "100,50");
    let objects = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .objects
            .len()
    };
    let before = objects(&app);
    let _ = app.feed_active_cmd("5,4");
    only_viewport(&app);

    app.undo_active_tab();

    assert!(viewports(&app).is_empty());
    assert_eq!(objects(&app), before, "nor what its scale added");
}

/// The box is drawn square to the screen, so a turned plan view gives a
/// viewport turned the same way, not the box's world extents.
#[test]
fn a_turned_plan_view_gives_a_viewport_turned_the_same_way() {
    let mut app = one_layout_app();
    let twist = std::f64::consts::FRAC_PI_6;
    app.handle_twist_view(twist);
    // 100 along the screen's X and 50 up it, from the origin.
    let (sin, cos) = twist.sin_cos();
    let (x, y) = (100.0 * cos + 50.0 * sin, -100.0 * sin + 50.0 * cos);

    pick_area(&mut app, "0,0", &format!("{x},{y}"));
    let _ = app.feed_active_cmd("5,4");

    let vp = only_viewport(&app);
    let close = |a: f64, b: f64| (a - b).abs() < 1e-4;
    assert!(close(vp.twist_angle, twist), "{}", vp.twist_angle);
    assert!(close(vp.view_height, 50.0), "{}", vp.view_height);
    assert!(close(vp.width / vp.custom_scale, 100.0));
}

/// Insert view on a layout keeps its size until a scale is picked.
#[test]
fn insert_view_on_a_layout_takes_a_scale() {
    for scale in [None, Some("1:37")] {
        let mut app = one_layout_app();
        let i = app.active_tab;
        let sheet = paper_layouts(&app).remove(0);
        app.tabs[i].scene.layout_setup.create_viewport = false;
        let _ = app.on_layout_switch(sheet.clone());
        let ((x0, y0), (x1, y1)) = app.tabs[i].scene.printable_area_limits().unwrap();
        let unit = app.tabs[i].scene.default_scale_unit_factor();

        let _ = app.run_command_line("MVIEW");
        let _ = app.feed_active_cmd("I");
        let _ = app.feed_active_cmd("N");
        let _ = app.feed_active_cmd("0,0");
        let _ = app.feed_active_cmd("100,50");
        assert_eq!(layout(&app), sheet);
        if let Some(scale) = scale {
            let _ = app.feed_active_cmd(scale);
        }
        let _ = app.feed_active_cmd("5,4");

        let vp = only_viewport(&app);
        let expected = match scale {
            None => ((x1 - x0) / 2.0 / 100.0).min((y1 - y0) / 2.0 / 50.0),
            Some(_) => unit / 37.0,
        };
        assert!(
            near(vp.custom_scale, expected),
            "{scale:?}: {}",
            vp.custom_scale
        );
        assert!(!vp.status.locked, "as before");
    }
}

/// A space ends a typed word, so a scale name is taken without its spaces.
#[test]
fn an_architectural_scale_is_typed_without_spaces() {
    use crate::command::CadCommand;
    let mut view = document::tables::View::new("");
    (view.width, view.height) = (480.0, 240.0);
    let scales = vec![
        ("1/8\" = 1'-0\"".to_string(), 1.0 / 96.0),
        ("1/4\" = 1'-0\"".to_string(), 1.0 / 48.0),
    ];
    let sheet = ((0.0, 0.0), (9.0, 7.0));
    let mut command = crate::modules::layout::mview::MviewCommand::place_from_model(
        view, sheet, scales, 1.0, false,
    );
    assert!(
        command.prompt().contains("<1/8\" = 1'-0\">"),
        "{}",
        command.prompt()
    );

    assert!(command.on_text_input("1/4\"=1'-0\"").is_some());

    assert!(
        command.prompt().contains("<1/4\" = 1'-0\">"),
        "{}",
        command.prompt()
    );
}
