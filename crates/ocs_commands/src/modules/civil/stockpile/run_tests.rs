//! The run of STOCKPILEVOLUME on yards made in the code, whose volumes are
//! known: cones of 6 m radius and 4 m height (150.80 m³) at E 500000,
//! N 6900000.

use std::sync::atomic::{AtomicBool, AtomicU16};

use super::super::pointcloud_class::points::Point;
use super::super::pointcloud_class::watch::Watch;
use super::run::{run, Found, Input, Note};
use super::settings::{BaseChoice, Choices};
use super::test_support::{cone, flat_yard, slope_at, sloping_yard, CENTRE, LEVEL};

const SPACING: f64 = 0.25;
const RADIUS: f64 = 6.0;
const HEIGHT: f64 = 4.0;

fn truth() -> f64 {
    std::f64::consts::PI * RADIUS * RADIUS * HEIGHT / 3.0
}

fn choices(find: bool, base: BaseChoice) -> Choices {
    Choices {
        ground_only: true,
        find,
        base,
        search: find.then_some([0.5, 10.0, 0.05, 2.0]),
        cell: 1.0,
        context: 4.0,
        method: "AUTO".into(),
        grid: Some(0.5),
        density: Some(1.6),
    }
}

fn input(points: Vec<Point>, choices: Choices) -> Input {
    Input { points, choices, base_surface: None, toes: Vec::new(), lines: Vec::new(), unit: 1.0 }
}

/// A flat yard with a cone at each of the given offsets from the centre.
fn yard(offsets: &[(f64, f64)]) -> Vec<Point> {
    let mut points: Vec<Point> = flat_yard(CENTRE, 40.0, LEVEL, SPACING, 0.0)
        .into_iter()
        .filter(|p| offsets.iter().all(|o| (p.e - CENTRE.0 - o.0).hypot(p.n - CENTRE.1 - o.1) > RADIUS))
        .collect();
    for o in offsets {
        points.extend(cone((CENTRE.0 + o.0, CENTRE.1 + o.1), RADIUS, HEIGHT, |_, _| LEVEL, SPACING));
    }
    points
}

fn ran(input: &Input) -> Found {
    run(input, &Watch::never()).expect("not stopped").expect("measured")
}

fn close(volume: f64, truth: f64) -> bool {
    ((volume - truth) / truth).abs() < 0.01
}

#[test]
fn two_piles_found_on_a_level_base_have_the_volume_of_their_cones() {
    let found = ran(&input(yard(&[(-15.0, 0.0), (15.0, 0.0)]), choices(true, BaseChoice::Level(LEVEL))));
    assert_eq!(found.piles.len(), 2, "{:?}", found.notes);
    assert_eq!(found.found_toes.len(), 2);
    for pile in &found.piles {
        assert!(close(pile.volume_above, truth()), "{} {}", pile.name, pile.volume_above);
        assert!(pile.volume_below.abs() < 0.5, "{}", pile.volume_below);
        let tonnes = pile.tonnes.expect("a density was typed");
        assert!((tonnes - 1.6 * pile.volume_above).abs() < 1e-9);
    }
    assert_eq!((found.piles[0].name.as_str(), found.piles[1].name.as_str()), ("Pile 1", "Pile 2"));
    assert!(found.notes.is_empty(), "{:?}", found.notes);
}

#[test]
fn a_line_cuts_touching_piles_in_two_halves_that_add_up() {
    let points = yard(&[(-5.0, 0.0), (5.0, 0.0)]);
    let whole = ran(&input(points.clone(), choices(true, BaseChoice::Level(LEVEL))));
    assert_eq!(whole.piles.len(), 1, "touching piles are one pile");
    let mut cut = input(points, choices(true, BaseChoice::Level(LEVEL)));
    let (e, n) = CENTRE;
    cut.lines = vec![[[e, n - 20.0], [e, n + 20.0]], [[e + 30.0, n - 1.0], [e + 30.0, n + 1.0]]];
    let found = ran(&cut);
    assert_eq!(found.piles.len(), 2);
    assert_eq!(found.piles[0].name, "Pile 1 left");
    let sum = found.piles[0].volume_above + found.piles[1].volume_above;
    assert!((sum - whole.piles[0].volume_above).abs() < 1e-6 * sum, "{sum} {}", whole.piles[0].volume_above);
    assert!(close(found.piles[0].volume_above, found.piles[1].volume_above));
    assert_eq!(found.notes, [Note::LineUnused(2)]);
}

#[test]
fn a_drawn_toe_on_a_sloping_yard_stands_on_a_plane_fitted_at_the_toe() {
    let ground = slope_at(CENTRE, 0.05, -0.02);
    let mut points: Vec<Point> = sloping_yard(CENTRE, 30.0, 0.05, -0.02, SPACING, RADIUS);
    points.extend(cone(CENTRE, RADIUS, HEIGHT, &ground, SPACING));
    let ring: Vec<[f64; 2]> = (0..72)
        .map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 72.0;
            [CENTRE.0 + 6.5 * a.cos(), CENTRE.1 + 6.5 * a.sin()]
        })
        .collect();
    let mut drawn = input(points, choices(false, BaseChoice::Plane));
    drawn.toes = vec![ring, vec![[CENTRE.0, CENTRE.1], [CENTRE.0 + 1.0, CENTRE.1]]];
    let found = ran(&drawn);
    assert_eq!(found.piles.len(), 1);
    assert!(found.found_toes.is_empty(), "a drawn toe is drawn already");
    assert!(close(found.piles[0].volume_above, truth()), "{}", found.piles[0].volume_above);
    assert!(matches!(found.notes[..], [Note::ToeRefused(2, _)]), "{:?}", found.notes);
}

#[test]
fn a_base_surface_of_the_drawing_gives_the_same_volume() {
    let points = yard(&[(0.0, 0.0)]);
    let bare: Vec<Point> = flat_yard(CENTRE, 40.0, LEVEL, 2.0, 0.0);
    let mut on_surface = input(points, choices(true, BaseChoice::Surface("bare yard".into())));
    on_surface.base_surface = super::toe::surface_of(&bare);
    let found = ran(&on_surface);
    assert_eq!(found.piles.len(), 1);
    assert!(close(found.piles[0].volume_above, truth()), "{}", found.piles[0].volume_above);
}

#[test]
fn a_stopped_run_keeps_nothing() {
    let stop = AtomicBool::new(true);
    let permille = AtomicU16::new(0);
    let found = run(&input(yard(&[(0.0, 0.0)]), choices(true, BaseChoice::Level(LEVEL))), &Watch::new(&stop, &permille));
    assert!(found.is_none());
}

#[test]
fn an_empty_cloud_is_refused_in_words() {
    let found = run(&input(Vec::new(), choices(true, BaseChoice::Level(LEVEL))), &Watch::never()).unwrap();
    assert!(found.is_err());
}

/// A line cuts the piles between its two ends, and no other on its way.
#[test]
fn a_line_cuts_only_between_its_ends() {
    let (e, n) = CENTRE;
    let mut yard = input(yard(&[(-15.0, 0.0), (15.0, 0.0)]), choices(true, BaseChoice::Level(LEVEL)));
    let names = |found: &Found| found.piles.iter().map(|pile| pile.name.clone()).collect::<Vec<_>>();
    // across the first pile, towards the second
    yard.lines = vec![[[e - 25.0, n], [e - 5.0, n]]];
    let found = ran(&yard);
    assert_eq!(names(&found), ["Pile 1 left", "Pile 1 right", "Pile 2"]);
    assert!(found.notes.is_empty(), "{:?}", found.notes);
    assert!(close(found.piles[2].volume_above, truth()), "{}", found.piles[2].volume_above);
    // across both, and short of both
    yard.lines = vec![[[e - 25.0, n], [e + 25.0, n]]];
    assert_eq!(ran(&yard).piles.len(), 4);
    yard.lines = vec![[[e - 5.0, n], [e + 5.0, n]]];
    let found = ran(&yard);
    assert_eq!((names(&found).len(), &found.notes[..]), (2, &[Note::LineUnused(1)][..]));
}

/// A line that ends inside a pile does not cut it, and that is said.
#[test]
fn a_line_that_ends_inside_a_pile_is_told() {
    let (e, n) = CENTRE;
    let mut yard = input(yard(&[(-15.0, 0.0), (15.0, 0.0)]), choices(true, BaseChoice::Level(LEVEL)));
    for line in [[[e - 25.0, n], [e - 14.0, n]], [[e - 14.0, n], [e - 25.0, n]], [[e - 16.0, n], [e - 14.0, n]]] {
        yard.lines = vec![line];
        let found = ran(&yard);
        assert_eq!(found.piles.len(), 2, "{line:?}");
        assert!(close(found.piles[0].volume_above, truth()));
        assert_eq!(found.notes, [Note::LineEndsInside(1, "Pile 1".into())], "{line:?}");
    }
    // it cuts the first and ends inside the second
    yard.lines = vec![[[e - 25.0, n], [e + 15.0, n]]];
    let found = ran(&yard);
    assert_eq!(found.piles.len(), 3);
    assert_eq!(found.notes, [Note::LineEndsInside(1, "Pile 2".into())]);
}

/// A line drawn from a corner of the toe to another reaches right across.
#[test]
fn a_line_from_toe_to_toe_cuts_the_pile() {
    let (e, n) = CENTRE;
    let ring: Vec<[f64; 2]> = (0..72).map(|k| (f64::from(k) * 5.0).to_radians()).map(|a| [e + 6.5 * a.cos(), n + 6.5 * a.sin()]).collect();
    let mut drawn = input(yard(&[(0.0, 0.0)]), choices(false, BaseChoice::Level(LEVEL)));
    for (from, to) in [(0, 36), (10, 40), (3, 41)] {
        let between = |k: usize| [(ring[k][0] + ring[k + 1][0]) / 2.0, (ring[k][1] + ring[k + 1][1]) / 2.0];
        for line in [[ring[from], ring[to]], [between(from), between(to)]] {
            drawn.lines = vec![line];
            drawn.toes = vec![ring.clone()];
            let found = ran(&drawn);
            assert_eq!((found.piles.len(), found.notes.len()), (2, 0), "{from} {to} {:?}", found.notes);
            assert!(close(found.piles[0].volume_above + found.piles[1].volume_above, truth()));
        }
    }
}

/// A toe bent like a horseshoe: a line across one arm cuts that arm off, though
/// the other lies on its way.
#[test]
fn a_line_across_one_arm_of_a_bent_toe_cuts_that_arm() {
    let (e, n) = CENTRE;
    let toe = super::Outline::drawn(&[[0.0, 0.0], [12.0, 0.0], [12.0, 10.0], [8.0, 10.0], [8.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]].map(|p: [f64; 2]| [e + p[0], n + p[1]])).unwrap();
    for (from, to) in [(-1.0, 5.0), (5.0, -1.0)] {
        let line = super::split::SplitLine::new([e + from, n + 7.0], [e + to, n + 7.0]).unwrap();
        let (left, right) = super::split::split_toe(&toe, &line).unwrap();
        let (arm, rest) = if from < to { (left, right) } else { (right, left) };
        assert!((arm.area() - 12.0).abs() < 1e-6, "{}", arm.area());
        assert!((rest.area() - 84.0).abs() < 1e-6, "{}", rest.area());
    }
}
