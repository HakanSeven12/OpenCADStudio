//! Fence / WPolygon / CPolygon typed at the "Select objects:" prompt of an
//! ordinary editing command, not only inside SELECT.

use super::super::*;
use document::entities::Line;
use document::types::Vector3;
use document::Handle;
use crate::ui::messages::ViewportMsg;
use crate::ui::command_line::CommandLineMsg;

fn drawing() -> (OpenCADStudio, Handle, Handle, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut line = |a: [f64; 2], b: [f64; 2]| {
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::new(a[0], a[1], 0.0),
                Vector3::new(b[0], b[1], 0.0),
            )))
    };
    // Inside the polygon below, crossing its edge, and far away.
    let inside = line([4.0, 4.0], [6.0, 6.0]);
    let crossing = line([9.0, 5.0], [14.0, 5.0]);
    let away = line([30.0, 30.0], [32.0, 30.0]);
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600., 900.);
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-2., -2., 0.),
        glam::DVec3::new(34., 34., 0.),
        1600. / 900.,
    );
    (app, inside, crossing, away)
}

fn feed(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn exists(app: &OpenCADStudio, h: Handle) -> bool {
    app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(h)
        .is_some()
}

fn erase_with(keyword: &str, points: &[&str]) -> (bool, bool, bool) {
    let (mut app, inside, crossing, away) = drawing();
    let _ = app.run_command_line("ERASE");
    feed(&mut app, keyword);
    for p in points {
        feed(&mut app, p);
    }
    feed(&mut app, ""); // end the path
    feed(&mut app, ""); // end the selection
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "ERASE must finish"
    );
    (
        !exists(&app, inside),
        !exists(&app, crossing),
        !exists(&app, away),
    )
}

const SQUARE: [&str; 4] = ["2,2", "10,2", "10,8", "2,8"];

#[test]
fn erase_wpolygon_takes_only_what_lies_inside() {
    assert_eq!(erase_with("WP", &SQUARE), (true, false, false));
}

#[test]
fn erase_cpolygon_also_takes_what_crosses_the_edge() {
    assert_eq!(erase_with("CP", &SQUARE), (true, true, false));
}

#[test]
fn erase_fence_takes_what_the_line_cuts() {
    assert_eq!(erase_with("F", &["12,0", "12,10"]), (false, true, false));
}

/// A left click at a world point, as the mouse gives it.
fn click(app: &mut OpenCADStudio, x: f64, y: f64) {
    let s = screen(app, x, y);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(s)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

/// The cursor moved over a world point.
fn hover(app: &mut OpenCADStudio, x: f64, y: f64) {
    let s = screen(app, x, y);
    let _ = app.update(Message::Viewport(ViewportMsg::Move(s)));
}

fn screen(app: &OpenCADStudio, x: f64, y: f64) -> iced::Point {
    let scene = &app.tabs[app.active_tab].scene;
    let (w, h) = scene.selection.borrow().view.vp_size;
    let b = scene.active_model_tile_bounds(w, h);
    let s = scene
        .view_state.camera
        .borrow()
        .project(
            glam::DVec3::new(x, y, 0.0),
            iced::Rectangle {
                x: 0.,
                y: 0.,
                width: b.width,
                height: b.height,
            },
        )
        .unwrap();
    iced::Point::new(s.x + b.x, s.y + b.y)
}

fn history(app: &OpenCADStudio) -> String {
    app.command_line
        .history
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn selected(app: &OpenCADStudio, h: Handle) -> bool {
    app.tabs[app.active_tab].scene.session.selection_set.selected.contains(&h)
}

/// Click a box corner in empty space with no command running, type the
/// keyword, click the other vertices, Enter.
fn implied_path(keyword: &str) -> (OpenCADStudio, Handle, Handle, Handle) {
    let (mut app, inside, crossing, away) = drawing();
    click(&mut app, 2.0, 2.0);
    assert!(
        history(&app).contains("Specify opposite corner or [Fence/WPolygon/CPolygon]:"),
        "a clicked box offers the paths:\n{}",
        history(&app)
    );
    feed(&mut app, keyword);
    click(&mut app, 10.0, 2.0);
    click(&mut app, 10.0, 8.0);
    click(&mut app, 2.0, 8.0);
    feed(&mut app, "");
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "the path is the whole selection:\n{}",
        history(&app)
    );
    (app, inside, crossing, away)
}

#[test]
fn a_clicked_box_turns_into_a_window_polygon_from_the_clicked_point() {
    let (app, inside, crossing, away) = implied_path("WP");
    assert!(selected(&app, inside));
    assert!(!selected(&app, crossing));
    assert!(!selected(&app, away));
    assert!(exists(&app, inside));
}

#[test]
fn a_clicked_box_turns_into_a_crossing_polygon_from_the_clicked_point() {
    let (app, inside, crossing, away) = implied_path("CP");
    assert!(selected(&app, inside));
    assert!(selected(&app, crossing));
    assert!(!selected(&app, away));
}

#[test]
fn a_box_clicked_at_select_objects_turns_into_a_fence() {
    let (mut app, inside, crossing, away) = drawing();
    let _ = app.run_command_line("ERASE");
    click(&mut app, 12.0, 0.0);
    feed(&mut app, "F");
    click(&mut app, 12.0, 10.0);
    feed(&mut app, ""); // end the fence
    feed(&mut app, ""); // end the selection
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "{}",
        history(&app)
    );
    assert!(exists(&app, inside));
    assert!(!exists(&app, crossing), "{}", history(&app));
    assert!(exists(&app, away));
}

fn highlighted(app: &OpenCADStudio, h: Handle) -> bool {
    app.tabs[app.active_tab]
        .scene
        .box_hover_highlights()
        .contains(&h)
}

/// What the path would catch rolls over while it is drawn, the cursor
/// standing for its next vertex, and goes when Enter applies it.
fn preview_with(keyword: &str) -> (bool, bool, bool) {
    let (mut app, inside, crossing, away) = drawing();
    click(&mut app, 2.0, 2.0);
    feed(&mut app, keyword);
    click(&mut app, 10.0, 2.0);
    click(&mut app, 10.0, 8.0);
    hover(&mut app, 2.0, 8.0);
    let lit = (
        highlighted(&app, inside),
        highlighted(&app, crossing),
        highlighted(&app, away),
    );
    feed(&mut app, "");
    assert!(
        app.tabs[app.active_tab]
            .scene
            .box_hover_highlights()
            .is_empty(),
        "the preview ends with the path"
    );
    lit
}

#[test]
fn a_window_polygon_highlights_what_it_would_take_while_drawn() {
    assert_eq!(preview_with("WP"), (true, false, false));
}

#[test]
fn a_crossing_polygon_highlights_what_it_would_take_while_drawn() {
    assert_eq!(preview_with("CP"), (true, true, false));
}

/// A click that adds a vertex leaves the rolled-over objects lit: they must
/// not go dark until the next pointer move brings them back.
#[test]
fn a_vertex_click_keeps_the_path_highlights() {
    let (mut app, _, crossing, away) = drawing();
    click(&mut app, 2.0, 2.0);
    feed(&mut app, "CP");
    click(&mut app, 10.0, 2.0);
    hover(&mut app, 10.0, 8.0);
    assert!(highlighted(&app, crossing), "lit before the click");
    click(&mut app, 10.0, 8.0);
    assert!(
        highlighted(&app, crossing) && !highlighted(&app, away),
        "the click must not clear the preview"
    );
    assert!(
        app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().and_then(|c| c.selection_path()).is_some()),
        "the path goes on after the click"
    );
}

#[test]
fn escape_drops_a_path_and_its_highlights() {
    let (mut app, inside, _, _) = drawing();
    click(&mut app, 2.0, 2.0);
    feed(&mut app, "CP");
    click(&mut app, 10.0, 2.0);
    click(&mut app, 10.0, 8.0);
    hover(&mut app, 2.0, 8.0);
    assert!(highlighted(&app, inside));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert!(app.tabs[app.active_tab]
        .scene
        .box_hover_highlights()
        .is_empty());
    assert!(!selected(&app, inside));
}

const BOX_PROMPT: &str = "Specify opposite corner or [Fence/WPolygon/CPolygon]:";

fn option_keywords(app: &OpenCADStudio) -> Vec<String> {
    app.command_line
        .step_options()
        .iter()
        .map(|option| option.keyword.clone())
        .collect()
}

fn pinned_prompt(app: &OpenCADStudio) -> Option<String> {
    app.command_line
        .history
        .iter()
        .rev()
        .find(|entry| entry.pinned)
        .map(|entry| entry.text.clone())
}

/// Whether the line the command line keeps and hangs the option buttons on
/// is the box prompt.
fn box_prompt_pinned(app: &OpenCADStudio) -> bool {
    pinned_prompt(app).is_some_and(|text| text.ends_with(BOX_PROMPT))
}

#[test]
fn a_clicked_box_asks_with_the_paths_as_its_options() {
    let (mut app, _, _, _) = drawing();
    click(&mut app, 2.0, 2.0);
    // The prompt stays, its three paths shown the way a command step's are.
    assert!(box_prompt_pinned(&app), "{:?}", pinned_prompt(&app));
    assert_eq!(option_keywords(&app), ["F", "WP", "CP"]);
    // Once the path is running the prompt and the options are its own.
    feed(&mut app, "F");
    assert!(!box_prompt_pinned(&app), "{:?}", pinned_prompt(&app));
    assert_ne!(option_keywords(&app), ["F", "WP", "CP"]);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(option_keywords(&app).is_empty());
}

#[test]
fn letters_typed_at_a_clicked_box_open_no_command_suggestions() {
    let (mut app, _, _, _) = drawing();
    assert!(app.autocomplete_allowed());
    click(&mut app, 2.0, 2.0);
    // F answers the prompt here; it is not the start of FILLET.
    let _ = app.update(Message::CommandInput("F".to_string()));
    assert!(!app.autocomplete_allowed());
    // Escape takes the typed letter first and the box second, as anywhere.
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.command_line.input.is_empty());
    assert!(!app.autocomplete_allowed());
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.autocomplete_allowed());
}

#[test]
fn escape_at_a_clicked_box_takes_its_options_away() {
    let (mut app, _, _, _) = drawing();
    click(&mut app, 2.0, 2.0);
    assert_eq!(option_keywords(&app), ["F", "WP", "CP"]);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(option_keywords(&app).is_empty());
    assert!(!box_prompt_pinned(&app), "{:?}", pinned_prompt(&app));
}

#[test]
fn a_path_button_at_a_clicked_box_starts_from_the_clicked_point() {
    let (mut app, inside, crossing, away) = drawing();
    click(&mut app, 2.0, 2.0);
    let _ = app.update(Message::CommandLine(CommandLineMsg::OptionPick("CP".to_string())));
    click(&mut app, 10.0, 2.0);
    click(&mut app, 10.0, 8.0);
    click(&mut app, 2.0, 8.0);
    feed(&mut app, "");
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "{}",
        history(&app)
    );
    assert!(selected(&app, inside), "{}", history(&app));
    assert!(selected(&app, crossing));
    assert!(!selected(&app, away));
}

#[test]
fn stretch_cpolygon_wpolygon_fence_box_and_remove_work_end_to_end() {
    // 1. CP polygon stretches only vertices inside the polygon.
    let (mut app, inside, crossing, away) = drawing();
    let _ = app.run_command_line("STRETCH");
    feed(&mut app, "CP");
    for pt in ["2,2", "10,2", "10,8", "2,8"] {
        feed(&mut app, pt);
    }
    feed(&mut app, ""); // close polygon
    feed(&mut app, ""); // end selection
    feed(&mut app, "0,0");
    feed(&mut app, "3,0");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());

    let line_pts = |app: &OpenCADStudio, h: Handle| {
        let document::EntityType::Line(l) = app.tabs[app.active_tab]
            .scene.session.document
            .get_entity(h)
            .unwrap()
        else {
            panic!("line");
        };
        (l.start, l.end)
    };
    let (in_a, in_b) = line_pts(&app, inside);
    assert_eq!(in_a, Vector3::new(7.0, 4.0, 0.0));
    assert_eq!(in_b, Vector3::new(9.0, 6.0, 0.0));
    let (cr_a, cr_b) = line_pts(&app, crossing);
    assert_eq!(cr_a, Vector3::new(12.0, 5.0, 0.0)); // (9,5) was inside CP, moved by +3
    assert_eq!(cr_b, Vector3::new(14.0, 5.0, 0.0)); // (14,5) was outside CP, stayed
    let (aw_a, aw_b) = line_pts(&app, away);
    assert_eq!(aw_a, Vector3::new(30.0, 30.0, 0.0));
    assert_eq!(aw_b, Vector3::new(32.0, 30.0, 0.0));

    // 2. WP polygon ignores `crossing` (partially outside) and stretches only `inside`.
    let (mut app, inside, crossing, _) = drawing();
    let _ = app.run_command_line("STRETCH");
    feed(&mut app, "WP");
    for pt in ["2,2", "10,2", "10,8", "2,8"] {
        feed(&mut app, pt);
    }
    feed(&mut app, "");
    feed(&mut app, "");
    feed(&mut app, "0,0");
    feed(&mut app, "0,2");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let (in_a, _) = line_pts(&app, inside);
    assert_eq!(in_a, Vector3::new(4.0, 6.0, 0.0));
    let (cr_a, _) = line_pts(&app, crossing);
    assert_eq!(cr_a, Vector3::new(9.0, 5.0, 0.0));

    // 3. F fence crosses `crossing` and moves the whole line.
    let (mut app, inside, crossing, _) = drawing();
    let _ = app.run_command_line("STRETCH");
    feed(&mut app, "F");
    feed(&mut app, "12,0");
    feed(&mut app, "12,10");
    feed(&mut app, "");
    feed(&mut app, "");
    feed(&mut app, "0,0");
    feed(&mut app, "1,2");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let (cr_a, cr_b) = line_pts(&app, crossing);
    assert_eq!(cr_a, Vector3::new(10.0, 7.0, 0.0));
    assert_eq!(cr_b, Vector3::new(15.0, 7.0, 0.0));
    let (in_a, _) = line_pts(&app, inside);
    assert_eq!(in_a, Vector3::new(4.0, 4.0, 0.0));

    // 4. BOX right-to-left (crossing) + Remove (R) fence removes one object before stretch.
    let (mut app, inside, crossing, _) = drawing();
    let _ = app.run_command_line("STRETCH");
    feed(&mut app, "BOX");
    feed(&mut app, "11,7");
    feed(&mut app, "3,3"); // right-to-left => crossing
    feed(&mut app, "R");
    feed(&mut app, "F");
    feed(&mut app, "12,0");
    feed(&mut app, "12,10");
    feed(&mut app, ""); // finish fence
    feed(&mut app, ""); // finish selection
    feed(&mut app, "0,0");
    feed(&mut app, "2,0");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let (in_a, _) = line_pts(&app, inside);
    assert_eq!(in_a, Vector3::new(6.0, 4.0, 0.0));
    let (cr_a, _) = line_pts(&app, crossing);
    assert_eq!(
        cr_a,
        Vector3::new(9.0, 5.0, 0.0),
        "removed crossing line stayed"
    );
}

#[test]
fn stretch_window_and_left_to_right_box_only_move_fully_enclosed_objects() {
    // A user types W or draws a left-to-right BOX: only objects entirely
    // inside are selected, so the crossing line stays put.
    for keyword in ["W", "BOX"] {
        let (mut app, inside, crossing, away) = drawing();
        let _ = app.run_command_line("STRETCH");
        feed(&mut app, keyword);
        feed(&mut app, "3,3");
        feed(&mut app, "7,7");
        feed(&mut app, ""); // end selection
        feed(&mut app, "0,0");
        feed(&mut app, "1,0");
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "{keyword}: {}",
            history(&app)
        );

        let line_pts = |app: &OpenCADStudio, h: Handle| {
            let document::EntityType::Line(l) = app.tabs[app.active_tab]
                .scene.session.document
                .get_entity(h)
                .unwrap()
            else {
                panic!("line");
            };
            (l.start, l.end)
        };
        let (a, b) = line_pts(&app, inside);
        assert_eq!(a, Vector3::new(5.0, 4.0, 0.0), "{keyword}");
        assert_eq!(b, Vector3::new(7.0, 6.0, 0.0), "{keyword}");
        let (cr_a, cr_b) = line_pts(&app, crossing);
        assert_eq!(cr_a, Vector3::new(9.0, 5.0, 0.0), "{keyword}");
        assert_eq!(cr_b, Vector3::new(14.0, 5.0, 0.0), "{keyword}");
        let (aw_a, _) = line_pts(&app, away);
        assert_eq!(aw_a, Vector3::new(30.0, 30.0, 0.0), "{keyword}");
    }
}

#[test]
fn stretch_remove_then_add_reinstates_the_objects() {
    // R (remove) followed by A (add) must put the whole selection back, so the
    // rigid preselection moves every object again.
    let (mut app, inside, crossing, away) = drawing();
    let _ = app.run_command_line("STRETCH");
    feed(&mut app, "ALL");
    feed(&mut app, "R");
    feed(&mut app, "ALL"); // empty the set
    feed(&mut app, "A");
    feed(&mut app, "ALL"); // put it back
    feed(&mut app, ""); // continue
    feed(&mut app, "0,0");
    feed(&mut app, "1,1");
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "{}",
        history(&app)
    );

    let line_pts = |app: &OpenCADStudio, h: Handle| {
        let document::EntityType::Line(l) = app.tabs[app.active_tab]
            .scene.session.document
            .get_entity(h)
            .unwrap()
        else {
            panic!("line");
        };
        (l.start, l.end)
    };
    let (a, b) = line_pts(&app, inside);
    assert_eq!(a, Vector3::new(5.0, 5.0, 0.0));
    assert_eq!(b, Vector3::new(7.0, 7.0, 0.0));
    let (a, b) = line_pts(&app, crossing);
    assert_eq!(a, Vector3::new(10.0, 6.0, 0.0));
    assert_eq!(b, Vector3::new(15.0, 6.0, 0.0));
    let (a, b) = line_pts(&app, away);
    assert_eq!(a, Vector3::new(31.0, 31.0, 0.0));
    assert_eq!(b, Vector3::new(33.0, 31.0, 0.0));
}

#[test]
fn a_window_that_touches_no_vertex_changes_neither_dirty_nor_undo() {
    // A crossing polygon around the middle of a line selects the line but
    // contains none of its points, so STRETCH must be a no-op: no dirty mark,
    // no undo entry.
    let (mut app, _inside, crossing, _away) = drawing();
    app.tabs[app.active_tab].dirty = false;
    let undo_before = app.tabs[app.active_tab].history.undo_stack.len();
    let _ = app.run_command_line("STRETCH");
    feed(&mut app, "CP");
    for pt in ["10.5,4.5", "11.5,4.5", "11.5,5.5", "10.5,5.5"] {
        feed(&mut app, pt);
    }
    feed(&mut app, ""); // close polygon
    feed(&mut app, ""); // continue
    feed(&mut app, "0,0");
    feed(&mut app, "1,0");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert!(
        !app.tabs[app.active_tab].dirty,
        "a no-op must not mark dirty"
    );
    assert_eq!(
        app.tabs[app.active_tab].history.undo_stack.len(),
        undo_before,
        "a no-op must not push an undo entry"
    );
    let document::EntityType::Line(l) = app.tabs[app.active_tab]
        .scene.session.document
        .get_entity(crossing)
        .unwrap()
    else {
        panic!("line");
    };
    assert_eq!(l.start, Vector3::new(9.0, 5.0, 0.0));
}

/// STRETCH moves the corners of a hatch that follows no boundary; the drawn
/// fill goes with them, comes back on undo, and REGEN draws it from the
/// drawing again.
#[test]
fn stretch_undo_and_regen_redraw_a_hatch_without_associativity() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut hatch = Hatch::new();
    hatch.is_associative = false;
    for (low, high) in [(0.0, 100.0), (2.0, 98.0)] {
        let corners = [(low, low), (high, low), (high, high), (low, high)]
            .map(|(x, y)| document::types::Vector2::new(x, y));
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners.to_vec(), true)));
        hatch.paths.push(path);
    }
    let handle = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Hatch(Box::new(hatch)));
    app.tabs[i].scene.populate_hatches_from_document();
    let drawn_to = |app: &OpenCADStudio| {
        let model = &app.tabs[i].scene.models.hatches[&handle];
        model
            .boundary
            .iter()
            .map(|p| p[0] as f64 + model.world_origin[0])
            .filter(|x| !x.is_nan())
            .fold(f64::MIN, f64::max)
    };
    assert!((drawn_to(&app) - 100.0).abs() < 1e-3);
    let drawn_before = app.tabs[i].scene.models.hatches[&handle].clone();

    let _ = app.run_command_line("STRETCH");
    for text in ["C", "90,-5", "110,105", "", "0,0", "50,0"] {
        feed(&mut app, text);
    }
    assert!(app.tabs[i].active_cmd.is_none(), "{}", history(&app));
    assert!((drawn_to(&app) - 150.0).abs() < 1e-3, "stretch: {}", drawn_to(&app));

    app.tabs[i].scene.models.hatches.insert(handle, drawn_before);
    let _ = app.run_command_line("REGEN");
    assert!((drawn_to(&app) - 150.0).abs() < 1e-3, "regen: {}", drawn_to(&app));

    app.undo_active_tab();
    assert!((drawn_to(&app) - 100.0).abs() < 1e-3, "undo: {}", drawn_to(&app));
}

/// Without a window the canvas has no size; typed corners and paths still
/// name the same objects.
#[test]
fn typed_corners_and_paths_select_without_a_canvas() {
    let erased = |answers: &[&str]| {
        let (mut app, inside, crossing, away) = drawing();
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (0.0, 0.0);
        let _ = app.run_command_line("ERASE");
        for answer in answers {
            feed(&mut app, answer);
        }
        feed(&mut app, "");
        assert!(app.tabs[i].active_cmd.is_none(), "ERASE must finish: {answers:?}");
        [inside, crossing, away].map(|h| !exists(&app, h))
    };
    assert_eq!(erased(&["W", "2,2", "10,8"]), [true, false, false]);
    assert_eq!(erased(&["C", "2,2", "10,8"]), [true, true, false]);
    // Without a keyword the direction decides.
    assert_eq!(erased(&["2,2", "10,8"]), [true, false, false]);
    assert_eq!(erased(&["10,8", "2,2"]), [true, true, false]);
    assert_eq!(erased(&["F", "12,2", "12,8", ""]), [false, true, false]);
    assert_eq!(erased(&["CP", "2,2", "10,2", "10,8", "2,8", ""]), [true, true, false]);
}

/// After Window or Crossing the next point is a corner of the box, also when
/// it lies on an object; the object there is not picked.
#[test]
fn a_box_asked_for_by_name_may_start_on_an_object() {
    for typed in [true, false] {
        for (keyword, taken) in [("W", (false, false)), ("C", (true, true))] {
            let (mut app, inside, crossing, away) = drawing();
            let _ = app.run_command_line("ERASE");
            feed(&mut app, keyword);
            // On the line `inside`, then beyond the start of the other line.
            if typed {
                feed(&mut app, "4.5,4.5");
                feed(&mut app, "12,7");
            } else {
                click(&mut app, 4.5, 4.5);
                click(&mut app, 12.0, 7.0);
            }
            feed(&mut app, "");
            let gone = (!exists(&app, inside), !exists(&app, crossing));
            assert_eq!(gone, taken, "{keyword}, typed: {typed}");
            assert!(exists(&app, away));
        }
    }
}

/// The keyword holds for one box: the next point picks the object under it.
#[test]
fn the_point_after_the_box_picks_an_object_again() {
    let (mut app, inside, crossing, _) = drawing();
    let _ = app.run_command_line("ERASE");
    for text in ["W", "4.5,4.5", "12,7", "10,5", ""] {
        feed(&mut app, text);
    }
    assert!(exists(&app, inside));
    assert!(!exists(&app, crossing));
}

/// In a UCS standing on edge a path keeps the height of its points; flattened
/// to the ground it would enclose and cut nothing.
#[test]
fn a_path_selects_in_an_upright_ucs() {
    for (keyword, points, taken) in [
        ("WP", &SQUARE[..], (true, false)),
        ("CP", &SQUARE[..], (true, true)),
        ("F", &["12,0", "12,10"][..], (false, true)),
    ] {
        let (mut app, ..) = drawing();
        let i = app.active_tab;
        for command in ["ERASE ALL", "UCS X 90", "PLAN C"] {
            let _ = app.run_command_line(command);
        }
        let mut line = |a: [f64; 2], b: [f64; 2]| {
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Line(Line::from_points(
                    Vector3::new(a[0], 0.0, a[1]),
                    Vector3::new(b[0], 0.0, b[1]),
                )))
        };
        let inside = line([4.0, 4.0], [6.0, 6.0]);
        let crossing = line([9.0, 5.0], [14.0, 5.0]);
        let away = line([30.0, 30.0], [32.0, 30.0]);
        let _ = app.run_command_line("ZOOM E");
        let _ = app.run_command_line("ERASE");
        feed(&mut app, keyword);
        for point in points {
            feed(&mut app, point);
        }
        feed(&mut app, "");
        feed(&mut app, "");
        let gone = (!exists(&app, inside), !exists(&app, crossing));
        assert_eq!(gone, taken, "{keyword}");
        assert!(exists(&app, away));
    }
}
