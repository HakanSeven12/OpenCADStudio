//! The base a pile stands on.

use super::super::pointcloud_class::points::Point;
use super::base::{Base, BaseKind};

/// A yard that falls five per cent to the east.
fn sloped_yard(e: f64, _n: f64) -> f64 {
    50.0 + 0.05 * (e - 500000.0)
}

#[test]
fn a_flat_base_is_the_same_level_everywhere() {
    let base = Base::flat(50.0);
    assert_eq!(base.kind(), BaseKind::Flat);
    assert_eq!(base.height_at(500000.0, 6900000.0), Some(50.0));
    assert_eq!(base.height_at(500010.0, 6900005.0), Some(50.0));
}

#[test]
fn a_plane_base_tilts_with_its_slope() {
    let base = Base::plane([500000.0, 6900000.0], 50.0, 0.05, -0.02);
    assert_eq!(base.kind(), BaseKind::Plane);
    let height = base.height_at(500010.0, 6900005.0).unwrap();
    assert!((height - 50.4).abs() < 1e-9, "{height}");
}

#[test]
fn a_plane_fitted_through_the_toe_follows_the_yard() {
    let toe: Vec<Point> = (0..12)
        .map(|k| {
            let e = 500000.0 + k as f64 * 2.0;
            let n = 6900000.0 + (k % 3) as f64;
            Point::new(e, n, sloped_yard(e, n))
        })
        .collect();
    let base = Base::fit_plane_through(&toe, [500006.0, 6900001.0]).unwrap();
    assert_eq!(base.kind(), BaseKind::Plane);
    assert!((base.slope_east().unwrap() - 0.05).abs() < 1e-9, "{:?}", base.slope_east());
    assert!(base.slope_north().unwrap().abs() < 1e-9, "{:?}", base.slope_north());
    let height = base.height_at(500016.0, 6900001.0).unwrap();
    assert!((height - sloped_yard(500016.0, 6900001.0)).abs() < 1e-9, "{height}");
}

#[test]
fn a_given_surface_is_read_between_its_points() {
    let points: Vec<Point> = (0..=4)
        .flat_map(|x| {
            (0..=4).map(move |y| {
                Point::new(
                    500000.0 + x as f64,
                    6900000.0 + y as f64,
                    50.0 + 0.5 * (x + y) as f64,
                )
            })
        })
        .collect();
    let base = Base::surface(points).unwrap();
    assert_eq!(base.kind(), BaseKind::Surface);
    let height = base.height_at(500002.0, 6900002.0).unwrap();
    assert!((height - 52.0).abs() < 1e-9, "{height}");
}

#[test]
fn a_base_with_too_few_points_is_refused() {
    let points = vec![
        Point::new(500000.0, 6900000.0, 50.0),
        Point::new(500001.0, 6900000.0, 50.0),
    ];
    assert!(Base::surface(points.clone()).is_err());
    assert!(Base::fit_plane_through(&points, [500000.0, 6900000.0]).is_err());
}
