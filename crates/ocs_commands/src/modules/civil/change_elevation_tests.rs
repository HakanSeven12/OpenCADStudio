use super::*;
use document::entities::{Circle, Line, LwPolyline, LwVertex, Point};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn v(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(E + x, N + y, z)
}

/// Two planes meeting at a ridge x = 40 (level 12): 10 at x = 0, falling to
/// 6 at x = 100; over y 0..100. Named "Design".
fn ridge() -> document::Document {
    crate::entities::civil::use_surface_engine();
    let mut doc = document::Document::new();
    let z = |x: f64| if x <= 40.0 { 10.0 + 0.05 * x } else { 12.0 - 0.1 * (x - 40.0) };
    let p: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (100.0, 0.0), (0.0, 100.0), (40.0, 100.0), (100.0, 100.0)].iter().map(|&(x, y)| v(x, y, z(x))).collect();
    let t = [[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]];
    c3d::add_tin_surface_from_triangles(&mut doc, "Design", &p, &t, &[false; 4], None).unwrap();
    doc
}

fn surface(height: f64) -> Way {
    Way::Surface { surface: "design".into(), height, vertices: true, tolerance: TOLERANCE }
}

fn add(doc: &mut document::Document, e: EntityType) -> Handle {
    doc.add_entity(e).unwrap()
}

fn line(doc: &mut document::Document, a: (f64, f64, f64), b: (f64, f64, f64)) -> Handle {
    add(doc, EntityType::Line(Line::from_points(v(a.0, a.1, a.2), v(b.0, b.1, b.2))))
}

fn lw(doc: &mut document::Document, points: &[(f64, f64)], elevation: f64) -> Handle {
    let mut p = LwPolyline::new();
    p.elevation = elevation;
    p.vertices = points.iter().map(|&(x, y)| LwVertex::from_coords(E + x, N + y)).collect();
    add(doc, EntityType::LwPolyline(p))
}

fn one(doc: &document::Document, h: Handle, way: &Way) -> Item {
    plan(doc, &[h], way, &|_| false).unwrap().remove(0)
}

/// The vertices of a replaced 3D polyline, from (E, N).
fn vertices(item: &Item) -> Vec<[f64; 3]> {
    let Change::Replace(e) = &item.change else { panic!("not replaced: {:?}", item.change) };
    let EntityType::Polyline3D(p) = &**e else { panic!("not a 3D polyline") };
    let r = |x: f64| (x * 1e6).round() / 1e6;
    p.vertices.iter().map(|v| [r(v.position.x - E), r(v.position.y - N), r(v.position.z)]).collect()
}

#[test]
fn a_line_across_the_ridge_becomes_a_3d_polyline_with_a_vertex_there() {
    let mut doc = ridge();
    let h = line(&mut doc, (10.0, 20.0, 0.0), (60.0, 20.0, 0.0));
    let mut data = document::xdata::ExtendedDataRecord::new("StringName");
    data.add_value(document::xdata::XDataValue::String("KB01".into()));
    let e = doc.get_entity_mut(h).unwrap();
    e.common_mut().extended_data.add_record(data);
    e.common_mut().color = document::types::Color::Index(3);
    let item = one(&doc, h, &surface(0.0));
    // Also where the line crosses the diagonal of the square east of the
    // ridge (x = 52 at this northing).
    assert_eq!(vertices(&item), [[10.0, 20.0, 10.5], [40.0, 20.0, 12.0], [52.0, 20.0, 10.8], [60.0, 20.0, 10.0]].to_vec());
    assert_eq!(item.status, Status::Changed);
    let Change::Replace(new) = &item.change else { unreachable!() };
    assert_eq!(new.common().handle, h);
    assert_eq!(new.common().color, document::types::Color::Index(3));
    assert_eq!(new.common().extended_data.records().len(), 1);
    // Its two vertices, with the places it crosses the triangles between.
    assert_eq!(item.rows.iter().map(|r| r.crossing).collect::<Vec<_>>(), [false, true, true, false]);
    assert_eq!((item.rows[0].level, item.rows[0].other), (Some(0.0), Some(10.5)));
}

#[test]
fn the_height_is_added_and_a_line_on_one_triangle_stays_a_line() {
    let mut doc = ridge();
    let h = line(&mut doc, (45.0, 5.0, 0.0), (55.0, 5.0, 0.0));
    let item = one(&doc, h, &surface(0.15));
    let Change::Replace(e) = &item.change else { panic!() };
    let EntityType::Line(l) = &**e else { panic!("a line") };
    assert!((l.start.z - 11.65).abs() < 1e-9 && (l.end.z - 10.65).abs() < 1e-9, "{} {}", l.start.z, l.end.z);
}

#[test]
fn a_2d_polyline_stays_2d_only_while_one_level_serves() {
    let mut doc = ridge();
    // Along the ridge: level all the way.
    let flat = lw(&mut doc, &[(40.0, 10.0), (40.0, 90.0)], 0.0);
    let item = one(&doc, flat, &surface(0.0));
    let Change::Replace(e) = &item.change else { panic!() };
    let EntityType::LwPolyline(p) = &**e else { panic!("stays 2D") };
    assert!((p.elevation - 12.0).abs() < 1e-9);
    let sloped = lw(&mut doc, &[(10.0, 50.0), (30.0, 50.0)], 0.0);
    assert!(vertices(&one(&doc, sloped, &surface(0.0))).len() >= 2);
}

#[test]
fn off_the_surface_stays_and_a_part_over_it_keeps_its_own_levels_outside() {
    let mut doc = ridge();
    let off = add(&mut doc, EntityType::Point(Point::at(v(200.0, 5.0, 3.0))));
    let item = one(&doc, off, &surface(0.0));
    assert_eq!(item.status, Status::Off);
    assert!(matches!(item.change, Change::None));
    let part = line(&mut doc, (90.0, 20.0, 3.0), (120.0, 20.0, 4.0));
    let item = one(&doc, part, &surface(0.0));
    assert_eq!(item.status, Status::Partly);
    let found = vertices(&item);
    assert_eq!(found[0], [90.0, 20.0, 7.0]);
    assert_eq!(found[found.len() - 2], [100.0, 20.0, 6.0]);
    assert_eq!(found[found.len() - 1], [120.0, 20.0, 4.0]);
    // Both ends off, the middle over it.
    let through = line(&mut doc, (-10.0, 20.0, 1.0), (110.0, 20.0, 2.0));
    let item = one(&doc, through, &surface(0.0));
    assert_eq!(item.status, Status::Partly);
    assert_eq!(vertices(&item)[1], [0.0, 20.0, 10.0]);
}

#[test]
fn to_a_level_everything_is_exactly_there_and_kinds_stay() {
    let mut doc = document::Document::new();
    let point = add(&mut doc, EntityType::Point(Point::at(v(1.0, 2.0, 7.3))));
    let polyline = lw(&mut doc, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 4.2);
    let mut c = Circle::from_coords(E, N, 9.1, 5.0);
    let circle = add(&mut doc, EntityType::Circle(c.clone()));
    let l = line(&mut doc, (0.0, 0.0, 1.0), (5.0, 5.0, 2.0));
    c.normal = Vector3::new(1.0, 0.0, 0.0);
    let tilted = add(&mut doc, EntityType::Circle(c));
    let items = plan(&doc, &[point, polyline, circle, l, tilted], &Way::Level(12.345), &|_| false).unwrap();
    let Change::Move(dz) = items[0].change else { panic!() };
    assert!((7.3 + dz - 12.345).abs() < 1e-12);
    let Change::Replace(e) = &items[1].change else { panic!() };
    assert!(matches!(&**e, EntityType::LwPolyline(p) if p.elevation == 12.345));
    let Change::Replace(e) = &items[2].change else { panic!() };
    assert!(matches!(&**e, EntityType::Circle(c) if c.center.z == 12.345));
    let Change::Replace(e) = &items[3].change else { panic!() };
    assert!(matches!(&**e, EntityType::Line(l) if l.start.z == 12.345 && l.end.z == 12.345));
    assert_eq!(items[4].status, Status::Skipped(Why::Tilted));
}

/// A polyline drawn looking from below keeps its plan and takes the true
/// level, not the level in its own plane.
#[test]
fn a_flipped_plane_takes_the_true_level() {
    let mut doc = document::Document::new();
    let mut p = LwPolyline::new();
    p.normal = Vector3::new(0.0, 0.0, -1.0);
    p.elevation = -3.0;
    p.vertices = vec![LwVertex::from_coords(0.0, 0.0), LwVertex::from_coords(10.0, 0.0)];
    let h = add(&mut doc, EntityType::LwPolyline(p));
    let item = one(&doc, h, &Way::Level(8.0));
    assert_eq!(item.rows[0].level, Some(3.0));
    let Change::Replace(e) = &item.change else { panic!() };
    assert!(matches!(&**e, EntityType::LwPolyline(p) if p.elevation == -8.0));
}

#[test]
fn an_arc_on_a_slope_becomes_chords_within_the_tolerance() {
    let mut doc = ridge();
    let mut a = document::entities::Arc::new();
    a.center = v(20.0, 50.0, 0.0);
    a.radius = 10.0;
    a.start_angle = 0.0;
    a.end_angle = TAU / 4.0;
    let h = add(&mut doc, EntityType::Arc(a));
    let found = vertices(&one(&doc, h, &surface(0.0)));
    assert_eq!(found[0], [30.0, 50.0, 11.5]);
    assert_eq!(found[found.len() - 1], [20.0, 60.0, 11.0]);
    assert!(found.len() > 8);
    for w in found.windows(2) {
        let mid = [(w[0][0] + w[1][0]) / 2.0 - 20.0, (w[0][1] + w[1][1]) / 2.0 - 50.0];
        assert!(10.0 - mid[0].hypot(mid[1]) <= TOLERANCE + 1e-6);
    }
    for p in &found {
        assert!((p[2] - (10.0 + 0.05 * p[0])).abs() < 1e-5, "{p:?}");
    }
}

#[test]
fn a_feature_line_gets_elevation_points_at_the_crossings() {
    let mut doc = ridge();
    let site = c3d::add_site(&mut doc, "Site", "").unwrap();
    let h = c3d::add_feature_line(&mut doc, site, "FL1", &[v(10.0, 20.0, 0.0), v(60.0, 20.0, 0.0)], None).unwrap();
    let item = one(&doc, h, &surface(0.0));
    assert_eq!(item.name, "FL1");
    let Change::Feature(points) = &item.change else { panic!("{:?}", item.change) };
    let found: Vec<(f64, f64, bool)> = points.iter().map(|p| (((p.point.x - E) * 1e6).round() / 1e6, (p.point.z * 1e6).round() / 1e6, p.elevation_point)).collect();
    assert_eq!(found, [(10.0, 10.5, false), (40.0, 12.0, true), (52.0, 10.8, true), (60.0, 10.0, false)]);
}

#[test]
fn cogo_points_surfaces_and_locked_objects() {
    let mut doc = ridge();
    let (cogo, number) = c3d::create_cogo_point(&mut doc, v(20.0, 20.0, 1.0), Some("KB"), None).unwrap();
    let locked = line(&mut doc, (1.0, 1.0, 1.0), (2.0, 2.0, 2.0));
    let tin = super::super::quick_profile::surfaces(&doc)[0].0;
    let items = plan(&doc, &[cogo, locked, tin], &surface(0.0), &|h| h == locked).unwrap();
    assert_eq!(items[0].name, number.to_string());
    let Change::Cogo(p) = &items[0].change else { panic!() };
    assert!((p.position.z - 11.0).abs() < 1e-9);
    assert_eq!(items[1].status, Status::Skipped(Why::Locked));
    assert_eq!(items[2].status, Status::Skipped(Why::Surface));
    assert!(plan(&doc, &[cogo], &Way::Surface { surface: "no".into(), height: 0.0, vertices: true, tolerance: TOLERANCE }, &|_| false).is_err());
}

#[test]
fn without_vertices_only_the_ends_take_the_surface() {
    let mut doc = ridge();
    let h = line(&mut doc, (10.0, 20.0, 0.0), (60.0, 20.0, 0.0));
    let way = Way::Surface { surface: "Design".into(), height: 0.0, vertices: false, tolerance: TOLERANCE };
    let item = one(&doc, h, &way);
    assert!(matches!(&item.change, Change::Replace(e) if matches!(&**e, EntityType::Line(l) if (l.start.z - 10.5).abs() < 1e-9 && (l.end.z - 10.0).abs() < 1e-9)));
}

#[test]
fn the_command_line_is_read() {
    let r = parse("CHANGEELEVATION SURFACE \"My top\" HEIGHT -0.15 VERTICES OFF COPY \"As built\" REPORT ONLY FILE \"r.txt\"").unwrap();
    assert_eq!(r.way, Way::Surface { surface: "My top".into(), height: -0.15, vertices: false, tolerance: TOLERANCE });
    assert_eq!((r.copy.as_deref(), r.report_only, r.file.as_deref()), (Some("As built"), true, Some("r.txt")));
    assert_eq!(parse("CHANGEELEVATION LEVEL 12.5 OBJECT 2A").unwrap().objects, [Handle::new(0x2A)]);
    assert_eq!(parse("CHANGEELEVATION RAISE -0.1").unwrap().way, Way::Raise(-0.1));
    for bad in ["CHANGEELEVATION", "CHANGEELEVATION LEVEL", "CHANGEELEVATION LEVEL x", "CHANGEELEVATION LEVEL 1 RAISE 2", "CHANGEELEVATION LEVEL 1 HEIGHT 2", "CHANGEELEVATION RAISE NaN"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

/// 10 000 points on a surface of 100 000 triangles stay quick.
#[test]
fn ten_thousand_points_on_a_big_surface_are_quick() {
    crate::entities::civil::use_surface_engine();
    let mut doc = document::Document::new();
    let (nx, ny) = (250usize, 200usize);
    let p: Vec<Vector3> = (0..=ny).flat_map(|j| (0..=nx).map(move |i| v(i as f64, j as f64, 10.0 + 0.01 * i as f64))).collect();
    let mut t = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let a = j * (nx + 1) + i;
            let b = a + nx + 1;
            t.push([a, a + 1, b + 1]);
            t.push([a, b + 1, b]);
        }
    }
    assert_eq!(t.len(), 100_000);
    c3d::add_tin_surface_from_triangles(&mut doc, "Design", &p, &t, &vec![false; t.len()], None).unwrap();
    let handles: Vec<Handle> = (0..10_000).map(|k| add(&mut doc, EntityType::Point(Point::at(v((k % 250) as f64 + 0.3, (k % 199) as f64 + 0.6, 0.0))))).collect();
    let start = std::time::Instant::now();
    let items = plan(&doc, &handles, &surface(0.0), &|_| false).unwrap();
    let took = start.elapsed();
    assert!(items.iter().all(|i| matches!(i.change, Change::Move(_))));
    println!("10 000 points on 100 000 triangles: {took:?}");
    assert!(took.as_secs() < 20, "{took:?}");
}

#[test]
fn the_work_counts_its_objects_and_stops_when_told() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let mut doc = ridge();
    let handles: Vec<Handle> = (0..5).map(|k| line(&mut doc, (10.0, f64::from(k), 0.0), (60.0, f64::from(k), 0.0))).collect();
    let (done, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let prepared = prepare(&doc, &handles, &surface(0.0), &|_| false).unwrap();
    assert_eq!(prepared.total(), 5);
    assert_eq!(prepared.run(&done, &stop).unwrap().len(), 5);
    assert_eq!(done.load(Ordering::Relaxed), 5);
    done.store(0, Ordering::Relaxed);
    stop.store(true, Ordering::Relaxed);
    assert!(prepare(&doc, &handles, &surface(0.0), &|_| false).unwrap().run(&done, &stop).unwrap().is_empty());
    assert_eq!(done.load(Ordering::Relaxed), 0);
}
