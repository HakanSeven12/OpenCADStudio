//! The volume of a pile: above the base, below it, the area of the toe
//! and the highest point.

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::Point;
use super::test_support::{cone, flat_yard, frustum, pit, slope_at, sloping_yard, windrow, CENTRE, LEVEL};
use super::base::Base;
use super::params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
use super::toe::{find_piles, index_of, points_near, Outline, ToeSettings};
use super::volume::{measure, MethodUsed, VolumeMethod, VolumeSettings};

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

/// The yard points that lie outside the pile, as the surveyor's first
/// guess of the ground.
fn ground_away_from(toe: &Outline, points: &[Point], index: &super::super::pointcloud_class::points::GridIndex) -> Vec<Point> {
    let near = points_near(index, points, toe, Radius::new(3.0));
    near.iter()
        .map(|i| points[*i as usize])
        .filter(|point| !toe.contains(point.e, point.n))
        .collect()
}

#[test]
fn a_cone_has_the_volume_of_a_cone() {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0);
    points.extend(cone(CENTRE, 6.0, 4.0, |_, _| LEVEL, 0.5));
    let base = Base::flat(LEVEL);
    let piles = find_piles(&points, &base, &toe_settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let result = measure("Pile 1", &points, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    let truth = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;
    let error = (result.volume_above - truth) / truth;
    println!("cone: {} against {truth}, error {error:.4}", result.volume_above);
    assert!(error.abs() < 0.02, "{error}");
    assert!(result.volume_below.abs() < 1e-6, "{}", result.volume_below);
    println!("toe area {}, measured area {}", result.toe_area, result.measured_area);
    assert_eq!(result.method, MethodUsed::Overlay);
    assert!(result.complete, "the surface does not cover the whole toe");
}

#[test]
fn a_frustum_has_the_volume_of_a_frustum() {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0);
    points.extend(frustum(CENTRE, 6.0, 3.0, 4.0, |_, _| LEVEL, 0.5));
    let base = Base::flat(LEVEL);
    let piles = find_piles(&points, &base, &toe_settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let result = measure("Pile 1", &points, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    let truth = std::f64::consts::PI * 4.0 * (36.0 + 18.0 + 9.0) / 3.0;
    let error = (result.volume_above - truth) / truth;
    println!("frustum: {} against {truth}, error {error:.4}", result.volume_above);
    assert!(error.abs() < 0.02, "{error}");
}

#[test]
fn a_windrow_has_the_volume_of_a_prism() {
    let from = (CENTRE.0 - 15.0, CENTRE.1);
    let to = (CENTRE.0 + 15.0, CENTRE.1);
    let mut points: Vec<Point> = flat_yard(CENTRE, 25.0, LEVEL, 1.0, 0.0)
        .into_iter()
        .filter(|point| (point.n - CENTRE.1).abs() > 2.5)
        .collect();
    points.extend(windrow(from, to, 4.0, 2.0, 2.0, |_, _| LEVEL, 0.5));
    let base = Base::flat(LEVEL);
    let piles = find_piles(&points, &base, &toe_settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let result = measure("Windrow", &points, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    // The prism without the two ends that fall away.
    let truth = 30.0 * 4.0 * 2.0 / 2.0 - 2.0 * 4.0;
    let error = (result.volume_above - truth) / truth;
    println!("windrow: {} against {truth}, error {error:.4}", result.volume_above);
    println!("windrow toe area {}, measured area {}", result.toe_area, result.measured_area);
    assert!(error.abs() < 0.02, "{error}");
}

#[test]
fn a_pile_on_a_sloping_yard_has_the_volume_above_the_plane() {
    let ground = slope_at(CENTRE, 0.05, 0.0);
    let mut points = sloping_yard(CENTRE, 20.0, 0.05, 0.0, 1.0, 6.0);
    points.extend(cone(CENTRE, 6.0, 4.0, &ground, 0.5));
    // The surveyor's first guess of the ground: a plane through the yard.
    let first = Base::fit_plane_through(
        &points
            .iter()
            .filter(|point| (point.e - CENTRE.0).abs() > 12.0)
            .copied()
            .collect::<Vec<Point>>(),
        [CENTRE.0, CENTRE.1],
    )
    .unwrap();
    let piles = find_piles(&points, &first, &toe_settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    // The plane is then fitted through the ground at the toe.
    let toe = &piles[0].toe;
    let base = Base::fit_plane_through(&ground_away_from(toe, &points, &index), toe.centre()).unwrap();
    assert!((base.slope_east().unwrap() - 0.05).abs() < 0.005, "{:?}", base.slope_east());
    let result = measure("Pile 1", &points, &index, &base, toe, &volume_settings()).unwrap();
    let truth = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;
    let error = (result.volume_above - truth) / truth;
    println!("sloping yard: {} against {truth}, error {error:.4}", result.volume_above);
    assert!(error.abs() < 0.03, "{error}");
}

#[test]
fn a_hole_under_the_base_is_measured_on_its_own() {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 3.0);
    points.extend(pit(CENTRE, 2.0, 1.0, 0.5));
    let base = Base::flat(LEVEL);
    // The toe the surveyor draws around the hole.
    let ring = vec![
        [CENTRE.0 - 4.0, CENTRE.1 - 4.0],
        [CENTRE.0 + 4.0, CENTRE.1 - 4.0],
        [CENTRE.0 + 4.0, CENTRE.1 + 4.0],
        [CENTRE.0 - 4.0, CENTRE.1 + 4.0],
    ];
    let toe = Outline::drawn(&ring).unwrap();
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let result = measure("Hole", &points, &index, &base, &toe, &volume_settings()).unwrap();
    let truth = std::f64::consts::PI * 2.0 * 2.0 * 1.0 / 3.0;
    println!("hole: {} below the base, truth {truth}", result.volume_below);
    assert!(result.volume_above.abs() < 0.01, "{}", result.volume_above);
    assert!((result.volume_below - truth).abs() / truth < 0.05, "{} against {truth}", result.volume_below);
}

#[test]
fn the_toe_area_and_the_highest_point_are_the_right_ones() {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0);
    points.extend(cone(CENTRE, 6.0, 4.0, |_, _| LEVEL, 0.5));
    let base = Base::flat(LEVEL);
    let piles = find_piles(&points, &base, &toe_settings());
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let result = measure("Pile 1", &points, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    assert!((result.toe_area - piles[0].toe.area()).abs() < 1e-9);
    // The toe lies inside the foot of the cone.
    let truth = std::f64::consts::PI * 6.0 * 6.0;
    assert!(result.toe_area < truth && result.toe_area > truth * 0.9, "{}", result.toe_area);
    let highest = result.highest.expect("the pile has a highest point");
    assert!((highest.above_base - 4.0).abs() < 0.2, "{highest:?}");
    assert!((highest.h - (LEVEL + 4.0)).abs() < 0.2, "{highest:?}");
    // The outline is ready to draw: the places of the cloud itself.
    for point in result.toe.points() {
        assert!((point[0] - CENTRE.0).abs() < 10.0 && (point[1] - CENTRE.1).abs() < 10.0, "{point:?}");
    }
}

/// On the grid, and with the exact overlay refused, a pile has the volume it
/// has: at the coordinates of a survey, near the origin and on both sides of it.
#[test]
fn the_grid_has_the_volume_of_a_cone_wherever_it_stands() {
    let truth = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;
    for centre in [CENTRE, (30.0, 40.0), (0.3, -0.2), (-500.0, -900.0)] {
        let mut points = flat_yard(centre, 20.0, LEVEL, 0.5, 6.0);
        points.extend(cone(centre, 6.0, 4.0, |_, _| LEVEL, 0.25));
        let ring: Vec<[f64; 2]> = (0..72).map(|k| (f64::from(k) * 5.0).to_radians()).map(|a| [centre.0 + 6.5 * a.cos(), centre.1 + 6.5 * a.sin()]).collect();
        let toe = Outline::drawn(&ring).unwrap();
        let index = index_of(&points, CellSize::new(1.0)).unwrap();
        let settings = VolumeSettings { method: VolumeMethod::Grid, grid_spacing: GridSpacing::new(0.1), ..volume_settings() };
        let result = measure("Pile 1", &points, &index, &Base::flat(LEVEL), &toe, &settings);
        let result = result.unwrap_or_else(|e| panic!("{centre:?}: {}", e.0));
        assert_eq!(result.method, MethodUsed::Grid);
        let error = (result.volume_above - truth) / truth;
        assert!(error.abs() < 0.01, "{centre:?}: {} against {truth}", result.volume_above);
        assert!(result.volume_below < 0.01, "{centre:?}: {}", result.volume_below);
        assert!((result.measured_area - result.toe_area).abs() < 0.01 * result.toe_area, "{centre:?}");
    }
}

/// A base surface wider than the exact overlay takes: AUTO measures on the grid,
/// says so, and the volume is that of the cone.
#[test]
fn auto_falls_back_on_the_grid_when_the_overlay_is_refused() {
    let truth = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;
    for centre in [CENTRE, (30.0, 40.0)] {
        let mut points = flat_yard(centre, 20.0, LEVEL, 0.5, 6.0);
        points.extend(cone(centre, 6.0, 4.0, |_, _| LEVEL, 0.25));
        let ring: Vec<[f64; 2]> = (0..72).map(|k| (f64::from(k) * 5.0).to_radians()).map(|a| [centre.0 + 6.5 * a.cos(), centre.1 + 6.5 * a.sin()]).collect();
        let toe = Outline::drawn(&ring).unwrap();
        let index = index_of(&points, CellSize::new(1.0)).unwrap();
        let wide: Vec<Point> = flat_yard(centre, 40_000.0, LEVEL, 20_000.0, 0.0);
        let base = Base::Surface { tin: super::toe::surface_of(&wide).unwrap() };
        let with = |method| measure("Pile 1", &points, &index, &base, &toe, &VolumeSettings { method, grid_spacing: GridSpacing::new(0.1), ..volume_settings() });
        assert!(with(VolumeMethod::Overlay).is_err(), "the overlay takes it: this tests nothing");
        let result = with(VolumeMethod::Auto).unwrap_or_else(|e| panic!("{centre:?}: {}", e.0));
        assert_eq!(result.method, MethodUsed::Grid);
        assert!(((result.volume_above - truth) / truth).abs() < 0.01, "{centre:?}: {} against {truth}", result.volume_above);
    }
}
