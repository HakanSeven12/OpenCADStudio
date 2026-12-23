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
