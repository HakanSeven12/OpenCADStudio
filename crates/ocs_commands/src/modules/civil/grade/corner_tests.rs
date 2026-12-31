//! Without an alignment, at hard corners: pieces of the start line shorter
//! than the distance out, chamfers, steps, arcs tighter than the distance,
//! narrow islands and sharp noses. The answers are worked out by hand,
//! then made-up start lines are checked a second way, from what the new
//! line must be:
//!
//! - no point of it nearer to the whole start line than the distance;
//! - no two pieces of it crossing, and no piece crossing itself;
//! - every place square out from the start line, the distance out, that
//!   nothing of the start line comes nearer to, on it.

use super::string3d::Vertex;
use super::test_common::{Rng, E, N};
use super::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// A start line through (east, north, bulge), level 100, the made-up
/// coordinates moved to E, N.
fn line(points: &[(f64, f64, f64)]) -> String3d {
    let vertices = points.iter().map(|&(east, north, bulge)| Vertex { east: E + east, north: N + north, level: 100.0, bulge }).collect();
    String3d::new("start", vertices).expect("the test line is made")
}

/// The job on `start` at -3 % to a typed distance, a chainage every
/// `spacing`.
fn run(start: &String3d, closed: bool, side: Side, distance: f64, spacing: f64, longest: Option<f64>) -> ExtendedLine {
    let strings = vec![start.clone()];
    let baseline = StringLine::new(start);
    let job = Job {
        alignment: &baseline,
        start,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance },
        stations: StationSettings { from: 0.0, to: start.length(), spacing: Some(spacing), smallest_gap: 0.05, max_stations: 1_000_000, checking_step: None },
        direction: Direction::Normal,
        surface: None,
        side,
        left_name: Some("L".into()),
        right_name: Some("R".into()),
        grade_settings: GradeSettings { min_offset_gap: 0.01 },
    };
    let mut done = extend_along_start(&job, closed, Corners { longest }).expect("the work is done");
    done.lines.remove(0)
}

/// A piece of the start line: straight, or an arc (bulge).
#[derive(Clone, Copy, Debug)]
struct Edge {
    a: [f64; 2],
    b: [f64; 2],
    bulge: f64,
}

fn edges(start: &String3d, closed: bool) -> Vec<Edge> {
    let v = &start.vertices;
    let mut out: Vec<Edge> = v.windows(2).map(|w| Edge { a: [w[0].east, w[0].north], b: [w[1].east, w[1].north], bulge: w[0].bulge }).collect();
    if closed {
        let (l, f) = (v[v.len() - 1], v[0]);
        if (l.east - f.east).hypot(l.north - f.north) > 1e-9 {
            out.push(Edge { a: [l.east, l.north], b: [f.east, f.north], bulge: 0.0 });
        }
    }
    out
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0) };
    dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

/// The centre, radius, start angle and signed sweep of an arc edge.
fn arc_of(e: &Edge) -> ([f64; 2], f64, f64, f64) {
    let theta = 4.0 * e.bulge.atan();
    let c = dist(e.a, e.b);
    let u = [(e.b[0] - e.a[0]) / c, (e.b[1] - e.a[1]) / c];
    let left = [-u[1], u[0]];
    let h = c / 2.0 / (theta / 2.0).tan();
    let m = [(e.a[0] + e.b[0]) / 2.0, (e.a[1] + e.b[1]) / 2.0];
    let centre = [m[0] + left[0] * h, m[1] + left[1] * h];
    let r = c / (2.0 * (theta / 2.0).sin().abs());
    let start = (e.a[1] - centre[1]).atan2(e.a[0] - centre[0]);
    (centre, r, start, theta)
}

/// The distance from a point to one edge: exact on an arc.
fn to_edge(p: [f64; 2], e: &Edge) -> f64 {
    if e.bulge == 0.0 {
        return to_segment(p, e.a, e.b);
    }
    let (centre, r, start, sweep) = arc_of(e);
    let phi = (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let along = if sweep > 0.0 { (phi - start).rem_euclid(TAU) } else { (start - phi).rem_euclid(TAU) };
    if along <= sweep.abs() {
        (dist(p, centre) - r).abs()
    } else {
        dist(p, e.a).min(dist(p, e.b))
    }
}

fn to_start(p: [f64; 2], edges: &[Edge]) -> f64 {
    edges.iter().map(|e| to_edge(p, e)).fold(f64::INFINITY, f64::min)
}

fn xy(p: &GradePoint) -> [f64; 2] {
    [p.east, p.north]
}

fn to_new_line(p: [f64; 2], l: &ExtendedLine) -> f64 {
    let mut best = f64::INFINITY;
    for piece in &l.pieces {
        for w in piece.points.windows(2) {
            best = best.min(to_segment(p, xy(&w[0]), xy(&w[1])));
        }
    }
    best
}

fn cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// The straight pieces of the new line, with the piece and place of each.
fn segments(l: &ExtendedLine) -> Vec<(usize, usize, [f64; 2], [f64; 2])> {
    let mut out = Vec::new();
    for (k, piece) in l.pieces.iter().enumerate() {
        for (i, w) in piece.points.windows(2).enumerate() {
            out.push((k, i, xy(&w[0]), xy(&w[1])));
        }
    }
    out
}

/// The three checks. `bow` is how far a straight piece of the new line
/// may come inside the true offset of an arc between two chainages: its
/// sagitta (nothing without arcs). `early` is how far before a place
/// square out the new line may stop: where the chord of an offset arc
/// meets another line at a glancing angle, it is cut that much sooner
/// than the arc would be (nothing without arcs).
#[allow(clippy::too_many_arguments)]
fn check(job: &str, start: &String3d, closed: bool, side: Side, d: f64, l: &ExtendedLine, bow: impl Fn(f64) -> f64, early: f64, coverage: usize) {
    let edges = edges(start, closed);
    // 1. Nothing nearer than the distance. A point where the line is cut
    // or joined lies on a straight piece between two chainages, and may be
    // as near as that piece.
    for piece in &l.pieces {
        for (i, p) in piece.points.iter().enumerate() {
            let next = |j: usize| piece.points.get(j).map_or(0.0, |q| dist(xy(p), xy(q)));
            let longest = next(i + 1).max(if i > 0 { next(i - 1) } else { 0.0 });
            let at = to_start(xy(p), &edges);
            assert!(at >= d - 1e-4 - bow(longest), "{job}: a point is {at:.6} from the start line, the distance is {d}: {p:?}");
        }
        for w in piece.points.windows(2) {
            let (a, b) = (xy(&w[0]), xy(&w[1]));
            let allowed = 1e-4 + bow(dist(a, b));
            for k in 1..10 {
                let t = k as f64 / 10.0;
                let q = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                let at = to_start(q, &edges);
                assert!(at >= d - allowed, "{job}: between two points the line is {at:.6} from the start line, the distance is {d}: {:?} {:?} t {t}", [a[0] - E, a[1] - N], [b[0] - E, b[1] - N]);
            }
        }
    }
    // 2. Nothing crosses.
    let segs = segments(l);
    for (x, s) in segs.iter().enumerate() {
        for t in &segs[x + 1..] {
            let ring = |k: usize| {
                let p = &l.pieces[k].points;
                dist(xy(&p[0]), xy(&p[p.len() - 1])) < 1e-6
            };
            let neighbours = s.0 == t.0 && (t.1 == s.1 + 1 || (ring(s.0) && s.1 == 0 && t.1 == l.pieces[s.0].points.len() - 2));
            if !neighbours {
                assert!(!cross(s.2, s.3, t.2, t.3), "{job}: the new line crosses itself: {s:?} {t:?}");
            }
        }
    }
    // 3. Every place square out that nothing comes nearer to is on it,
    // but for a place in the corner of an outside corner: the new line is
    // carried on to a point there.
    let corners = outside_corners(start, closed, side, d);
    let longest_piece = segs.iter().map(|s| dist(s.2, s.3)).fold(0.0, f64::max);
    for k in 0..coverage {
        let s = (k as f64 + 0.5) / coverage as f64 * start.length();
        let Some(p) = start.at(s) else { continue };
        if start.vertices.iter().any(|v| (v.east - p.east).hypot(v.north - p.north) < 1e-3 * d) {
            continue;
        }
        let dl = p.direction[0].hypot(p.direction[1]);
        let u = [p.direction[0] / dl, p.direction[1] / dl];
        let out = match side {
            Side::Left => [-u[1], u[0]],
            _ => [u[1], -u[0]],
        };
        let q = [p.east + d * out[0], p.north + d * out[1]];
        if to_start(q, &edges) < d - 1e-9 || corners.iter().any(|c| in_corner(q, &c.0)) {
            continue;
        }
        let off = to_new_line(q, l);
        let to_an_end = l.pieces.iter().flat_map(|p| [xy(&p.points[0]), xy(&p.points[p.points.len() - 1])]).map(|e| dist(e, q)).fold(f64::INFINITY, f64::min);
        assert!(off <= 1e-4 + bow(longest_piece) || to_an_end <= early, "{job}: the place {:?} square out at {s:.4} is {off:.6} from the new line", [q[0] - E, q[1] - N]);
    }
}

/// The way a piece of the start line runs at its start and at its end.
fn ways(e: &Edge) -> ([f64; 2], [f64; 2]) {
    let chord = (e.b[1] - e.a[1]).atan2(e.b[0] - e.a[0]);
    let half = 2.0 * e.bulge.atan();
    let (s, t) = (chord - half, chord + half);
    ([s.cos(), s.sin()], [t.cos(), t.sin()])
}

/// The corner of each outside corner on `side`: the corner of the start
/// line, its two square-out points and where the two new lines meet; and
/// whether both pieces of the start line there are straight.
fn outside_corners(start: &String3d, closed: bool, side: Side, d: f64) -> Vec<([[f64; 2]; 4], bool)> {
    let e = edges(start, closed);
    let n = e.len();
    let mut out = Vec::new();
    let pairs: Vec<(usize, usize)> = (1..n).map(|i| (i - 1, i)).chain(closed.then_some((n - 1, 0))).collect();
    for (i, j) in pairs {
        let (u, v) = (ways(&e[i]).1, ways(&e[j]).0);
        let turn = u[0] * v[1] - u[1] * v[0];
        let outside = match side {
            Side::Left => turn < -1e-12,
            _ => turn > 1e-12,
        };
        if !outside {
            continue;
        }
        let normal = |w: [f64; 2]| match side {
            Side::Left => [-w[1], w[0]],
            _ => [w[1], -w[0]],
        };
        let c = e[j].a;
        let (nu, nv) = (normal(u), normal(v));
        let pa = [c[0] + d * nu[0], c[1] + d * nu[1]];
        let pb = [c[0] + d * nv[0], c[1] + d * nv[1]];
        // pa + s u = pb - t v
        let den = u[0] * v[1] - u[1] * v[0];
        let q = [pb[0] - pa[0], pb[1] - pa[1]];
        let s = (q[0] * v[1] - q[1] * v[0]) / den;
        let m = [pa[0] + s * u[0], pa[1] + s * u[1]];
        out.push(([c, pa, m, pb], e[i].bulge == 0.0 && e[j].bulge == 0.0));
    }
    out
}

/// Whether a point is inside a corner (a four-sided shape, either way
/// round), not on its edge.
fn in_corner(p: [f64; 2], c: &[[f64; 2]; 4]) -> bool {
    let sides: Vec<f64> = (0..4)
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            let l = dist(a, b).max(1e-12);
            ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / l
        })
        .collect();
    sides.iter().all(|s| *s > 1e-7) || sides.iter().all(|s| *s < -1e-7)
}

fn has(l: &ExtendedLine, east: f64, north: f64) -> bool {
    l.pieces.iter().flat_map(|p| p.points.iter()).any(|p| (p.east - E - east).hypot(p.north - N - north) < 1e-6)
}

fn said(l: &ExtendedLine, words: &str) -> bool {
    l.notes.iter().any(|n| n.contains(words))
}

/// North 20 m, a kerb return of radius 3 turning right (its centre on the
/// right), east 20 m. 4 m to the right is more than the radius: nothing of
/// the return is left, and the two straights are cut back to where their
/// new lines cross, (4, -1). The return is said to be swallowed.
#[test]
fn a_return_tighter_than_the_distance_in_chords_and_as_an_arc() {
    let mut chords = vec![(0.0, -20.0, 0.0)];
    for i in 0..=12 {
        let a = PI - FRAC_PI_2 * i as f64 / 12.0;
        chords.push((3.0 + 3.0 * a.cos(), 3.0 * a.sin(), 0.0));
    }
    chords.push((23.0, 3.0, 0.0));
    let arc = [(0.0, -20.0, 0.0), (0.0, 0.0, -(PI / 8.0).tan()), (3.0, 3.0, 0.0), (23.0, 3.0, 0.0)];
    for (what, start) in [("chords", line(&chords)), ("arc", line(&arc))] {
        let l = run(&start, false, Side::Right, 4.0, 1.0, None);
        assert_eq!(l.pieces.len(), 1, "{what}: {:?}", l.gaps);
        assert!(l.gaps.is_empty(), "{what}: {:?}", l.gaps);
        assert!(has(&l, 4.0, -1.0), "{what}: the straights meet at (4, -1)");
        assert!(has(&l, 4.0, -20.0) && has(&l, 23.0, -1.0), "{what}");
        let p = &l.pieces[0].points;
        assert!(p.iter().all(|q| (q.new_level - 99.88).abs() < 1e-9), "{what}: -3 % for 4 m");
        assert!(said(&l, "chainage 19.000 - 25.7") && said(&l, "is swallowed"), "{what}: {:?}", l.notes);
        check(what, &start, false, Side::Right, 4.0, &l, |_| 0.0, 0.0, 400);
    }
}

/// North, a short chamfer of 0.7 m to the north-east, east: at 3 m to the
/// right the chamfer is swallowed and the two long pieces meet at
/// (3, -2.5).
#[test]
fn a_chamfer_shorter_than_the_distance() {
    let start = line(&[(0.0, -10.0, 0.0), (0.0, 0.0, 0.0), (0.5, 0.5, 0.0), (10.0, 0.5, 0.0)]);
    let l = run(&start, false, Side::Right, 3.0, 1.0, None);
    assert_eq!(l.pieces.len(), 1, "{:?}", l.gaps);
    assert!(l.gaps.is_empty());
    assert!(has(&l, 3.0, -2.5) && has(&l, 3.0, -10.0) && has(&l, 10.0, -2.5));
    assert!(said(&l, "swallowed"), "{:?}", l.notes);
    check("chamfer", &start, false, Side::Right, 3.0, &l, |_| 0.0, 0.0, 400);
}

/// North, a step of 0.2 m east, north. To the right the step turns in
/// then out: the first line is cut where it meets the step's, and the
/// step's is carried on to meet the last line's.
#[test]
fn a_small_step() {
    let start = line(&[(0.0, -10.0, 0.0), (0.0, 0.0, 0.0), (0.2, 0.0, 0.0), (0.2, 10.0, 0.0)]);
    for d in [0.3, 1.0] {
        let l = run(&start, false, Side::Right, d, 0.5, None);
        assert_eq!(l.pieces.len(), 1, "{d}: {:?}", l.gaps);
        assert!(has(&l, d, -d), "{d}: the first line meets the step's");
        assert!(has(&l, 0.2 + d, -d), "{d}: the step's meets the last");
        assert!(has(&l, 0.2 + d, 10.0), "{d}");
        check("step", &start, false, Side::Right, d, &l, |_| 0.0, 0.0, 400);
    }
}

/// An island 10 by 2: 1.5 m inside there is nothing at 1.5 m from all its
/// sides. Nothing is drawn, and one gap says why.
#[test]
fn a_narrow_island_inside_draws_nothing() {
    let start = line(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (10.0, 2.0, 0.0), (0.0, 2.0, 0.0)]);
    let l = run(&start, true, Side::Left, 1.5, 0.5, None);
    assert!(l.pieces.is_empty(), "{:?}", l.pieces.len());
    assert_eq!(l.gaps.len(), 1, "{:?}", l.gaps);
    assert!((l.gaps[0].from - 0.0).abs() < 1e-9 && (l.gaps[0].to - 24.0).abs() < 1e-9, "{:?}", l.gaps);
    assert!(l.gaps[0].reason.contains("distance out from the whole start line"), "{}", l.gaps[0].reason);
    // Outside it is all there, one ring.
    let l = run(&start, true, Side::Right, 1.5, 0.5, None);
    assert_eq!(l.pieces.len(), 1);
    assert!(l.gaps.is_empty(), "{:?}", l.gaps);
    check("island outside", &start, true, Side::Right, 1.5, &l, |_| 0.0, 0.0, 400);
    // 0.9 m inside: a ring 8.2 by 0.2.
    let l = run(&start, true, Side::Left, 0.9, 0.5, None);
    assert_eq!(l.pieces.len(), 1);
    assert!(has(&l, 0.9, 0.9) && has(&l, 9.1, 0.9) && has(&l, 9.1, 1.1) && has(&l, 0.9, 1.1));
    check("island inside", &start, true, Side::Left, 0.9, &l, |_| 0.0, 0.0, 400);
}

/// East 20 m, then sharply back to (0, 2): the right is the outside of a
/// nose of under 6 degrees. Carried on, the corner reaches about 12 m out:
/// that is said. With the longest corner at 2 times the distance it is
/// cut off square, 1.2 m straight out from the corner.
#[test]
fn a_sharp_nose() {
    let start = line(&[(0.0, 0.0, 0.0), (20.0, 0.0, 0.0), (0.0, 2.0, 0.0)]);
    let d = 0.6;
    let l = run(&start, false, Side::Right, d, 1.0, None);
    assert_eq!(l.pieces.len(), 1);
    let far = l.pieces[0].points.iter().map(|p| dist(xy(p), [E + 20.0, N])).fold(0.0, f64::max);
    assert!(far > 10.0, "{far}");
    assert!(said(&l, "the corner reaches 12.0") || said(&l, "the corner reaches 1"), "{:?}", l.notes);
    assert!(said(&l, "a longest corner cuts it off"), "{:?}", l.notes);
    let l = run(&start, false, Side::Right, d, 1.0, Some(2.0));
    assert_eq!(l.pieces.len(), 1);
    // Straight out from the corner: the way that halves it.
    let half = (0.1f64.atan2(-1.0) - PI) / 2.0;
    let u = [half.cos(), half.sin()];
    let far = l.pieces[0].points.iter().map(|p| (p.east - E - 20.0) * u[0] + (p.north - N) * u[1]).fold(f64::MIN, f64::max);
    assert!((far - 1.2).abs() < 1e-6, "{far} {u:?}");
    assert!(said(&l, "cut off square 1.200 out from the corner"), "{:?}", l.notes);
    check("nose", &start, false, Side::Right, d, &l, |_| 0.0, 0.0, 400);
    // The inside is still right.
    let l = run(&start, false, Side::Left, d, 1.0, None);
    check("nose inside", &start, false, Side::Left, d, &l, |_| 0.0, 0.0, 400);
    // A longest corner under 1 is refused.
    let strings = vec![start.clone()];
    let baseline = StringLine::new(&start);
    let job = Job {
        alignment: &baseline,
        start: &start,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: d },
        stations: StationSettings { from: 0.0, to: start.length(), spacing: Some(1.0), smallest_gap: 0.05, max_stations: 1000, checking_step: None },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: None,
        right_name: None,
        grade_settings: GradeSettings { min_offset_gap: 0.01 },
    };
    assert!(extend_along_start(&job, false, Corners { longest: Some(0.5) }).is_err());
}

/// Where two runs on different levels are joined at a crossing, the
/// difference is said when it is more than a millimetre.
#[test]
fn a_join_on_two_levels_is_said() {
    let mut start = line(&[(0.0, -10.0, 0.0), (0.0, 0.0, 0.0), (0.5, 0.5, 0.0), (10.0, 0.5, 0.0)]);
    for (i, v) in start.vertices.iter_mut().enumerate() {
        v.level = 100.0 + 0.1 * i as f64;
    }
    let l = run(&start, false, Side::Right, 3.0, 1.0, None);
    assert_eq!(l.pieces.len(), 1);
    assert!(said(&l, "apart in level; the mean is used"), "{:?}", l.notes);
}

/// A falling kerb return of radius 10 in 12 short chords, 0.6 m inside
/// it: the new lines of every two chords meet a few mm apart in level.
/// That is said once for the whole return, not once a chord.
#[test]
fn joins_on_two_levels_one_after_another_are_said_once() {
    let mut points = vec![(0.0, -20.0, 0.0)];
    for i in 0..=12 {
        let a = PI - FRAC_PI_2 * i as f64 / 12.0;
        points.push((10.0 + 10.0 * a.cos(), 10.0 * a.sin(), 0.0));
    }
    points.push((30.0, 10.0, 0.0));
    let mut start = line(&points);
    for (i, v) in start.vertices.iter_mut().enumerate() {
        v.level = 100.0 - 0.1 * i as f64;
    }
    let l = run(&start, false, Side::Right, 0.6, 1.0, None);
    assert_eq!(l.pieces.len(), 1);
    let level: Vec<&String> = l.notes.iter().filter(|n| n.contains("apart in level")).collect();
    assert_eq!(level.len(), 1, "{:?}", l.notes);
    assert!(level[0].contains("13 joins where the two lines meet up to"), "{:?}", level);
}

/// The points of a made-up line and the radius of its tightest arc.
type MadeUp = (Vec<(f64, f64, f64)>, f64);

/// A made-up start line, open: a walk of pieces long and short, corners
/// both ways up to 150 degrees, arcs tighter than the distance, chamfers
/// and steps. None if it crosses itself.
fn made_up_open(rng: &mut Rng, d: f64) -> Option<MadeUp> {
    let mut heading = rng.between(-PI, PI);
    let mut p = [0.0, 0.0];
    let mut pts: Vec<(f64, f64, f64)> = vec![(0.0, 0.0, 0.0)];
    let mut tightest = f64::INFINITY;
    let n = 3 + (rng.between(0.0, 7.0) as usize);
    for _ in 0..n {
        let kind = rng.between(0.0, 5.0) as usize;
        match kind {
            0 => {
                // An arc, tight or not, from the way the line runs.
                let r = rng.between(0.3 * d, 3.0 * d);
                let sweep = rng.between(20.0, 170.0).to_radians() * if rng.next() > 0.0 { 1.0 } else { -1.0 };
                let chord = 2.0 * r * (sweep.abs() / 2.0).sin();
                let way = heading + sweep / 2.0;
                pts.last_mut().unwrap().2 = (sweep / 4.0).tan();
                p = [p[0] + chord * way.cos(), p[1] + chord * way.sin()];
                pts.push((p[0], p[1], 0.0));
                heading += sweep;
                tightest = tightest.min(r);
                if rng.next() > 0.0 {
                    heading += rng.between(-150.0, 150.0).to_radians();
                }
                continue;
            }
            1 => {
                // A chamfer: half a turn, a short piece, half a turn.
                let turn = rng.between(-150.0, 150.0).to_radians();
                heading += turn / 2.0;
                let len = rng.between(0.05 * d, 0.9 * d);
                p = [p[0] + len * heading.cos(), p[1] + len * heading.sin()];
                pts.push((p[0], p[1], 0.0));
                heading += turn / 2.0;
            }
            2 => {
                // A step: square across a little, square back.
                let way = if rng.next() > 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 };
                let len = rng.between(0.05 * d, 1.5 * d);
                let h = heading + way;
                p = [p[0] + len * h.cos(), p[1] + len * h.sin()];
                pts.push((p[0], p[1], 0.0));
            }
            _ => {
                heading += rng.between(-150.0, 150.0).to_radians();
            }
        }
        let len = if rng.next() > 0.3 { rng.between(2.0 * d, 10.0 * d) } else { rng.between(0.05 * d, d) };
        p = [p[0] + len * heading.cos(), p[1] + len * heading.sin()];
        pts.push((p[0], p[1], 0.0));
    }
    simple(&pts, false).then_some((pts, tightest))
}

/// A made-up island: corners round a centre, some cut off with a chamfer,
/// some sides bowed.
fn made_up_closed(rng: &mut Rng, d: f64) -> Option<MadeUp> {
    let k = 3 + (rng.between(0.0, 7.0) as usize);
    let mut angles: Vec<f64> = (0..k).map(|_| rng.between(0.0, TAU)).collect();
    angles.sort_by(f64::total_cmp);
    let corners: Vec<[f64; 2]> = angles
        .iter()
        .map(|a| {
            let r = rng.between(1.0 * d, 10.0 * d);
            [r * a.cos(), r * a.sin()]
        })
        .collect();
    let mut pts: Vec<(f64, f64, f64)> = Vec::new();
    let mut tightest = f64::INFINITY;
    for i in 0..k {
        let (prev, here, next) = (corners[(i + k - 1) % k], corners[i], corners[(i + 1) % k]);
        if rng.next() > 0.4 {
            let cut = rng.between(0.05 * d, 0.8 * d);
            let back = |to: [f64; 2]| {
                let l = dist(here, to);
                let t = (cut / l).min(0.4);
                (here[0] + t * (to[0] - here[0]), here[1] + t * (to[1] - here[1]), 0.0)
            };
            pts.push(back(prev));
            pts.push(back(next));
        } else {
            pts.push((here[0], here[1], 0.0));
        }
    }
    let n = pts.len();
    for i in 0..n {
        if rng.next() > 0.6 {
            let b = rng.between(-0.6, 0.6);
            let (a, c) = (pts[i], pts[(i + 1) % n]);
            let chord = (c.0 - a.0).hypot(c.1 - a.1);
            let theta = 4.0 * b.atan();
            tightest = tightest.min(chord / (2.0 * (theta / 2.0).sin().abs()));
            pts[i].2 = b;
        }
    }
    // The closing piece is drawn as the last vertex back to the first.
    let first = pts[0];
    pts.push((first.0, first.1, 0.0));
    simple(&pts, true).then_some((pts, tightest))
}

/// Whether a start line does not cross or touch itself (arcs as fine
/// chords).
fn simple(pts: &[(f64, f64, f64)], closed: bool) -> bool {
    let start = line(pts);
    let len = start.length();
    if len <= 0.0 || len.is_nan() {
        return false;
    }
    let n = 2000;
    let c: Vec<[f64; 2]> = (0..=n).filter_map(|k| start.at(len * k as f64 / n as f64)).map(|p| [p.east, p.north]).collect();
    // Sorted by east, so that only pieces that overlap east to west are
    // tried against each other.
    let m = c.len() - 1;
    let lo = |i: usize| c[i][0].min(c[i + 1][0]);
    let hi = |i: usize| c[i][0].max(c[i + 1][0]);
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| lo(a).total_cmp(&lo(b)));
    for (x, &a) in order.iter().enumerate() {
        for &b in &order[x + 1..] {
            if lo(b) > hi(a) {
                break;
            }
            let (i, j) = (a.min(b), a.max(b));
            if j < i + 2 || (closed && i == 0 && j == m - 1) {
                continue;
            }
            if cross(c[i], c[i + 1], c[j], c[j + 1]) {
                return false;
            }
        }
    }
    true
}

/// 300 made-up start lines, open and closed, both sides, some with a
/// longest corner: the three checks, and the longest corner kept to.
#[test]
fn hard_made_up_lines_worked_out_a_second_way() {
    let mut rng = Rng::new(20261222);
    let (mut tried, mut open, mut closed_seen, mut swallowed, mut arcs) = (0, 0, 0, 0, 0);
    while tried < 300 {
        let d = rng.between(0.3, 2.5);
        let closed = rng.next() > 0.3;
        let Some((pts, tightest)) = (if closed { made_up_closed(&mut rng, d) } else { made_up_open(&mut rng, d) }) else { continue };
        tried += 1;
        let start = line(&pts);
        let side = if rng.next() > 0.0 { Side::Left } else { Side::Right };
        let longest = (rng.next() > 0.0).then(|| rng.between(1.0, 3.0));
        // A chainage every tenth of the distance, but no nearer than the
        // smallest gap (5 cm).
        let spacing = (d / 10.0).max(0.06);
        let l = run(&start, closed, side, d, spacing, longest);
        if closed {
            closed_seen += 1;
        } else {
            open += 1;
        }
        if tightest.is_finite() {
            arcs += 1;
        }
        if l.notes.iter().any(|n| n.contains("swallowed")) {
            swallowed += 1;
        }
        let job = format!("job {tried} ({} d={d} {side:?} longest={longest:?}) {pts:?}", if closed { "closed" } else { "open" });
        // A straight piece of the new line between two chainages of an
        // arc is a chord of its true offset, radius at least the arc's
        // plus the distance (inside, the arc is swallowed sooner).
        // Two chainages are at most a spacing and the smallest gap apart (a
        // vertex of the start line adds one, and one too near it goes),
        // and a part of such a piece may be all that is left of it.
        let bow = |len: f64| {
            if tightest.is_finite() {
                let chord = len.max((spacing + 0.05) * (tightest + d) / tightest);
                chord * chord / (8.0 * (tightest + d))
            } else {
                0.0
            }
        };
        let early = if tightest.is_finite() { (spacing + 0.05) * (tightest + d) / tightest } else { 0.0 };
        check(&job, &start, closed, side, d, &l, bow, early, 300);
        // With a longest corner, no corner reaches further straight out
        // from its corner: the points made at a corner are on its corner
        // of the start line. (Next to an arc the new line is carried on
        // along its last chord, a little off the way straight out.)
        if let Some(most) = longest {
            for (c, straight) in outside_corners(&start, closed, side, d) {
                if !straight {
                    continue;
                }
                let reach = dist(c[2], c[0]);
                let u = [(c[2][0] - c[0][0]) / reach, (c[2][1] - c[0][1]) / reach];
                for p in l.pieces.iter().flat_map(|p| p.points.iter()) {
                    if dist([p.start_east, p.start_north], c[0]) < 1e-9 && dist(xy(p), c[0]) > d + 1e-6 {
                        let out = (p.east - c[0][0]) * u[0] + (p.north - c[0][1]) * u[1];
                        assert!(out <= most * d + 1e-6, "{job}: a corner reaches {out:.4} out, the longest is {:.4}", most * d);
                    }
                }
            }
        }
    }
    assert!(open > 50 && closed_seen > 50 && arcs > 50 && swallowed > 20, "open {open} closed {closed_seen} arcs {arcs} swallowed {swallowed}");
}







/// To a string, not a distance: the distance out is each point's own, and
/// nothing is left nearer to the whole start line than that. North, a
/// chamfer of 0.7 m, east; the string 2 m inside on the right, then a
/// slanting one.
#[test]
fn to_a_string_nothing_is_left_nearer_than_its_own_distance() {
    let start = line(&[(0.0, -20.0, 0.0), (0.0, 0.0, 0.0), (0.5, 0.5, 0.0), (20.0, 0.5, 0.0)]);
    let targets = [
        line(&[(2.0, -20.0, 0.0), (2.0, -1.5, 0.0), (20.0, -1.5, 0.0)]),
        line(&[(3.0, -20.0, 0.0), (4.0, -4.0, 0.0), (20.0, -2.5, 0.0)]),
    ];
    for (k, target) in targets.iter().enumerate() {
        let mut target = target.clone();
        target.name = "TARGET".into();
        let strings = vec![start.clone(), target];
        let baseline = StringLine::new(&start);
        let job = Job {
            alignment: &baseline,
            start: &start,
            strings: &strings,
            grade: Grade::Percent(-3.0),
            target: Target::ToString { name: "TARGET".into() },
            stations: StationSettings { from: 0.0, to: start.length(), spacing: Some(0.5), smallest_gap: 0.05, max_stations: 100_000, checking_step: None },
            direction: Direction::Normal,
            surface: None,
            side: Side::Right,
            left_name: None,
            right_name: Some("R".into()),
            grade_settings: GradeSettings { min_offset_gap: 0.01 },
        };
        let done = extend_along_start(&job, false, Corners::default()).expect("the work is done");
        let l = &done.lines[0];
        assert!(!l.pieces.is_empty(), "{k}: {:?} {:?} {}", l.gaps, l.notes, done.lines.len());
        let edges = edges(&start, false);
        for p in l.pieces.iter().flat_map(|p| p.points.iter()) {
            let own = dist(xy(p), [p.start_east, p.start_north]);
            let at = to_start(xy(p), &edges);
            assert!(at >= own - 1e-4, "{k}: a point {own:.4} out is {at:.4} from the start line: {p:?}");
        }
        assert!(l.notes.iter().any(|n| n.contains("swallowed")), "{k}: {:?}", l.notes);
        let segs = segments(l);
        for (x, s) in segs.iter().enumerate() {
            for t in &segs[x + 1..] {
                if !(s.0 == t.0 && t.1 == s.1 + 1) {
                    assert!(!cross(s.2, s.3, t.2, t.3), "{k}: crosses");
                }
            }
        }
    }
}
