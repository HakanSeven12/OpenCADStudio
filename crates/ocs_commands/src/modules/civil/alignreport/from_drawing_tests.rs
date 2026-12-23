//! The drawing's pieces read back in any order: each alignment is walked
//! here in millimetre steps from curvature (or offset) laws written again
//! in this file, its solved points taken every metre as a drawing holds
//! them, read by [`read_pieces`], and every place of the report checked
//! against the walk.

use super::*;
use crate::modules::civil::alignreport::horizontal::{ElementKind, Unread};
use crate::modules::civil::alignreport::setout::{self, SetoutSpec};
use std::f64::consts::PI;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;
/// The aim: a tenth of a millimetre over the whole alignment.
const AIM: f64 = 1e-4;

/// One piece of a walked alignment.
#[derive(Clone, Copy)]
enum Seg {
    Line(f64),
    /// Curvature (positive left), length.
    Arc(f64, f64),
    /// A shape along the curve: length, curvature at start and at end.
    Along(Shape, f64, f64, f64),
    /// A shape given from a straight: length, design curvature at the
    /// curved end, and whether it runs in from the straight.
    Offset(Shape, f64, f64, bool),
}

/// The curvature laws along the curve, written again here.
fn part(shape: Shape, t: f64) -> f64 {
    match shape {
        Shape::Clothoid => t,
        Shape::Bloss => t * t * (3.0 - 2.0 * t),
        Shape::Sinusoidal => t - (2.0 * PI * t).sin() / (2.0 * PI),
        Shape::Biquadratic => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - 2.0 * (1.0 - t) * (1.0 - t)
            }
        }
        _ => unreachable!(),
    }
}

/// A shape given from a straight, walked along its tangent in tenth of a
/// millimetre steps: (length along, x, y, slope) every step.
fn offset_walk(shape: Shape, r: f64, l: f64) -> Vec<(f64, f64, f64, f64)> {
    let (bend, x_end): (Box<dyn Fn(f64) -> f64>, Option<f64>) = match shape {
        Shape::SineHalfWave => {
            let x_end = l - (1.0 / 3.0 - 1.5 / (PI * PI)) / 8.0 * l.powi(3) / (r * r);
            (Box::new(move |x| (1.0 - (PI * x / x_end).cos()) / (2.0 * r)), Some(x_end))
        }
        Shape::JapaneseCubic => {
            let (mut lo, mut hi) = (0.0, l);
            for _ in 0..200 {
                let m = (lo + hi) / 2.0;
                if m + m.powi(3) / (40.0 * r * r) < l { lo = m } else { hi = m }
            }
            let x_end = (lo + hi) / 2.0;
            (Box::new(move |x| x / (r * x_end)), Some(x_end))
        }
        Shape::CubicParabola => (Box::new(move |x| x / (r * l)), None),
        _ => unreachable!(),
    };
    let dx = 1e-4;
    let (mut x, mut y, mut slope, mut arc) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut out = vec![(0.0, 0.0, 0.0, 0.0)];
    loop {
        let mid = slope + (bend(x) + bend(x + dx / 2.0)) / 4.0 * dx;
        let step = dx * (1.0 + mid * mid).sqrt();
        let done = match x_end {
            Some(end) => x + dx > end,
            None => arc + step > l,
        };
        if done {
            let d = match x_end {
                Some(end) => end - x,
                None => dx * (l - arc) / step,
            };
            y += d * slope + bend(x) * d * d / 2.0;
            arc += d * (1.0 + (slope + bend(x) * d / 2.0).powi(2)).sqrt();
            slope += bend(x) * d;
            x += d;
            out.push((arc, x, y, slope));
            return out;
        }
        y += dx * slope + (bend(x) + 2.0 * bend(x + dx / 2.0)) / 6.0 * dx * dx;
        slope += (bend(x) + 4.0 * bend(x + dx / 2.0) + bend(x + dx)) / 6.0 * dx;
        x += dx;
        arc += step;
        out.push((arc, x, y, slope));
    }
}

/// A walked alignment: the drawing's solved pieces (a point every metre
/// of each piece and at its end), and the place every millimetre along.
struct Walked {
    pieces: Vec<(Piece, f64, Vec<DVec2>)>,
    /// Along, point, heading.
    places: Vec<(f64, DVec2, f64)>,
    /// Where each piece starts along.
    starts: Vec<f64>,
}

fn walk(segs: &[Seg]) -> Walked {
    let mut point = DVec2::new(E, N);
    let mut heading = 0.3f64;
    let mut along = 0.0;
    let mut out = Walked { pieces: Vec::new(), places: vec![(0.0, point, heading)], starts: Vec::new() };
    for seg in segs {
        out.starts.push(along);
        let mut solved = vec![point];
        let mut since = 0.0;
        let mut mark = |p: DVec2, d: f64, last: bool, solved: &mut Vec<DVec2>| {
            since += d;
            if since >= 1.0 - 1e-9 || last {
                solved.push(p);
                since = 0.0;
            }
        };
        match *seg {
            Seg::Line(length) => {
                let end = point + DVec2::new(heading.cos(), heading.sin()) * length;
                let n = (length / 0.001).round() as usize;
                for i in 1..=n {
                    let d = length * i as f64 / n as f64;
                    out.places.push((along + d, point + DVec2::new(heading.cos(), heading.sin()) * d, heading));
                }
                along += length;
                point = end;
                out.pieces.push((Piece::Line, 0.0, vec![solved[0], end]));
                continue;
            }
            Seg::Arc(_, length) | Seg::Along(_, length, _, _) => {
                let law = |s: f64| match *seg {
                    Seg::Arc(k, _) => k,
                    Seg::Along(shape, l, k0, k1) => k0 + (k1 - k0) * part(shape, s / l),
                    _ => unreachable!(),
                };
                let n = (length / 0.001).round() as usize;
                let ds = length / n as f64;
                for i in 0..n {
                    let s = i as f64 * ds;
                    // The heading halfway through the step, and at its end,
                    // by Simpson's rule on the curvature.
                    let mid = heading + (law(s) + 4.0 * law(s + ds / 4.0) + law(s + ds / 2.0)) / 6.0 * ds / 2.0;
                    let next = heading + (law(s) + 4.0 * law(s + ds / 2.0) + law(s + ds)) / 6.0 * ds;
                    // The step's chord by Simpson's rule on the direction.
                    point += (DVec2::new(heading.cos(), heading.sin()) + 4.0 * DVec2::new(mid.cos(), mid.sin()) + DVec2::new(next.cos(), next.sin())) / 6.0 * ds;
                    heading = next;
                    out.places.push((along + s + ds, point, heading));
                    mark(point, ds, i + 1 == n, &mut solved);
                }
                along += length;
                let (kind, k) = match *seg {
                    Seg::Arc(k, _) => (Piece::Curve, k),
                    _ => (Piece::Spiral, 0.0),
                };
                out.pieces.push((kind, k, solved));
                continue;
            }
            Seg::Offset(..) => {}
        }
        if let Seg::Offset(shape, l, k, inward) = *seg {
            let local = offset_walk(shape, 1.0 / k.abs(), l);
            let side = k.signum();
            let total = local.last().unwrap().0;
            let rot = |v: DVec2, a: f64| DVec2::new(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
            let (start, h0) = (point, heading);
            let place = |s: f64| -> (DVec2, f64) {
                // The local walk at a length along from the straight end.
                let u = if inward { s } else { total - s };
                let j = local.partition_point(|q| q.0 < u).min(local.len() - 1);
                let (a, b) = (local[j.saturating_sub(1)], local[j]);
                let f = if b.0 > a.0 { (u - a.0) / (b.0 - a.0) } else { 0.0 };
                let (x, y, slope) = (a.1 + f * (b.1 - a.1), a.2 + f * (b.2 - a.2), a.3 + f * (b.3 - a.3));
                if inward {
                    (start + rot(DVec2::new(x, side * y), h0), h0 + side * slope.atan())
                } else {
                    let last = local.last().unwrap();
                    let he = h0 + side * last.3.atan();
                    let end = start - rot(DVec2::new(last.1, -side * last.2), he + PI);
                    (end + rot(DVec2::new(x, -side * y), he + PI), he - side * slope.atan())
                }
            };
            let n = (total / 0.001).ceil() as usize;
            for i in 1..=n {
                let s = total * i as f64 / n as f64;
                let (p, h) = place(s);
                out.places.push((along + s, p, h));
                mark(p, total / n as f64, i == n, &mut solved);
                point = p;
                heading = h;
            }
            along += total;
            out.pieces.push((Piece::Spiral, 0.0, solved));
        }
    }
    out
}

fn listed_with(shapes: &[Shape]) -> Listed {
    Listed { shapes: shapes.to_vec(), unknown: Vec::new(), offset: false }
}

fn parts_of(pieces: Vec<(Piece, f64, Vec<DVec2>)>) -> AlignmentParts {
    AlignmentParts { start: 1000.0, equations: Vec::new(), pieces }
}

fn chainages() -> Chainages {
    Chainages::from_alignment(&Alignment {
        name: "T".into(),
        start_chainage: 1000.0,
        equations: Vec::new(),
        vertices: Vec::new(),
        first_arc: None,
        corners: Vec::new(),
        profiles: Vec::new(),
    })
}

/// Reads a walked alignment and checks every millimetre of it, then the
/// joins; gives the report's geometry and the worst distance.
fn read_and_check(walked: &Walked, shapes: &[Shape]) -> (Horizontal, f64) {
    let mut notes = Vec::new();
    let read = read_pieces(&parts_of(walked.pieces.clone()), &listed_with(shapes), &mut notes);
    let h = horizontal::from_pieces(&read.pieces, chainages()).unwrap();
    let mut worst = 0.0f64;
    for &(along, p, heading) in walked.places.iter().step_by(250) {
        let got = h.point_at_along(along.min(h.length), 0.0).unwrap();
        worst = worst.max(DVec2::new(got.easting, got.northing).distance(p));
        let bearing = super::super::angle::heading_of_bearing(got.bearing);
        let turn = (bearing - heading).rem_euclid(2.0 * PI);
        assert!(turn.min(2.0 * PI - turn) < 1e-6, "direction at {along}: {} off", turn.min(2.0 * PI - turn));
    }
    assert!(worst < AIM, "{worst} m off the walk; notes {notes:?}");
    assert!(read.largest_difference < AIM, "{} m off the solved points", read.largest_difference);
    let joins = h.joins.iter().map(|j| j.position).fold(0.0, f64::max);
    let turns = h.joins.iter().map(|j| j.direction.abs()).fold(0.0, f64::max);
    assert!(joins < AIM && turns < 1e-6, "joins apart by {joins} m and {turns} rad");
    assert!((h.length - walked.places.last().unwrap().0).abs() < AIM, "length {} not {}", h.length, walked.places.last().unwrap().0);
    eprintln!("worst {worst:.2e} m, solved points {:.2e} m, joins {joins:.2e} m {turns:.2e} rad", read.largest_difference);
    (h, worst)
}

/// The kinds of the report's elements, in order: S straight, A arc, T
/// transition, U not read.
fn kinds(h: &Horizontal) -> String {
    h.elements
        .iter()
        .map(|e| match e.kind {
            ElementKind::Straight => 'S',
            ElementKind::Arc(_) => 'A',
            ElementKind::Spiral(_) => 'T',
            ElementKind::Unread(_) => 'U',
        })
        .collect()
}

fn transition(h: &Horizontal, i: usize) -> super::super::transition::Transition {
    match h.elements[i].kind {
        ElementKind::Spiral(s) => s.transition,
        _ => panic!("element {i} is not a transition"),
    }
}

#[test]
fn a_transition_on_one_side_only_either_way_round() {
    for shape in [Shape::Clothoid, Shape::Bloss, Shape::Sinusoidal, Shape::Biquadratic] {
        for k in [1.0 / 400.0, -1.0 / 400.0] {
            let walked = walk(&[Seg::Line(120.0), Seg::Along(shape, 50.0, 0.0, k), Seg::Arc(k, 80.0), Seg::Line(60.0)]);
            let (h, _) = read_and_check(&walked, &[shape]);
            assert_eq!(kinds(&h), "STAS");
            let t = transition(&h, 1);
            assert_eq!(t.shape, shape);
            assert!((t.length - 50.0).abs() < 1e-6 && t.k_start == 0.0 && (t.k_end - k).abs() < 1e-12, "{t:?}");
            let walked = walk(&[Seg::Line(120.0), Seg::Arc(k, 80.0), Seg::Along(shape, 50.0, k, 0.0), Seg::Line(60.0)]);
            let (h, _) = read_and_check(&walked, &[shape]);
            assert_eq!(kinds(&h), "SATS");
        }
    }
}

#[test]
fn different_lengths_in_and_out_and_every_shape_given_from_a_straight() {
    let walked = walk(&[Seg::Line(100.0), Seg::Along(Shape::Clothoid, 40.0, 0.0, -1.0 / 350.0), Seg::Arc(-1.0 / 350.0, 90.0), Seg::Along(Shape::Clothoid, 75.0, -1.0 / 350.0, 0.0), Seg::Line(50.0)]);
    let (h, _) = read_and_check(&walked, &[Shape::Clothoid]);
    assert_eq!(kinds(&h), "STATS");
    assert!((transition(&h, 1).length - 40.0).abs() < 1e-6 && (transition(&h, 3).length - 75.0).abs() < 1e-6);
    for shape in [Shape::CubicParabola, Shape::JapaneseCubic, Shape::SineHalfWave] {
        for k in [1.0 / 500.0, -1.0 / 500.0] {
            let walked = walk(&[Seg::Line(100.0), Seg::Offset(shape, 60.0, k, true), Seg::Arc(k, 70.0), Seg::Offset(shape, 90.0, k, false), Seg::Line(50.0)]);
            let (h, _) = read_and_check(&walked, &[shape]);
            assert_eq!(kinds(&h), "STATS", "{shape:?}");
            assert!((transition(&h, 1).length - 60.0).abs() < 1e-5 && (transition(&h, 3).length - 90.0).abs() < 1e-5, "{shape:?}");
        }
    }
}

#[test]
fn a_compound_curve_with_a_transition_between_its_two_radii() {
    for shape in [Shape::Clothoid, Shape::Bloss, Shape::Sinusoidal, Shape::Biquadratic] {
        let walked = walk(&[
            Seg::Line(80.0),
            Seg::Along(shape, 45.0, 0.0, 1.0 / 600.0),
            Seg::Arc(1.0 / 600.0, 70.0),
            Seg::Along(shape, 35.0, 1.0 / 600.0, 1.0 / 300.0),
            Seg::Arc(1.0 / 300.0, 60.0),
            Seg::Along(shape, 50.0, 1.0 / 300.0, 0.0),
            Seg::Line(40.0),
        ]);
        let (h, _) = read_and_check(&walked, &[shape]);
        assert_eq!(kinds(&h), "STATATS");
        let between = transition(&h, 3);
        assert!((between.k_start - 1.0 / 600.0).abs() < 1e-12 && (between.k_end - 1.0 / 300.0).abs() < 1e-12);
        let (a, b) = between.end_radii();
        assert!((a.unwrap() - 600.0).abs() < 1e-6 && (b.unwrap() - 300.0).abs() < 1e-6);
        assert!(between.from_straight().is_none(), "no straight end: no shift");
    }
}

#[test]
fn reverse_curves_with_transitions_meeting_and_curves_meeting() {
    let walked = walk(&[
        Seg::Line(60.0),
        Seg::Arc(1.0 / 500.0, 60.0),
        Seg::Along(Shape::Bloss, 40.0, 1.0 / 500.0, 0.0),
        Seg::Along(Shape::Bloss, 55.0, 0.0, -1.0 / 450.0),
        Seg::Arc(-1.0 / 450.0, 50.0),
        Seg::Arc(-1.0 / 900.0, 40.0),
        Seg::Arc(1.0 / 700.0, 45.0),
        Seg::Line(30.0),
    ]);
    let (h, _) = read_and_check(&walked, &[Shape::Bloss]);
    assert_eq!(kinds(&h), "SATTAAAS");
    let names: Vec<&str> = h.key_points.iter().map(|k| k.name.as_str()).collect();
    for name in ["SS", "PCC", "PRC"] {
        assert!(names.contains(&name), "{names:?}");
    }
    // Two transitions that turn the same way meet at their tightest.
    let walked = walk(&[Seg::Line(60.0), Seg::Along(Shape::Clothoid, 50.0, 0.0, 1.0 / 300.0), Seg::Along(Shape::Clothoid, 70.0, 1.0 / 300.0, 0.0), Seg::Line(30.0)]);
    let (h, _) = read_and_check(&walked, &[Shape::Clothoid]);
    assert_eq!(kinds(&h), "STTS");
    assert!((transition(&h, 1).k_end - 1.0 / 300.0).abs() < 1e-9, "{:?}", transition(&h, 1));
}

#[test]
fn a_transition_of_an_unknown_shape_is_named_and_nothing_is_set_out_on_it() {
    let segs = [Seg::Line(100.0), Seg::Along(Shape::Clothoid, 40.0, 0.0, 1.0 / 300.0), Seg::Arc(1.0 / 300.0, 60.0), Seg::Along(Shape::Bloss, 40.0, 1.0 / 300.0, 0.0), Seg::Line(80.0)];
    let walked = walk(&segs);
    // The drawing does not solve the fourth piece: a gap between runs.
    let mut pieces = walked.pieces.clone();
    pieces.remove(3);
    let mut listed = listed_with(&[Shape::Clothoid]);
    listed.unknown = vec![(264, Some(40.0))];
    let mut notes = Vec::new();
    let read = read_pieces(&parts_of(pieces.clone()), &listed, &mut notes);
    let h = horizontal::from_pieces(&read.pieces, chainages()).unwrap();
    assert_eq!(kinds(&h), "STAUS");
    assert_eq!(h.elements[3].kind, ElementKind::Unread(Unread::UnknownShape(264)));
    let gap = (walked.starts[3], walked.starts[4]);
    assert!((h.elements[3].chainage_start - (1000.0 + gap.0)).abs() < AIM && (h.elements[3].chainage_end - (1000.0 + gap.1)).abs() < AIM);
    assert!(matches!(h.point_at_along(gap.0 + 10.0, 0.0), Err(horizontal::Error::Unread { .. })));
    // The places after it are the drawing's and are right.
    for &(along, p, _) in walked.places.iter().filter(|q| q.0 > gap.1).step_by(500) {
        let got = h.point_at_along(along, 0.0).unwrap();
        assert!(DVec2::new(got.easting, got.northing).distance(p) < AIM, "after the gap at {along}");
    }
    let table = setout::build(&h, None, &SetoutSpec { interval: 10.0, left: Vec::new(), right: Vec::new(), profile: None }).unwrap();
    let inside: Vec<_> = table.stations.iter().filter(|s| s.along > gap.0 + 1e-6 && s.along < gap.1 - 1e-6).collect();
    assert!(!inside.is_empty() && inside.iter().all(|s| s.points.is_empty() && s.description.contains("NOT READ")));
    let text = super::super::report::geometry_text_of(&Alignment { name: "T".into(), start_chainage: 1000.0, equations: Vec::new(), vertices: Vec::new(), first_arc: None, corners: Vec::new(), profiles: Vec::new() }, &h, &super::super::report::ReportOptions { decimals: 3, bearing_decimals: 1, setout: None }).unwrap();
    assert!(text.contains("transition of unknown shape (code 264)"), "{text}");
    // Without a stored length the chainages after it are not known: the
    // report stops there.
    listed.unknown = vec![(264, None)];
    let mut notes = Vec::new();
    let read = read_pieces(&parts_of(pieces), &listed, &mut notes);
    assert_eq!(read.pieces.len(), 4);
    assert!(notes.iter().any(|n| n.contains("stops")), "{notes:?}");
}

#[test]
fn a_transition_is_never_read_as_a_shape_it_is_not() {
    // A Bloss transition in an alignment that lists only clothoids.
    let walked = walk(&[Seg::Line(100.0), Seg::Along(Shape::Bloss, 60.0, 0.0, 1.0 / 250.0), Seg::Arc(1.0 / 250.0, 50.0), Seg::Line(1.0)]);
    let mut notes = Vec::new();
    let read = read_pieces(&parts_of(walked.pieces.clone()), &listed_with(&[Shape::Clothoid]), &mut notes);
    let h = horizontal::from_pieces(&read.pieces, chainages()).unwrap();
    assert_eq!(h.elements[1].kind, ElementKind::Unread(Unread::NotMatched));
    assert!(notes.iter().any(|n| n.contains("matches none")), "{notes:?}");
    // Listing both, each transition takes its own.
    let walked = walk(&[Seg::Line(100.0), Seg::Along(Shape::Bloss, 60.0, 0.0, 1.0 / 250.0), Seg::Arc(1.0 / 250.0, 50.0), Seg::Along(Shape::Clothoid, 60.0, 1.0 / 250.0, 0.0), Seg::Line(40.0)]);
    let (h, _) = read_and_check(&walked, &[Shape::Clothoid, Shape::Bloss]);
    assert_eq!((transition(&h, 1).shape, transition(&h, 3).shape), (Shape::Bloss, Shape::Clothoid));
}
