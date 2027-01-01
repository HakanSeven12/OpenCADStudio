//! The modelling calls the app makes, on bodies whose volumes are worked out by hand.

use std::f64::consts::{FRAC_PI_4, PI};

use ocs_geom::geom2d::{Circle, Curve, Line};
use ocs_geom::space::Plane;
use solidcore_ops::sweep::Curve as Swept;
use solidcore_record::brep as r;

use crate::model::*;

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "{got}, not {want}");
}

fn cube() -> Brep {
    make_box([0.0; 3], [10.0; 3]).unwrap()
}

/// The volume of a sound solid.
fn solid(body: &Brep) -> f64 {
    assert!(is_solid(body), "not a solid");
    assert_eq!(check(body), Vec::<String>::new());
    volume(body).unwrap()
}

fn face(body: &Brep, p: [f64; 3]) -> u32 {
    face_at_point(body, p, 1e-6).expect("a face there")
}

fn rectangle(x: [f64; 2], y: [f64; 2]) -> Vec<Curve> {
    let c = [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]];
    (0..4).map(|i| Curve::Line(Line { start: c[i], end: c[(i + 1) % 4] })).collect()
}

fn circle(centre: [f64; 2], radius: f64) -> Vec<Curve> {
    vec![Curve::Circle(Circle { centre, radius })]
}

fn area(sheet: &Brep) -> f64 {
    mass_properties(sheet).unwrap().area
}

#[test]
fn a_box_is_measured() {
    let body = make_box([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]).unwrap();
    let found = mass_properties(&body).unwrap();
    near(found.volume, 6000.0, 1e-6);
    near(found.area, 2200.0, 1e-6);
    for (k, want) in [6.0, 12.0, 18.0].into_iter().enumerate() {
        near(found.centroid[k], want, 1e-9);
    }
    // m (b² + c²) / 12 about each axis.
    for (k, want) in [400.0 + 900.0, 100.0 + 900.0, 100.0 + 400.0].into_iter().enumerate() {
        near(found.moments[k], 6000.0 * want / 12.0, 1e-3);
    }
    near(size(&body), 1400f64.sqrt(), 1e-9);
    assert_eq!(aabb(&body).unwrap().max, [11.0, 22.0, 33.0]);
    assert_eq!(face_edges(&body, 0).len(), 4);
    assert!(edge_faces(&body).iter().all(|faces| faces.len() == 2));
}

#[test]
fn faces_are_moved_hollowed_and_drafted() {
    let body = cube();
    let top = face(&body, [5.0, 5.0, 10.0]);
    near(solid(&offset_faces(&body, &[top], 3.0).unwrap()), 1300.0, 1e-6);
    // A wall one thick, open at the top.
    near(solid(&shell(&body, &[top], -1.0).unwrap()), 1000.0 - 8.0 * 8.0 * 9.0, 1e-6);
    near(solid(&transform_face(&body, top, [0.0, 0.0, 3.0], [5.0, 5.0, 10.0], [1.0, 0.0, 0.0], 0.0).unwrap()), 1300.0, 1e-6);
    // Turned about its own middle the top gains on one side what it loses on the other.
    let tilted = transform_face(&body, top, [0.0; 3], [5.0, 5.0, 10.0], [1.0, 0.0, 0.0], 0.2f64.atan()).unwrap();
    near(solid(&tilted), 1000.0, 1e-6);
    near(bounds(&tilted).unwrap().1[2], 11.0, 1e-6);
    // One side leant a tenth over from its foot: a wedge of fifty more or less.
    let side = face(&body, [10.0, 5.0, 5.0]);
    let mut leant = [0.1f64, -0.1].map(|t| solid(&draft(&body, &[side], [0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], t.atan()).unwrap()));
    leant.sort_by(f64::total_cmp);
    near(leant[0], 950.0, 1e-6);
    near(leant[1], 1050.0, 1e-6);
}

#[test]
fn edges_are_rounded_and_bevelled() {
    let body = cube();
    let edge = nearest_edge(&body, [0.0, 0.0, 5.0]).unwrap();
    near(solid(&fillet(&body, &[edge], 2.0).unwrap()), 1000.0 - (4.0 - PI) * 10.0, 1e-3);
    // Two back along one face, three along the other.
    let front = face(&body, [5.0, 0.0, 5.0]);
    let bevelled = chamfer(&body, &[edge], front, 2.0, 3.0).unwrap();
    near(solid(&bevelled), 1000.0 - 3.0 * 10.0, 1e-6);
    let corner = |p: [f64; 3]| bevelled.vertices.iter().any(|v| crate::geometry::length(crate::geometry::sub(v.point, p)) < 1e-6);
    assert!(corner([2.0, 0.0, 0.0]) && corner([0.0, 3.0, 0.0]), "the base distance is not along the base face");
}

#[test]
fn a_flat_region_is_thickened_and_combined() {
    let region = |x: [f64; 2]| planar_region(Plane::XY, &[rectangle(x, [0.0, 10.0])]).unwrap();
    let (a, b, far) = (region([0.0, 10.0]), region([5.0, 15.0]), region([50.0, 60.0]));
    near(volume(&thicken(&a, 2.0).unwrap()).unwrap().abs(), 200.0, 1e-6);
    near(area(&union_regions(&[a.clone(), b.clone()]).unwrap()), 150.0, 1e-6);
    near(area(&subtract_regions(std::slice::from_ref(&a), std::slice::from_ref(&b)).unwrap()), 50.0, 1e-6);
    let Ok(PlanarIntersection::Area(shared)) = intersect_regions(&[a.clone(), b]) else { panic!("they overlap") };
    near(area(&shared), 50.0, 1e-6);
    assert!(matches!(intersect_regions(&[a.clone(), far]), Ok(PlanarIntersection::Disjoint)));
    assert!(union_regions(&[]).is_err());

    // A hole in it, and its profile read back.
    let holed = planar_region(Plane::XY, &[rectangle([0.0, 10.0], [0.0, 10.0]), circle([5.0, 5.0], 2.0)]).unwrap();
    near(area(&holed), 100.0 - 4.0 * PI, 1e-6);
    let profile = planar_face_profile(&holed, 0).unwrap();
    assert_eq!(profile.loops.iter().map(Vec::len).collect::<Vec<_>>(), [4, 1]);
    let Curve::Circle(hole) = &profile.loops[1][0] else { panic!("{:?}", profile.loops[1]) };
    near(hole.radius, 2.0, 1e-9);
}

#[test]
fn faces_are_pulled_out_and_pushed_in_with_their_holes() {
    let body = cube();
    let top = face(&body, [5.0, 5.0, 10.0]);
    near(solid(&extrude_faces(&body, &[top], 4.0, 0.0).unwrap()), 1400.0, 1e-6);
    near(solid(&extrude_faces(&body, &[top], -4.0, 0.0).unwrap()), 600.0, 1e-6);
    // Tapered to an eight by eight end over five.
    let taper = extrude_faces(&body, &[top], 5.0, 0.2f64.atan()).unwrap();
    near(solid(&taper), 1000.0 + 5.0 / 3.0 * (100.0 + 80.0 + 64.0), 1e-3);

    let bored = boolean(&body, &make_cylinder([5.0, 5.0, -1.0], 2.0, 12.0).unwrap(), BooleanOp::Subtract).unwrap().unwrap();
    near(solid(&bored), 1000.0 - 40.0 * PI, 1e-3);
    let top = face(&bored, [1.0, 1.0, 10.0]);
    near(solid(&extrude_faces(&bored, &[top], 2.0, 0.0).unwrap()), 12.0 * (100.0 - 4.0 * PI), 1e-3);
    let wall = face(&bored, [7.0, 5.0, 5.0]);
    assert!(extrude_faces(&bored, &[wall], 2.0, 0.0).is_err(), "a round face has no plane to be pulled from");
    let profile = planar_face_profile(&bored, top).unwrap();
    assert!(pull_region(&bored, &profile, 0.0, 0.0).is_err());
}

#[test]
fn solids_are_sliced_split_and_separated() {
    let body = cube();
    let (below, above) = slice(&body, [0.0, 0.0, 3.0], [0.0, 0.0, 1.0]).unwrap().unwrap();
    near(solid(&below), 300.0, 1e-6);
    near(solid(&above), 700.0, 1e-6);
    // By a tilted sheet through the middle: two halves.
    let plane = Plane::orthonormal([5.0, 5.0, 5.0], [1.0, 0.0, 0.0], [0.0, 1.0, 2.0]).unwrap();
    let sheet = planar_region(plane, &[rectangle([-30.0, 30.0], [-30.0, 30.0])]).unwrap();
    let (back, front) = split_by_sheet(&body, &sheet, 0).unwrap().unwrap();
    near(solid(&back), 500.0, 1e-6);
    near(solid(&front), 500.0, 1e-6);
    let normal = planar_face_profile(&sheet, 0).unwrap().outward;
    let ahead = [0, 1, 2].map(|k| 5.0 + 4.0 * normal[k]);
    near(sheet_side(&sheet, ahead).unwrap(), 4.0, 1e-9);
    near(sheet_side(&sheet, [0, 1, 2].map(|k| 10.0 - ahead[k])).unwrap(), -4.0, 1e-9);
    let middle = mass_properties(&front).unwrap().centroid;
    assert!(sheet_side(&sheet, middle).unwrap() > 0.0, "the front half is behind the sheet");

    let apart = union_all(&[body.clone(), make_box([20.0, 0.0, 0.0], [1.0, 2.0, 3.0]).unwrap()]).unwrap();
    let mut volumes: Vec<f64> = separated(&apart).iter().map(solid).collect();
    volumes.sort_by(f64::total_cmp);
    assert_eq!(volumes.len(), 2);
    near(volumes[0], 6.0, 1e-9);
    near(volumes[1], 1000.0, 1e-6);
    assert_eq!(separated(&body).len(), 1);
    let drilled = subtract_all(&body, &[make_box([1.0, 1.0, -1.0], [2.0, 2.0, 12.0]).unwrap(), make_box([6.0, 6.0, -1.0], [3.0, 3.0, 12.0]).unwrap()]);
    near(solid(&drilled.unwrap().unwrap()), 1000.0 - 40.0 - 90.0, 1e-6);
}

#[test]
fn bodies_meet_when_they_touch() {
    let body = cube();
    let beside = |x: f64| make_box([x, 0.0, 0.0], [1.0; 3]).unwrap();
    assert_eq!(meets(&body, &beside(5.0), 1e-6), Some(true));
    assert_eq!(meets(&body, &beside(10.0), 1e-6), Some(true));
    assert_eq!(meets(&body, &beside(10.5), 1e-6), Some(false));
    assert_eq!(meets(&body, &beside(10.5), 0.6), Some(true));
}

#[test]
fn an_imprint_divides_a_face_and_cleaning_joins_it_again() {
    let body = cube();
    let (stamped, changed) = imprint(&body, &make_box([2.0, 2.0, 10.0], [3.0; 3]).unwrap()).unwrap();
    assert!(changed);
    assert_eq!(stamped.faces.len(), 7);
    near(solid(&stamped), 1000.0, 1e-6);
    assert_eq!(clean(&stamped).unwrap().faces.len(), 6);
    assert!(!imprint(&body, &make_box([20.0; 3], [3.0; 3]).unwrap()).unwrap().1);

    let line = Swept::Line { start: [0.0, 4.0, 10.0], end: [10.0, 4.0, 10.0] };
    let (cut, changed) = imprint_curves(&body, &[(line.clone(), [5.0, 4.0, 10.0])]).unwrap();
    assert!(changed);
    assert_eq!(cut.faces.len(), 7);
    let part = planar_face_at_point(&cut, [5.0, 2.0, 10.0], 1e-6).unwrap();
    near(area(&face_sheet(&cut, &[part]).unwrap()), 40.0, 1e-6);
    // One whose middle is on no face cuts nothing.
    assert!(!imprint_curves(&body, &[(line, [5.0, 4.0, 30.0])]).unwrap().1);
}

fn span_length(span: &(r::Curve, [f64; 2])) -> f64 {
    let points = crate::geometry::points_on(&span.0, span.1, 200).unwrap();
    points.windows(2).map(|w| crate::geometry::length(crate::geometry::sub(w[1], w[0]))).sum()
}

#[test]
fn a_cylinder_is_cut_in_a_circle_an_ellipse_or_a_rectangle() {
    let body = make_cylinder([0.0; 3], 5.0, 20.0).unwrap();
    let level = plane_section(&body, [0.0, 0.0, 8.0], [0.0, 0.0, 1.0]).unwrap();
    assert!(level.iter().all(|(c, _)| matches!(c, r::Curve::Circle { radius, .. } if (radius - 5.0).abs() < 1e-6)), "{level:?}");
    near(level.iter().map(span_length).sum(), 10.0 * PI, 1e-2);

    let s = FRAC_PI_4.sin();
    let tilted = plane_section(&body, [0.0, 0.0, 10.0], [s, 0.0, s]).unwrap();
    for (curve, _) in &tilted {
        let r::Curve::Ellipse { radii, .. } = curve else { panic!("{curve:?}") };
        near(radii[0].max(radii[1]), 5.0 * 2f64.sqrt(), 1e-6);
        near(radii[0].min(radii[1]), 5.0, 1e-6);
    }
    let upright = plane_section(&body, [3.0, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap();
    assert!(upright.iter().all(|(c, _)| matches!(c, r::Curve::Line { .. })), "{upright:?}");
    near(upright.iter().map(span_length).sum(), 2.0 * (20.0 + 8.0), 1e-6);
    assert!(plane_section(&body, [0.0, 0.0, 30.0], [0.0, 0.0, 1.0]).unwrap().is_empty());
}

#[test]
fn facets_make_a_solid_or_a_sheet() {
    let corners = [[0.0; 3], [3.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 5.0]];
    let sides = [vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]];
    let tetrahedron = faceted_solid(&corners, &sides).unwrap();
    near(solid(&tetrahedron), 10.0, 1e-9);
    let sheet = faceted_sheet(&corners, &sides[..2]).unwrap();
    assert!(!is_solid(&sheet));
    near(area(&sheet), 6.0 + 7.5, 1e-9);
    assert!(faceted_solid(&corners, &[vec![0, 1, 9]]).is_none());
    assert!(faceted_solid(&corners, &[vec![0, 1]]).is_none());
    // Lying flat it encloses nothing.
    assert!(faceted_solid(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], &[vec![0, 1, 2]]).is_none());
}

#[test]
fn placements_combine_and_are_told_from_shears() {
    // A quarter turn about z and doubled, then moved.
    let first = Placement::of_columns([0.0, 2.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 1.0, 0.0, 0.0, 1.0]).unwrap();
    assert_eq!(first.point([3.0, 0.0, 1.0]), [1.0, 6.0, 2.0]);
    assert_eq!(first.scale(), Some(2.0));
    let moved = first.then(&Placement { origin: [0.0, 0.0, 5.0], ..Placement::IDENTITY });
    assert_eq!(moved.point([3.0, 0.0, 1.0]), [1.0, 6.0, 7.0]);
    near(solid(&placed(&cube(), &moved).unwrap()), 8000.0, 1e-3);
    assert_eq!(Placement { x_axis: [3.0, 0.0, 0.0], ..Placement::IDENTITY }.scale(), None);
    let mut projective = [0.0; 16];
    for i in 0..4 {
        projective[i * 5] = 1.0;
    }
    projective[3] = 0.5;
    assert_eq!(Placement::of_columns(projective), None);
}
