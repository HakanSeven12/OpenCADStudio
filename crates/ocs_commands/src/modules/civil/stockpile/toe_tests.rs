//! The toe of a pile: the outline where it leaves the base.

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::test_support::{cone, flat_yard, CENTRE, LEVEL};
use super::base::Base;
use super::params::{PileMinArea, PileMinHeight, ToeTolerance};
use super::toe::{find_piles, Outline, ToeSettings};

fn settings() -> ToeSettings {
    ToeSettings {
        min_height: PileMinHeight::new(0.5),
        min_area: PileMinArea::new(10.0),
        tolerance: ToeTolerance::new(0.05),
        link_radius: Radius::new(2.0),
        cell: CellSize::new(1.0),
        context_radius: Radius::new(4.0),
    }
}

/// A yard with one cone of material on it.
fn yard_with_a_cone() -> Vec<super::super::pointcloud_class::points::Point> {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0);
    points.extend(cone(CENTRE, 6.0, 4.0, |_, _| LEVEL, 0.5));
    points
}

#[test]
fn a_cone_has_a_toe_around_its_foot() {
    let points = yard_with_a_cone();
    let piles = find_piles(&points, &Base::flat(LEVEL), &settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let area = piles[0].toe.area();
    // The toe lies a little inside the foot of the cone, because the toe is
    // where the ground leaves the base by more than the tolerance.
    let truth = std::f64::consts::PI * 6.0 * 6.0;
    assert!(area < truth, "the toe is larger than the foot: {area} against {truth}");
    assert!(area > truth * 0.9, "the toe is too small: {area} against {truth}");
}

#[test]
fn a_yard_without_a_pile_has_no_toe() {
    let points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 0.0);
    let piles = find_piles(&points, &Base::flat(LEVEL), &settings());
    assert!(piles.is_empty(), "{piles:?}");
}

#[test]
fn two_piles_that_touch_each_other_make_one_toe() {
    let left = (CENTRE.0 - 4.5, CENTRE.1);
    let right = (CENTRE.0 + 4.5, CENTRE.1);
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 0.0);
    points.extend(cone(left, 5.0, 3.0, |_, _| LEVEL, 0.5));
    points.extend(cone(right, 5.0, 3.0, |_, _| LEVEL, 0.5));
    let piles = find_piles(&points, &Base::flat(LEVEL), &settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    // The toe is around both piles, so it is bigger than one of them.
    assert!(piles[0].toe.area() > 100.0, "{}", piles[0].toe.area());
}

#[test]
fn a_toe_drawn_the_wrong_way_round_is_the_same_toe() {
    let ring = vec![
        [500000.0, 6900000.0],
        [500010.0, 6900000.0],
        [500010.0, 6900008.0],
        [500000.0, 6900008.0],
    ];
    let one = Outline::drawn(&ring).unwrap();
    let mut backwards = ring.clone();
    backwards.reverse();
    let other = Outline::drawn(&backwards).unwrap();
    assert!((one.area() - other.area()).abs() < 1e-9, "{} against {}", one.area(), other.area());
    assert!((one.area() - 80.0).abs() < 1e-9, "{}", one.area());
}

#[test]
fn a_toe_that_crosses_itself_is_refused() {
    let ring = vec![
        [500000.0, 6900000.0],
        [500010.0, 6900008.0],
        [500010.0, 6900000.0],
        [500000.0, 6900008.0],
    ];
    assert!(Outline::drawn(&ring).is_err());
}

#[test]
fn a_toe_with_no_area_is_refused() {
    let ring = vec![
        [500000.0, 6900000.0],
        [500010.0, 6900000.0],
        [500020.0, 6900000.0],
    ];
    assert!(Outline::drawn(&ring).is_err());
}
