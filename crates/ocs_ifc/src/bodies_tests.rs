//! Made-up files whose faces are known.
use super::*;
use crate::made_up::{At, MadeUp, Outline};

const SITE: [f64; 3] = [500_000.0, 6_900_000.0, 20.0];

fn index(text: &str) -> SemanticIndex {
    semantics::read(text.as_bytes(), "made-up", &Default::default()).unwrap()
}

fn read(text: &str, ids: &[usize]) -> Vec<Body> {
    let ids = ids.iter().map(|k| *k as u32).collect();
    native::read(text.as_bytes(), &index(text), &ids, Arc::default()).unwrap()
}

fn faces(body: &Body) -> Vec<Triangle> {
    body.parts.iter().flatten().copied().collect()
}

fn bounds(body: &Body) -> [[f64; 3]; 2] {
    faces(body).iter().flatten().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[l, h], p| [std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))])
}

/// Six times the volume over six, signed: plus when the faces look out.
fn volume(body: &Body) -> f64 {
    let all = faces(body);
    let o = all[0][0];
    all.iter()
        .map(|t| {
            let [a, b, c] = t.map(|p| [p[0] - o[0], p[1] - o[1], p[2] - o[2]]);
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum::<f64>()
        / 6.0
}

fn near(found: [[f64; 3]; 2], wanted: [[f64; 3]; 2]) {
    for (f, w) in found.iter().flatten().zip(wanted.iter().flatten()) {
        assert!((f - w).abs() < 2e-5, "{found:?} for {wanted:?}");
    }
}

#[test]
fn objects_are_listed_with_type_name_and_storey_and_without_their_openings() {
    let mut f = MadeUp::new(At::new(SITE), true);
    f.storey("Ground");
    let wall = f.object("IFCWALL", "Wall 1", At::new([0.; 3]), Outline::Rectangle(4., 0.2), 3.);
    f.opening(wall, At::new([0.; 3]), Outline::Rectangle(1., 0.4), 2.);
    f.storey("First");
    let slab = f.object("IFCSLAB", "Slab", At::new([0., 0., 3.]), Outline::Rectangle(4., 4.), 0.2);
    let all = listed(&index(&f.text())).unwrap();
    let one = |id: usize, kind: &str, name: &str, storey: &str| Listed { step_id: id as u32, global_id: Some(MadeUp::global_id(id)), ifc_type: kind.into(), name: name.into(), storey: storey.into() };
    assert_eq!(all, [one(wall, "IFCWALL", "Wall 1", "Ground"), one(slab, "IFCSLAB", "Slab", "First")]);
}

#[test]
fn a_wall_far_from_nought_is_read_where_it_stands_in_either_unit() {
    for millimetres in [true, false] {
        let mut f = MadeUp::new(At::new(SITE), millimetres);
        let wall = f.object("IFCWALL", "Wall", At::new([10., 5., 1.]), Outline::Rectangle(4., 0.2), 3.);
        let other = f.object("IFCWALL", "Other", At::new([20., 5., 1.]), Outline::Rectangle(4., 0.2), 3.);
        let text = f.text();
        let bodies = read(&text, &[wall]);
        assert_eq!(bodies.len(), 1);
        near(bounds(&bodies[0]), [[500_008., 6_900_004.9, 21.], [500_012., 6_900_005.1, 24.]]);
        assert!((volume(&bodies[0]).abs() - 2.4).abs() < 1e-4);
        assert_eq!((bodies[0].gap, bodies[0].guess, &bodies[0].doubt), (0.0, 0.0, &None));
        assert_eq!(read(&text, &[other, wall]).iter().map(|b| b.step_id).collect::<Vec<_>>(), [wall as u32, other as u32]);
    }
}

#[test]
fn a_turned_site_turns_its_objects() {
    let mut f = MadeUp::new(At::turned(SITE, 90.), true);
    let wall = f.object("IFCWALL", "Wall", At::new([10., 5., 1.]), Outline::Rectangle(4., 0.2), 3.);
    near(bounds(&read(&f.text(), &[wall])[0]), [[499_994.9, 6_900_008., 21.], [499_995.1, 6_900_012., 24.]]);
}

#[test]
fn an_opening_is_cut_out() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let wall = f.object("IFCWALL", "Wall", At::new([0.; 3]), Outline::Rectangle(4., 0.2), 3.);
    f.opening(wall, At::new([0., 0., 0.5]), Outline::Rectangle(1., 0.4), 2.);
    let body = &read(&f.text(), &[wall])[0];
    assert!((volume(body).abs() - (2.4 - 0.4)).abs() < 1e-4, "{}", volume(body));
    assert_eq!(body.doubt, None);
}

#[test]
fn a_bolt_hole_is_cut_too() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let plate = f.object("IFCPLATE", "Plate", At::new([0.; 3]), Outline::Rectangle(0.3, 0.3), 0.01);
    f.opening(plate, At::new([0., 0., -0.01]), Outline::Circle(0.011), 0.03);
    let body = &read(&f.text(), &[plate])[0];
    let hole = 0.0009 - volume(body).abs();
    assert!((hole / (std::f64::consts::PI * 0.011 * 0.011 * 0.01) - 1.0).abs() < 0.05, "{hole}");
    assert!(body.gap > 0.0 && body.guess == 0.0, "{} {}", body.gap, body.guess);
}

/// How far the middle of the outermost flat faces of an upright round body is
/// inside its radius.
fn measured_gap(body: &Body, middle: [f64; 2], radius: f64) -> f64 {
    let mut worst = 0.0f64;
    for t in faces(body) {
        let level = t.iter().all(|p| (p[2] - t[0][2]).abs() < 1e-6);
        if level {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let half = ((a[0] + b[0]) / 2. - middle[0]).hypot((a[1] + b[1]) / 2. - middle[1]);
            worst = worst.max(radius - half);
        }
    }
    worst
}

#[test]
fn the_gap_of_a_round_column_is_the_one_its_pieces_have() {
    for radius in [0.05, 0.3, 2.5] {
        let mut f = MadeUp::new(At::new(SITE), true);
        let column = f.object("IFCCOLUMN", "Column", At::new([1., 2., 0.]), Outline::Circle(radius), 3.);
        let body = &read(&f.text(), &[column])[0];
        let wanted = measured_gap(body, [SITE[0] + 1., SITE[1] + 2.], radius);
        println!("radius {radius}: {} faces, gap {}", faces(body).len(), body.gap);
        assert!(wanted > 0.0 && (body.gap / wanted - 1.0).abs() < 0.05, "{} for {wanted}", body.gap);
        assert_eq!(body.guess, 0.0);
    }
}

#[test]
fn both_rounds_of_a_pipe_are_stated() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let lying = At { point: [0.; 3], up: [1., 0., 0.], along: [0., 0., 1.] };
    let pipe = f.object("IFCPIPESEGMENT", "Pipe", lying, Outline::Pipe(0.5, 0.1), 4.);
    let body = &read(&f.text(), &[pipe])[0];
    assert!(body.gap > 0.0 && body.guess == 0.0, "{} {}", body.gap, body.guess);
}

fn round_triangles(n: usize, radius: f64) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let at = |k: usize, z: f64| {
        let turn = k as f64 / n as f64 * std::f64::consts::TAU;
        [radius * turn.cos(), radius * turn.sin(), z]
    };
    let corners = (0..2 * n).map(|k| at(k % n, if k < n { 0. } else { 3. })).collect();
    let mut all: Vec<[usize; 3]> = (0..n).flat_map(|k| { let m = (k + 1) % n; [[k, m, n + m], [k, n + m, n + k]] }).collect();
    all.extend((1..n - 1).flat_map(|k| [[0, k + 1, k], [n, n + k, n + k + 1]]));
    (corners, all)
}

#[test]
fn a_round_body_of_plain_triangles_is_said_to_look_round() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let (corners, all) = round_triangles(24, 0.4);
    let column = f.triangles("IFCCOLUMN", "Column", At::new([0.; 3]), &corners, &all, true);
    let body = &read(&f.text(), &[column])[0];
    let wanted = 0.4 * (1.0 - (std::f64::consts::PI / 24.0).cos());
    assert!(body.gap == 0.0 && (body.guess / wanted - 1.0).abs() < 0.05, "{} {} for {wanted}", body.gap, body.guess);
}

#[test]
fn an_object_without_a_shape_has_no_parts_and_a_stop_stops() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let wall = f.object("IFCWALL", "Wall", At::new([0.; 3]), Outline::Rectangle(4., 0.2), 3.);
    let text = f.text().replace(&format!("#{wall}=IFCWALL('{}',$,'Wall',$,$,#{},#{}", MadeUp::global_id(wall), wall - 1, wall - 6), &format!("#{wall}=IFCWALL('{}',$,'Wall',$,$,#{},$", MadeUp::global_id(wall), wall - 1));
    assert!(text.contains(",$,$,.NOTDEFINED.)"), "{text}");
    let bodies = read(&text, &[wall]);
    assert_eq!((bodies.len(), bodies[0].parts.len()), (1, 0));
    let stop = Arc::new(AtomicBool::new(true));
    assert_eq!(native::read(text.as_bytes(), &index(&text), &HashSet::from([wall as u32]), stop).err(), Some(NotRead::Stopped));
}
