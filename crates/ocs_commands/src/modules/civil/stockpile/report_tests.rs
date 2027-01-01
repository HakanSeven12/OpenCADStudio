//! The tonnes of the material and the report of the yard.

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::Point;
use super::test_support::{cone, flat_yard, CENTRE, LEVEL};
use super::base::Base;
use super::density::BulkDensity;
use super::params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
use super::report::Report;
use super::toe::{find_piles, index_of, ToeSettings};
use super::volume::{measure, VolumeMethod, VolumeSettings};
use std::time::Duration;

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

fn volume_settings(density: Option<BulkDensity>) -> VolumeSettings {
    VolumeSettings {
        method: VolumeMethod::Auto,
        context_radius: Radius::new(4.0),
        grid_spacing: GridSpacing::new(0.5),
        unit: MetresPerUnit::new(1.0),
        density,
    }
}

/// The yard with one cone of material on it.
fn yard() -> Vec<Point> {
    let mut points = flat_yard(CENTRE, 20.0, LEVEL, 1.0, 6.0);
    points.extend(cone(CENTRE, 6.0, 4.0, |_, _| LEVEL, 0.5));
    points
}

/// The piles of the yard, measured.
fn measured(density: Option<BulkDensity>) -> Vec<super::volume::PileResult> {
    let points = yard();
    let base = Base::flat(LEVEL);
    let piles = find_piles(&points, &base, &toe_settings());
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    piles
        .iter()
        .enumerate()
        .map(|(k, pile)| {
            measure(
                &format!("Pile {}", k + 1),
                &points,
                &index,
                &base,
                &pile.toe,
                &volume_settings(density),
            )
            .unwrap()
        })
        .collect()
}

#[test]
fn a_density_gives_the_tonnes_of_the_material() {
    let piles = measured(Some(BulkDensity::new(1.6)));
    assert_eq!(piles.len(), 1);
    let pile = &piles[0];
    let tonnes = pile.tonnes.expect("the material weighs something");
    assert!((tonnes - pile.volume_above * 1.6).abs() < 1e-9, "{tonnes}");
    // The cone of 150.33 cubic metres weighs 240 tonnes.
    assert!((tonnes - 240.5).abs() < 1.0, "{tonnes}");
}

#[test]
fn without_a_density_there_are_no_tonnes() {
    let piles = measured(None);
    assert!(piles[0].tonnes.is_none());
}

#[test]
fn the_text_report_says_what_was_measured() {
    let report = Report::new(
        measured(Some(BulkDensity::new(1.6))),
        vec![
            ("min height".to_string(), "0.500".to_string()),
            ("toe tolerance".to_string(), "0.050".to_string()),
        ],
        MetresPerUnit::new(1.0),
        Duration::from_millis(1234),
    );
    let text = report.to_text();
    println!("{text}");
    assert!(text.contains("Pile 1"), "{text}");
    assert!(text.contains("toe area"), "{text}");
    assert!(text.contains("volume above"), "{text}");
    assert!(text.contains("volume below"), "{text}");
    assert!(text.contains("tonnes"), "{text}");
    assert!(text.contains("highest point"), "{text}");
    assert!(text.contains("min height"), "{text}");
    assert!(text.contains("1.234 s"), "{text}");
}

#[test]
fn the_csv_report_has_a_row_for_every_pile() {
    let report = Report::new(
        measured(Some(BulkDensity::new(1.6))),
        vec![("min height".to_string(), "0.500".to_string())],
        MetresPerUnit::new(1.0),
        Duration::from_millis(1234),
    );
    let csv = report.to_csv();
    println!("{csv}");
    let rows: Vec<&str> = csv.lines().collect();
    assert!(rows[0].starts_with("name,toe_area_m2"), "{}", rows[0]);
    assert!(rows[1].starts_with("Pile 1,"), "{}", rows[1]);
    assert!(csv.contains("min height,0.500"), "{csv}");
    // The row holds the numbers of the pile.
    let fields: Vec<&str> = rows[1].split(',').collect();
    assert_eq!(fields.len(), 13, "{:?}", fields);
    assert_eq!(fields[2], "flat");
    assert_eq!(fields[12], "overlay");
    // The highest point is written in full, to the millimetre.
    assert_eq!((fields[10], fields[11]), ("500000.000", "6900000.000"));
}
