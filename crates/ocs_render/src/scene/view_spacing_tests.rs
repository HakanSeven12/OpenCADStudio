use super::*;
use document::tables::VPort;

#[test]
fn a_drawing_keeps_its_own_spacing() {
    let spacing = ViewSpacing::from_stored([1.5, 2.5], [3.0, 6.0], 12, true);
    assert_eq!(
        spacing,
        ViewSpacing {
            snap: [1.5, 2.5],
            grid: [3.0, 6.0],
            major_every: 12
        }
    );
}

#[test]
fn a_value_that_cannot_be_used_takes_the_default_of_the_units() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e10] {
        let metric = ViewSpacing::from_stored([bad; 2], [bad; 2], 0, true);
        assert_eq!(metric, ViewSpacing::of_units(true), "{bad}");
        let imperial = ViewSpacing::from_stored([bad; 2], [bad; 2], 101, false);
        assert_eq!(imperial, ViewSpacing::of_units(false), "{bad}");
    }
    assert_eq!(ViewSpacing::of_units(true).grid, [10.0; 2]);
    assert_eq!(ViewSpacing::of_units(false).grid, [0.5; 2]);
}

#[test]
fn a_grid_spacing_of_zero_follows_the_snap_spacing() {
    let spacing = ViewSpacing::from_stored([2.0, 4.0], [0.0, 8.0], 5, true);
    assert_eq!(spacing.grid, [2.0, 8.0]);
}

#[test]
fn a_record_that_gives_the_spacing_already_keeps_its_own_values() {
    let mut vport = VPort::new("*Active");
    vport.snap_spacing = document::types::Vector2::new(2.0, 2.0);
    vport.grid_spacing = document::types::Vector2::new(0.0, 0.0);
    vport.grid_major = 0;
    let spacing = ViewSpacing::of_vport(&vport, true);
    spacing.store_in_vport(&mut vport, true);
    assert_eq!((vport.grid_spacing.x, vport.grid_major), (0.0, 0));

    let changed = ViewSpacing {
        major_every: 4,
        ..spacing
    };
    changed.store_in_vport(&mut vport, true);
    assert_eq!((vport.grid_spacing.x, vport.grid_major), (2.0, 4));
}
