// Roofs on walls that were measured, and ground that stands up beside them.

use super::pipeline;
use super::points::{Class, Point};
use super::raised::Patch;
use super::test_support::{settings, Rng, EASTING, NORTHING};

/// How many points are measured on each square metre, walls as well.
const DENSITY: f64 = 12.0;

/// A made-up site of 60 by 60 m, on ground that rises by `grade`.
struct Site {
    rng: Rng,
    grade: f64,
    points: Vec<Point>,
}

impl Site {
    fn new(grade: f64) -> Self {
        Self { rng: Rng::new(11), grade, points: Vec::new() }
    }

    /// Points on the box from `low` to `high` in plan, `h` above the ground.
    fn area(&mut self, low: [f64; 2], high: [f64; 2], h: impl Fn(f64, f64) -> f64, skip: impl Fn(f64, f64) -> bool) {
        for _ in 0..((high[0] - low[0]) * (high[1] - low[1]) * DENSITY) as usize {
            let (e, n) = (self.rng.between(low[0], high[0]), self.rng.between(low[1], high[1]));
            if !skip(e, n) {
                self.add(e, n, h(e, n));
            }
        }
    }

    fn add(&mut self, e: f64, n: f64, h: f64) {
        let h = h + self.grade * e + self.rng.between(-0.01, 0.01);
        self.points.push(Point::new(EASTING + e, NORTHING + n, h));
    }

    /// Points on an upright face from one place to another, from the ground
    /// up to `top`.
    fn wall(&mut self, from: [f64; 2], to: [f64; 2], top: impl Fn(f64, f64) -> f64) {
        self.wall_from(0.0, from, to, top);
    }

    fn wall_from(&mut self, foot: f64, from: [f64; 2], to: [f64; 2], top: impl Fn(f64, f64) -> f64) {
        for _ in 0..((to[0] - from[0]).hypot(to[1] - from[1]) * 10.0 * DENSITY) as usize {
            let (t, h) = (self.rng.next_f64(), self.rng.between(0.0, 10.0));
            let (e, n) = (from[0] + t * (to[0] - from[0]), from[1] + t * (to[1] - from[1]));
            if h > foot && h < top(e, n) {
                self.add(e, n, h);
            }
        }
    }

    /// The four faces of a box.
    fn walls(&mut self, low: [f64; 2], high: [f64; 2], top: impl Fn(f64, f64) -> f64) {
        let corners = [low, [high[0], low[1]], high, [low[0], high[1]]];
        for k in 0..4 {
            self.wall(corners[k], corners[(k + 1) % 4], &top);
        }
    }

    /// The share of the points in a box, `edge` inside it and more than
    /// `above` over the ground, that got the class.
    fn share(&self, classes: &[Point], low: [f64; 2], high: [f64; 2], above: f64, class: Class) -> f64 {
        let edge = 0.8;
        let (mut all, mut found) = (0, 0);
        for (p, c) in self.points.iter().zip(classes) {
            let (e, n) = (p.e - EASTING, p.n - NORTHING);
            let inside = e > low[0] + edge && e < high[0] - edge && n > low[1] + edge && n < high[1] - edge;
            if inside && p.h - self.grade * e > above {
                all += 1;
                found += usize::from(c.class == class);
            }
        }
        assert!(all > 20, "only {all} points");
        found as f64 / all as f64
    }

    fn run(&self) -> Vec<Point> {
        self.run_named().0
    }

    /// The points with their classes, and the patches named.
    fn run_named(&self) -> (Vec<Point>, Vec<Patch>) {
        let result = pipeline::run(self.points.clone(), &settings());
        (result.cloud.points, result.report.raised)
    }
}

fn within(low: [f64; 2], high: [f64; 2]) -> impl Fn(f64, f64) -> bool {
    move |e, n| e > low[0] && e < high[0] && n > low[1] && n < high[1]
}

#[test]
fn a_roof_is_not_ground_when_its_walls_are_measured() {
    // flat, pitched, two levels, and a hall
    let flat = |_: f64, _: f64| 3.0;
    let pitched = |_: f64, n: f64| 3.0 + 2.5 * (1.0 - (n - 9.0).abs() / 4.0);
    let stepped = |e: f64, _: f64| if e < 48.0 { 3.0 } else { 6.5 };
    let hall = |_: f64, _: f64| 8.0;
    type Top<'a> = &'a dyn Fn(f64, f64) -> f64;
    let roofs: [([f64; 2], [f64; 2], Top); 4] = [
        ([5.0, 5.0], [11.0, 11.0], &flat),
        ([20.0, 5.0], [30.0, 13.0], &pitched),
        ([40.0, 5.0], [56.0, 15.0], &stepped),
        ([10.0, 25.0], [50.0, 50.0], &hall),
    ];
    for grade in [0.0, 0.1] {
        let mut site = Site::new(grade);
        site.area([0.0, 0.0], [60.0, 60.0], |_, _| 0.0, |e, n| roofs.iter().any(|(low, high, _)| within(*low, *high)(e, n)));
        for (low, high, top) in roofs {
            site.area(low, high, top, |_, _| false);
            site.walls(low, high, top);
        }
        // the wall between the levels, seen from inside as well
        site.wall([48.0, 5.0], [48.0, 15.0], |_, _| 6.5);
        let classes = site.run();
        for (low, high, _) in roofs {
            assert_eq!(site.share(&classes, low, high, 2.5, Class::Ground), 0.0, "roof at {low:?}, grade {grade}");
            // the wall between the levels, a fifth of the points there, lies on
            // no roof
            assert!(site.share(&classes, low, high, 2.5, Class::Building) > 0.75, "roof at {low:?}, grade {grade}");
        }
        assert!(site.share(&classes, [0.0, 16.0], [60.0, 24.0], -1.0, Class::Ground) > 0.99);
    }
}

#[test]
fn ground_behind_a_wall_stays_ground() {
    // An upper level that goes on to the edge, and a level half way between
    // two walls.
    let height = |e: f64, n: f64| match n {
        n if n < 40.0 => 0.0,
        n if n < 48.0 && within([10.0, 0.0], [50.0, 60.0])(e, n) => 2.6,
        _ => 5.2,
    };
    let mut site = Site::new(0.0);
    site.area([0.0, 0.0], [60.0, 60.0], height, |_, _| false);
    site.wall([0.0, 40.0], [60.0, 40.0], |e, _| if within([10.0, -1.0], [50.0, 1.0])(e, 0.0) { 2.6 } else { 5.2 });
    for (from, to) in [([10.0, 48.0], [50.0, 48.0]), ([10.0, 40.0], [10.0, 48.0]), ([50.0, 40.0], [50.0, 48.0])] {
        site.wall_from(2.6, from, to, |_, _| 5.2);
    }
    let (classes, named) = site.run_named();
    assert_eq!(named.iter().map(|patch| patch.out).collect::<Vec<_>>(), [false], "the upper level is named: {named:?}");
    assert!(site.share(&classes, [10.0, 40.0], [50.0, 48.0], 1.0, Class::Ground) > 0.95, "between the walls");
    assert!(site.share(&classes, [0.0, 48.0], [60.0, 60.0], 1.0, Class::Ground) > 0.95, "the upper level");
}

#[test]
fn banks_piles_and_docks_stay_ground() {
    let bank = |low: [f64; 2], high: [f64; 2], h: f64, steep: f64| {
        move |e: f64, n: f64| h.min(steep * (e - low[0]).min(high[0] - e).min(n - low[1]).min(high[1] - n).max(0.0))
    };
    // 4 m high at 1:1.5, 1:1 and 2:1, a pile at 35 degrees, a dock of 1.2 m
    // with upright sides and a platform of 3 m with a ramp.
    let banks = [
        bank([2.0, 2.0], [18.0, 18.0], 4.0, 0.67),
        bank([20.0, 2.0], [36.0, 18.0], 4.0, 1.0),
        bank([40.0, 2.0], [56.0, 18.0], 4.0, 2.0),
    ];
    let height = move |e: f64, n: f64| {
        let pile = (5.0 - 0.7 * (e - 12.0).hypot(n - 30.0)).max(0.0);
        let dock = if within([24.0, 24.0], [34.0, 32.0])(e, n) { 1.2 } else { 0.0 };
        let platform = if within([5.0, 42.0], [20.0, 55.0])(e, n) {
            3.0
        } else if within([20.0, 42.0], [35.0, 47.0])(e, n) {
            3.0 * (1.0 - (e - 20.0) / 15.0)
        } else {
            0.0
        };
        banks.iter().map(|bank| bank(e, n)).sum::<f64>() + pile + dock + platform
    };
    let mut site = Site::new(0.0);
    site.area([0.0, 0.0], [60.0, 60.0], height, |_, _| false);
    site.walls([24.0, 24.0], [34.0, 32.0], |_, _| 1.2);
    site.walls([5.0, 42.0], [20.0, 55.0], |e, n| if e > 19.9 && n < 47.0 { 0.0 } else { 3.0 });
    for n in [42.0, 47.0] {
        site.wall([20.0, n], [35.0, n], |e, _| 3.0 * (1.0 - (e - 20.0) / 15.0));
    }
    let classes = site.run();
    for (what, low, high) in [
        ("bank 1:1.5", [2.0, 2.0], [18.0, 18.0]),
        ("bank 1:1", [20.0, 2.0], [36.0, 18.0]),
        ("bank 2:1", [40.0, 2.0], [56.0, 18.0]),
        ("pile", [6.0, 24.0], [18.0, 36.0]),
        ("dock", [24.0, 24.0], [34.0, 32.0]),
        ("platform", [5.0, 42.0], [20.0, 55.0]),
    ] {
        let found = site.share(&classes, low, high, 0.6, Class::Ground);
        assert!(found > 0.95, "{what}: {found}");
    }
}

#[test]
fn a_roof_cut_by_the_edge_of_the_cloud_is_not_ground() {
    let (low, high) = ([40.0, 20.0], [60.0, 40.0]);
    let mut site = Site::new(0.0);
    site.area([0.0, 0.0], [60.0, 60.0], |_, _| 0.0, within(low, high));
    site.area(low, high, |_, _| 7.0, |_, _| false);
    for (from, to) in [([40.0, 20.0], [60.0, 20.0]), ([40.0, 20.0], [40.0, 40.0]), ([40.0, 40.0], [60.0, 40.0])] {
        site.wall(from, to, |_, _| 7.0);
    }
    let classes = site.run();
    assert_eq!(site.share(&classes, low, high, 2.5, Class::Ground), 0.0);
    assert!(site.share(&classes, [0.0, 0.0], [38.0, 60.0], -1.0, Class::Ground) > 0.99);
}

#[test]
fn a_sunken_court_and_a_pit_stay_ground() {
    // a building round a court 1.5 m lower than the ground outside, and a pit
    let (outer, court, pit) = (([10.0, 10.0], [40.0, 40.0]), ([19.0, 19.0], [31.0, 31.0]), ([45.0, 45.0], [56.0, 56.0]));
    let height = move |e: f64, n: f64| {
        if within(court.0, court.1)(e, n) {
            -1.5
        } else if within(outer.0, outer.1)(e, n) {
            6.0
        } else if within(pit.0, pit.1)(e, n) {
            -4.0
        } else {
            0.0
        }
    };
    let mut site = Site::new(0.0);
    site.area([0.0, 0.0], [60.0, 60.0], height, |_, _| false);
    site.walls(outer.0, outer.1, |_, _| 6.0);
    for ((low, high), from, to) in [(court, -1.5, 6.0), (pit, -4.0, 0.0)] {
        let corners = [low, [high[0], low[1]], high, [low[0], high[1]]];
        for k in 0..4 {
            for _ in 0..1000 {
                let (t, h) = (site.rng.next_f64(), site.rng.between(from, to));
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                site.add(a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), h);
            }
        }
    }
    let classes = site.run();
    for (what, (low, high)) in [("court", court), ("pit", pit)] {
        let found = site.share(&classes, low, high, -9.0, Class::Ground);
        assert!(found > 0.95, "{what}: {found}");
    }
    assert_eq!(site.share(&classes, [10.0, 10.0], [19.0, 40.0], 5.0, Class::Ground), 0.0, "the roof");
}

#[test]
fn a_pad_with_walls_and_no_way_up_is_named() {
    let mut site = Site::new(0.0);
    let (low, high) = ([20.0, 20.0], [40.0, 35.0]);
    site.area([0.0, 0.0], [60.0, 60.0], |e, n| if within(low, high)(e, n) { 3.0 } else { 0.0 }, |_, _| false);
    site.walls(low, high, |_, _| 3.0);
    let (_, named) = site.run_named();
    let [pad] = &named[..] else { panic!("{named:?}") };
    let near = |a: f64, b: f64| (a - b).abs() < 0.3;
    assert!(pad.out && near(pad.height, 3.0) && near(pad.size[0], 20.0) && near(pad.size[1], 15.0), "{pad:?}");
    assert!(near(pad.middle[0], EASTING + 30.0) && near(pad.middle[1], NORTHING + 27.5), "{pad:?}");
}
