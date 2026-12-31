//! Surface modelling on sheets whose areas, bounds and points are known by hand.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use solidcore_ops::sweep::Curve as Swept;
use solidcore_record::brep as r;

use crate::geometry::{point_on, points_on, OnSurface};
use crate::model::{self, Brep};
use crate::surfacing::*;

fn line(start: [f64; 3], end: [f64; 3]) -> Span {
    (r::Curve::Line { start, end }, [0.0, 1.0])
}

/// An arc about `center` in the plane of x and `up` (y or z).
fn arc(center: [f64; 3], up: [f64; 3], radius: f64, interval: [f64; 2]) -> Span {
    (r::Curve::Circle { frame: r::Frame { origin: center, x_axis: [1.0, 0.0, 0.0], y_axis: up }, radius }, interval)
}

/// The patch on the four corners, in order round it.
fn quad(corners: [[f64; 3]; 4]) -> Brep {
    patch(&(0..4).map(|i| line(corners[i], corners[(i + 1) % 4])).collect::<Vec<_>>()).expect("a quad")
}

/// A flat square sheet of side ten, its low corner at `(x, 0, z)`.
fn plate(x: f64, z: f64) -> Brep {
    quad([[x, 0.0, z], [x + 10.0, 0.0, z], [x + 10.0, 10.0, z], [x, 10.0, z]])
}

fn area(sheet: &Brep) -> f64 {
    model::mass_properties(sheet).expect("an area").area
}

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "{got}, not {want}");
}

fn at(got: [f64; 3], want: [f64; 3], tolerance: f64) {
    assert!((0..3).all(|k| (got[k] - want[k]).abs() <= tolerance), "{got:?}, not {want:?}");
}

fn edge(sheet: &Brep, p: [f64; 3]) -> u32 {
    model::nearest_edge(sheet, p).expect("an edge")
}

/// The open wall of a cylinder about z: radius five, ten high.
fn wall() -> Brep {
    let circle = model::ellipse([0.0; 3], 5.0, 5.0);
    model::extrude(&circle, [0.0, 0.0, 1.0], 10.0, 0.0, false).expect("a wall")
}

#[test]
fn a_network_is_built_however_its_curves_are_picked_and_drawn() {
    // Half circles across, straight lines along: half a cylinder. Out of order, some reversed.
    let hoop = |y: f64| arc([0.0, y, 0.0], [0.0, 0.0, 1.0], 5.0, [0.0, PI]);
    let hoops = [hoop(12.0), hoop(0.0), hoop(6.0)];
    let along = |x: f64, z: f64, back: bool| {
        let ends = [[x, 0.0, z], [x, 12.0, z]];
        line(ends[usize::from(back)], ends[usize::from(!back)])
    };
    let rails = [along(0.0, 5.0, true), along(-5.0, 0.0, false), along(5.0, 0.0, true)];
    let half = network(&hoops, &rails).unwrap();
    assert_eq!(half.faces.len(), 1);
    near(area(&half), PI * 5.0 * 12.0, 1e-2);
    let (low, high) = model::bounds(&half).unwrap();
    at(low, [-5.0, 0.0, 0.0], 1e-3);
    at(high, [5.0, 12.0, 5.0], 1e-3);
}

#[test]
fn a_network_names_the_curves_that_do_not_meet() {
    let across = |y: f64, z: f64| line([0.0, y, z], [10.0, y, z]);
    let up = |x: f64| line([x, 0.0, 0.0], [x, 10.0, 0.0]);
    let flat = network(&[across(10.0, 0.0), across(0.0, 0.0)], &[up(0.0), up(10.0)]).unwrap();
    near(area(&flat), 100.0, 1e-6);
    let lifted = network(&[across(0.0, 0.0), across(5.0, 1.0), across(10.0, 0.0)], &[up(0.0), up(10.0)]).unwrap_err();
    assert!(lifted.starts_with("first-direction curve 2 and second-direction curve 1 do not meet: they are 1.000000 apart"), "{lifted}");
    assert!(network(&[across(0.0, 0.0)], &[up(0.0), up(10.0)]).unwrap_err().contains("at least two"));
}

#[test]
fn patches_fill_loops_of_two_to_five_sides() {
    // Two half circles: a disc.
    let up = [0.0, 1.0, 0.0];
    let disc = patch(&[arc([0.0; 3], up, 3.0, [0.0, PI]), arc([0.0; 3], up, 3.0, [PI, TAU])]).unwrap();
    near(area(&disc), 9.0 * PI, 1e-6);
    let corners = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    let triangle = patch(&(0..3).map(|i| line(corners[i], corners[(i + 1) % 3])).collect::<Vec<_>>()).unwrap();
    near(area(&triangle), 50.0, 1e-4);
    let five = model::regular_polygon([0.0; 3], 10.0, 5);
    let pentagon = patch(&(0..5).map(|i| line(five[i], five[(i + 1) % 5])).collect::<Vec<_>>()).unwrap();
    near(area(&pentagon), 250.0 * (TAU / 5.0).sin(), 1e-2);

    // One corner of a square lifted by eight: a hyperbolic paraboloid, its middle a quarter up.
    let saddle = quad([[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 8.0], [0.0, 10.0, 0.0]]);
    let surface = OnSurface::of(saddle.faces[0].parameters()).unwrap();
    let middle = saddle.faces[0].domain.map(|[a, b]| (a + b) / 2.0);
    at(surface.point(middle).unwrap(), [5.0, 5.0, 2.0], 1e-9);

    let open = [line([0.0; 3], [10.0, 0.0, 0.0]), line([10.0, 0.0, 0.0], [10.0, 10.0, 0.0]), line([10.0, 10.0, 0.0], [0.0, 10.0, 3.0])];
    assert!(patch(&open).is_err(), "the last side does not come back to the first");
}

#[test]
fn a_blend_bridges_two_sheets_flat_where_they_are_level() {
    let (a, b) = (plate(0.0, 0.0), plate(20.0, 0.0));
    let (from, to) = (edge(&a, [10.0, 5.0, 0.0]), edge(&b, [20.0, 5.0, 0.0]));
    for order in [0, 1, 2] {
        let bridge = blend(&a, from, &b, to, [order; 2], [0.0; 2]).unwrap();
        near(area(&bridge), 100.0, 1e-2);
        let (low, high) = model::bounds(&bridge).unwrap();
        at(low, [10.0, 0.0, 0.0], 1e-3);
        at(high, [20.0, 10.0, 0.0], 1e-3);
    }
    // Between levels it leaves both tangent: halfway along it is halfway up.
    let raised = plate(20.0, 6.0);
    let step = blend(&a, from, &raised, edge(&raised, [20.0, 5.0, 6.0]), [1; 2], [0.0; 2]).unwrap();
    let surface = OnSurface::of(step.faces[0].parameters()).unwrap();
    for (p, level) in [([10.0, 5.0, 0.0], true), ([20.0, 5.0, 6.0], true), ([15.0, 5.0, 3.0], false)] {
        let uv = surface.uv(p).unwrap();
        at(surface.point(uv).unwrap(), p, 1e-3);
        assert_eq!(surface.normal(uv).unwrap()[2].abs() > 0.999, level, "at {p:?}");
    }
}

#[test]
fn a_fillet_rounds_the_corner_two_sheets_meet_in() {
    let floor = quad([[0.0; 3], [10.0, 0.0, 0.0], [10.0, 20.0, 0.0], [0.0, 20.0, 0.0]]);
    let side = quad([[0.0; 3], [0.0, 20.0, 0.0], [0.0, 20.0, 10.0], [0.0, 0.0, 10.0]]);
    let (round, trimmed) = fillet(&floor, &side, 2.0, true, None).unwrap();
    // A quarter of a cylinder; each sheet cut back by the radius.
    near(area(&round), FRAC_PI_2 * 2.0 * 20.0, 1e-2);
    let (a, b) = trimmed.unwrap();
    near(area(&a), 8.0 * 20.0, 1e-2);
    near(area(&b), 8.0 * 20.0, 1e-2);
    let (_, trimmed) = fillet(&floor, &side, 2.0, false, None).unwrap();
    assert!(trimmed.is_none());
}

/// Sheets that cross are filleted in the quadrant the picks lie in.
#[test]
fn a_fillet_of_crossing_sheets_takes_the_picked_quadrant() {
    let floor = quad([[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 20.0, 0.0], [-10.0, 20.0, 0.0]]);
    let side = quad([[0.0, 0.0, -10.0], [0.0, 20.0, -10.0], [0.0, 20.0, 10.0], [0.0, 0.0, 10.0]]);
    for (x, z) in [(5.0, 5.0), (-5.0, 5.0), (5.0, -5.0), (-5.0, -5.0)] {
        let (round, _) = fillet(&floor, &side, 2.0, true, Some(([x, 10.0, 0.0], [0.0, 10.0, z]))).unwrap();
        near(area(&round), FRAC_PI_2 * 2.0 * 20.0, 1e-2);
        let (low, high) = model::bounds(&round).unwrap();
        let middle = [0, 2].map(|k| (low[k] + high[k]) / 2.0);
        assert!(middle[0] * x > 0.0 && middle[1] * z > 0.0, "picked {x} {z}, rounded {low:?} {high:?}");
    }
}

#[test]
fn a_sheet_is_extended_past_one_edge() {
    let sheet = plate(0.0, 0.0);
    for stretch in [false, true] {
        let longer = extend(&sheet, edge(&sheet, [10.0, 5.0, 0.0]), 5.0, stretch).unwrap();
        near(area(&longer), 150.0, 1e-3);
        at(model::bounds(&longer).unwrap().1, [15.0, 10.0, 0.0], 1e-4);
    }
}

#[test]
fn a_trimmed_hole_is_untrimmed_again() {
    let sheet = plate(0.0, 0.0);
    let hole = whole(r::Curve::Circle {
        frame: r::Frame { origin: [5.0, 5.0, 0.0], x_axis: [1.0, 0.0, 0.0], y_axis: [0.0, 1.0, 0.0] },
        radius: 2.0,
    });
    let holed = trim(&sheet, 0, std::slice::from_ref(&hole), [5.0, 5.0, 0.0]).unwrap();
    near(area(&holed), 100.0 - 4.0 * PI, 1e-3);
    near(area(&untrim(&holed, 0, false).unwrap()), 100.0, 1e-3);
    // The rest taken away instead, only the disc is left.
    near(area(&trim(&sheet, 0, &[hole], [1.0, 1.0, 0.0]).unwrap()), 4.0 * PI, 1e-3);

    let cut = trim(&sheet, 0, &[line([4.0, 0.0, 0.0], [4.0, 10.0, 0.0])], [1.0, 5.0, 0.0]).unwrap();
    near(area(&cut), 60.0, 1e-3);
    at(model::bounds(&cut).unwrap().0, [4.0, 0.0, 0.0], 1e-4);
}

#[test]
fn an_offset_wall_is_a_wall_of_another_radius() {
    let wall = wall();
    near(area(&wall), TAU * 5.0 * 10.0, 1e-3);
    let mut areas = [1.0, -1.0].map(|d| area(&offset(&wall, d).unwrap()));
    areas.sort_by(f64::total_cmp);
    near(areas[0], TAU * 4.0 * 10.0, 1e-3);
    near(areas[1], TAU * 6.0 * 10.0, 1e-3);
}

#[test]
fn the_faces_of_a_box_sew_shut_and_five_of_them_do_not() {
    let cube = model::make_box([0.0; 3], [10.0; 3]).unwrap();
    let faces: Vec<Brep> = (0..6).map(|f| model::face_sheet(&cube, &[f]).unwrap()).collect();
    let (solid, closed) = sew(&faces.iter().collect::<Vec<_>>(), 1e-4).unwrap();
    assert!(closed && model::is_solid(&solid));
    near(model::volume(&solid).unwrap().abs(), 1000.0, 1e-3);
    let (open, closed) = sew(&faces[..5].iter().collect::<Vec<_>>(), 1e-4).unwrap();
    assert!(!closed && !model::is_solid(&open));
    assert_eq!((open.faces.len(), open.edges.len(), open.vertices.len()), (5, 12, 8));
}

#[test]
fn a_line_projected_onto_a_wall_lies_on_it() {
    // A cylinder wall lying along y, the line above it dropped straight down.
    let circle = Swept::Arc { center: [0.0; 3], axis: [0.0, -1.0, 0.0], reference: [1.0, 0.0, 0.0], radius: 5.0, start: 0.0, end: PI };
    let half = model::extrude(&[circle], [0.0, 1.0, 0.0], 10.0, 0.0, false).unwrap();
    let onto = project(&half, 0, &[line([-3.0, 2.0, 20.0], [3.0, 8.0, 20.0])], [0.0, 0.0, -1.0]).unwrap();
    let points: Vec<[f64; 3]> = onto.iter().flat_map(|(c, i)| points_on(c, *i, 16).unwrap()).collect();
    for p in &points {
        near(p[0].hypot(p[2]), 5.0, 2e-3);
        near(p[1] - 5.0, p[0], 2e-3);
        assert!(p[2] > 0.0);
    }
    for end in [[-3.0, 2.0, 4.0], [3.0, 8.0, 4.0]] {
        assert!(points.iter().any(|p| (0..3).all(|k| (p[k] - end[k]).abs() < 2e-3)), "{end:?} is not reached");
    }
}

#[test]
fn control_points_are_added_moved_and_removed() {
    let sheet = plate(0.0, 0.0);
    let net = control_net(&sheet).unwrap();
    assert_eq!((net.rows, net.cols, net.degree), (2, 2, [1, 1]));

    // Rows added where they are asked for leave the sheet as it was.
    let mut denser = sheet.clone();
    for along_v in [false, true] {
        denser = add_control_row(&denser, [3.0, 4.0, 0.0], along_v).unwrap();
    }
    let net = control_net(&denser).unwrap();
    assert_eq!((net.rows, net.cols), (3, 3));
    near(area(&denser), 100.0, 1e-6);
    at(net.points[net.cols + 1], [3.0, 4.0, 0.0], 1e-9);

    // The middle one lifted: four bilinear pieces rising to it.
    let peaked = move_control_points(&denser, &[((1, 1), [3.0, 4.0, 6.0])]).unwrap();
    at(model::bounds(&peaked).unwrap().1, [10.0, 10.0, 6.0], 1e-3);
    let pulled = drag_point(&denser, [3.0, 4.0, 0.0], [3.0, 4.0, 6.0]).unwrap();
    at(control_net(&pulled).unwrap().points[4], [3.0, 4.0, 6.0], 1e-9);

    let (cubic, moved) = rebuild(&denser, [3, 3], [2, 2], 1e-3).unwrap();
    assert!(moved < 1e-3);
    let net = control_net(&cubic).unwrap();
    assert_eq!((net.rows, net.cols, net.degree), (5, 5, [3, 3]));
    near(area(&cubic), 100.0, 1e-2);
    let fewer = remove_control_row(&cubic, true, 1e-3).unwrap();
    let net = control_net(&fewer).unwrap();
    assert_eq!((net.rows, net.cols), (5, 4));

    for along_v in [false, true] {
        assert!(remove_control_row(&sheet, along_v, 1e-3).unwrap_err().contains("no row"));
    }
    assert!(control_net(&model::make_box([0.0; 3], [1.0; 3]).unwrap()).is_err(), "six faces have no one net");
}

/// A knot put into a rational net keeps the cylinder a cylinder.
#[test]
fn a_row_added_to_a_wall_keeps_it_round() {
    let w = 0.5f64.sqrt();
    let column = |x: f64, y: f64, w: f64| vec![[x * w, y * w, 0.0, w], [x * w, y * w, 10.0 * w, w]];
    let wall = spline_sheet(r::Surface::RationalSpline {
        u_knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        v_knots: vec![0.0, 0.0, 1.0, 1.0],
        homogeneous: vec![column(5.0, 0.0, 1.0), column(5.0, 5.0, w), column(0.0, 5.0, 1.0)],
    })
    .unwrap();
    for (along_v, size) in [(false, (4, 2)), (true, (3, 3))] {
        let denser = add_control_row(&wall, [3.0, 4.0, 2.5], along_v).unwrap();
        let net = control_net(&denser).unwrap();
        assert_eq!((net.rows, net.cols), size);
        let surface = OnSurface::of(denser.faces[0].parameters()).unwrap();
        let [us, vs] = denser.faces[0].domain;
        for i in 0..=6 {
            for j in 0..=6 {
                let uv = [us[0] + (us[1] - us[0]) * i as f64 / 6.0, vs[0] + (vs[1] - vs[0]) * j as f64 / 6.0];
                let p = surface.point(uv).unwrap();
                near(p[0].hypot(p[1]), 5.0, 1e-9);
            }
        }
        near(area(&denser), FRAC_PI_2 * 50.0, 1e-3);
    }
}

#[test]
fn isolines_of_a_wall_are_its_hoops_and_its_straight_lines() {
    let wall = wall();
    let lines = [false, true].map(|along_v| isoline(&wall, 0, [0.0, 5.0, 4.0], along_v).unwrap());
    let level = |c: &ocs_geom::space::NurbsCurve3| (0..=20).all(|i| (c.point_at(i as f64 / 20.0)[2] - 4.0).abs() < 1e-6);
    let hoops: Vec<_> = lines.iter().filter(|c| level(c)).collect();
    let straight: Vec<_> = lines.iter().filter(|c| !level(c)).collect();
    assert_eq!((hoops.len(), straight.len()), (1, 1));
    for i in 0..=20 {
        let t = i as f64 / 20.0;
        let (p, q) = (hoops[0].point_at(t), straight[0].point_at(t));
        // A cubic through 33 points of the hoop, loosest in its first and last span.
        near(p[0].hypot(p[1]), 5.0, 2e-3);
        at([q[0], q[1], 0.0], [0.0, 5.0, 0.0], 1e-6);
    }
    let (a, b) = (straight[0].point_at(0.0)[2], straight[0].point_at(1.0)[2]);
    near((a - b).abs(), 10.0, 1e-6);
    assert!(isoline(&wall, 9, [0.0, 5.0, 4.0], false).is_none());
}

#[test]
fn a_wall_as_a_nurbs_sheet_keeps_its_face() {
    let sheets = to_nurbs_sheets(&wall()).unwrap();
    assert_eq!(sheets.len(), 1);
    assert!(matches!(sheets[0].faces[0].surface, r::Surface::Spline { .. } | r::Surface::RationalSpline { .. }));
    near(area(&sheets[0]), 100.0 * PI, 1e-3);
}

#[test]
fn spans_are_read_over_the_part_they_cover() {
    let quarter = arc([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 2.0, [0.0, FRAC_PI_2]);
    let fitted = polynomial(&quarter).unwrap();
    let [a, b] = natural_range(&fitted);
    at(point_on(&fitted, a).unwrap(), [3.0, 0.0, 0.0], 1e-9);
    at(point_on(&fitted, b).unwrap(), [1.0, 2.0, 0.0], 1e-9);
    for p in points_on(&fitted, [a, b], 50).unwrap() {
        near((p[0] - 1.0).hypot(p[1]), 2.0, 1e-6);
    }
    let half = (r::Curve::Line { start: [0.0; 3], end: [8.0, 4.0, 0.0] }, [0.25, 0.75]);
    assert_eq!(polynomial(&half).unwrap(), r::Curve::Line { start: [2.0, 1.0, 0.0], end: [6.0, 3.0, 0.0] });
    let bent = r::Curve::Polyline { points: vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]] };
    assert_eq!(natural_range(&bent), [0.0, 2.0]);

    // The sweep layer's own arc, about an axis pointing down: it runs clockwise seen from above.
    let swept = Swept::Arc { center: [0.0; 3], axis: [0.0, 0.0, -1.0], reference: [1.0, 0.0, 0.0], radius: 2.0, start: 0.0, end: FRAC_PI_2 };
    let (curve, [_, end]) = span_of_sweep(&swept);
    at(point_on(&curve, end).unwrap(), [0.0, -2.0, 0.0], 1e-12);
    // A rational one: a quarter circle by its three weighted points.
    let w = 0.5f64.sqrt();
    let swept = Swept::Nurbs { degree: 2, points: vec![[2.0, 0.0, 0.0, 1.0], [2.0, 2.0, 0.0, w], [0.0, 2.0, 0.0, 1.0]], knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0] };
    let (curve, interval) = span_of_sweep(&swept);
    for p in points_on(&curve, interval, 10).unwrap() {
        near(p[0].hypot(p[1]), 2.0, 1e-12);
    }
}
