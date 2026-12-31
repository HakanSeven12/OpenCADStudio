//! The network by itself, on links that are made up: the true moves are
//! known, and every link misses by a chance drawn from its own accuracy.

use super::loops::loops;
use super::motion::{Cov6, Motion, NO_COV};
use super::network::{solve, Control, Limits, Link, Solution};
use super::suspects::blame;
use crate::math::Vec3;

/// The same bell shaped numbers every time.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f64 {
        let sum: f64 = (0..12)
            .map(|_| {
                self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (self.0 >> 33) as f64 / (1u64 << 31) as f64
            })
            .sum();
        sum - 6.0
    }
}

const REACH: f64 = 8.0;

/// A link known to `accuracy` in its middle and at its edge.
fn covariance(accuracy: f64, free: bool) -> Cov6 {
    let mut cov = NO_COV;
    for (i, row) in cov.iter_mut().enumerate() {
        let turn = accuracy / REACH;
        row[i] = if i < 3 { accuracy * accuracy } else if free || i == 5 { turn * turn } else { 0.0 };
    }
    cov
}

/// Stations 12 m apart on a ring of ten, the first one fixed.
struct Ring {
    centres: Vec<Vec3>,
    truth: Vec<Motion>,
    free: bool,
}

const LIMITS: Limits = Limits { free_level: false, clear_factor: 3.0, disagrees: 0.005, loose: 0.05 };

impl Ring {
    fn new(count: usize, free: bool, chance: &mut Chance) -> Self {
        let spot = |k: usize| {
            let (s, c) = (k as f64 / 10.0 * std::f64::consts::TAU).sin_cos();
            Vec3::new(20.0 * s, 20.0 * c, 0.3 * k as f64)
        };
        let centres: Vec<Vec3> = (1..=count).map(spot).collect();
        let mut d = |size: f64| chance.next() * size;
        let truth = centres
            .iter()
            .map(|c| {
                let tilt = if free { 0.002 } else { 0.0 };
                Motion::about(*c, Vec3::new(d(0.05), d(0.05), d(0.03)), Vec3::new(d(tilt), d(tilt), d(0.003)))
            })
            .collect();
        Self { centres, truth, free }
    }

    fn body(k: usize) -> Option<usize> {
        k.checked_sub(1)
    }

    fn motion(&self, k: usize) -> Motion {
        Self::body(k).map_or(Motion::NONE, |b| self.truth[b])
    }

    /// The link from station `i` to `j`, 0 being the fixed one.
    fn link(&self, i: usize, j: usize, accuracy: f64, chance: &mut Chance) -> Link {
        let at = |k: usize| Self::body(k).map_or(Vec3::new(0.0, 20.0, 0.0), |b| self.centres[b]);
        let centre = (at(i) + at(j)) * 0.5;
        let mut d = |on: bool, size: f64| if on { chance.next() * size } else { 0.0 };
        let turn = accuracy / REACH;
        let shift = Vec3::new(d(true, accuracy), d(true, accuracy), d(true, accuracy));
        let off = Motion::about(centre, shift, Vec3::new(d(self.free, turn), d(self.free, turn), d(true, turn)));
        let motion = off.after(&self.motion(i).inverse()).after(&self.motion(j));
        Link { a: Self::body(i), b: Self::body(j), motion, centre, reach: REACH, covariance: covariance(accuracy, self.free) }
    }

    fn solve(&self, links: &[Link], controls: &[Control]) -> Solution {
        solve(&self.centres, links, controls, &Limits { free_level: self.free, ..LIMITS }).expect("a solution")
    }
}

fn used(free: bool) -> &'static [usize] {
    if free { &[0, 1, 2, 3, 4, 5] } else { &[0, 1, 2, 5] }
}

/// Over many made-up networks the true errors are as large as the network
/// says: the mean square of error over accuracy is 1, and so is the spread.
#[test]
fn the_accuracy_it_states_is_the_error_it_makes() {
    for free in [false, true] {
        let mut chance = Chance(7);
        let (mut sum, mut count, mut spread, mut turn, mut runs) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for _ in 0..150 {
            let ring = Ring::new(9, free, &mut chance);
            let mut links: Vec<Link> = (0..10).map(|k| ring.link(k, (k + 1) % 10, 0.002, &mut chance)).collect();
            links.extend([(0, 5), (2, 7)].map(|(i, j)| ring.link(i, j, 0.004, &mut chance)));
            let s = ring.solve(&links, &[]);
            for (b, centre) in ring.centres.iter().enumerate() {
                let (shift, turned) = s.motions[b].after(&ring.truth[b].inverse()).at(*centre);
                for (i, v) in shift.to_array().into_iter().enumerate() {
                    sum += v * v / s.covariances[b][i][i];
                    count += 1.0;
                }
                turn += turned.z * turned.z / s.covariances[b][5][5];
            }
            spread += s.spread.expect("measured more than once").powi(2);
            runs += 1.0;
            assert!((s.redundancy - 3.0 * used(free).len() as f64).abs() < 1e-3, "{}", s.redundancy);
        }
        println!("free {free}: shift {:.3}, heading {:.3}, spread {:.3}", sum / count, turn / runs / 9.0, spread / runs);
        assert!((sum / count - 1.0).abs() < 0.12);
        assert!((turn / runs / 9.0 - 1.0).abs() < 0.12);
        assert!((spread / runs - 1.0).abs() < 0.12);
    }
}

/// Good networks are not accused: hardly one in a hundred links.
#[test]
fn chance_alone_accuses_hardly_anyone() {
    let mut chance = Chance(21);
    let (mut accused, mut all) = (0, 0);
    for _ in 0..100 {
        let ring = Ring::new(9, false, &mut chance);
        let links: Vec<Link> = (0..10).map(|k| ring.link(k, (k + 1) % 10, 0.003, &mut chance)).collect();
        let s = ring.solve(&links, &[]);
        accused += s.links.iter().filter(|m| m.disagrees).count();
        all += links.len();
    }
    println!("{accused} of {all}");
    assert!(accused * 100 <= all, "{accused} of {all}");
}

#[test]
fn a_loop_closes_by_the_error_that_was_put_in() {
    let mut chance = Chance(3);
    let ring = Ring::new(4, false, &mut chance);
    let mut links: Vec<Link> = (0..5).map(|k| ring.link(k, (k + 1) % 5, 1e-6, &mut chance)).collect();
    links.iter_mut().for_each(|l| l.covariance = covariance(0.002, false));
    let closed = loops(&links, 4, used(false), 0.05);
    assert_eq!(closed.len(), 1);
    assert!(closed[0].shift.norm() < 1e-4 && closed[0].ratio < 0.1, "{closed:?}");
    // 60 mm to the east in one link
    links[2].motion.shift.x += 0.060;
    let closed = loops(&links, 4, used(false), 0.05);
    assert!((closed[0].shift.x.abs() - 0.060).abs() < 1e-3, "{closed:?}");
    assert!(closed[0].ratio > 3.0);
    // one loop: any of the five can be the wrong one, and that is what it says
    let s = ring.solve(&links, &[]);
    assert!(s.links.iter().all(|m| m.disagrees), "{:?}", s.links);
    let who = blame(&ring.centres, &links, &[], &LIMITS, &s);
    assert_eq!(who.links, [0, 1, 2, 3, 4]);
    // the error is shared out by the five: nobody is more than 40 % off
    for (b, c) in ring.centres.iter().enumerate() {
        let off = s.motions[b].after(&ring.truth[b].inverse()).at(*c).0.norm();
        assert!(off < 0.040, "{off}");
    }
}

#[test]
fn with_more_loops_the_wrong_link_is_named() {
    let mut chance = Chance(5);
    let ring = Ring::new(4, false, &mut chance);
    let mut links = Vec::new();
    for (i, j) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 0), (0, 2), (1, 3), (2, 4)] {
        links.push(ring.link(i, j, 0.002, &mut chance));
    }
    let s = ring.solve(&links, &[]);
    assert!(s.agrees(), "{:?}", s.links);
    links[6].motion.shift.y += 0.035;
    let s = ring.solve(&links, &[]);
    assert_eq!(blame(&ring.centres, &links, &[], &LIMITS, &s).links, [6]);
}

/// All links to one station are wrong, each in its own way: no single link
/// explains it, the station does.
#[test]
fn a_bad_station_is_named_and_not_a_link() {
    let mut chance = Chance(5);
    let ring = Ring::new(4, false, &mut chance);
    let mut links = Vec::new();
    for (i, j) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 0), (0, 2), (1, 3), (2, 4), (0, 3), (1, 4)] {
        links.push(ring.link(i, j, 0.002, &mut chance));
    }
    for (k, e) in [(2, 0.03), (3, -0.05), (6, 0.08), (8, -0.02)] {
        links[k].motion.shift.x += e;
        links[k].motion.shift.y -= 0.7 * e;
    }
    let s = ring.solve(&links, &[]);
    let who = blame(&ring.centres, &links, &[], &LIMITS, &s);
    assert!(who.links.is_empty(), "{who:?}");
    // the third station is body 2
    assert_eq!(who.bodies, [2]);
}

/// Two targets hold a body that no scan is fixed for; one that is typed wrong
/// is found once there are enough of them.
#[test]
fn targets_hold_a_body_and_a_wrong_one_is_named() {
    let mut chance = Chance(9);
    let ring = Ring::new(3, false, &mut chance);
    let links: Vec<Link> = [(1, 2), (2, 3), (3, 1)].map(|(i, j)| ring.link(i, j, 0.002, &mut chance)).to_vec();
    let spot = |b: usize, by: Vec3, chance: &mut Chance| {
        let at = ring.centres[b] + by;
        let mut d = || chance.next() * 0.002;
        Control { body: Some(b), at, known: ring.truth[b].apply(at) + Vec3::new(d(), d(), d()), accuracy: 0.002 }
    };
    let mut controls = vec![
        spot(0, Vec3::new(5.0, 2.0, 1.0), &mut chance),
        spot(2, Vec3::new(-6.0, 1.0, 2.0), &mut chance),
        spot(1, Vec3::new(4.0, -6.0, 0.5), &mut chance),
        spot(1, Vec3::new(-4.0, 6.0, 0.5), &mut chance),
    ];
    let s = ring.solve(&links, &controls);
    for (b, c) in ring.centres.iter().enumerate() {
        let off = s.motions[b].after(&ring.truth[b].inverse()).at(*c).0;
        let known = (0..3).map(|i| s.covariances[b][i][i]).sum::<f64>().sqrt();
        assert!(off.norm() < 3.0 * known && known < 0.01, "{off:?} {known}");
    }
    assert!(s.agrees());
    controls[1].known.z += 0.05;
    let s = ring.solve(&links, &controls);
    let who = blame(&ring.centres, &links, &controls, &LIMITS, &s);
    assert_eq!((who.links.len(), who.controls), (0, vec![1]));
}

/// A chain that nothing closes: the solution meets every link exactly, and
/// nothing in it is checked.
#[test]
fn nothing_checks_an_open_chain() {
    let mut chance = Chance(13);
    let ring = Ring::new(3, false, &mut chance);
    let links: Vec<Link> = (0..3).map(|k| ring.link(k, k + 1, 0.002, &mut chance)).collect();
    let s = ring.solve(&links, &[]);
    assert_eq!(s.spread, None);
    assert!(s.links.iter().all(|m| m.checked < 1e-4 && m.apart < 1e-6 && !m.disagrees), "{:?}", s.links);
    // further out it is known less well
    let known = |b: usize| s.covariances[b][0][0].sqrt();
    assert!(known(0) < known(1) && known(1) < known(2), "{} {} {}", known(0), known(1), known(2));
}

/// Far from zero in the base the moves of metres still come out.
#[test]
fn a_link_that_is_metres_out_is_met() {
    let mut chance = Chance(17);
    let mut ring = Ring::new(3, false, &mut chance);
    ring.truth[1] = Motion::about(ring.centres[1], Vec3::new(2.4, -1.1, 0.3), Vec3::new(0.0, 0.0, 0.2));
    let links: Vec<Link> = [(0, 1), (1, 2), (2, 3), (3, 0)].map(|(i, j)| ring.link(i, j, 1e-6, &mut chance)).to_vec();
    let s = ring.solve(&links, &[]);
    let off = s.motions[1].after(&ring.truth[1].inverse()).at(ring.centres[1]).0.norm();
    assert!(off < 1e-5, "{off}");
}
