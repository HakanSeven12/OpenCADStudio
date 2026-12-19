//! SURFACEOFFSET carried out, at survey coordinates (E 500 000 / N 6 900 000).

use super::*;
use document::entities::{Circle, LwPolyline, LwVertex};
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A drawing with the surface "Top", 40 m square, falling 2% to the east
/// from 10.0.
fn app() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let v: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)].iter().map(|&(x, y)| Vector3::new(E + x, N + y, 10.0 - 0.02 * x)).collect();
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    let top = c3d::add_tin_surface_from_triangles(doc, "Top", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    (app, top)
}

fn add(app: &mut OpenCADStudio, entity: EntityType) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(entity)
}

fn ring(app: &mut OpenCADStudio, points: &[(f64, f64, f64)], closed: bool) -> Handle {
    let mut p = LwPolyline::new();
    for (x, y, bulge) in points {
        let mut v = LwVertex::new(Vector2::new(E + x, N + y));
        v.bulge = *bulge;
        p.vertices.push(v);
    }
    p.is_closed = closed;
    add(app, EntityType::LwPolyline(p))
}

fn square(app: &mut OpenCADStudio, x: f64, y: f64, size: f64) -> Handle {
    ring(app, &[(x, y, 0.0), (x + size, y, 0.0), (x + size, y + size, 0.0), (x, y + size, 0.0)], true)
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

fn names(app: &OpenCADStudio) -> Vec<String> {
    super::super::surfaces::surfaces(&app.tabs[app.active_tab].scene.session.document).into_iter().map(|(n, _)| n).collect()
}

fn surface(app: &OpenCADStudio, name: &str) -> Handle {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let found = super::super::surfaces::surfaces(doc).into_iter().find(|(n, _)| n == name);
    Handle::new(found.unwrap_or_else(|| panic!("no surface {name}")).1)
}

fn at(app: &OpenCADStudio, name: &str, x: f64, y: f64) -> Option<f64> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    crate::entities::civil::engine_tin(doc, surface(app, name)).unwrap().elevations().at(E + x, N + y)
}

fn area(app: &OpenCADStudio, name: &str) -> f64 {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let tin = crate::entities::civil::engine_tin(doc, surface(app, name)).unwrap();
    tin.drawn_triangles().iter().map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) / 2.0).sum()
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

#[test]
fn a_typed_line_makes_each_layer_inside_the_boundary_as_one_undo_step() {
    let (mut app, _) = app();
    let b = square(&mut app, 10.0, 10.0, 12.0);
    let hole = square(&mut app, 12.0, 12.0, 3.0);
    run(&mut app, &format!(r#"SURFACEOFFSET SURFACE "Top" OFFSET -0.05 OFFSET -0.53 BOUNDARY {:X} EXCEPT {:X} NAME "3A""#, b.value(), hole.value()));
    assert_eq!(names(&app), ["Top", "3A -0.05", "3A -0.53"]);
    for (name, depth) in [("3A -0.05", 0.05), ("3A -0.53", 0.53)] {
        assert!(near(at(&app, name, 20.0, 11.0), 10.0 - 0.4 - depth), "{name}");
        assert_eq!(at(&app, name, 13.0, 13.0), None);
        assert_eq!(at(&app, name, 23.0, 11.0), None);
        assert!((area(&app, name) - 135.0).abs() < 1e-3);
    }
    assert!(near(at(&app, "Top", 20.0, 11.0), 9.6));
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert_eq!(names(&app), ["Top"]);
}

#[test]
fn several_boundaries_are_numbered_and_a_bad_one_is_named() {
    let (mut app, top) = app();
    let (a, b) = (square(&mut app, 1.0, 1.0, 5.0), square(&mut app, 11.0, 1.0, 5.0));
    let open = ring(&mut app, &[(1.0, 1.0, 0.0), (5.0, 1.0, 0.0), (5.0, 5.0, 0.0), (1.0, 5.0, 0.0)], false);
    let edge = square(&mut app, 35.0, 35.0, 10.0);
    let request = Request { offsets: vec![-0.2], boundaries: vec![a, open, b, edge], ..Request::default() };
    let i = app.active_tab;
    let said = app.offset_surface(i, top, &request).unwrap();
    assert_eq!(names(&app), ["Top", "Top -0.2 (1)", "Top -0.2 (2)", "Top -0.2 (3)"]);
    assert!(said.contains(&format!("object {:X} is not a closed outline", open.value())), "{said}");
    assert!(said.contains("does not reach all") && said.contains(&format!("{:X}", edge.value())), "{said}");
    assert!((area(&app, "Top -0.2 (3)") - 25.0).abs() < 1e-3);
    // Nothing to make: an error, no surface and no undo step.
    let undo = app.tabs[i].history.undo_stack.len();
    assert!(app.offset_surface(i, top, &Request { offsets: vec![-0.2], boundaries: vec![open], ..Request::default() }).is_err());
    assert_eq!((names(&app).len(), app.tabs[i].history.undo_stack.len()), (4, undo));
}

#[test]
fn arcs_of_a_boundary_are_followed() {
    let (mut app, _) = app();
    // A 10 m square with a half circle on its east side.
    let d = ring(&mut app, &[(5.0, 5.0, 0.0), (15.0, 5.0, 1.0), (15.0, 15.0, 0.0), (5.0, 15.0, 0.0)], true);
    let c = add(&mut app, EntityType::Circle(Circle::from_center_radius(Vector3::new(E + 30.0, N + 20.0, 0.0), 4.0)));
    run(&mut app, &format!("SURFACEOFFSET SURFACE Top OFFSET 0.1 BOUNDARY {:X} NAME D", d.value()));
    run(&mut app, &format!("SURFACEOFFSET SURFACE Top OFFSET 0.1 BOUNDARY {:X} NAME C", c.value()));
    let pi = std::f64::consts::PI;
    assert!((area(&app, "D") - (100.0 + pi * 12.5)).abs() < 1e-2, "{}", area(&app, "D"));
    assert!((area(&app, "C") - pi * 16.0).abs() < 1e-2);
    assert!(near(at(&app, "D", 19.9, 10.0), 10.0 - 0.398 + 0.1));
}

#[test]
fn a_taken_name_and_an_unknown_surface_are_refused() {
    let (mut app, _) = app();
    let b = square(&mut app, 1.0, 1.0, 5.0);
    run(&mut app, &format!("SURFACEOFFSET SURFACE Top OFFSET -1 BOUNDARY {:X} NAME top", b.value()));
    run(&mut app, &format!("SURFACEOFFSET SURFACE Nope OFFSET -1 BOUNDARY {:X}", b.value()));
    assert_eq!(names(&app), ["Top"]);
}

/// Boundaries with a gap between them, as the parts of one surface.
#[test]
fn several_boundaries_make_one_surface_with_parts() {
    let (mut app, _) = app();
    let (a, b) = (square(&mut app, 1.0, 1.0, 5.0), square(&mut app, 11.0, 1.0, 5.0));
    // One laid over the first: the shared area counts once.
    let c = square(&mut app, 3.0, 1.0, 5.0);
    run(&mut app, &format!("SURFACEOFFSET SURFACE Top OFFSET -0.1,-0.2 BOUNDARY {:X} BOUNDARY {:X} BOUNDARY {:X} NAME Layer PARTS ONE", a.value(), b.value(), c.value()));
    assert_eq!(names(&app), ["Top", "Layer -0.1", "Layer -0.2"]);
    assert!((area(&app, "Layer -0.2") - 60.0).abs() < 1e-3);
    assert!(near(at(&app, "Layer -0.2", 12.0, 3.0), 10.0 - 0.24 - 0.2));
    assert_eq!(at(&app, "Layer -0.2", 9.0, 3.0), None);
}

/// The panel: opened on what is selected, a pick on the screen, Apply.
#[test]
fn the_panel_picks_and_applies() {
    use crate::app::ModalKind;
    let (mut app, _) = app();
    let (a, b) = (square(&mut app, 1.0, 1.0, 5.0), square(&mut app, 11.0, 1.0, 5.0));
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(a, false);
    run(&mut app, "SURFACEOFFSET");
    assert_eq!(app.active_modal, Some(ModalKind::SurfaceOffset));
    let state = |app: &OpenCADStudio| app.dialogs.surface_offset_dialog.clone().unwrap();
    assert_eq!((state(&app).source, state(&app).boundaries), (Some(0), vec![a.value()]));
    // The panel steps aside, and comes back with both.
    let send = |app: &mut OpenCADStudio, m| drop(app.update(Message::SurfaceOffset(m)));
    send(&mut app, SurfaceOffsetMsg::PickBoundaries);
    assert!(app.active_modal.is_none() && app.tabs[i].active_cmd.is_some());
    let _ = app.dispatch_command(&format!("{PICKED} BOUNDARY {:X} {:X}", a.value(), b.value()));
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!((app.active_modal, state(&app).boundaries.len()), (Some(ModalKind::SurfaceOffset), 2));
    send(&mut app, SurfaceOffsetMsg::Offset("-0.3".into()));
    send(&mut app, SurfaceOffsetMsg::Name("Subgrade".into()));
    send(&mut app, SurfaceOffsetMsg::One(true));
    send(&mut app, SurfaceOffsetMsg::Apply);
    assert_eq!(names(&app), ["Top", "Subgrade"]);
    assert!((area(&app, "Subgrade") - 50.0).abs() < 1e-3);
    assert!(state(&app).said.unwrap().is_ok() && state(&app).boundaries.is_empty());
    assert_eq!(app.active_modal, Some(ModalKind::SurfaceOffset), "open for the next");
    assert!(state(&app).made, "a second click does not take the whole surface");
    // Escape while picking: nothing changes.
    send(&mut app, SurfaceOffsetMsg::PickSurface);
    let _ = app.dispatch_command(PICKED);
    assert_eq!(state(&app).source, Some(0));
}

/// Without a boundary: the whole surface, less what is left out.
#[test]
fn without_a_boundary_the_whole_surface_is_offset() {
    let (mut app, top) = app();
    run(&mut app, "SURFACEOFFSET SURFACE Top OFFSET -0.5 NAME All");
    assert_eq!(names(&app), ["Top", "All"]);
    assert!((area(&app, "All") - 1600.0).abs() < 1e-6);
    assert!(near(at(&app, "All", 20.0, 11.0), 10.0 - 0.4 - 0.5));
    let hole = square(&mut app, 12.0, 12.0, 3.0);
    let i = app.active_tab;
    let said = app.offset_surface(i, top, &Request { offsets: vec![-0.1], except: vec![hole], ..Request::default() }).unwrap();
    assert!((area(&app, "Top -0.1") - 1591.0).abs() < 1e-3);
    assert_eq!(at(&app, "Top -0.1", 13.0, 13.0), None);
    assert!(!said.contains("does not reach"), "{said}");
}
