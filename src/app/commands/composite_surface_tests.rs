//! CREATECOMPOSITESURFACE carried out, at survey coordinates
//! (E 500 000 / N 6 000 000).

use super::*;
use document::classes::civil as c3d;
use document::types::Vector3;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    (app, i)
}

/// A level TIN surface at `z` over the local square `(x0, y0)`-`(x1, y1)`.
fn square(
    app: &mut OpenCADStudio,
    name: &str,
    (x0, y0): (f64, f64),
    (x1, y1): (f64, f64),
    z: f64,
) -> Handle {
    let v: Vec<Vector3> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .iter()
        .map(|&(x, y)| Vector3::new(E + x, N + y, z))
        .collect();
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    c3d::add_tin_surface_from_triangles(doc, name, &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None)
        .unwrap()
}

/// The elevation of surface `h` at local `(x, y)`.
fn at(app: &OpenCADStudio, h: Handle, x: f64, y: f64) -> Option<f64> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let tin = ocs_model::entities::civil::engine_tin(doc, h)?;
    let (x, y) = (E + x, N + y);
    tin.drawn_triangles().iter().find_map(|[a, b, c]| {
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
        let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
        let l3 = 1.0 - l1 - l2;
        (l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9).then(|| l1 * a.z + l2 * b.z + l3 * c.z)
    })
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

fn handle(app: &OpenCADStudio, name: &str) -> Option<Handle> {
    super::super::surfaces::surfaces(&app.tabs[app.active_tab].scene.session.document)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, h)| Handle::new(h))
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let i = app.active_tab;
    let _ = start_createcompositesurface(app, line, i);
}

/// Ground, a design and a dig; each the lowest in a different place.
fn job(app: &mut OpenCADStudio) -> (Handle, Handle, Handle) {
    let ground = square(app, "Ground", (0.0, 0.0), (40.0, 40.0), 10.0);
    let design = square(app, "Design", (5.0, 5.0), (25.0, 25.0), 9.5);
    let dig = square(app, "Dig", (20.0, 20.0), (30.0, 30.0), 9.0);
    (ground, design, dig)
}

/// Typed, the command makes the composite as one undo step and reports it.
#[test]
fn a_typed_line_makes_a_lowest_as_one_undo_step() {
    let (mut app, _) = app();
    let (ground, design, dig) = job(&mut app);
    run(
        &mut app,
        r#"CREATECOMPOSITESURFACE NAME "Bottom" METHOD LOWEST SOURCE "Ground" SOURCE "Design" SOURCE "Dig""#,
    );
    let low = handle(&app, "Bottom").expect("the composite");
    assert!(
        near(at(&app, low, 10.0, 10.0), 9.5)
            && near(at(&app, low, 28.0, 28.0), 9.0)
            && near(at(&app, low, 35.0, 5.0), 10.0)
    );
    let doc = &app.tabs[app.active_tab].scene.session.document;
    assert_eq!(
        composite::composite_of(doc, low),
        Some(Composite {
            method: Method::Lowest,
            sources: vec![ground, design, dig]
        })
    );
    let _ = app.update(crate::app::Message::History(
        crate::ui::messages::HistoryMsg::Undo,
    ));
    assert_eq!(
        handle(&app, "Bottom"),
        None,
        "one UNDO takes the composite back"
    );
    assert!(handle(&app, "Dig").is_some());
}

/// A refused line (an unknown surface, a name already used, a loop) changes
/// nothing and leaves no undo step.
#[test]
fn refused_lines_change_nothing() {
    let (mut app, i) = app();
    job(&mut app);
    run(
        &mut app,
        r#"CREATECOMPOSITESURFACE NAME "Top" SOURCE "Ground" SOURCE "Design""#,
    );
    let entities = app.tabs[i].scene.session.document.entities().count();
    let undo = app.tabs[i].history.undo_stack.len();
    for line in [
        r#"CREATECOMPOSITESURFACE NAME "X" SOURCE "Ground" SOURCE "Nowhere""#,
        r#"CREATECOMPOSITESURFACE NAME "Ground" SOURCE "Design""#,
        r#"CREATECOMPOSITESURFACE NAME "X" SOURCE "Ground" SOURCE "Ground""#,
        r#"CREATECOMPOSITESURFACE EDIT "Top" SOURCE "Ground" SOURCE "Top""#,
        r#"CREATECOMPOSITESURFACE EDIT "Design" SOURCE "Ground""#,
        r#"CREATECOMPOSITESURFACE NAME "X" LAYER "No such layer" SOURCE "Ground""#,
    ] {
        run(&mut app, line);
        assert_eq!(
            app.tabs[i].scene.session.document.entities().count(),
            entities,
            "{line}"
        );
        assert_eq!(
            app.tabs[i].history.undo_stack.len(),
            undo,
            "no undo step for {line}"
        );
    }
}

/// The composite follows its sources: a dig surveyed deeper rebuilds the
/// lowest, and through it the paste composite made of it; a deleted source
/// is dropped from the list.
#[test]
fn composites_follow_their_sources() {
    let (mut app, i) = app();
    let (ground, design, dig) = job(&mut app);
    run(
        &mut app,
        r#"CREATECOMPOSITESURFACE NAME "Low" METHOD LOWEST SOURCE "Design" SOURCE "Dig""#,
    );
    run(
        &mut app,
        r#"CREATECOMPOSITESURFACE NAME "Top" METHOD PASTE SOURCE "Ground" SOURCE "Low""#,
    );
    let (low, top) = (handle(&app, "Low").unwrap(), handle(&app, "Top").unwrap());
    assert!(near(at(&app, top, 28.0, 28.0), 9.0) && near(at(&app, top, 35.0, 5.0), 10.0));
    // The dig surveyed again, 0.5 m deeper.
    let deeper = square(&mut app, "Deeper", (20.0, 20.0), (30.0, 30.0), 8.5);
    let doc = &mut app.tabs[i].scene.session.document;
    let mut edited = doc.get_entity(deeper).unwrap().clone();
    doc.remove_entity(deeper);
    edited.common_mut().handle = dig;
    *doc.get_entity_mut(dig).unwrap() = edited;
    app.tabs[i]
        .scene
        .bump_entities(&[(dig, ChangeKind::Modified)]);
    assert!(
        near(at(&app, low, 28.0, 28.0), 8.5),
        "the lowest follows the dig"
    );
    assert!(
        near(at(&app, top, 28.0, 28.0), 8.5),
        "and the paste composite follows the lowest"
    );
    // The design deleted: the lowest is the dig alone.
    let doc = &mut app.tabs[i].scene.session.document;
    doc.remove_entity(design);
    app.tabs[i]
        .scene
        .bump_entities(&[(design, ChangeKind::Removed)]);
    let doc = &app.tabs[i].scene.session.document;
    assert_eq!(
        composite::composite_of(doc, low).unwrap().sources,
        vec![dig]
    );
    assert_eq!(at(&app, low, 10.0, 10.0), None);
    assert!(
        near(at(&app, top, 10.0, 10.0), 10.0),
        "the ground shows where the design was"
    );
    assert_eq!(
        composite::composite_of(doc, top).unwrap().sources,
        vec![ground, low]
    );
}

/// Bare, the command opens the palette; Apply makes the composite and the
/// palette stays on it, so a second Apply changes it.
#[test]
fn the_palette_makes_and_changes_a_composite() {
    use crate::ui::window::composite_surface::{method_label, CompositeSurfaceMsg as M};
    let (mut app, i) = app();
    job(&mut app);
    run(&mut app, "CREATECOMPOSITESURFACE");
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::CompositeSurface)
    );
    let state = app
        .dialogs
        .composite_surface_dialog
        .as_ref()
        .expect("the palette");
    assert_eq!(state.surfaces, ["Ground", "Design", "Dig"]);
    assert_eq!(state.name, "New Composite Surface");
    for (pick, add) in [("Ground", true), ("Dig", true)] {
        let _ = app.update(crate::app::Message::CompositeSurface(M::Pick(pick.into())));
        if add {
            let _ = app.update(crate::app::Message::CompositeSurface(M::Add));
        }
    }
    let _ = app.update(crate::app::Message::CompositeSurface(M::Apply));
    let made = handle(&app, "New Composite Surface").expect("made by Apply");
    assert!(
        near(at(&app, made, 25.0, 25.0), 9.0),
        "the dig pasted on the ground"
    );
    let state = app.dialogs.composite_surface_dialog.as_ref().unwrap();
    assert_eq!(state.editing.as_deref(), Some("New Composite Surface"));
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::CompositeSurface),
        "the palette stays open"
    );
    // Dig first, ground last: the ground covers the dig. Then highest.
    let _ = app.update(crate::app::Message::CompositeSurface(M::Select(1)));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Up));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Apply));
    assert!(near(at(&app, made, 25.0, 25.0), 10.0));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Method(
        method_label("HIGHEST"),
    )));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Apply));
    assert_eq!(
        handle(&app, "New Composite Surface"),
        Some(made),
        "made again in place"
    );
    let doc = &app.tabs[i].scene.session.document;
    assert_eq!(
        composite::composite_of(doc, made).unwrap().method,
        Method::Highest
    );
    // The next new one is numbered.
    assert_eq!(
        app.dialogs
            .composite_surface_dialog
            .as_ref()
            .unwrap()
            .new_name,
        "New Composite Surface (1)"
    );
    let _ = app.update(crate::app::Message::CompositeSurface(M::Composite(
        "(new composite)".into(),
    )));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Pick(
        "Design".into(),
    )));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Add));
    let _ = app.update(crate::app::Message::CompositeSurface(M::Apply));
    assert!(handle(&app, "New Composite Surface (1)").is_some());
}
