//! QUICKPROFILE with IFC objects and 3D bodies: a made-up IFC file (a
//! pipe into a pit with an opening, and a slab, in a site at E 500 000 /
//! N 6 900 000) attached as the drawing attaches one, then moved, turned,
//! scaled and raised; every outline checked against chainages and levels
//! worked by hand.

use crate::app::OpenCADStudio;
use crate::modules::civil::quick_profile_bodies::{self as bodies, BodyCut, Ring};
use crate::ui::message::Message;
use crate::ui::window::quick_profile::{body_status, snap, BodyState, PrintKind, QuickProfileMsg, BODY_POINT};
use document::{EntityType, Handle};
use glam::{DMat2, DVec2, DVec3};

const THREE: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/quick-profile/three-bodies.ifc"));
const SITE: [f64; 3] = [500_000.0, 6_900_000.0, 20.0];

/// Where the reference was put: its insertion point, turn and scale (on top
/// of the millimetres-to-metres the attach gives).
#[derive(Clone, Copy)]
struct Put {
    at: [f64; 3],
    degrees: f64,
    times: f64,
}

impl Put {
    /// The site's point (x, y) in the drawing, by hand: turned about the
    /// insertion point, the file's coordinates in metres times the scale.
    fn site(&self, x: f64, y: f64) -> [f64; 2] {
        let turn = DMat2::from_angle(self.degrees.to_radians());
        let p = DVec2::from([self.at[0], self.at[1]]) + turn * (DVec2::new(SITE[0] + x, SITE[1] + y) * self.times);
        [p.x, p.y]
    }
}

/// A drawing in metres with the made-up file attached and put as `put`.
fn app_with_ifc(put: Put) -> (OpenCADStudio, usize, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("three.ifc");
    std::fs::write(&path, THREE).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.path().join("host.dxf"));
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    let model = crate::ifc_plan::load_model(THREE).unwrap();
    let view = crate::io::xref::ifc_slice::View::new(&model, 0, 1.0, 3.0).unwrap();
    let read = crate::io::xref::ifc_slice::from_model(&model, &path, &view).unwrap();
    app.place_ifc_at(i, &path, &view, read, [put.at[0], put.at[1]], put.degrees.to_radians());
    app.finish_pending_history(i);
    let doc = &mut app.tabs[i].scene.session.document;
    let handle = doc.entities().find(|e| matches!(e, EntityType::Insert(x) if x.block_name.to_lowercase().starts_with("three"))).map(|e| e.common().handle).expect("the reference");
    let Some(EntityType::Insert(insert)) = doc.get_entity_mut(handle) else { unreachable!() };
    let scale = insert.x_scale();
    assert!((scale - 0.001).abs() < 1e-12, "millimetres to metres: {scale}");
    insert.insert_point.z = put.at[2];
    insert.set_x_scale(scale * put.times);
    insert.set_y_scale(scale * put.times);
    insert.set_z_scale(scale * put.times);
    (app, i, dir)
}

/// QUICKPROFILE along two clicks.
fn open(app: &mut OpenCADStudio, i: usize, a: [f64; 2], b: [f64; 2]) {
    let _ = app.dispatch_command("QUICKPROFILE");
    let command = app.tabs[i].active_cmd.as_mut().expect("QUICKPROFILE runs");
    let _ = command.on_entity_pick(Handle::NULL, DVec3::new(a[0], a[1], 0.0));
    let result = command.on_point(DVec3::new(b[0], b[1], 0.0));
    let task = app.apply_cmd_result(result);
    app.drive_headless_task(task).expect("the section");
}

fn send(app: &mut OpenCADStudio, m: QuickProfileMsg) {
    let task = app.update(Message::QuickProfile(m));
    app.drive_headless_task(task).expect("the message");
}

fn found(app: &OpenCADStudio, i: usize) -> std::sync::Arc<BodyCut> {
    match &app.palettes.quick_profile.profile(app.tabs[i].id).unwrap().bodies.state {
        BodyState::Done(cut) => cut.clone(),
        other => panic!("not cut: {other:?}"),
    }
}

/// A closed four-sided outline's corners in millimetres, sorted.
fn corners(ring: &Ring) -> Vec<[i64; 2]> {
    assert!(ring.closed, "{ring:?}");
    let n = ring.points.len();
    let mut out: Vec<[i64; 2]> = (0..n)
        .filter(|&k| {
            let (a, b, c) = (DVec2::from(ring.points[(k + n - 1) % n]), DVec2::from(ring.points[k]), DVec2::from(ring.points[(k + 1) % n]));
            (b - a).normalize().perp_dot((c - b).normalize()).abs() > 1e-6
        })
        .map(|k| ring.points[k].map(|v| (v * 1000.).round() as i64))
        .collect();
    out.sort_unstable();
    out
}

fn rect(c0: f64, c1: f64, z0: f64, z1: f64) -> Vec<[i64; 2]> {
    let mm = |v: f64| (v * 1000.).round() as i64;
    let mut out = vec![[mm(c0), mm(z0)], [mm(c0), mm(z1)], [mm(c1), mm(z0)], [mm(c1), mm(z1)]];
    out.sort_unstable();
    out
}

/// Attached as the drawing attaches it, then moved, turned, scaled and
/// raised: the pit's walls come out where they were worked out by hand, to
/// the millimetre, for each placing.
#[test]
fn an_attached_ifc_is_cut_where_the_drawing_puts_it() {
    let _lock = crate::headless_ui_lock();
    for put in [Put { at: [0., 0., 0.], degrees: 0., times: 1. }, Put { at: [1000., 2000., 5.], degrees: 30., times: 1. }, Put { at: [-300., 50., -2.5], degrees: -112.5, times: 2. }] {
        let (mut app, i, _dir) = app_with_ifc(put);
        // Along the pipe from x −1 to 15 through the pit.
        open(&mut app, i, put.site(-1., 0.), put.site(15., 0.));
        send(&mut app, QuickProfileMsg::Bodies);
        let cut = found(&app, i);
        assert_eq!(cut.unread, Vec::<String>::new());
        let pit = cut.bodies.iter().find(|b| b.label == "Pit 1").expect("the pit");
        let mut got: Vec<_> = pit.rings.iter().map(corners).collect();
        got.sort();
        let (c, z) = (|v: f64| v * put.times, |v: f64| v * put.times + put.at[2]);
        let mut want = vec![rect(c(12.), c(12.2), z(18.), z(18.7)), rect(c(12.), c(12.2), z(19.3), z(20.)), rect(c(13.8), c(14.), z(18.), z(20.))];
        want.sort();
        assert_eq!(got, want, "put at {:?} turned {} times {}", put.at, put.degrees, put.times);
        assert!(cut.bodies.iter().any(|b| b.label == "Pipe 1"));
        assert!(bodies::kept() > 0, "the file is kept while ticked");
        // Unticked, the file goes.
        send(&mut app, QuickProfileMsg::Bodies);
        assert_eq!(bodies::kept(), 0);
    }
}

/// A reference turned about the drawing's origin and moved back so that its
/// site stays at survey coordinates: its insertion point is then millions of
/// metres away, and its placing still takes every point of the file to the
/// tenth of a millimetre, and the pit is cut to the millimetre.
#[test]
fn a_turned_ifc_at_survey_coordinates_is_cut_where_it_lies() {
    let _lock = crate::headless_ui_lock();
    for degrees in [0., 45., 90., 137., -17.5, 180.] {
        let there = Put { at: [0., 0., 0.], degrees, times: 1. }.site(0., 0.);
        let put = Put { at: [500_100. - there[0], 6_900_200. - there[1], 0.], degrees, times: 1. };
        let (mut app, i, _dir) = app_with_ifc(put);
        let (ifcs, _) = app.quick_profile_body_sources(i);
        for (x, y) in [(0., 0.), (12., 0.), (0., 80.)] {
            let got = ifcs[0].to_drawing.transform_point3(DVec3::new(SITE[0] + x, SITE[1] + y, SITE[2]) * 1000.);
            let want = put.site(x, y);
            let off = DVec2::new(got.x - want[0], got.y - want[1]).length();
            assert!(off < 1e-4, "turned {degrees}: ({x}, {y}) is {off:.4} m off");
        }
        open(&mut app, i, put.site(-1., 0.), put.site(15., 0.));
        send(&mut app, QuickProfileMsg::Bodies);
        let cut = found(&app, i);
        let pit = cut.bodies.iter().find(|b| b.label == "Pit 1").expect("the pit");
        let mut got: Vec<_> = pit.rings.iter().map(corners).collect();
        got.sort();
        let mut want = vec![rect(12., 12.2, 18., 18.7), rect(12., 12.2, 19.3, 20.), rect(13.8, 14., 18., 20.)];
        want.sort();
        assert_eq!(got, want, "turned {degrees}");
        bodies::release();
    }
}

/// A 3D solid of the drawing is cut with the IFC objects; the line under
/// the settings says how many, measuring snaps to a corner, the page shows
/// them, and a missing file is named.
#[test]
fn solids_are_cut_with_the_ifc_and_a_missing_file_is_named() {
    let _lock = crate::headless_ui_lock();
    let put = Put { at: [0., 0., 0.], degrees: 0., times: 1. };
    let (mut app, i, dir) = app_with_ifc(put);
    // A box 1 m by 4 m by 2 m standing on level 18 at the site's x 5.
    let body = crate::scene::model::solid_model::box_solid([SITE[0] + 5., SITE[1], 19.], 1., 4., 2.).unwrap();
    let entity = crate::app::model_ops::entity_with_boolean_body(EntityType::Solid3D(Box::new(document::entities::Solid3D::new())), &body).unwrap();
    let scene = &mut app.tabs[i].scene;
    let solid = scene.add_entity(entity);
    scene.models.solid_models.insert(solid, body);
    open(&mut app, i, put.site(-1., 0.), put.site(15., 0.));
    send(&mut app, QuickProfileMsg::Bodies);
    let cut = found(&app, i);
    let label = crate::tr!("quick-profile", "body-solid");
    let box_ = cut.bodies.iter().find(|b| b.label == label).expect("the solid");
    assert_eq!(corners(&box_.rings[0]), rect(5.5, 6.5, 18., 20.));
    let profile = app.palettes.quick_profile.profile(app.tabs[i].id).unwrap();
    let said = body_status(profile).unwrap();
    assert!(said.contains(&format!("Objects cut: {}.", cut.bodies.len())), "{said}");
    // A click by the solid's top corner takes it.
    let size = iced::Size::new(600.0, 300.0);
    let f = profile.frame(size).unwrap();
    let at = f.point(5.5, 20.);
    let spot = snap(profile, &f, iced::Point::new(at.x + 3.0, at.y + 3.0), None, false);
    assert_eq!((spot.chainage, spot.elevation, spot.surface), (5.5, 20., Some(BODY_POINT)));
    // Printed, the page holds them.
    let pdf = app.quick_profile_print_bytes(PrintKind::Pdf).unwrap().unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    // The file gone: named, and the solid still cut.
    std::fs::remove_file(dir.path().join("three.ifc")).unwrap();
    bodies::release();
    send(&mut app, QuickProfileMsg::Bodies);
    send(&mut app, QuickProfileMsg::Bodies);
    let cut = found(&app, i);
    assert_eq!(cut.unread.len(), 1, "{:?}", cut.unread);
    assert!(cut.unread[0].contains("missing"), "{:?}", cut.unread);
    assert!(cut.bodies.iter().any(|b| b.label == label));
    let said = body_status(app.palettes.quick_profile.profile(app.tabs[i].id).unwrap()).unwrap();
    assert!(said.contains(&cut.unread[0]), "{said}");
}

/// A line that misses everything says so.
#[test]
fn a_line_that_crosses_nothing_says_so() {
    let _lock = crate::headless_ui_lock();
    let put = Put { at: [0., 0., 0.], degrees: 0., times: 1. };
    let (mut app, i, _dir) = app_with_ifc(put);
    open(&mut app, i, put.site(-5., 40.), put.site(30., 40.));
    send(&mut app, QuickProfileMsg::Bodies);
    let cut = found(&app, i);
    assert!(cut.bodies.is_empty());
    let said = body_status(app.palettes.quick_profile.profile(app.tabs[i].id).unwrap()).unwrap();
    assert_eq!(said, crate::tr!("quick-profile", "no-ifc-crossed"));
    bodies::release();
}

/// A 3D solid read from a saved drawing (no body made this session) is cut
/// as one made now.
#[test]
fn a_solid_read_from_a_saved_drawing_is_cut() {
    let _lock = crate::headless_ui_lock();
    let put = Put { at: [0., 0., 0.], degrees: 0., times: 1. };
    let (mut app, i, dir) = app_with_ifc(put);
    let body = crate::scene::model::solid_model::box_solid([SITE[0] + 5., SITE[1], 19.], 1., 4., 2.).unwrap();
    let entity = crate::app::model_ops::entity_with_boolean_body(EntityType::Solid3D(Box::new(document::entities::Solid3D::new())), &body).unwrap();
    let scene = &mut app.tabs[i].scene;
    let solid = scene.add_entity(entity);
    scene.models.solid_models.insert(solid, body);
    let dwg = dir.path().join("host.dwg");
    let path = dwg.display().to_string().replace('\\', "/");
    app.automation_op(&format!(r#"{{"op":"save","path":"{path}"}}"#));
    let mut app = OpenCADStudio::new_for_test();
    let said = app.automation_op(&format!(r#"{{"op":"open","path":"{path}"}}"#));
    let i = app.active_tab;
    assert!(app.tabs[i].scene.models.solid_models.is_empty(), "no body in memory: {said}");
    open(&mut app, i, put.site(-1., 0.), put.site(15., 0.));
    send(&mut app, QuickProfileMsg::Bodies);
    let cut = found(&app, i);
    let label = crate::tr!("quick-profile", "body-solid");
    let box_ = cut.bodies.iter().find(|b| b.label == label).expect("the solid");
    assert_eq!(corners(&box_.rings[0]), rect(5.5, 6.5, 18., 20.));
    assert!(cut.bodies.iter().any(|b| b.label == "Pit 1"), "the reference read back too");
    bodies::release();
}
