//! The silly things a surveyor may run into: nothing in the yard, a pile
//! at the edge of the cloud, a toe drawn the wrong way round.

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::Point;
use super::test_support::{cone, flat_yard, CENTRE, LEVEL};
use super::base::Base;
use super::params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
use super::report::Report;
use super::toe::{find_piles, index_of, Outline, ToeSettings};
use super::volume::{measure, VolumeMethod, VolumeSettings};

fn toe_settings() -> ToeSettings {
    ToeSettings {
        min_height: PileMinHeight::new(0.5),
        min_area: PileMinArea::new(10.0),
        tolerance: ToeTolerance::new(0.05),
        link_radius: Radius::new(2.0),
        cell: CellSize::new(1.0),
        context_radius: Radius::new(4.0),
    }
}

fn volume_settings() -> VolumeSettings {
    VolumeSettings {
        method: VolumeMethod::Auto,
        context_radius: Radius::new(4.0),
        grid_spacing: GridSpacing::new(0.5),
        unit: MetresPerUnit::new(1.0),
        density: None,
    }
}

#[test]
fn a_cloud_without_points_has_no_pile() {
    let points: Vec<Point> = Vec::new();
    assert!(find_piles(&points, &Base::flat(LEVEL), &toe_settings()).is_empty());
    // The report of a yard without piles is still a report.
    let report = Report::new(
        Vec::new(),
        Vec::new(),
        MetresPerUnit::new(1.0),
        std::time::Duration::from_millis(1),
    );
    assert!(report.to_text().contains("piles          0"));
    assert!(report.to_csv().contains("name,toe_area_m2"));
}

#[test]
fn a_cloud_with_one_point_has_no_pile() {
    let points = vec![Point::new(CENTRE.0, CENTRE.1, LEVEL)];
    assert!(find_piles(&points, &Base::flat(LEVEL), &toe_settings()).is_empty());
}

#[test]
fn a_pile_at_the_edge_of_the_cloud_is_measured_as_far_as_it_goes() {
    // The cloud is cut in half: the pile stands at its edge, and the
    // ground around it is missing on that side.
    let mut points: Vec<Point> = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0)
        .into_iter()
        .filter(|point| point.e < CENTRE.0 + 3.0)
        .collect();
    points.extend(
        cone(CENTRE, 6.0, 4.0, |_, _| LEVEL, 0.5)
            .into_iter()
            .filter(|point| point.e < CENTRE.0 + 3.0),
    );
    let base = Base::flat(LEVEL);
    // The search does not fall over the edge of the cloud.
    let _ = find_piles(&points, &base, &toe_settings());
    // The surveyor draws the toe, because the program cannot close it.
    let ring: Vec<[f64; 2]> = (0..72)
        .map(|k| {
            let angle = 2.0 * std::f64::consts::PI * (k as f64) / 72.0;
            [
                CENTRE.0 + 6.0 * angle.cos(),
                CENTRE.1 + 6.0 * angle.sin(),
            ]
        })
        .collect();
    let toe = Outline::drawn(&ring).unwrap();
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let result = measure("Pile 1", &points, &index, &base, &toe, &volume_settings()).unwrap();
    let truth = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;
    println!(
        "pile at the edge: {} against {truth}, complete {}",
        result.volume_above, result.complete
    );
    // The half of the pile that is in the cloud is measured, and the report
    // says that the surface does not cover the whole toe.
    assert!(result.volume_above < truth, "{}", result.volume_above);
    assert!(result.volume_above > truth * 0.2, "{}", result.volume_above);
    assert!(!result.complete, "the report should say the toe is not covered");
}

#[test]
fn a_toe_drawn_the_wrong_way_round_gives_the_same_volume() {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0);
    points.extend(cone(CENTRE, 6.0, 4.0, |_, _| LEVEL, 0.5));
    let base = Base::flat(LEVEL);
    let piles = find_piles(&points, &base, &toe_settings());
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let one = measure("Pile 1", &points, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    // The same toe, drawn the other way round.
    let mut ring: Vec<[f64; 2]> = piles[0].toe.points().to_vec();
    ring.reverse();
    let other = Outline::drawn(&ring).unwrap();
    let two = measure("Pile 1", &points, &index, &base, &other, &volume_settings()).unwrap();
    assert!((one.volume_above - two.volume_above).abs() < 1e-9, "{} against {}", one.volume_above, two.volume_above);
    assert!((one.toe_area - two.toe_area).abs() < 1e-9);
}

#[test]
fn a_toe_that_crosses_itself_is_refused() {
    let ring = vec![
        [CENTRE.0 - 6.0, CENTRE.1 - 6.0],
        [CENTRE.0 + 6.0, CENTRE.1 + 6.0],
        [CENTRE.0 + 6.0, CENTRE.1 - 6.0],
        [CENTRE.0 - 6.0, CENTRE.1 + 6.0],
    ];
    assert!(Outline::drawn(&ring).is_err());
}
