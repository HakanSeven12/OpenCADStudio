use super::*;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn path(points: &[(f64, f64)]) -> WrapPath {
    WrapPath { points: points.iter().map(|p| [E + p.0, N + p.1, 10.0 + p.0 / 10.0]).collect(), arcs: Vec::new() }
}

fn square(x: f64, y: f64, s: f64) -> WrapPath {
    path(&[(x, y), (x + s, y), (x + s, y + s), (x, y + s), (x, y)])
}

fn circle(x: f64, y: f64, radius: f64) -> WrapPath {
    let n = 64;
    let points: Vec<_> = (0..=n).map(|k| f64::from(k % n) * std::f64::consts::TAU / f64::from(n)).map(|a| (x + radius * a.cos(), y + radius * a.sin())).collect();
    WrapPath { arcs: vec![Some(WrapArc { center: [E + x, N + y], radius }); points.len()], ..path(&points) }
}

fn wrap(paths: &[WrapPath], gap: f64, mode: WrapMode) -> Wrapped {
    shrink_wrap(paths, gap, &mode, 0.0).unwrap()
}

fn areas(w: &Wrapped) -> Vec<f64> {
    w.outlines.iter().map(|o| (o.area * 1000.0).round() / 1000.0).collect()
}

#[test]
fn crossing_squares_are_wrapped_as_one() {
    let w = wrap(&[square(0.0, 0.0, 10.0), square(5.0, 5.0, 10.0)], 0.0, WrapMode::Outside);
    assert_eq!(areas(&w), [175.0]);
    assert_eq!((w.outlines[0].corners.len(), w.outlines[0].bridges, w.left_out.len()), (8, 0, 0));
}

#[test]
fn groups_apart_get_an_outline_each_until_the_gap_spans_them() {
    let s = [square(0.0, 0.0, 10.0), square(12.0, 0.0, 10.0)];
    assert_eq!(areas(&wrap(&s, 1.9, WrapMode::Outside)), [100.0, 100.0]);
    let w = wrap(&s, 2.1, WrapMode::Outside);
    assert_eq!((areas(&w), w.outlines[0].bridges), (vec![220.0], 2));
    // Straight across: the corners between are no corners any more.
    assert_eq!(w.outlines[0].corners.len(), 4);
}

/// The narrowest place is between a line's end and the middle of a long line.
#[test]
fn an_opening_at_the_middle_of_a_long_line_is_crossed_square() {
    let lines = [path(&[(0.0, 0.0), (100.0, 0.0)]), path(&[(40.0, 0.5), (40.0, 10.0), (60.0, 10.0), (60.0, 0.5)])];
    let w = wrap(&lines, 0.6, WrapMode::Holes);
    assert_eq!((areas(&w), w.outlines[0].bridges), (vec![200.0], 2));
    assert!(wrap(&lines, 0.4, WrapMode::Holes).outlines.is_empty());
}

#[test]
fn loose_points_are_wrapped_by_their_spacing() {
    // An L of shots, 1 m apart.
    let mut shots = Vec::new();
    for x in 0..=10 {
        for y in 0..=10 {
            if x <= 4 || y <= 4 {
                shots.push(path(&[(f64::from(x), f64::from(y))]));
            }
        }
    }
    let w = wrap(&shots, 1.2, WrapMode::Outside);
    assert_eq!((w.outlines.len(), w.left_out.len()), (1, 0));
    // Within the notch at the inside corner.
    assert!((w.outlines[0].area - 64.0).abs() < 1.0, "{}", w.outlines[0].area);
    // A rubber band.
    assert_eq!(areas(&wrap(&shots, 50.0, WrapMode::Outside)), [82.0]);
}

#[test]
fn every_space_between_is_filled_and_a_pick_fills_one() {
    let s = [square(0.0, 0.0, 30.0), path(&[(10.0, 0.0), (10.0, 30.0)]), path(&[(10.0, 15.0), (30.0, 15.0)])];
    assert_eq!(areas(&wrap(&s, 0.0, WrapMode::Holes)), [300.0, 300.0, 300.0]);
    let one = wrap(&s, 0.0, WrapMode::HolesAt(vec![[E + 5.0, N + 5.0]]));
    assert_eq!((one.outlines.len(), one.outlines[0].corners.len()), (1, 4));
    assert!(wrap(&s, 0.0, WrapMode::HolesAt(vec![[E + 50.0, N + 5.0]])).outlines.is_empty());
    let w = shrink_wrap(&s, 0.0, &WrapMode::Holes, 301.0).unwrap();
    assert_eq!((w.outlines.len(), w.small), (0, 3));
}

/// A hole keeps its sharp corners and its full size although the gap is
/// wider than they are, also where the whole hole is.
#[test]
fn a_hole_is_filled_to_its_corners() {
    let wedge = [path(&[(0.0, 0.0), (30.0, 0.0), (30.0, 6.0), (0.0, 0.0)])];
    for gap in [0.0, 2.0, 5.0, 100.0] {
        assert_eq!(areas(&wrap(&wedge, gap, WrapMode::Holes)), [90.0], "{gap}");
    }
}

#[test]
fn arcs_stay_arcs() {
    let pi = std::f64::consts::PI;
    let w = wrap(&[circle(0.0, 0.0, 5.0)], 0.1, WrapMode::Outside);
    assert!((w.outlines[0].area - 25.0 * pi).abs() < 1e-6, "{}", w.outlines[0].area);
    assert_eq!(w.outlines[0].corners.len(), 2);
    // A circle run through by a square: a corner of the square, three
    // quarters of the circle.
    let w = wrap(&[circle(0.0, 0.0, 5.0), square(0.0, 0.0, 20.0)], 0.0, WrapMode::Outside);
    assert!((w.outlines[0].area - (400.0 + 0.75 * 25.0 * pi)).abs() < 0.02, "{}", w.outlines[0].area);
    let bulges: Vec<_> = w.outlines[0].corners.iter().filter(|c| c.1 != 0.0).collect();
    assert_eq!((w.outlines[0].corners.len(), bulges.len()), (5, 1));
    assert!((bulges[0].1 - (3.0 * pi / 8.0).tan()).abs() < 0.01, "{bulges:?}");
}

#[test]
fn elevations_come_from_the_objects() {
    let w = wrap(&[square(0.0, 0.0, 10.0), square(5.0, 5.0, 10.0)], 0.0, WrapMode::Outside);
    for (p, _) in &w.outlines[0].corners {
        assert!((p[2] - (10.0 + (p[0] - E) / 10.0)).abs() < 1e-6, "{p:?}");
    }
}

#[test]
fn what_encloses_nothing_is_left_out_and_said() {
    let w = wrap(&[square(0.0, 0.0, 10.0), path(&[(20.0, 0.0), (20.0, 10.0)]), path(&[(10.0, 5.0), (15.0, 5.0)])], 1.0, WrapMode::Outside);
    assert_eq!((areas(&w), w.left_out), (vec![100.0], vec![1]));
    assert_eq!(shrink_wrap(&[], 1.0, &WrapMode::Outside, 0.0), Err(WrapError::Empty));
    assert!(wrap(&[path(&[(0.0, 0.0), (9.0, 0.0)])], 1.0, WrapMode::Outside).outlines.is_empty());
    let bad = WrapPath { points: vec![[f64::NAN, 0.0, 0.0]], ..WrapPath::default() };
    assert_eq!(shrink_wrap(&[bad], 1.0, &WrapMode::Outside, 0.0), Err(WrapError::Unreadable));
}

/// Lines drawn past the corners they make are part of the outline, though
/// their ends are not.
#[test]
fn lines_that_overrun_their_corners_are_not_left_out() {
    let frame = [path(&[(-1.0, 0.0), (11.0, 0.0)]), path(&[(10.0, -1.0), (10.0, 11.0)]), path(&[(11.0, 10.0), (-1.0, 10.0)]), path(&[(0.0, 11.0), (0.0, -1.0)])];
    let w = wrap(&frame, 0.5, WrapMode::Outside);
    assert_eq!((areas(&w), w.left_out), (vec![100.0], vec![]));
}

#[test]
fn a_large_set_is_wrapped_quickly() {
    let shots: Vec<_> = (0..200).flat_map(|x| (0..200).map(move |y| path(&[(f64::from(x) + f64::from((x * y) % 7) * 0.05, f64::from(y))]))).collect();
    let started = std::time::Instant::now();
    assert_eq!(wrap(&shots, 1.6, WrapMode::Outside).outlines.len(), 1);
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

/// Lines and circles at random, some on a grid so that they touch, overlap
/// and cross at corners.
#[test]
fn messy_objects_are_wrapped_without_fail() {
    let mut seed = 88_172_645_463_325_252_u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1_u64 << 53) as f64
    };
    for round in 0..60 {
        let mut place = || {
            let v = random() * 20.0;
            if round % 3 == 0 { (v / 2.0).round() * 2.0 } else { v }
        };
        let objects: Vec<WrapPath> = (0..10)
            .map(|k| match k % 3 {
                0 => circle(place(), place(), 1.0 + place() / 4.0),
                1 => square(place(), place(), 1.0 + place()),
                _ => path(&[(place(), place()), (place(), place()), (place(), place())]),
            })
            .collect();
        for gap in [0.0, 0.5, 40.0] {
            for mode in [WrapMode::Outside, WrapMode::Holes] {
                let w = wrap(&objects, gap, mode.clone());
                assert!(w.outlines.iter().all(|o| o.corners.len() >= 2 && o.area.is_finite()), "{round}");
                if gap == 40.0 && mode == WrapMode::Outside {
                    assert_eq!((w.outlines.len(), w.left_out.len()), (1, 0), "{round}");
                }
            }
        }
    }
}
