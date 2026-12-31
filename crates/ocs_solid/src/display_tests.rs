//! Display meshes of bodies whose edges, areas and isolines are known.

use std::f64::consts::{FRAC_PI_4, PI, TAU};

use crate::display::{mesh, subset, Display, RecordMesh};
use crate::model::{self, Brep};

fn display(isolines: usize) -> Display {
    Display { angle: 0.1, chord: None, isolines: [isolines; 2], planar_isolines: false, solid_isolines: true }
}

fn shown(body: &Brep, display: &Display) -> RecordMesh {
    mesh(body, display, model::size(body)).expect("a mesh")
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Each triangle's corners, and its normal of twice its area.
fn facets(mesh: &RecordMesh) -> Vec<([[f64; 3]; 3], [f64; 3])> {
    mesh.triangles
        .iter()
        .map(|t| {
            let c = t.map(|i| mesh.positions[i]);
            let (u, v) = (sub(c[1], c[0]), sub(c[2], c[0]));
            (c, [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
        })
        .collect()
}

fn area(mesh: &RecordMesh) -> f64 {
    facets(mesh).iter().map(|(_, n)| dot(*n, *n).sqrt() / 2.0).sum()
}

/// The volume the facets enclose: right only when they are closed and all face outward.
fn volume(mesh: &RecordMesh) -> f64 {
    facets(mesh).iter().map(|(c, n)| dot(c[0], *n) / 6.0).sum()
}

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "{got}, not {want}");
}

#[test]
fn a_box_is_twelve_triangles_facing_out_and_twelve_edges() {
    let body = model::make_box([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]).unwrap();
    let mesh = shown(&body, &display(4));
    assert_eq!((mesh.triangles.len(), mesh.edges.len(), mesh.drawing_edges.len()), (12, 12, 12));
    assert!(mesh.isolines.is_empty() && mesh.missing_faces.is_empty());
    near(area(&mesh), 2.0 * (200.0 + 600.0 + 300.0), 1e-9);
    near(volume(&mesh), 6000.0, 1e-6);
    for (triangle, (_, n)) in mesh.triangles.iter().zip(facets(&mesh)) {
        assert!(triangle.iter().all(|i| dot(mesh.normals[*i], n) > 0.0), "a normal against its facet");
    }
    for face in 0..6 {
        assert_eq!(mesh.triangle_faces.iter().filter(|f| **f == face).count(), 2);
    }
    // Flat faces get isolines only on request.
    let ruled = shown(&body, &Display { planar_isolines: true, solid_isolines: false, ..display(2) });
    assert!((0..6).all(|face| ruled.isolines.iter().any(|(f, _)| *f == face)));
}

#[test]
fn a_cylinder_shows_its_rims_and_isolines_but_not_its_seam() {
    let body = model::make_cylinder([0.0; 3], 5.0, 10.0).unwrap();
    let mesh = shown(&body, &display(4));
    assert_eq!(mesh.edges.len(), 2, "two rims");
    for (_, rim) in &mesh.edges {
        assert!(rim.iter().all(|p| (p[0].hypot(p[1]) - 5.0).abs() < 1e-6 && (p[2].abs() < 1e-6 || (p[2] - 10.0).abs() < 1e-6)));
    }
    // Four lines up the side, a quarter turn apart.
    assert_eq!(mesh.isolines.len(), 4);
    let mut angles = Vec::new();
    for (_, line) in &mesh.isolines {
        let (low, high) = line.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
        near(high - low, 10.0, 1e-9);
        let first = line[0][1].atan2(line[0][0]);
        assert!(line.iter().all(|p| (p[1].atan2(p[0]) - first).sin().abs() < 1e-6), "a line not upright");
        angles.push(first.rem_euclid(TAU - 1e-9));
    }
    angles.sort_by(f64::total_cmp);
    for pair in angles.windows(2) {
        near(pair[1] - pair[0], TAU / 4.0, 1e-6);
    }
    near(volume(&mesh), 250.0 * PI, 2.0);
}

/// The chord a drawing asks for is held to a thousandth of the body: a far-off view does not
/// turn a small ball into a polyhedron.
#[test]
fn a_ball_is_meshed_to_its_own_size_and_finer_on_request() {
    let body = model::make_sphere([0.0; 3], 10.0).unwrap();
    let size = model::size(&body);
    let off = |chord: f64| {
        let mesh = shown(&body, &Display { angle: 3.0, chord: Some(chord), ..display(0) });
        let farthest = facets(&mesh)
            .iter()
            .map(|(c, _)| {
                let middle = [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
                10.0 - dot(middle, middle).sqrt()
            })
            .fold(0.0, f64::max);
        (farthest, mesh.triangles.len())
    };
    let (coarse, few) = off(1e6);
    assert!(coarse <= size * 1e-3 * 1.01, "{coarse}");
    let (fine, many) = off(1e-3);
    assert!(fine < coarse / 5.0, "{fine} against {coarse}");
    assert!(many > few);
}

#[test]
fn a_ball_shows_meridians_and_parallels() {
    let body = model::make_sphere([0.0; 3], 10.0).unwrap();
    let mesh = shown(&body, &display(4));
    assert!(mesh.isolines.iter().flat_map(|(_, l)| l).all(|p| (dot(*p, *p).sqrt() - 10.0).abs() < 0.05));
    // Three parallels cut the ball into four bands of 45 degrees.
    let levels: Vec<f64> = mesh
        .isolines
        .iter()
        .filter(|(_, l)| l.iter().all(|p| (p[2] - l[0][2]).abs() < 1e-6))
        .map(|(_, l)| l[0][2])
        .collect();
    for want in [-10.0 * FRAC_PI_4.sin(), 0.0, 10.0 * FRAC_PI_4.sin()] {
        assert!(levels.iter().any(|z| (z - want).abs() < 0.05), "no parallel at {want}: {levels:?}");
    }
    assert!(mesh.isolines.len() > levels.len(), "no meridians");
}

#[test]
fn a_ring_shows_circles_round_its_tube_and_round_its_axis() {
    let body = model::make_torus([0.0; 3], 20.0, 5.0).unwrap();
    let mesh = shown(&body, &display(4));
    let of = |p: &[f64; 3]| (p[0].hypot(p[1]), p[2]);
    let (mut round_tube, mut round_axis) = (0.0, 0.0);
    for (_, line) in &mesh.isolines {
        let length: f64 = line.windows(2).map(|w| dot(sub(w[1], w[0]), sub(w[1], w[0])).sqrt()).sum();
        for p in line {
            let (rho, z) = of(p);
            near((rho - 20.0).hypot(z), 5.0, 0.1);
        }
        let (rho, z) = of(&line[0]);
        if line.iter().all(|p| (of(p).0 - rho).abs() < 0.1 && (of(p).1 - z).abs() < 0.1) {
            round_axis += length;
        } else {
            round_tube += length;
        }
    }
    // Four of each: the tube's all alike, the axis's at the outside, the inside and twice between.
    near(round_tube, 4.0 * TAU * 5.0, 1.0);
    near(round_axis, TAU * (25.0 + 15.0 + 20.0 + 20.0), 4.0);
}

/// Where a round runs smoothly into its faces a wireframe draws nothing; a drawing view does.
#[test]
fn smooth_joins_are_left_to_drawing_views() {
    let cube = model::make_box([0.0; 3], [10.0; 3]).unwrap();
    let edge = model::nearest_edge(&cube, [0.0, 0.0, 5.0]).unwrap();
    let rounded = model::fillet(&cube, &[edge], 2.0).unwrap();
    let mesh = shown(&rounded, &display(0));
    // The box's twelve edges, one gone, two joins and two arcs come.
    assert_eq!(mesh.drawing_edges.len(), 15);
    assert_eq!(mesh.edges.len(), 13);
    let smooth: Vec<_> = mesh.drawing_edges.iter().filter(|(e, _)| !mesh.edges.iter().any(|(f, _)| e == f)).collect();
    for (_, line) in smooth {
        let p = line[0];
        assert!((p[0] - 2.0).abs() + p[1].abs() < 1e-6 || p[0].abs() + (p[1] - 2.0).abs() < 1e-6, "{p:?} is on no join");
    }
}

#[test]
fn faces_are_taken_out_with_only_their_own_edges() {
    let cube = model::make_box([0.0; 3], [10.0; 3]).unwrap();
    let edge = model::nearest_edge(&cube, [0.0, 0.0, 5.0]).unwrap();
    let pair = &model::edge_faces(&cube)[edge as usize];
    let two = subset(&cube, pair).unwrap();
    assert_eq!((two.faces.len(), two.edges.len(), two.vertices.len()), (2, 7, 6));
    assert!(two.edges.iter().all(|e| e.vertices.iter().all(|v| (*v as usize) < 6)));
    assert!(subset(&cube, &[6]).is_none());
}
