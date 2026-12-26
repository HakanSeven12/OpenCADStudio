//! Cross sections stepped along a made-up alignment near E 500000,
//! N 6900000: a straight east, an arc of 80 turning left 45°, a straight,
//! a spiral-curve-spiral (20, 100, 20) turning left 45° more, a straight
//! north; a plane surface under it all. Offsets and levels are worked by
//! hand (the arc from its centre, the spiral from the clothoid's series).

use super::quick_profile_steps::{across, step, steps, Across};
use super::point_alignment::RoadLine;
use document::classes::aec::civil as c3d;
use document::types::{Vector2, Vector3};
use document::{Document, Handle};
use std::f64::consts::FRAC_PI_4;

const E0: f64 = 500_000.0;
const N0: f64 = 6_900_000.0;

/// The surface: a plane rising 1 % east and 2 % north from 20 at (E0, N0).
fn plane(e: f64, n: f64) -> f64 {
    20.0 + 0.01 * (e - E0) + 0.02 * (n - N0)
}

/// The corners of the alignment, local to (E0, N0).
const CORNERS: [[f64; 2]; 4] = [[0.0, 0.0], [100.0, 0.0], [200.0, 100.0], [200.0, 250.0]];
const R1: f64 = 80.0;
const LS: f64 = 20.0;
const R2: f64 = 100.0;

fn drawing(equation: Option<(f64, f64)>) -> (Document, Handle) {
    let mut doc = Document::new();
    let v: Vec<Vector3> = [(-100.0, -100.0), (400.0, -100.0), (400.0, 400.0), (-100.0, 400.0)].iter().map(|&(x, y)| Vector3::new(E0 + x, N0 + y, plane(E0 + x, N0 + y))).collect();
    c3d::add_tin_surface_from_triangles(&mut doc, "Ground", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    let corners: Vec<Vector2> = CORNERS.iter().map(|c| Vector2::new(E0 + c[0], N0 + c[1])).collect();
    let curves = [c3d::VertexCurve::Arc(R1), c3d::VertexCurve::SpiralCurveSpiral { spiral_in: LS, radius: R2, spiral_out: LS }];
    let al = c3d::add_alignment_with_curves(&mut doc, "AL-1", &corners, &curves, None).unwrap();
    if let Some((raw, ahead)) = equation {
        c3d::add_station_equations(&mut doc, al, &[(raw, ahead, true)]).unwrap();
    }
    (doc, al)
}

/// Where the arc starts (its chainage) and its centre: the tangent length is
/// R tan(Δ/2) back from the corner.
fn arc() -> (f64, [f64; 2]) {
    let t = R1 * (FRAC_PI_4 / 2.0).tan();
    (100.0 - t, [E0 + 100.0 - t, N0 + R1])
}

/// The spiral's start (its chainage, point and heading): the clothoid's
/// shift and spiral tangent worked from their series.
fn spiral() -> (f64, [f64; 2], f64) {
    let (arc_start, _) = arc();
    let arc_end = arc_start + R1 * FRAC_PI_4;
    let t1 = R1 * (FRAC_PI_4 / 2.0).tan();
    let theta = LS / (2.0 * R2);
    // The spiral's end, from its start.
    let x = LS * (1.0 - theta.powi(2) / 10.0 + theta.powi(4) / 216.0);
    let y = LS * (theta / 3.0 - theta.powi(3) / 42.0 + theta.powi(5) / 1320.0);
    let p = y - R2 * (1.0 - theta.cos());
    let k = x - R2 * theta.sin();
    let ts = (R2 + p) * (FRAC_PI_4 / 2.0).tan() + k;
    // From the arc's end along 45° to the corner (200, 100), back by Ts.
    let corner_gap = (100.0f64.hypot(100.0)) - t1 - ts;
    let (s, c) = FRAC_PI_4.sin_cos();
    let start = [E0 + 100.0 + t1 * c + corner_gap * c, N0 + t1 * s + corner_gap * s];
    (arc_end + corner_gap, start, FRAC_PI_4)
}

/// The two ends of a section and its offsets and levels at its ends.
fn ends(doc: &Document, al: Handle, chainage: f64) -> ([[f64; 2]; 2], [[f64; 2]; 2], Across) {
    let section = across(doc, al, chainage, 10.0, 12.0).expect("a section");
    let a = section.across.clone().expect("across");
    let run = section.surfaces[0].runs.iter().flatten().copied().collect::<Vec<_>>();
    let (first, last) = (run[0], run[run.len() - 1]);
    let shift = a.left;
    ([section.path[0], section.path[1]], [[first[0] - shift, first[1]], [last[0] - shift, last[1]]], a)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// Checks a section square at `point` heading `heading`: its ends 10 left
/// and 12 right, their offsets and their levels on the plane.
fn square(doc: &Document, al: Handle, chainage: f64, point: [f64; 2], heading: f64) {
    let (path, cut, _) = ends(doc, al, chainage);
    let (s, c) = heading.sin_cos();
    let left = [point[0] - s * 10.0, point[1] + c * 10.0];
    let right = [point[0] + s * 12.0, point[1] - c * 12.0];
    for (got, want) in [(path[0], left), (path[1], right)] {
        assert!(near(got[0], want[0]) && near(got[1], want[1]), "at {chainage}: {got:?} not {want:?}");
    }
    assert!(near(cut[0][0], -10.0) && near(cut[1][0], 12.0), "offsets {cut:?}");
    assert!(near(cut[0][1], plane(left[0], left[1])) && near(cut[1][1], plane(right[0], right[1])), "levels at {chainage}: {cut:?}");
}

#[test]
fn a_section_on_the_straight_is_square_to_it() {
    let (doc, al) = drawing(None);
    square(&doc, al, 30.0, [E0 + 30.0, N0], 0.0);
    // The start, square to the first line.
    square(&doc, al, 0.0, [E0, N0], 0.0);
}

#[test]
fn a_section_on_the_arc_points_at_its_centre() {
    let (doc, al) = drawing(None);
    let (start, centre) = arc();
    let s = 20.0;
    let theta = s / R1;
    let point = [centre[0] + R1 * theta.sin(), centre[1] - R1 * theta.cos()];
    square(&doc, al, start + s, point, theta);
}

#[test]
fn a_section_on_the_spiral_is_square_to_the_clothoid() {
    let (doc, al) = drawing(None);
    let (start, at, heading) = spiral();
    let l: f64 = 10.0;
    // The clothoid from its start: x and y in its own frame, and its turn.
    let a = R2 * LS;
    let x = l - l.powi(5) / (40.0 * a * a) + l.powi(9) / (3456.0 * a.powi(4));
    let y = l.powi(3) / (6.0 * a) - l.powi(7) / (336.0 * a.powi(3));
    let (s, c) = heading.sin_cos();
    let point = [at[0] + x * c - y * s, at[1] + x * s + y * c];
    square(&doc, al, start + l, point, heading + l * l / (2.0 * a));
}

#[test]
fn the_end_is_square_to_the_last_line() {
    let (doc, al) = drawing(None);
    let end = RoadLine::of(doc.get_entity(al).unwrap()).unwrap();
    let last = crate::modules::civil::cutfill::alignment::Alignment::end(&end);
    square(&doc, al, last, [E0 + 200.0, N0 + 250.0], std::f64::consts::FRAC_PI_2);
}

#[test]
fn a_section_says_where_it_is_and_is_not_kept() {
    let (doc, al) = drawing(Some((150.0, 1000.0)));
    let section = across(&doc, al, 160.0, 10.0, 12.0).unwrap();
    let a = section.across.as_ref().unwrap();
    assert_eq!((a.alignment, a.name.as_str()), (al, "AL-1"));
    assert!(near(a.chainage, 160.0) && near(a.station, 1010.0), "{a:?}");
    assert!(near(a.left, 10.0) && near(a.right, 12.0) && near(section.length, 22.0));
    // Keep makes profiles along an alignment: a cross section has none.
    assert_eq!(section.alignment, None);
    // The alignment itself is not a crossed line.
    assert!(section.crossings.iter().all(|c| c.label != "AL-1"), "{:?}", section.crossings);
}

#[test]
fn steps_fall_on_round_stations_and_both_ends() {
    let (doc, al) = drawing(None);
    let road = RoadLine::of(doc.get_entity(al).unwrap()).unwrap();
    let end = crate::modules::civil::cutfill::alignment::Alignment::end(&road);
    let all = steps(&road, 25.0);
    assert!(near(all[0], 0.0) && near(all[1], 25.0) && near(*all.last().unwrap(), end), "{all:?}");
    assert!(all.windows(2).all(|w| w[1] > w[0]));
    assert!(all[..all.len() - 1].iter().all(|c| near((c / 25.0).round() * 25.0, *c)));
    // Forwards and back, and nothing past the ends.
    assert!(near(step(&all, 0.0, true).unwrap(), 25.0));
    assert!(near(step(&all, 30.0, false).unwrap(), 25.0));
    assert!(near(step(&all, 30.0, true).unwrap(), 50.0));
    assert_eq!(step(&all, 0.0, false), None);
    assert_eq!(step(&all, end, true), None);
}

#[test]
fn steps_follow_the_station_equation() {
    // Raw 155 reads 1000: the steps after it read 1010, 1020 ... at raw 165, 175 ...
    let (doc, al) = drawing(Some((155.0, 1000.0)));
    let road = RoadLine::of(doc.get_entity(al).unwrap()).unwrap();
    let all = steps(&road, 10.0);
    let shown: Vec<f64> = all.iter().map(|c| road.shown(*c)).collect();
    let k = all.iter().position(|c| near(*c, 150.0)).expect("150 before the equation");
    assert!(near(all[k + 1], 155.0) && near(shown[k + 1], 1000.0), "{all:?} {shown:?}");
    assert!(near(all[k + 2], 165.0) && near(shown[k + 2], 1010.0), "{all:?} {shown:?}");
}

#[test]
fn a_section_off_the_alignment_or_of_no_width_is_refused() {
    let (doc, al) = drawing(None);
    assert!(across(&doc, al, -5.0, 10.0, 10.0).is_err());
    assert!(across(&doc, al, 10.0, 0.0, 0.0).is_err());
    let surface = doc.entities().find(|e| e.common().handle != al).unwrap().common().handle;
    assert!(across(&doc, surface, 10.0, 10.0, 10.0).is_err());
}

#[test]
fn the_cross_section_command_cuts_the_same_line() {
    use crate::modules::civil::sections::section::{cut as section_cut, Surface};
    let (doc, al) = drawing(None);
    let road = RoadLine::of(doc.get_entity(al).unwrap()).unwrap();
    let ground = doc.entities().find(|e| e.common().handle != al).unwrap().common().handle;
    let tin = crate::entities::civil::current_tin(&doc, ground).unwrap();
    let cutter = ocs_model::entities::civil::engine_tin_of(&tin).cutter().unwrap();
    let (arc_start, _) = arc();
    for c in [30.0, arc_start + 20.0, spiral().0 + 10.0] {
        let theirs = section_cut(&road, c, 10.0, 12.0, &[Surface { name: "Ground".into(), cutter: cutter.clone() }]).unwrap();
        let ours = across(&doc, al, c, 10.0, 12.0).unwrap();
        let a: Vec<[f64; 2]> = theirs.lines[0].pieces.iter().flatten().map(|p| [p.offset, p.level]).collect();
        let b: Vec<[f64; 2]> = ours.surfaces[0].runs.iter().flatten().map(|p| [p[0] - 10.0, p[1]]).collect();
        assert_eq!(a.len(), b.len(), "at {c}");
        assert!(a.iter().zip(&b).all(|(p, q)| near(p[0], q[0]) && near(p[1], q[1])), "at {c}: {a:?} {b:?}");
    }
}

#[test]
fn at_a_kink_the_section_is_square_to_the_line_ahead_and_says_so() {
    let mut doc = Document::new();
    let v: Vec<Vector3> = [(-100.0, -100.0), (400.0, -100.0), (400.0, 400.0), (-100.0, 400.0)].iter().map(|&(x, y)| Vector3::new(E0 + x, N0 + y, plane(E0 + x, N0 + y))).collect();
    c3d::add_tin_surface_from_triangles(&mut doc, "Ground", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    let corners: Vec<Vector2> = [[0.0, 0.0], [100.0, 0.0], [200.0, 100.0]].iter().map(|c| Vector2::new(E0 + c[0], N0 + c[1])).collect();
    let al = c3d::add_alignment(&mut doc, "AL-K", &corners, None).unwrap();
    square(&doc, al, 100.0, [E0 + 100.0, N0], FRAC_PI_4);
    assert!(ends(&doc, al, 100.0).2.kink);
    assert!(!ends(&doc, al, 99.0).2.kink && !ends(&doc, al, 0.0).2.kink);
}

#[test]
fn across_asks_for_an_alignment_and_hands_it_back_with_the_pick() {
    use super::quick_profile::{parse_picked, Picked, QuickProfileCommand, PICKED};
    use crate::command::{CadCommand, CmdResult};
    let mut command = QuickProfileCommand::new();
    assert!(command.options().iter().any(|o| o.label == "Across"));
    assert!(matches!(command.on_text_input("a"), Some(CmdResult::NeedPoint)));
    assert!(command.options().is_empty() && command.needs_entity_pick());
    // A click on nothing keeps asking.
    assert!(matches!(command.on_entity_pick(Handle::NULL, glam::DVec3::new(E0, N0, 0.0)), CmdResult::NeedPoint));
    let CmdResult::Dispatch(text) = command.on_entity_pick(Handle::new(0x2A), glam::DVec3::new(E0 + 5.0, N0 + 1.5, 0.0)) else { panic!("no dispatch") };
    assert_eq!(parse_picked(&text[PICKED.len()..]), Some(Picked::Across(Handle::new(0x2A), [E0 + 5.0, N0 + 1.5])));
}

/// How long one step takes on a large surface: `QP_GRID` squares a side
/// (default 500: half a million triangles, 1 m apart), run by hand.
#[test]
#[ignore]
fn timing_a_step_on_a_large_surface() {
    let n: usize = std::env::var("QP_GRID").ok().and_then(|v| v.parse().ok()).unwrap_or(500);
    let mut doc = Document::new();
    let mut v = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for k in 0..=n {
            let (x, y) = (k as f64 - 50.0, j as f64 - 50.0);
            v.push(Vector3::new(E0 + x, N0 + y, plane(E0 + x, N0 + y) + 0.1 * ((x * 0.3).sin() + (y * 0.2).cos())));
        }
    }
    let mut t = Vec::with_capacity(2 * n * n);
    for j in 0..n {
        for k in 0..n {
            let a = j * (n + 1) + k;
            t.push([a, a + 1, a + n + 2]);
            t.push([a, a + n + 2, a + n + 1]);
        }
    }
    let made = std::time::Instant::now();
    c3d::add_tin_surface_from_triangles(&mut doc, "Ground", &v, &t, &vec![false; t.len()], None).unwrap();
    let corners: Vec<Vector2> = CORNERS.iter().map(|c| Vector2::new(E0 + c[0], N0 + c[1])).collect();
    let curves = [c3d::VertexCurve::Arc(R1), c3d::VertexCurve::SpiralCurveSpiral { spiral_in: LS, radius: R2, spiral_out: LS }];
    let al = c3d::add_alignment_with_curves(&mut doc, "AL-1", &corners, &curves, None).unwrap();
    println!("surface of {} triangles made in {:?}", t.len(), made.elapsed());
    let first = std::time::Instant::now();
    across(&doc, al, 10.0, 10.0, 10.0).unwrap();
    println!("first step: {:?}", first.elapsed());
    let road = RoadLine::of(doc.get_entity(al).unwrap()).unwrap();
    let all = steps(&road, 10.0);
    let started = std::time::Instant::now();
    for c in &all[..20] {
        let s = across(&doc, al, *c, 10.0, 10.0).unwrap();
        assert!(!s.surfaces[0].runs.is_empty());
    }
    println!("a step after it: {:?}", started.elapsed() / 20);
}
