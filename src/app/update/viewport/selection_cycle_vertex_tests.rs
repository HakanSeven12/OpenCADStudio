//! Selection cycling goes on from the objects under the cursor to their
//! vertices: Tab lights a vertex, and a click takes its grip.

use super::selection_cycle_hover_tests::*;
use super::*;
use crate::command::DynRole;
use crate::ui::command_line::CommandLineMsg;
use document::entities::{Arc as ArcEntity, LwPolyline};
use document::types::{Vector2, Vector3};
use document::EntityType;

/// The vertex the cycle lit: its object and grip.
fn lit_vertex(app: &OpenCADStudio) -> Option<(Handle, usize)> {
    let vertex = app.selection_ui.lit_cycle?.vertex?;
    assert_eq!(lit(app), Some(vertex.handle), "its object is lit with it");
    Some((vertex.handle, vertex.grip_id))
}

/// Every step of the cycle once round, from the first press of Tab.
fn steps(app: &mut OpenCADStudio, count: usize) -> Vec<(Option<Handle>, Option<usize>)> {
    (0..count)
        .map(|_| {
            tab(app);
            (lit(app), lit_vertex(app).map(|(_, grip)| grip))
        })
        .collect()
}

/// Press Tab until `vertex` is lit, no more than twice round.
fn tab_to(app: &mut OpenCADStudio, vertex: (Handle, usize)) {
    let tabbed = (0..12).any(|_| {
        tab(app);
        lit_vertex(app) == Some(vertex)
    });
    assert!(tabbed, "Tab does not reach {vertex:?}");
}

/// Three lines that end at (5, 5), the cursor's place in these tests.
fn three_ends(app: &mut OpenCADStudio) -> [Handle; 3] {
    [[0.0, 5.0], [5.0, 0.0], [10.0, 5.0]].map(|start| line(app, start, [5.0, 5.0]))
}

fn polyline(app: &mut OpenCADStudio, points: &[[f64; 2]]) -> Handle {
    let i = app.active_tab;
    let points = points.iter().map(|p| Vector2::new(p[0], p[1])).collect();
    let pline = LwPolyline::from_points(points);
    app.tabs[i].scene.add_entity(EntityType::LwPolyline(pline))
}

fn ends(app: &OpenCADStudio, handle: Handle) -> [[f64; 2]; 2] {
    let document = &app.tabs[app.active_tab].scene.session.document;
    match document.get_entity(handle) {
        Some(EntityType::Line(line)) => [&line.start, &line.end].map(|point| [point.x, point.y]),
        other => panic!("a line, not {other:?}"),
    }
}

fn assert_near(got: [f64; 2], want: [f64; 2]) {
    let off = (got[0] - want[0]).hypot(got[1] - want[1]);
    assert!(off < 1e-9, "{got:?}, not {want:?}");
}

/// The grips the drag moves: their objects and grips.
fn dragged(app: &OpenCADStudio) -> Vec<(Handle, usize)> {
    let grip = app.tabs[app.active_tab].active_grip.as_ref();
    grip.map_or_else(Vec::new, |grip| {
        let targets = grip.targets.iter();
        targets
            .map(|target| (target.handle, target.grip_id))
            .collect()
    })
}

fn type_and_enter(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(
            c.to_string(),
        )));
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

#[test]
fn tab_goes_on_from_the_objects_to_their_vertices() {
    let mut app = drawing();
    three_ends(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let hits = app.status_ui.cycle_hits.clone();
    assert_eq!(hits.len(), 3);

    let (a, b, c) = (Some(hits[0]), Some(hits[1]), Some(hits[2]));
    let round = [
        (b, None),
        (c, None),
        (a, Some(1)),
        (b, Some(1)),
        (c, Some(1)),
        (a, None),
    ];
    assert_eq!(steps(&mut app, 6), round);

    shift_tab(&mut app);
    assert_eq!(lit_vertex(&app), Some((hits[2], 1)), "back to the last one");
    shift_tab(&mut app);
    assert_eq!(lit_vertex(&app), Some((hits[1], 1)));
}

#[test]
fn one_line_and_its_end_are_two_steps() {
    let mut app = drawing();
    let line = line(&mut app, [0.0, 5.0], [5.0, 5.0]);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let round = [(Some(line), Some(1)), (Some(line), None)];
    assert_eq!(steps(&mut app, 2), round);

    // Away from its ends a line alone has nothing to cycle.
    let middle = screen(&app, 2.0, 5.0);
    rest(&mut app, middle);
    tab(&mut app);
    assert!(app.selection_ui.lit_cycle.is_none());
}

#[test]
fn a_click_on_a_lit_vertex_takes_its_grip() {
    for mode in [1, 2] {
        let mut app = drawing();
        app.selection_ui.selection_cycling = mode;
        app.prefs.dyn_input = true;
        three_ends(&mut app);
        let at = screen(&app, 5.0, 5.0);
        rest(&mut app, at);
        for _ in 0..4 {
            tab(&mut app);
        }
        let (owner, grip) = lit_vertex(&app).expect("a vertex");
        click(&mut app, moved(at, 2.0));
        assert_eq!(selected(&app), vec![owner], "SELECTIONCYCLING {mode}");
        assert_eq!(dragged(&app), vec![(owner, grip)]);
        assert!(app.selection_ui.cycle_candidates.is_none(), "no list opens");
        assert!(app.selection_ui.lit_cycle.is_none(), "the cycle is over");
        assert!(app.status_ui.cycle_point.is_none(), "and so is its badge");

        // Tab now steps through the dimensions of the grip.
        let i = app.active_tab;
        let focus = |app: &OpenCADStudio| {
            let tab = &app.tabs[app.active_tab];
            tab.dyn_fields[tab.dyn_active].role
        };
        assert!(app.grip_dimensions_shown(i));
        assert_eq!(focus(&app), DynRole::LengthChange);
        tab(&mut app);
        assert_eq!(focus(&app), DynRole::Distance);
    }
}

#[test]
fn a_length_typed_after_the_click_moves_only_that_end() {
    let mut app = drawing();
    app.prefs.dyn_input = true;
    let lines = three_ends(&mut app);
    let i = app.active_tab;
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab_to(&mut app, (lines[0], 1));
    let undo = app.tabs[i].history.undo_stack.len();
    click(&mut app, at);
    tab(&mut app);
    type_and_enter(&mut app, "8");
    assert_near(ends(&app, lines[0])[0], [0.0, 5.0]);
    assert_near(ends(&app, lines[0])[1], [8.0, 5.0]);
    assert_near(ends(&app, lines[1])[1], [5.0, 5.0]);
    assert_near(ends(&app, lines[2])[1], [5.0, 5.0]);
    let depth = app.tabs[i].history.undo_stack.len();
    assert_eq!(depth, undo + 1, "one undo step");
    assert!(app.tabs[i].active_grip.is_none());
    assert!(app.tabs[i].hot_grips.is_empty(), "no grip stays hot");
}

/// Coincident grips of selected objects move together in a plain click. The
/// one the cycle lit moves alone, and the selection stays.
#[test]
fn a_lit_vertex_moves_alone_among_selected_coincident_ends() {
    let mut app = drawing();
    let lines = three_ends(&mut app);
    let i = app.active_tab;
    app.tabs[i].scene.select_entities(&lines);
    app.refresh_selected_grips();
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab_to(&mut app, (lines[1], 1));
    click(&mut app, at);
    assert_eq!(dragged(&app), vec![(lines[1], 1)]);
    assert_eq!(selected(&app), lines.to_vec());
}

#[test]
fn shift_click_leaves_the_lit_vertex_hot() {
    let mut app = drawing();
    let line = line(&mut app, [0.0, 5.0], [5.0, 5.0]);
    let i = app.active_tab;
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    app.keys.shift_down = true;
    click(&mut app, at);
    assert_eq!(selected(&app), vec![line]);
    assert!(app.tabs[i].active_grip.is_none(), "nothing is dragged");
    assert!(app.tabs[i].hot_grips.contains(&(line, 1)));
}

/// The nearest vertex comes first, and those that carry no dimensions, such
/// as a middle or a centre, are left out.
#[test]
fn the_vertices_are_line_and_arc_ends_and_polyline_vertices() {
    let mut app = drawing();
    let pline = polyline(&mut app, &[[0.0, 5.0], [5.0, 5.0], [5.0, 10.0]]);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    assert_eq!(lit_vertex(&app), Some((pline, 1)));
    let middle = screen(&app, 2.5, 5.0);
    rest(&mut app, middle);
    tab(&mut app);
    assert!(app.selection_ui.lit_cycle.is_none(), "a segment's middle");

    let mut app = drawing();
    let i = app.active_tab;
    let quarter = std::f64::consts::FRAC_PI_2;
    let centre = Vector3::new(0.0, 0.0, 0.0);
    let arc = ArcEntity::from_center_radius_angles(centre, 5.0, 0.0, quarter);
    let arc = app.tabs[i].scene.add_entity(EntityType::Arc(arc));
    for (place, grip) in [([5.0, 0.0], Some(1)), ([0.0, 5.0], Some(2))] {
        let at = screen(&app, place[0], place[1]);
        rest(&mut app, at);
        tab(&mut app);
        assert_eq!(lit_vertex(&app), grip.map(|grip| (arc, grip)));
    }
    let half = 5.0 * std::f64::consts::FRAC_1_SQRT_2;
    let at = screen(&app, half, half);
    rest(&mut app, at);
    tab(&mut app);
    assert!(app.selection_ui.lit_cycle.is_none(), "the arc's middle");
}

#[test]
fn the_nearest_vertex_comes_first() {
    let mut app = drawing();
    app.theme.model_space.grip_size = 12;
    let at = screen(&app, 5.0, 5.0);
    let pixel = 1.0 / f64::from(screen(&app, 6.0, 5.0).x - at.x);
    let far = line(&mut app, [0.0, 5.0], [5.0 - 10.0 * pixel, 5.0]);
    let near = line(&mut app, [10.0, 5.0], [5.0 + 7.0 * pixel, 5.0]);
    rest(&mut app, at);
    assert!(
        app.status_ui.cycle_hits.is_empty(),
        "no line is under the cursor"
    );
    let round = [(Some(near), Some(1)), (Some(far), Some(1))];
    assert_eq!(steps(&mut app, 2), round);
}

#[test]
fn the_reach_is_the_larger_of_pickbox_and_gripsize() {
    for (pick_box, grip_size, reach) in [(3, 5, 5.0), (3, 12, 12.0), (10, 5, 10.0)] {
        let mut app = drawing();
        app.prefs.pick_box = pick_box;
        app.theme.model_space.grip_size = grip_size;
        let line = line(&mut app, [0.0, 5.0], [5.0, 5.0]);
        let end = screen(&app, 5.0, 5.0);
        rest(&mut app, moved(end, reach - 0.5));
        // The line itself comes first where the pick box reaches it.
        let round = steps(&mut app, 2);
        assert!(
            round.contains(&(Some(line), Some(1))),
            "PICKBOX {pick_box}, GRIPSIZE {grip_size}: {round:?}"
        );

        rest(&mut app, moved(end, 40.0));
        rest(&mut app, moved(end, reach + 0.5));
        assert!(steps(&mut app, 2).iter().all(|(_, grip)| grip.is_none()));
    }
}

#[test]
fn tab_alone_changes_nothing_in_the_drawing() {
    let mut app = drawing();
    three_ends(&mut app);
    let i = app.active_tab;
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    let undo = app.tabs[i].history.undo_stack.len();
    let epoch = app.tabs[i].scene.epochs.geometry_epoch;
    for _ in 0..4 {
        tab(&mut app);
    }
    assert!(lit_vertex(&app).is_some());
    assert!(selected(&app).is_empty());
    assert!(app.tabs[i].active_grip.is_none());
    assert!(app.tabs[i].hot_grips.is_empty());
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, epoch);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
}

/// The rest of a vertex cycle's rules are the object cycle's: the lit vertex
/// survives a small move and ends with a larger one, a zoom or an edit.
#[test]
fn a_lit_vertex_stays_over_a_small_move_only() {
    let mut app = drawing();
    let ends = three_ends(&mut app);
    let i = app.active_tab;
    let at = screen(&app, 5.0, 5.0);
    let light = |app: &mut OpenCADStudio| {
        rest(app, at);
        for _ in 0..3 {
            tab(app);
        }
        assert!(lit_vertex(app).is_some());
    };
    light(&mut app);
    let first = lit_vertex(&app);
    rest(&mut app, moved(at, 2.0));
    assert_eq!(lit_vertex(&app), first);
    tab(&mut app);
    assert_ne!(lit_vertex(&app), first, "Tab goes on from it");
    rest(&mut app, moved(at, 60.0));
    assert!(app.selection_ui.lit_cycle.is_none(), "the cursor left");

    light(&mut app);
    app.tabs[i].scene.epochs.camera_generation += 1;
    click(&mut app, at);
    assert!(app.tabs[i].active_grip.is_none(), "the view changed");
    assert!(selected(&app).iter().all(|handle| ends.contains(handle)));
}

#[test]
fn a_locked_layer_offers_the_object_only() {
    let mut app = drawing();
    let locked = line(&mut app, [0.0, 5.0], [5.0, 5.0]);
    let i = app.active_tab;
    let mut layer = document::tables::Layer::new("LOCKED");
    layer.flags.locked = true;
    let document = &mut app.tabs[i].scene.session.document;
    let _ = document.layers.add(layer);
    if let Some(entity) = document.get_entity_mut(locked) {
        entity.common_mut().layer = "LOCKED".into();
    }
    assert!(app.tabs[i].scene.is_layer_locked(locked));
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    assert!(app.selection_ui.lit_cycle.is_none());
}

#[test]
fn a_group_offers_vertices_only_while_its_members_are_picked_alone() {
    for (style, offered) in [(1, false), (0, true)] {
        let mut app = drawing();
        let i = app.active_tab;
        let lines = [
            line(&mut app, [0.0, 5.0], [5.0, 5.0]),
            line(&mut app, [0.0, 0.0], [10.0, 0.0]),
        ];
        app.tabs[i].scene.create_group("G".into(), lines.to_vec());
        app.tabs[i].scene.session.document.header.pick_style = style;
        let at = screen(&app, 5.0, 5.0);
        rest(&mut app, at);
        tab(&mut app);
        assert_eq!(lit_vertex(&app).is_some(), offered, "PICKSTYLE {style}");
    }
}

#[test]
fn no_vertex_past_the_grip_object_limit() {
    let mut app = drawing();
    app.prefs.grip_object_limit = 1;
    let i = app.active_tab;
    let kept = line(&mut app, [0.0, 0.0], [10.0, 0.0]);
    let end = line(&mut app, [0.0, 5.0], [5.0, 5.0]);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    assert_eq!(
        lit_vertex(&app),
        Some((end, 1)),
        "one object is not over it"
    );

    app.tabs[i].scene.select_entity(kept, true);
    app.refresh_selected_grips();
    rest(&mut app, moved(at, 60.0));
    rest(&mut app, at);
    tab(&mut app);
    assert_eq!(lit_vertex(&app), None, "two selected objects show no grips");
}

#[test]
fn commands_the_badge_and_the_list_see_objects_only() {
    let mut app = drawing();
    app.selection_ui.selection_cycling = 2;
    let lines = three_ends(&mut app);
    let at = screen(&app, 5.0, 5.0);
    // The vertices were found before the command started.
    rest(&mut app, at);
    let _ = app.run_command_line("ERASE");
    for _ in 0..6 {
        tab(&mut app);
        assert_eq!(lit_vertex(&app), None);
        assert!(lit(&app).is_some());
    }
    rest(&mut app, at);
    for _ in 0..6 {
        tab(&mut app);
        assert_eq!(lit_vertex(&app), None);
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));

    let mut app = drawing();
    app.selection_ui.selection_cycling = 2;
    three_ends(&mut app);
    click(&mut app, at);
    let list = app.selection_ui.cycle_candidates.as_ref();
    let list = list.expect("the list opens");
    assert_eq!(list.handles.len(), lines.len());
}

#[test]
fn a_command_started_on_a_lit_vertex_does_not_take_its_grip() {
    let mut app = drawing();
    line(&mut app, [0.0, 5.0], [5.0, 5.0]);
    let i = app.active_tab;
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    assert!(lit_vertex(&app).is_some());
    let _ = app.run_command_line("LINE");
    click(&mut app, at);
    assert!(app.tabs[i].active_grip.is_none());
    assert!(app.tabs[i].active_cmd.is_some(), "LINE took the point");
}

#[test]
fn with_cycling_off_tab_reaches_no_vertex() {
    let mut app = drawing();
    app.selection_ui.selection_cycling = 0;
    three_ends(&mut app);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    tab(&mut app);
    assert!(app.selection_ui.lit_cycle.is_none());
}

/// The vertices found before an edit may have moved: they are not offered
/// until the cursor rests again.
#[test]
fn an_edit_ends_the_vertices_until_the_cursor_rests_again() {
    let mut app = drawing();
    line(&mut app, [0.0, 5.0], [5.0, 5.0]);
    let at = screen(&app, 5.0, 5.0);
    rest(&mut app, at);
    line(&mut app, [0.0, 0.0], [10.0, 0.0]);
    tab(&mut app);
    assert_eq!(lit_vertex(&app), None);
    rest(&mut app, at);
    tab(&mut app);
    assert!(lit_vertex(&app).is_some());
}
