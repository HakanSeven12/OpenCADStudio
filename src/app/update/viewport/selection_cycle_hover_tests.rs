//! Selection cycling as the user drives it: the cursor rests over objects
//! that overlap, Tab and Shift+Tab light them in turn, and a click takes the
//! lit one.

use super::*;
use crate::app::{HoverDwell, HOVER_DWELL_MS};
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ViewportMsg;
use document::entities::{BoundaryEdge, BoundaryPath, Circle, Hatch, Line, PolylineEdge, Solid3D};
use document::types::{Vector2, Vector3};
use document::EntityType;

const SIZE: (f32, f32) = (1600.0, 900.0);

/// A drawing with cycling on (badge only) and nothing that moves the cursor.
pub(super) fn drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.selection_ui.selection_cycling = 1;
    app.prefs.pick_first = true;
    app.prefs.pick_add = true;
    app.snapper.snap_enabled = false;
    app.snapper.grid_snap_on = false;
    app.snapper.otrack_enabled = false;
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = SIZE;
    app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .fit_to_bounds_f64(
            glam::DVec3::new(-10.0, -10.0, 0.0),
            glam::DVec3::new(20.0, 20.0, 0.0),
            SIZE.0 / SIZE.1,
        );
    app
}

pub(super) fn line(app: &mut OpenCADStudio, a: [f64; 2], b: [f64; 2]) -> Handle {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(a[0], a[1], 0.0),
            Vector3::new(b[0], b[1], 0.0),
        )))
}

/// Three lines on top of each other through (5, 5).
fn three_lines(app: &mut OpenCADStudio) -> [Handle; 3] {
    [(); 3].map(|()| line(app, [0.0, 5.0], [10.0, 5.0]))
}

/// A solid fill from (0, 0) to (10, 10).
fn fill(app: &mut OpenCADStudio) -> Handle {
    let i = app.active_tab;
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut boundary = BoundaryPath::new();
    boundary.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(boundary);
    app.tabs[i]
        .scene
        .add_entity(EntityType::Hatch(Box::new(hatch)))
}

/// A 6 by 6 by 2 box centred over (5, 5) at height `z`.
fn solid(app: &mut OpenCADStudio, z: f64) -> Handle {
    use crate::scene::model::solid_model;
    let i = app.active_tab;
    let body = solid_model::box_solid([5.0, 5.0, z], 6.0, 6.0, 2.0).expect("kernel box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.set_sat_document(&sat);
    solid.wires = solid_model::edge_wires(&body);
    app.tabs[i].scene.add_entity(EntityType::Solid3D(Box::new(solid)))
}

pub(super) fn screen(app: &OpenCADStudio, x: f64, y: f64) -> Point {
    let scene = &app.tabs[app.active_tab].scene;
    let bounds = scene.active_model_tile_bounds(SIZE.0, SIZE.1);
    let point = scene
        .view_state
        .camera
        .borrow()
        .project(
            glam::DVec3::new(x, y, 0.0),
            iced::Rectangle::with_size(bounds.size()),
        )
        .expect("in view");
    Point::new(point.x + bounds.x, point.y + bounds.y)
}

/// Move the cursor to `at` and let it rest until the hover pick runs.
pub(super) fn rest(app: &mut OpenCADStudio, at: Point) {
    let _ = app.on_viewport_move(at);
    if let Some(dwell) = app.pointer_pulses.hover_dwell.as_mut() {
        dwell.last_move_at =
            Instant::now() - std::time::Duration::from_millis(HOVER_DWELL_MS as u64 * 2);
    }
    let _ = app.on_hover_dwell_tick();
}

pub(super) fn click(app: &mut OpenCADStudio, at: Point) {
    let _ = app.on_viewport_move(at);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

pub(super) fn tab(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
}

pub(super) fn shift_tab(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabPrev));
}

pub(super) fn lit(app: &OpenCADStudio) -> Option<Handle> {
    app.tabs[app.active_tab].scene.highlights.hover_highlight
}

pub(super) fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    let set = &app.tabs[app.active_tab].scene.session.selection_set;
    let mut handles: Vec<Handle> = set.selected.iter().copied().collect();
    handles.sort_unstable_by_key(Handle::value);
    handles
}

pub(super) fn moved(at: Point, dx: f32) -> Point {
    Point::new(at.x + dx, at.y)
}

#[test]
fn tab_steps_through_the_objects_and_shift_tab_steps_back() {
    let mut app = drawing();
    let lines = three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let hits = app.status_ui.cycle_hits.clone();
    assert_eq!(hits.len(), 3);
    assert!(lines.iter().all(|line| hits.contains(line)));
    assert_eq!(
        lit(&app),
        Some(hits[0]),
        "the list starts at the object a click takes"
    );

    for expected in [hits[1], hits[2], hits[0], hits[1]] {
        tab(&mut app);
        assert_eq!(lit(&app), Some(expected));
    }
    for expected in [hits[0], hits[2]] {
        shift_tab(&mut app);
        assert_eq!(lit(&app), Some(expected));
    }
}

#[test]
fn the_badge_keeps_to_the_moving_cursor_until_the_next_pick() {
    let mut app = drawing();
    three_lines(&mut app);
    let i = app.active_tab;
    let at = screen(&app, 5.0, 5.0);
    assert_eq!(app.selection_cycle_badge(i), None);
    rest(&mut app, at);
    assert_eq!(app.selection_cycle_badge(i), Some(at));

    // Along the lines it does not go off between two picks.
    for step in 1..=30 {
        let along = moved(at, step as f32 * 2.0);
        let _ = app.on_viewport_move(along);
        assert_eq!(app.selection_cycle_badge(i), Some(along), "step {step}");
    }

    // Off the lines the next pick takes it away, and it stays away.
    let off = Point::new(at.x, at.y + 100.0);
    rest(&mut app, off);
    assert_eq!(app.selection_cycle_badge(i), None);
    let _ = app.on_viewport_move(moved(off, 2.0));
    assert_eq!(app.selection_cycle_badge(i), None);
}

#[test]
fn shift_tab_first_lights_the_last_object() {
    let mut app = drawing();
    three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    shift_tab(&mut app);
    assert_eq!(lit(&app), app.status_ui.cycle_hits.last().copied());
}

#[test]
fn tab_does_not_cycle_with_text_typed_a_command_running_or_cycling_off() {
    let mut app = drawing();
    three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let top = lit(&app);

    app.command_line.input = "LI".into();
    tab(&mut app);
    shift_tab(&mut app);
    assert_eq!(lit(&app), top, "text is typed");
    app.command_line.input.clear();

    let _ = app.run_command_line("LINE");
    tab(&mut app);
    shift_tab(&mut app);
    assert!(
        app.selection_ui.lit_cycle.is_none(),
        "LINE asks for a point"
    );
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));

    app.selection_ui.selection_cycling = 0;
    rest(&mut app, at);
    tab(&mut app);
    assert!(app.selection_ui.lit_cycle.is_none(), "cycling is off");
}

#[test]
fn tab_cycles_while_a_command_gathers_objects() {
    let mut app = drawing();
    three_lines(&mut app);
    let _ = app.run_command_line("ERASE");
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    let second = app.status_ui.cycle_hits[1];
    assert_eq!(lit(&app), Some(second));
    click(&mut app, at);
    assert_eq!(selected(&app), vec![second]);
}

#[test]
fn a_two_pixel_move_keeps_the_lit_object_and_the_next_step() {
    let mut app = drawing();
    three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let hits = app.status_ui.cycle_hits.clone();
    tab(&mut app);
    rest(&mut app, moved(at, 2.0));
    assert_eq!(lit(&app), Some(hits[1]));
    tab(&mut app);
    assert_eq!(lit(&app), Some(hits[2]));
}

#[test]
fn the_lit_object_stays_lit_with_the_rollover_off() {
    let mut app = drawing();
    app.theme.model_space.selection_preview = 0;
    three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    assert_eq!(lit(&app), None);
    tab(&mut app);
    let second = app.status_ui.cycle_hits[1];
    rest(&mut app, moved(at, 2.0));
    assert_eq!(lit(&app), Some(second));
}

#[test]
fn a_click_after_a_two_pixel_move_picks_the_lit_object() {
    for mode in [1, 2] {
        let mut app = drawing();
        app.selection_ui.selection_cycling = mode;
        three_lines(&mut app);
        let at = screen(&app, 5.0, 5.0);
        rest(&mut app, at);
        tab(&mut app);
        let second = app.status_ui.cycle_hits[1];
        click(&mut app, moved(at, 2.0));
        assert_eq!(selected(&app), vec![second], "SELECTIONCYCLING {mode}");
        assert!(app.selection_ui.cycle_candidates.is_none(), "no list opens");
    }
}

#[test]
fn leaving_the_pick_box_starts_again() {
    let mut app = drawing();
    three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let top = lit(&app);
    tab(&mut app);
    assert_ne!(lit(&app), top);
    let away = moved(
        at,
        crate::ui::overlay::pick_box_aperture_px(app.prefs.pick_box) + 2.0,
    );
    rest(&mut app, away);
    assert_eq!(lit(&app), top);
    assert!(app.selection_ui.lit_cycle.is_none());
}

#[test]
fn a_zoom_an_edit_or_another_drawing_ends_the_cycle() {
    let mut app = drawing();
    three_lines(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    let i = app.active_tab;
    assert!(app.selection_cycle_holds(i, at));

    app.tabs[i].scene.epochs.camera_generation += 1;
    assert!(!app.selection_cycle_holds(i, at), "the view changed");
    app.tabs[i].scene.epochs.camera_generation -= 1;

    line(&mut app, [0.0, 0.0], [1.0, 0.0]);
    assert!(!app.selection_cycle_holds(i, at), "the drawing changed");

    rest(&mut app, at);
    tab(&mut app);
    assert!(app.selection_cycle_holds(i, at));
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::New));
    let other = app.active_tab;
    assert_ne!(other, i);
    assert!(!app.selection_cycle_holds(other, at), "another drawing");
}

#[test]
fn a_group_is_one_step_only_while_groups_are_picked_whole() {
    let mut app = drawing();
    let lines = three_lines(&mut app);
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .create_group("G".into(), lines[..2].to_vec());
    let at = screen(&app, 5.0, 5.0);
    for (style, steps) in [(1, 2), (0, 3)] {
        app.tabs[i].scene.session.document.header.pick_style = style;
        rest(&mut app, at);
        assert_eq!(app.status_ui.cycle_hits.len(), steps, "PICKSTYLE {style}");
    }
}

#[test]
fn a_click_on_a_lit_group_selects_the_whole_group() {
    let mut app = drawing();
    let lines = three_lines(&mut app);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.pick_style = 1;
    app.tabs[i]
        .scene
        .create_group("G".into(), lines[..2].to_vec());
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    assert_eq!(app.status_ui.cycle_hits.len(), 2);
    tab(&mut app);
    if !lit(&app).is_some_and(|handle| lines[..2].contains(&handle)) {
        tab(&mut app);
    }
    click(&mut app, at);
    assert_eq!(selected(&app), lines[..2].to_vec());
}

#[test]
fn a_hatch_under_a_line_is_in_the_cycle() {
    let mut app = drawing();
    let hatch = fill(&mut app);
    let line = line(&mut app, [0.0, 5.0], [10.0, 5.0]);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    assert_eq!(app.status_ui.cycle_hits, vec![line, hatch]);
    tab(&mut app);
    click(&mut app, at);
    assert_eq!(selected(&app), vec![hatch]);
}

#[test]
fn two_solids_one_behind_the_other_are_both_reached() {
    let mut app = drawing();
    let low = solid(&mut app, 1.0);
    let high = solid(&mut app, 11.0);
    let i = app.active_tab;
    app.tabs[i].wireframe = false;
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    assert_eq!(app.status_ui.cycle_hits, vec![high, low]);
    tab(&mut app);
    click(&mut app, at);
    assert_eq!(selected(&app), vec![low]);

    // In wireframe a solid is picked by its edges only.
    app.tabs[i].wireframe = true;
    rest(&mut app, moved(at, 1.0));
    assert!(app.status_ui.cycle_hits.is_empty());
}

#[test]
fn a_tilted_view_lists_the_same_objects_as_the_plan() {
    let list = |tilted: bool| {
        let mut app = drawing();
        let hatch = fill(&mut app);
        let line = line(&mut app, [0.0, 5.0], [10.0, 5.0]);
        if tilted {
            let i = app.active_tab;
            let scene = &mut app.tabs[i].scene;
            scene
                .view_state
                .camera
                .borrow_mut()
                .snap_to_direction(glam::Vec3::new(-1.0, -1.0, 1.0), glam::Mat4::IDENTITY);
            scene.epochs.camera_generation += 1;
        }
        let at = screen(&app, 5.0, 5.0);
        rest(&mut app, at);
        assert_eq!(
            app.status_ui.cycle_hits,
            vec![line, hatch],
            "tilted: {tilted}"
        );
        app.status_ui.cycle_hits.len()
    };
    assert_eq!(list(false), list(true));
}

#[test]
fn the_list_box_offers_the_same_objects() {
    let mut app = drawing();
    app.selection_ui.selection_cycling = 2;
    let hatch = fill(&mut app);
    let circle = {
        let i = app.active_tab;
        let mut circle = Circle::new();
        circle.center = Vector3::new(5.0, 0.0, 0.0);
        circle.radius = 5.0;
        app.tabs[i].scene.add_entity(EntityType::Circle(circle))
    };
    let at = screen(&app, 5.0, 5.0);
    click(&mut app, at);
    let list = app
        .selection_ui
        .cycle_candidates
        .as_ref()
        .expect("the list opens");
    assert_eq!(list.handles, vec![circle, hatch]);
    assert_eq!(
        selected(&app),
        vec![circle],
        "the first one is picked at once"
    );
}
