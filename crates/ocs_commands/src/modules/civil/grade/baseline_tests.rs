//! Without an alignment: the start string is the baseline. The answers
//! are worked out by hand, then made-up jobs are checked a second way.

use super::test_common::{Rng, E, N};
use super::string3d::Vertex;
use super::*;

/// A start line through (east, north, level, bulge).
fn line(name: &str, points: &[(f64, f64, f64, f64)]) -> String3d {
    let vertices = points.iter().map(|&(east, north, level, bulge)| Vertex { east, north, level, bulge }).collect();
    String3d::new(name, vertices).expect("the test line is made")
}

/// The job on `start` at a typed grade to a typed distance.
fn run(start: &String3d, closed: bool, side: Side, grade: f64, distance: f64, spacing: f64) -> Extended {
    let strings = vec![start.clone()];
    let baseline = StringLine::new(start);
    let job = Job {
        alignment: &baseline,
        start,
        strings: &strings,
        grade: Grade::Percent(grade),
        target: Target::Distance { distance },
        stations: StationSettings { from: 0.0, to: start.length(), spacing: Some(spacing), smallest_gap: 0.05, max_stations: 100_000, checking_step: None },
        direction: Direction::Normal,
        surface: None,
        side,
        left_name: Some("L".into()),
        right_name: Some("R".into()),
        grade_settings: GradeSettings { min_offset_gap: 0.01 },
    };
    extend_along_start(&job, closed, Corners::default()).expect("the work is done")
}

fn points(line: &ExtendedLine) -> Vec<GradePoint> {
    line.pieces.iter().flat_map(|p| p.points.iter().copied()).collect()
}

fn near(p: &GradePoint, east: f64, north: f64) -> bool {
    (p.east - east).hypot(p.north - north) < 1e-6
}

/// A straight start line running north, level 100: at -3 % for 2 m the
/// new line is 2 m east on the right (99.94) and 2 m west on the left.
#[test]
fn a_straight_start_line_is_its_own_baseline() {
    let start = line("kerb", &[(E, N, 100.0, 0.0), (E, N + 100.0, 100.0, 0.0)]);
    for (side, east) in [(Side::Right, E + 2.0), (Side::Left, E - 2.0)] {
        let done = run(&start, false, side, -3.0, 2.0, 10.0);
        let l = &done.lines[0];
        assert!(l.gaps.is_empty(), "{:?}", l.gaps);
        let pts = points(l);
        assert_eq!(pts.len(), 11);
        for (i, p) in pts.iter().enumerate() {
            assert!((p.chainage - 10.0 * i as f64).abs() < 1e-9, "{p:?}");
            assert!(near(p, east, N + 10.0 * i as f64), "{p:?}");
            assert!((p.new_level - 99.94).abs() < 1e-9, "{p:?}");
            assert!(p.start_offset.abs() < 1e-9, "the start line is offset 0: {p:?}");
        }
    }
}

/// The level of the start line counts at every chainage: it rises 1 m in
/// 100 m, and +2 % for 3 m adds 0.06.
#[test]
fn the_start_level_is_followed() {
    let start = line("edge", &[(E, N, 100.0, 0.0), (E, N + 100.0, 101.0, 0.0)]);
    let done = run(&start, false, Side::Right, 2.0, 3.0, 25.0);
    for p in points(&done.lines[0]) {
        let want = 100.0 + p.chainage / 100.0 + 0.06;
        assert!((p.new_level - want).abs() < 1e-9, "{p:?}");
    }
}

/// A quarter circle of radius 20 about (E, N), anticlockwise: its left is
/// the centre. 2 m to the right is radius 22, 2 m to the left radius 18.
#[test]
fn an_arc_start_line() {
    let bulge = (std::f64::consts::FRAC_PI_2 / 4.0).tan();
    let start = line("island", &[(E + 20.0, N, 50.0, bulge), (E, N + 20.0, 50.0, 0.0)]);
    let length = 20.0 * std::f64::consts::FRAC_PI_2;
    assert!((start.length() - length).abs() < 1e-9);
    for (side, radius) in [(Side::Right, 22.0), (Side::Left, 18.0)] {
        let done = run(&start, false, side, -2.5, 2.0, 1.0);
        let l = &done.lines[0];
        assert!(l.gaps.is_empty(), "{:?}", l.gaps);
        let pts = points(l);
        assert!((pts.last().unwrap().chainage - length).abs() < 1e-9);
        for p in &pts {
            assert!(((p.east - E).hypot(p.north - N) - radius).abs() < 1e-6, "{p:?}");
            assert!((p.new_level - 49.95).abs() < 1e-9, "{p:?}");
        }
    }
}

/// North 50 m, then east 50 m: a right turn. The right side is the
/// inside of the corner: the two new lines, x = E + 2 and y = N + 48,
/// cross at (E + 2, N + 48) and both are cut back to it. The left side is
/// the outside: x = E - 2 and y = N + 52 are joined where they meet, at
/// (E - 2, N + 52).
#[test]
fn an_l_with_an_inside_and_an_outside_corner() {
    let start = line("L", &[(E, N, 10.0, 0.0), (E, N + 50.0, 10.0, 0.0), (E + 50.0, N + 50.0, 10.0, 0.0)]);
    let done = run(&start, false, Side::Both, -3.0, 2.0, 10.0);
    let left = done.lines.iter().find(|l| l.side == Side::Left).unwrap();
    let right = done.lines.iter().find(|l| l.side == Side::Right).unwrap();
    for l in [left, right] {
        assert!(l.gaps.is_empty(), "{:?}", l.gaps);
        assert_eq!(l.pieces.len(), 1, "the corner is joined, not left open");
        for p in points(l) {
            assert!((p.new_level - 9.94).abs() < 1e-9, "{p:?}");
        }
    }
    // Inside: cut back to the crossing, nothing past it.
    let r = points(right);
    assert!(r.iter().any(|p| near(p, E + 2.0, N + 48.0)), "{r:?}");
    assert!(r.iter().all(|p| p.north <= N + 48.0 + 1e-9 && p.east >= E + 2.0 - 1e-9), "{r:?}");
    assert!(near(r.first().unwrap(), E + 2.0, N) && near(r.last().unwrap(), E + 50.0, N + 48.0));
    // Outside: the meeting of the two lines.
    let l = points(left);
    assert!(l.iter().any(|p| near(p, E - 2.0, N + 52.0)), "{l:?}");
    assert!(near(l.first().unwrap(), E - 2.0, N) && near(l.last().unwrap(), E + 50.0, N + 52.0));
    // The point at the corner keeps the corner as its start.
    let corner = l.iter().find(|p| near(p, E - 2.0, N + 52.0)).unwrap();
    assert!((corner.chainage - 50.0).abs() < 1e-9 && (corner.start_east - E).abs() < 1e-9 && (corner.start_north - (N + 50.0)).abs() < 1e-9);
}

/// A closed square island 20 by 20, anticlockwise: its left is inside.
/// 1 m to the right goes round it outside, the corners joined; 1 m to the
/// left goes round inside, the corners cut back. Both lines close.
#[test]
fn a_closed_kerb_island() {
    let start = line("island", &[(E, N, 5.0, 0.0), (E + 20.0, N, 5.0, 0.0), (E + 20.0, N + 20.0, 5.0, 0.0), (E, N + 20.0, 5.0, 0.0)]);
    for (side, lo, hi) in [(Side::Right, -1.0, 21.0), (Side::Left, 1.0, 19.0)] {
        let done = run(&start, true, side, 0.0, 1.0, 5.0);
        let l = &done.lines[0];
        assert!(l.gaps.is_empty(), "{:?}", l.gaps);
        assert_eq!(l.pieces.len(), 1);
        let pts = points(l);
        let (first, last) = (pts.first().unwrap(), pts.last().unwrap());
        assert!(near(first, last.east, last.north), "the line closes: {first:?} {last:?}");
        for (e, n) in [(lo, lo), (hi, lo), (hi, hi), (lo, hi)] {
            assert!(pts.iter().any(|p| near(p, E + e, N + n)), "corner {e},{n}: {pts:?}");
        }
        for p in &pts {
            let on = [(p.east - E - lo).abs(), (p.east - E - hi).abs(), (p.north - N - lo).abs(), (p.north - N - hi).abs()];
            assert!(on.iter().any(|d| *d < 1e-6), "{p:?}");
            assert!(p.east >= E + lo - 1e-6 && p.east <= E + hi + 1e-6 && p.north >= N + lo - 1e-6 && p.north <= N + hi + 1e-6, "{p:?}");
        }
    }
}

/// A round island of radius 10 (two half circles, anticlockwise): no
/// corner at all. 1 m to the right is a closed circle of radius 11.
#[test]
fn a_round_island_has_no_corner() {
    let start = line("round", &[(E + 10.0, N, 5.0, 1.0), (E - 10.0, N, 5.0, 1.0)]);
    let done = run(&start, true, Side::Right, 1.0, 1.0, 2.0);
    let l = &done.lines[0];
    assert_eq!(l.pieces.len(), 1);
    let pts = points(l);
    assert!(near(pts.first().unwrap(), pts.last().unwrap().east, pts.last().unwrap().north));
    for p in &pts {
        assert!(((p.east - E).hypot(p.north - N) - 11.0).abs() < 1e-6, "{p:?}");
        assert!((p.new_level - 5.01).abs() < 1e-9, "{p:?}");
    }
}

/// Turning the start line round swaps left and right.
#[test]
fn turned_round_swaps_the_sides() {
    let start = line("kerb", &[(E, N, 100.0, 0.0), (E + 30.0, N + 40.0, 100.0, 0.0)]);
    let turned = turned_round(&start).unwrap();
    let a = points(&run(&start, false, Side::Left, 0.0, 1.5, 10.0).lines[0]);
    let b = points(&run(&turned, false, Side::Right, 0.0, 1.5, 10.0).lines[0]);
    assert!(near(&a[0], b.last().unwrap().east, b.last().unwrap().north));
    assert!(near(a.last().unwrap(), b[0].east, b[0].north));
    // A turned arc keeps its arc.
    let bulge = 0.3;
    let arc = line("arc", &[(E, N, 1.0, bulge), (E + 10.0, N, 2.0, 0.0)]);
    let back = turned_round(&arc).unwrap();
    assert!((back.length() - arc.length()).abs() < 1e-9);
    let mid = arc.at(arc.length() / 2.0).unwrap();
    let mid_back = back.at(arc.length() / 2.0).unwrap();
    assert!((mid.east - mid_back.east).abs() < 1e-9 && (mid.north - mid_back.north).abs() < 1e-9);
}

/// The distance from a point to the start line, and whether it is on the
/// right of the nearest piece.
fn from_start(p: [f64; 2], corners: &[[f64; 2]]) -> f64 {
    corners
        .windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len2 = d[0] * d[0] + d[1] * d[1];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
            (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// The distance from a point to a polyline in plan.
fn from_line(p: [f64; 2], pts: &[GradePoint]) -> f64 {
    let c: Vec<[f64; 2]> = pts.iter().map(|q| [q.east, q.north]).collect();
    if c.len() == 1 {
        return (p[0] - c[0][0]).hypot(p[1] - c[0][1]);
    }
    from_start(p, &c)
}

fn segments_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// Made-up start lines of straights, turning both ways up to 100 degrees,
/// the pieces at least four times the distance long and no two pieces
/// that are not neighbours nearer than three times the distance: worked
/// out a second way, from the definition of the offset line itself.
/// Every point of the new line is the distance from the start line (or
/// further, at an outside corner, and then at the distance from both
/// neighbouring pieces), and every place at the distance square to the
/// start line that no other piece comes nearer to lies on the new line.
#[test]
fn made_up_lines_worked_out_a_second_way() {
    let mut rng = Rng::new(20261222);
    let mut tried = 0;
    let mut corners_seen = 0;
    while tried < 300 {
        let d = rng.between(0.3, 2.5);
        let n = 3 + (rng.between(0.0, 4.0) as usize);
        let mut heading = rng.between(-3.1, 3.1);
        let mut c = vec![[E + rng.between(-50.0, 50.0), N + rng.between(-50.0, 50.0)]];
        for i in 0..n {
            if i > 0 {
                heading += rng.between(-100.0, 100.0).to_radians();
            }
            let len = rng.between(4.0 * d + 1.0, 30.0);
            let last = *c.last().unwrap();
            c.push([last[0] + len * heading.cos(), last[1] + len * heading.sin()]);
        }
        // Pieces that are not neighbours stay apart.
        let apart = (0..n).all(|i| {
            (i + 2..n).all(|j| {
                let (a, b, p, q) = (c[i], c[i + 1], c[j], c[j + 1]);
                !segments_cross(a, b, p, q) && [p, q].iter().all(|x| from_start(*x, &[a, b]) > 3.0 * d) && [a, b].iter().all(|x| from_start(*x, &[p, q]) > 3.0 * d)
            })
        });
        if !apart {
            continue;
        }
        tried += 1;
        let level = rng.between(10.0, 200.0);
        let grade = rng.between(-6.0, 6.0);
        let pts: Vec<(f64, f64, f64, f64)> = c.iter().map(|p| (p[0], p[1], level, 0.0)).collect();
        let start = line("random", &pts);
        let side = if rng.next() > 0.0 { Side::Left } else { Side::Right };
        let done = run(&start, false, side, grade, d, rng.between(0.5, 7.0));
        let l = &done.lines[0];
        assert!(l.gaps.is_empty(), "job {tried}: {:?}", l.gaps);
        assert_eq!(l.pieces.len(), 1, "job {tried}");
        let got = points(l);
        corners_seen += n - 1;
        for p in &got {
            let dist = from_start([p.east, p.north], &c);
            assert!(dist >= d - 1e-6, "job {tried}: a point is inside: {dist} < {d}: {p:?}");
            if dist > d + 1e-6 {
                // An outside corner: at the distance from the lines of
                // the two pieces it joins.
                let k = c.iter().position(|q| (q[0] - p.start_east).hypot(q[1] - p.start_north) < 1e-9).expect("a joined point starts at a corner");
                for (a, b) in [(c[k - 1], c[k]), (c[k], c[k + 1])] {
                    let u = [(b[0] - a[0]) / (b[0] - a[0]).hypot(b[1] - a[1]), (b[1] - a[1]) / (b[0] - a[0]).hypot(b[1] - a[1])];
                    let across = ((p.east - a[0]) * -u[1] + (p.north - a[1]) * u[0]).abs();
                    assert!((across - d).abs() < 1e-6, "job {tried}: {p:?}");
                }
            }
            assert!((p.new_level - (level + grade / 100.0 * d)).abs() < 1e-9, "job {tried}: {p:?}");
        }
        // The other way round: the true offset at made-up places.
        for (i, w) in c.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let out = match side {
                Side::Left => [-u[1], u[0]],
                _ => [u[1], -u[0]],
            };
            for _ in 0..10 {
                let s = rng.between(0.0, len);
                let q = [a[0] + s * u[0] + d * out[0], a[1] + s * u[1] + d * out[1]];
                if from_start(q, &c) < d - 1e-6 {
                    continue; // swallowed by the corner: cut back
                }
                let off = from_line(q, &got);
                assert!(off < 1e-6, "job {tried} piece {i}: the place {q:?} is {off} m from the new line");
            }
        }
    }
    assert!(corners_seen > 300);
}

