//! A cloud measured against closed bodies: which side of them a point is on,
//! and that a face buried where two of them meet is never measured to.

use std::sync::atomic::{AtomicBool, AtomicU16};

use ocs_cloud_align::bodies::{exposed, Exposed};
use ocs_cloud_align::compare::{compare, CompareOptions, Compared, NormalOptions, Way, Why};
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::watch::Watch;

type Triangles = Vec<[Vec3; 3]>;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The usual size of survey coordinates.
const FAR: Vec3 = Vec3 { x: 500_000.0, y: 6_900_000.0, z: 100.0 };

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }

    fn at(&mut self, low: Vec3, high: Vec3) -> Vec3 {
        v(self.between(low.x, high.x), self.between(low.y, high.y), self.between(low.z, high.z))
    }
}

/// A box, its corners anticlockwise from outside.
fn block(low: Vec3, high: Vec3) -> Triangles {
    let c = |i: usize| v([low.x, high.x][i & 1], [low.y, high.y][i >> 1 & 1], [low.z, high.z][i >> 2]);
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    quads.iter().flat_map(|q| [[c(q[0]), c(q[1]), c(q[2])], [c(q[0]), c(q[2]), c(q[3])]]).collect()
}

fn moved(triangles: Triangles, to: impl Fn(Vec3) -> Vec3) -> Triangles {
    triangles.into_iter().map(|t| t.map(&to)).collect()
}

fn inside_out(triangles: Triangles) -> Triangles {
    triangles.into_iter().map(|[a, b, c]| [a, c, b]).collect()
}

fn made(objects: &[Triangles]) -> Exposed {
    let objects: Vec<Vec<Triangles>> = objects.iter().map(|o| vec![o.clone()]).collect();
    exposed(&objects, &Watch::never()).expect("nobody stops it")
}

fn square(most: f64) -> CompareOptions {
    CompareOptions { way: Way::Square, most, facing: None, normals: None }
}

const NORMALS: NormalOptions = NormalOptions { spacing: 0.02, radius: 0.1, mean_radius: 0.05, least_places: 8, most_thickness: 0.2, least_breadth: 0.02 };

fn run(points: &[Vec3], bodies: &Exposed, options: &CompareOptions, scanner: Option<Vec3>) -> Compared {
    compare(points.len(), |i| Some(points[i]), &bodies.faces, options, scanner, &Watch::never()).expect("nobody stops it")
}

fn answers(points: &[Vec3], bodies: &Exposed, options: &CompareOptions, scanner: Option<Vec3>) -> Vec<Result<f64, Why>> {
    run(points, bodies, options, scanner).values.into_iter().map(|v| v.get()).collect()
}

fn one(p: Vec3, bodies: &Exposed) -> f64 {
    answers(&[p], bodies, &square(100.0), None)[0].expect("measured")
}

fn near(found: f64, wanted: f64) {
    assert!((found - wanted).abs() < 2e-6, "{found} is not {wanted}");
}

/// The points of an upright face at `y`, `x` and `z` from `low` to `high`.
fn upright(at: Vec3, y: f64, low: [f64; 2], high: [f64; 2]) -> Vec<Vec3> {
    let mut out = Vec::new();
    let steps = |k: usize| ((high[k] - low[k]) / 0.02).round() as i32;
    for i in 0..=steps(0) {
        for j in 0..=steps(1) {
            out.push(at + v(low[0] + f64::from(i) * 0.02, y, low[1] + f64::from(j) * 0.02));
        }
    }
    out
}

#[test]
fn outside_a_wall_is_plus_and_inside_is_minus() {
    let wall = made(&[moved(block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0)), |p| p + FAR)]);
    assert!(wall.found[0].closed);
    // in front, behind and past the end: outside is plus on every side
    near(one(FAR + v(2.0, -0.005, 1.5), &wall), 0.005);
    near(one(FAR + v(2.0, 0.205, 1.5), &wall), 0.005);
    near(one(FAR + v(2.0, 0.005, 1.5), &wall), -0.005);
    near(one(FAR + v(2.0, 0.195, 1.5), &wall), -0.005);
    // at an edge and a corner the distance is to them
    near(one(FAR + v(-0.03, -0.04, 1.5), &wall), 0.05);
    near(one(FAR + v(-0.02, -0.03, -0.06), &wall), 0.07);
}

#[test]
fn a_body_whose_faces_look_in_is_turned_the_right_way() {
    let wall = made(&[inside_out(block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0)))]);
    assert!(wall.found[0].closed);
    near(one(v(2.0, -0.005, 1.5), &wall), 0.005);
    near(one(v(2.0, 0.005, 1.5), &wall), -0.005);
    // some faces one way and some the other
    let mut mixed = block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0));
    for k in [0, 3, 4, 7] {
        mixed[k].swap(1, 2);
    }
    let wall = made(&[mixed]);
    assert!(wall.found[0].closed);
    near(one(v(2.0, -0.005, 1.5), &wall), 0.005);
    near(one(v(2.0, 0.205, 1.5), &wall), 0.005);
    near(one(v(2.0, 0.005, 1.5), &wall), -0.005);
}

#[test]
fn an_edge_split_on_one_side_only_leaves_a_body_closed() {
    // the front face has a corner in the middle of the edge it shares with the top
    let mut wall = block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0));
    let whole = |t: &[Vec3; 3]| t.iter().all(|p| p.y == 0.0) && t.iter().filter(|p| p.z == 3.0).count() == 2;
    let k = wall.iter().position(whole).expect("one triangle has the edge");
    let t = wall.remove(k);
    let first = (0..3).find(|i| t[*i].z == 3.0 && t[(*i + 1) % 3].z == 3.0).expect("its edge");
    let (a, b, c) = (t[first], t[(first + 1) % 3], t[(first + 2) % 3]);
    let middle = v(1.3, 0.0, 3.0);
    wall.extend([[a, middle, c], [middle, b, c]]);
    assert!(made(&[wall]).found[0].closed);
}

#[test]
fn a_hollow_body_has_no_material_in_its_hollow() {
    let mut tank = block(v(0.0, 0.0, 0.0), v(4.0, 4.0, 4.0));
    tank.extend(inside_out(block(v(1.0, 1.0, 1.0), v(3.0, 3.0, 3.0))));
    let tank = made(&[tank]);
    assert!(tank.found[0].closed);
    near(one(v(2.0, 2.0, 1.1), &tank), 0.1);
    near(one(v(2.0, 2.0, 0.9), &tank), -0.1);
}

#[test]
fn an_open_body_has_no_inside_and_says_so() {
    let mut open = block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0));
    // without its top
    open.retain(|t| !t.iter().all(|p| p.z == 3.0));
    let open = made(&[open, block(v(10.0, 0.0, 0.0), v(11.0, 1.0, 1.0))]);
    assert!(!open.found[0].closed);
    assert!(open.found[1].closed);
    // the side is the one its face looks to
    near(one(v(2.0, -0.005, 1.5), &open), 0.005);
    near(one(v(2.0, 0.005, 1.5), &open), -0.005);
    // past its rim the distance is to the rim, as at any edge
    near(one(v(2.0, -0.03, 3.04), &open), 0.05);
}

#[test]
fn the_face_between_a_slab_and_the_wall_under_it_is_not_measured_to() {
    // the slab's underside and the wall's top lie on each other
    for gap in [0.0, 0.0004, -0.0004, -0.05] {
        let wall = block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0));
        let slab = block(v(-1.0, -1.0, 3.0 + gap), v(5.0, 5.0, 3.2));
        let both = made(&[wall.clone(), slab.clone()].map(|b| moved(b, |p| p + FAR)));
        // in the middle of the joint: the nearest place anybody can scan is
        // where the wall's side meets the underside
        near(one(FAR + v(2.0, 0.1, 3.0 + gap / 2.0), &both).abs(), 0.1f64.hypot(gap / 2.0));
        near(one(FAR + v(2.0, 0.08, 2.99 + gap.min(0.0)), &both), -0.08);
        // beside the wall the underside is there as before
        near(one(FAR + v(2.0, 0.5, 2.99 + gap), &both), 0.01);
        near(one(FAR + v(2.0, 1.5, 3.02 + gap), &both), -0.02);
        let area = 4.0 * 0.2;
        assert!((both.found[0].buried - area).abs() < 0.01 + 8.4 * gap.min(0.0).abs(), "{} {gap}", both.found[0].buried);
        assert!((both.found[1].buried - area).abs() < 0.01, "{} {gap}", both.found[1].buried);
        // the same whichever comes first
        let turned = made(&[slab, wall]);
        near(one(v(2.0, 0.1, 3.0 + gap / 2.0), &turned).abs(), 0.1f64.hypot(gap / 2.0));
    }
    // a gap a scanner can see into stays a gap
    let apart = made(&[block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0)), block(v(-1.0, -1.0, 3.01), v(5.0, 5.0, 3.2))]);
    assert_eq!(apart.found[0].buried, 0.0);
    near(one(v(2.0, 0.1, 3.004), &apart), 0.004);
}

#[test]
fn a_body_wholly_inside_another_has_no_face() {
    let both = made(&[block(v(0.0, 0.0, 0.0), v(4.0, 4.0, 4.0)), block(v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0))]);
    assert!((both.found[1].buried - 6.0).abs() < 1e-9 && (both.found[1].area - 6.0).abs() < 1e-9);
    near(one(v(1.5, 1.5, 0.99), &both), -0.99);
}

#[test]
fn the_same_object_twice_hides_nothing() {
    let wall = block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0));
    let both = made(&[wall.clone(), wall]);
    near(one(v(2.0, -0.005, 1.5), &both), 0.005);
    near(one(v(2.0, 0.005, 1.5), &both), -0.005);
    let found = run(&[v(2.0, -0.005, 1.5)], &both, &square(1.0), None);
    assert_eq!(found.owners.expect("objects have owners"), [0]);
}

#[test]
fn a_door_is_a_hole() {
    // a wall with a door from x = 1 to 2, up to z = 2, in three blocks that are
    // one object: what lies between them is buried too
    let wall = vec![vec![
        block(v(0.0, 0.0, 0.0), v(1.0, 0.2, 3.0)),
        block(v(2.0, 0.0, 0.0), v(4.0, 0.2, 3.0)),
        block(v(1.0, 0.0, 2.0), v(2.0, 0.2, 3.0)),
    ]];
    let wall = exposed(&wall, &Watch::never()).unwrap();
    assert!(wall.found[0].closed);
    // in the opening the nearest place is the reveal, not the wall across it
    near(one(v(1.3, 0.1, 1.0), &wall), 0.3);
    near(one(v(1.3, -0.4, 1.0), &wall), 0.5);
    near(one(v(1.01, 0.1, 2.5), &wall), -0.1);
    let far = answers(&[v(1.5, 0.1, 1.0)], &wall, &square(0.2), None);
    assert_eq!(far, [Err(Why::Far)]);
}

#[test]
fn a_thin_wall_scanned_from_one_side_never_goes_to_its_back() {
    let wall = made(&[moved(block(v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0)), |p| p + FAR)]);
    let facing = CompareOptions { facing: Some(45f64.to_radians()), normals: Some(NORMALS), ..square(0.5) };
    let scanner = Some(FAR + v(2.0, -6.0, 1.5));
    // 130 mm of the 200 are missing, and even all of them
    for y in [-0.005, 0.005, 0.13, 0.25] {
        let points = upright(FAR, y, [1.0, 1.0], [2.0, 2.0]);
        for found in answers(&points, &wall, &facing, scanner) {
            near(found.expect("measured"), -y);
        }
        let along = CompareOptions { way: Way::AlongNormal, ..facing };
        for found in answers(&points, &wall, &along, scanner) {
            assert!((found.expect("measured") + y).abs() < 1e-4);
        }
    }
    // both sides scanned, each from its own
    let back = upright(FAR, 0.205, [1.0, 1.0], [2.0, 2.0]);
    for found in answers(&back, &wall, &facing, Some(FAR + v(2.0, 6.0, 1.5))) {
        near(found.expect("measured"), 0.005);
    }
}

#[test]
fn every_point_says_which_object_it_was_measured_to() {
    let both = made(&[block(v(0.0, 0.0, 0.0), v(1.0, 1.0, 1.0)), block(v(5.0, 0.0, 0.0), v(6.0, 1.0, 1.0))]);
    let points = [v(5.5, 0.5, 1.1), v(0.5, 0.5, 1.1), v(3.0, 0.5, 9.0)];
    let found = run(&points, &both, &square(1.0), None);
    assert_eq!(found.owners.expect("objects have owners")[..2], [1, 0]);
    assert_eq!(found.values[2].get(), Err(Why::Far));
}

/// A box turned about any axis: its middle, its half sizes and the turn.
struct Turned {
    middle: Vec3,
    half: Vec3,
    turn: Mat3,
}

impl Turned {
    fn new(dice: &mut Dice) -> Turned {
        let turn = Mat3::from_axis_angle(dice.at(v(-1.0, -1.0, -1.0), v(1.0, 1.0, 1.0)).normalize(), dice.between(0.0, 3.0));
        Turned { middle: dice.at(v(-1.0, -1.0, -1.0), v(1.0, 1.0, 1.0)), half: dice.at(v(0.1, 0.1, 0.1), v(0.8, 0.8, 0.8)), turn }
    }

    fn triangles(&self) -> Triangles {
        moved(block(-self.half, self.half), |p| self.middle + self.turn.mul_vec(p))
    }

    /// How deep a point is in it: above zero inside.
    fn depth(&self, p: Vec3) -> f64 {
        let own = self.turn.transpose().mul_vec(p - self.middle).abs();
        (self.half.x - own.x).min(self.half.y - own.y).min(self.half.z - own.z)
    }
}

#[test]
fn random_bodies_through_each_other_agree_with_a_slow_search() {
    const STEPS: i32 = 60;
    let mut dice = Dice(7);
    for round in 0..12 {
        let boxes: Vec<Turned> = (0..2 + round % 4).map(|_| Turned::new(&mut dice)).collect();
        let bodies = made(&boxes.iter().map(Turned::triangles).collect::<Vec<_>>());
        assert!(bodies.found.iter().all(|f| f.closed && f.unsure == 0));
        // places on all faces, those inside another box left out
        let mut places: Vec<Vec3> = Vec::new();
        let mut step: f64 = 0.0;
        for (k, b) in boxes.iter().enumerate() {
            for [a, b, c] in b.triangles() {
                step = step.max((b - a).norm().max((c - a).norm()) / f64::from(STEPS));
                for i in 0..=STEPS {
                    for j in 0..=STEPS - i {
                        let p = a + (b - a) * (f64::from(i) / f64::from(STEPS)) + (c - a) * (f64::from(j) / f64::from(STEPS));
                        if boxes.iter().enumerate().all(|(o, other)| o == k || other.depth(p) <= 0.0) {
                            places.push(p);
                        }
                    }
                }
            }
        }
        let points: Vec<Vec3> = (0..300).map(|_| dice.at(v(-2.0, -2.0, -2.0), v(2.0, 2.0, 2.0))).collect();
        for (p, found) in points.iter().zip(answers(&points, &bodies, &square(10.0), None)) {
            let found = found.expect("measured");
            let slow = places.iter().map(|q| q.distance(*p)).fold(f64::INFINITY, f64::min);
            assert!(found.abs() <= slow + 0.002, "round {round}: {found} but a place is at {slow}");
            assert!(found.abs() >= slow - step, "round {round}: {found} but the nearest place is at {slow}");
            let depth = boxes.iter().map(|b| b.depth(*p)).fold(f64::NEG_INFINITY, f64::max);
            if depth.abs() > 1e-6 {
                assert_eq!(found < 0.0, depth > 0.0, "round {round}: {found} at a depth of {depth}");
            }
        }
    }
}

#[test]
fn random_bodies_apart_agree_exactly_with_every_face() {
    let mut dice = Dice(11);
    let mut objects = Vec::new();
    for i in 0..5 {
        for j in 0..5 {
            let mut one = Turned::new(&mut dice);
            one.middle = v(f64::from(i) * 4.0, f64::from(j) * 4.0, 0.0);
            objects.push(one);
        }
    }
    let triangles: Vec<Triangles> = objects.iter().map(Turned::triangles).collect();
    let all = made(&triangles);
    let singles: Vec<Exposed> = triangles.iter().flatten().map(|t| made(&[vec![*t]])).collect();
    let points: Vec<Vec3> = (0..500).map(|_| dice.at(v(-2.0, -2.0, -2.0), v(18.0, 18.0, 2.0))).collect();
    for (p, found) in points.iter().zip(answers(&points, &all, &square(100.0), None)) {
        let slow = singles.iter().map(|s| one(*p, s).abs()).fold(f64::INFINITY, f64::min);
        near(found.expect("measured").abs(), slow);
    }
}

#[test]
fn a_stopped_preparation_gives_nothing() {
    let (stop, done) = (AtomicBool::new(true), AtomicU16::new(0));
    let objects = vec![vec![block(v(0.0, 0.0, 0.0), v(1.0, 1.0, 1.0))]];
    assert!(exposed(&objects, &Watch::new(&stop, &done)).is_none());
}

#[test]
fn nothing_and_nonsense_are_no_crash() {
    assert!(made(&[]).faces.is_empty());
    let flat = vec![[v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(2.0, 0.0, 0.0)], [v(f64::NAN, 0.0, 0.0); 3]];
    let bodies = made(&[flat, Vec::new()]);
    assert!(bodies.faces.is_empty() && bodies.found.iter().all(|f| !f.closed));
}

/// Storeys of slabs, walls and round columns that all stand on each other,
/// with about `wanted` faces.
fn building(wanted: usize) -> Vec<Triangles> {
    let mut objects = Vec::new();
    let mut count = 0;
    let mut storey = 0.0;
    while count < wanted {
        let from = objects.len();
        objects.push(block(v(0.0, 0.0, storey), v(60.0, 60.0, storey + 0.3)));
        let (low, high) = (storey + 0.3, storey + 3.0);
        for k in 0..20 {
            let at = f64::from(k) * 3.0;
            objects.push(block(v(at, 0.0, low), v(at + 0.2, 60.0, high)));
            for j in 0..20 {
                let (x, y) = (at + 1.6, f64::from(j) * 3.0 + 1.5);
                let ring = |i: usize, z: f64| v(x + 0.25 * (i as f64 * 11.25).to_radians().cos(), y + 0.25 * (i as f64 * 11.25).to_radians().sin(), z);
                let side = (0..32).flat_map(|i| [[ring(i, low), ring(i + 1, low), ring(i + 1, high)], [ring(i, low), ring(i + 1, high), ring(i, high)]]);
                let ends = (1..31).flat_map(|i| [[ring(0, high), ring(i, high), ring(i + 1, high)], [ring(0, low), ring(i + 1, low), ring(i, low)]]);
                // the same corner to the last bit on both rounds
                let close = |p: Vec3| if (p - ring(0, p.z)).norm() < 1e-9 { ring(0, p.z) } else { p };
                objects.push(side.chain(ends).map(|t| t.map(close)).collect());
            }
        }
        count += objects[from..].iter().map(Vec::len).sum::<usize>();
        storey += 3.0;
    }
    objects
}

#[test]
fn a_building_whose_objects_all_touch_is_cut_and_stays_closed() {
    let objects = building(1000);
    let bodies = made(&objects);
    assert!(bodies.found.iter().all(|f| f.closed && f.unsure == 0));
    let area = objects.len() as f64;
    assert!(area > 400.0);
    // the foot of every column and wall lies on the slab
    let foot: f64 = bodies.found[1..].iter().map(|f| f.buried).sum();
    assert!((bodies.found[0].buried - foot).abs() < 1e-6, "{} {foot}", bodies.found[0].buried);
}

/// `cargo test --release -p ocs_cloud_align --test bodies -- --ignored --nocapture`
#[test]
#[ignore]
fn timing() {
    let objects = building(100_000);
    let start = std::time::Instant::now();
    let bodies = made(&objects);
    println!("{} objects, {} faces, {} after cutting: {:?}", objects.len(), objects.iter().map(Vec::len).sum::<usize>(), bodies.faces.len(), start.elapsed());
    let mut dice = Dice(3);
    let high = bodies.found.len() as f64 / 421.0 * 3.0;
    let points: Vec<Vec3> = (0..10_000_000)
        .map(|k| match k % 3 {
            // on a wall, on a slab's underside, on a column
            0 => v((dice.next() * 20.0).floor() * 3.0 + 0.2 + 0.01 * dice.next(), dice.between(0.0, 60.0), (dice.next() * high / 3.0).floor() * 3.0 + dice.between(0.3, 3.0)),
            1 => v(dice.between(0.0, 60.0), dice.between(0.0, 60.0), (dice.next() * high / 3.0).floor() * 3.0 - 0.01 * dice.next()),
            _ => {
                let turn = dice.between(0.0, std::f64::consts::TAU);
                v((dice.next() * 20.0).floor() * 3.0 + 1.6 + 0.255 * turn.cos(), (dice.next() * 20.0).floor() * 3.0 + 1.5 + 0.255 * turn.sin(), (dice.next() * high / 3.0).floor() * 3.0 + dice.between(0.3, 3.0))
            }
        })
        .collect();
    let normals = NormalOptions { spacing: 0.05, radius: 0.15, mean_radius: 0.05, least_places: 6, most_thickness: 0.3, least_breadth: 0.02 };
    let all = [("square", square(0.1)), ("facing", CompareOptions { facing: Some(0.8), normals: Some(normals), ..square(0.1) }), ("normal", CompareOptions { way: Way::AlongNormal, facing: Some(0.8), normals: Some(normals), most: 0.1 })];
    for count in [1_000_000, 10_000_000] {
        for (name, options) in &all {
            let start = std::time::Instant::now();
            let found = run(&points[..count], &bodies, options, None);
            let measured = found.values.iter().filter(|v| v.get().is_ok()).count();
            println!("{name} {count} points: {:?}, {measured} measured", start.elapsed());
        }
    }
}
