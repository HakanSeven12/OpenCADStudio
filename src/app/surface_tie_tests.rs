//! SURFACETIE carried out, at survey coordinates (E 500,000 / N 6,000,000).

use crate::app::OpenCADStudio;
use crate::modules::surface::command::SurfaceRequest;
use crate::scene::surface_tie::link_of;
use document::entities::Polyline3D;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle, classes::aec::civil as c3d};

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    (app, i)
}

/// A level TIN surface at `z` over local -100..100 m in 10 m squares, the
/// squares `hole(column, row)` left out (column 10 starts at x = 0).
fn ground(
    app: &mut OpenCADStudio,
    name: &str,
    z: f64,
    hole: impl Fn(usize, usize) -> bool,
) -> Handle {
    let n = 20;
    let at = |c: usize, r: usize| {
        Vector3::new(E + 10.0 * c as f64 - 100.0, N + 10.0 * r as f64 - 100.0, z)
    };
    let vertices: Vec<Vector3> = (0..=n)
        .flat_map(|r| (0..=n).map(move |c| (c, r)))
        .map(|(c, r)| at(c, r))
        .collect();
    let id = |c: usize, r: usize| r * (n + 1) + c;
    let (mut triangles, mut hidden) = (Vec::new(), Vec::new());
    for r in 0..n {
        for c in 0..n {
            if hole(c, r) {
                continue;
            }
            triangles.push([id(c, r), id(c + 1, r), id(c + 1, r + 1)]);
            triangles.push([id(c, r), id(c + 1, r + 1), id(c, r + 1)]);
            hidden.extend([false; 2]);
        }
    }
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    c3d::add_tin_surface_from_triangles(doc, name, &vertices, &triangles, &hidden, None)
        .expect("the surface is written")
}

/// A 3D polyline through local points.
fn string(app: &mut OpenCADStudio, points: &[[f64; 3]]) -> Handle {
    let i = app.active_tab;
    let points = points
        .iter()
        .map(|p| Vector3::new(E + p[0], N + p[1], p[2]))
        .collect();
    app.tabs[i]
        .scene
        .add_entity(EntityType::Polyline3D(Box::new(Polyline3D::from_points(points))))
}

fn run(
    app: &mut OpenCADStudio,
    objects: [Vec<Handle>; 3],
    texts: &[(&'static str, &str)],
) -> Result<String, String> {
    let req = SurfaceRequest {
        command: "SURFACETIE",
        objects,
        picks: Default::default(),
        points: Vec::new(),
        values: [("interval", 1.0), ("max_distance", 50.0)]
            .into_iter()
            .collect(),
        texts: texts.iter().map(|(k, v)| (*k, v.to_string())).collect(),
    };
    app.civil(app.active_tab, &req)
}

/// The ties in the drawing: each reference and the 3D polylines of its block.
fn ties(app: &OpenCADStudio) -> Vec<(Handle, Vec<Polyline3D>)> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .filter(|e| link_of(e).is_some())
        .map(|e| {
            let EntityType::Insert(insert) = e else {
                unreachable!()
            };
            let record = doc
                .block_records
                .iter()
                .find(|r| r.name == insert.block_name)
                .expect("its block");
            let strings = record
                .entity_handles
                .iter()
                .filter_map(|h| match doc.get_entity(*h) {
                    Some(EntityType::Polyline3D(p)) => Some(p.as_ref().clone()),
                    _ => None,
                })
                .collect();
            (insert.common.handle, strings)
        })
        .collect()
}

fn tin_surfaces(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter(|e| crate::modules::surface::command::civil_class(e) == Some("AECC_TIN_SURFACE"))
        .count()
}

fn local(p: Vector3) -> (f64, f64, f64) {
    (p.x - E, p.y - N, p.z)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn surfacetie_daylights_fill_on_the_right_and_cut_on_the_left() {
    let (mut app, _) = app();
    let target = ground(&mut app, "Ground", 10.0, |_, _| false);
    // 2 m above at 1 in 4 to the right (south): 8 m out.
    let fill = string(&mut app, &[[0.0, 0.0, 12.0], [20.0, 0.0, 12.0]]);
    let message = run(&mut app, [vec![fill], vec![target], Vec::new()], &[]).unwrap();
    assert!(
        message.contains("21 batter(s), 1 daylight string(s)"),
        "{message}"
    );
    // 3 m below at 2:1 (1 in 2) to the left (north): 6 m out.
    let cut = string(&mut app, &[[0.0, 50.0, 7.0], [20.0, 50.0, 7.0]]);
    run(
        &mut app,
        [vec![cut], vec![target], Vec::new()],
        &[("side", "Left"), ("cut", "2:1")],
    )
    .unwrap();
    let made = ties(&app);
    assert_eq!(made.len(), 2);
    let ys = |k: usize| {
        made[k].1[0]
            .vertices
            .iter()
            .map(|v| local(v.position))
            .collect::<Vec<_>>()
    };
    assert!(
        ys(0)
            .iter()
            .all(|&(_, y, z)| near(y, -8.0) && near(z, 10.0)),
        "{:?}",
        ys(0)
    );
    assert!(
        ys(1)
            .iter()
            .all(|&(_, y, z)| near(y, 56.0) && near(z, 10.0)),
        "{:?}",
        ys(1)
    );
    // A slope it cannot read, or no surface, is refused and adds nothing.
    assert!(
        run(
            &mut app,
            [vec![fill], vec![target], Vec::new()],
            &[("fill", "steep")]
        )
        .is_err()
    );
    assert!(run(&mut app, [vec![fill], Vec::new(), Vec::new()], &[]).is_err());
    assert_eq!(ties(&app).len(), 2);
}

#[test]
fn surfacetie_round_and_square_corners() {
    let (mut app, _) = app();
    let target = ground(&mut app, "Ground", 10.0, |_, _| false);
    let ell = string(
        &mut app,
        &[[0.0, 0.0, 12.0], [20.0, 0.0, 12.0], [20.0, 20.0, 12.0]],
    );
    run(
        &mut app,
        [vec![ell], vec![target], Vec::new()],
        &[("corners", "Square")],
    )
    .unwrap();
    run(
        &mut app,
        [vec![ell], vec![target], Vec::new()],
        &[("corners", "Round")],
    )
    .unwrap();
    let made = ties(&app);
    let square: Vec<_> = made[0].1[0]
        .vertices
        .iter()
        .map(|v| local(v.position))
        .collect();
    assert!(
        square
            .iter()
            .any(|&(x, y, _)| near(x, 28.0) && near(y, -8.0)),
        "the square corner: {square:?}"
    );
    let round: Vec<_> = made[1].1[0]
        .vertices
        .iter()
        .map(|v| local(v.position))
        .collect();
    assert!(
        !round
            .iter()
            .any(|&(x, y, _)| near(x, 28.0) && near(y, -8.0))
    );
    // Round the corner, 8 m from the vertex.
    let fan: Vec<_> = round
        .iter()
        .filter(|&&(x, y, _)| x > 20.0 + 1e-6 && y < -1e-6)
        .collect();
    assert!(
        !fan.is_empty() && fan.iter().all(|&&(x, y, _)| near((x - 20.0).hypot(y), 8.0)),
        "{fan:?}"
    );
}

#[test]
fn surfacetie_lists_the_stations_without_daylight_and_breaks_there() {
    let (mut app, _) = app();
    // A hole in the ground under the daylight from x 10 to 20.
    let target = ground(&mut app, "Ground", 10.0, |c, r| c == 11 && r == 9);
    let base = string(&mut app, &[[0.0, 0.0, 12.0], [30.0, 0.0, 12.0]]);
    let message = run(&mut app, [vec![base], vec![target], Vec::new()], &[]).unwrap();
    assert!(
        message.contains("2 daylight string(s)") && message.contains("No daylight at"),
        "{message}"
    );
    assert_eq!(ties(&app)[0].1.len(), 2);
}

#[test]
fn surfacetie_start_and_end_chainages_along_an_alignment() {
    let (mut app, i) = app();
    let target = ground(&mut app, "Ground", 10.0, |_, _| false);
    let base = string(&mut app, &[[0.0, 0.0, 12.0], [20.0, 0.0, 12.0]]);
    // The alignment starts 3 m before the base string: its 8 to 13 is the
    // base string's 5 to 10.
    let doc = &mut app.tabs[i].scene.session.document;
    let alignment = c3d::add_alignment(
        doc,
        "AL",
        &[
            Vector2::new(E - 3.0, N + 5.0),
            Vector2::new(E + 40.0, N + 5.0),
        ],
        None,
    )
    .unwrap();
    let message = run(
        &mut app,
        [vec![base], vec![target], vec![alignment]],
        &[("start", "8"), ("stop", "13"), ("lines", "Yes")],
    )
    .unwrap();
    assert!(message.contains("6 batter(s)"), "{message}");
    let made = ties(&app);
    // The daylight string and six batter lines, from x 5 to 10.
    assert_eq!(made[0].1.len(), 7);
    let xs: Vec<f64> = made[0].1[0]
        .vertices
        .iter()
        .map(|v| local(v.position).0)
        .collect();
    assert!(near(xs[0], 5.0) && near(xs[xs.len() - 1], 10.0), "{xs:?}");
    // Along the base string itself.
    run(
        &mut app,
        [vec![base], vec![target], Vec::new()],
        &[("start", "2.5"), ("stop", ".")],
    )
    .unwrap();
    let xs: Vec<f64> = ties(&app)[1].1[0]
        .vertices
        .iter()
        .map(|v| local(v.position).0)
        .collect();
    assert!(near(xs[0], 2.5) && near(xs[xs.len() - 1], 20.0), "{xs:?}");
}

#[test]
fn surfacetie_is_one_undo_step() {
    let (mut app, _) = app();
    let target = ground(&mut app, "Ground", 10.0, |_, _| false);
    let base = string(&mut app, &[[0.0, 0.0, 12.0], [20.0, 0.0, 12.0]]);
    let message = run(
        &mut app,
        [vec![base], vec![target], Vec::new()],
        &[("surface", "Yes")],
    )
    .unwrap();
    assert!(message.contains("TIN surface"), "{message}");
    assert_eq!((ties(&app).len(), tin_surfaces(&app)), (1, 2));
    let _ = app.update(crate::app::Message::History(
        crate::ui::messages::HistoryMsg::Undo,
    ));
    assert_eq!(
        (ties(&app).len(), tin_surfaces(&app)),
        (0, 1),
        "one UNDO takes the tie and its surface back"
    );
}

#[test]
fn surfacetie_follows_a_raised_surface() {
    let (mut app, i) = app();
    let target = ground(&mut app, "Ground", 10.0, |_, _| false);
    let base = string(&mut app, &[[0.0, 0.0, 12.0], [20.0, 0.0, 12.0]]);
    run(&mut app, [vec![base], vec![target], Vec::new()], &[]).unwrap();
    // The ground lifted to 11 m: the daylight comes in to 4 m.
    let raised = ground(&mut app, "Raised", 11.0, |_, _| false);
    let doc = &mut app.tabs[i].scene.session.document;
    let mut edited = doc.get_entity(raised).unwrap().clone();
    doc.remove_entity(raised);
    edited.common_mut().handle = target;
    *doc.get_entity_mut(target).unwrap() = edited;
    app.tabs[i]
        .scene
        .bump_entities(&[(target, crate::scene::ChangeKind::Modified)]);
    let made = ties(&app);
    assert!(
        made[0].1[0]
            .vertices
            .iter()
            .all(|v| near(local(v.position).1, -4.0) && near(v.position.z, 11.0)),
        "{:?}",
        made[0].1[0].vertices
    );
    // And a base string moved up 1 m: 8 m out again.
    let doc = &mut app.tabs[i].scene.session.document;
    if let Some(EntityType::Polyline3D(p)) = doc.get_entity_mut(base) {
        p.vertices.iter_mut().for_each(|v| v.position.z += 1.0);
    }
    app.tabs[i]
        .scene
        .bump_entities(&[(base, crate::scene::ChangeKind::Modified)]);
    assert!(
        ties(&app)[0].1[0]
            .vertices
            .iter()
            .all(|v| near(local(v.position).1, -8.0))
    );
}

#[test]
fn surfacetie_explodes_to_plain_3d_polylines() {
    let (mut app, i) = app();
    let target = ground(&mut app, "Ground", 10.0, |_, _| false);
    let base = string(&mut app, &[[0.0, 0.0, 12.0], [20.0, 0.0, 12.0]]);
    run(
        &mut app,
        [vec![base], vec![target], Vec::new()],
        &[("lines", "Yes")],
    )
    .unwrap();
    let (insert, _) = ties(&app)[0].clone();
    let doc = &app.tabs[i].scene.session.document;
    let pieces = crate::scene::explode::explode_entity(doc.get_entity(insert).unwrap(), doc);
    assert_eq!(pieces.len(), 1 + 21);
    assert!(
        pieces
            .iter()
            .all(|p| matches!(p, EntityType::Polyline3D(_)) && link_of(p).is_none()),
        "plain 3D polylines"
    );
}
