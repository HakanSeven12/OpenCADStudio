//! How many labels a setting would give, without making them all.

use crate::modules::civil::cutfill::alignment::Alignment;
use crate::modules::civil::cutfill::error::Error;
use crate::modules::civil::cutfill::labels::{grid_points, road_points, GridSettings, RoadSettings};
use crate::modules::civil::cutfill::surface::Difference;

/// How many labels a setting would give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// The labels the setting would give.
    pub labels: usize,
    /// The offsets left out because they crossed over on the inside of a
    /// tight curve.
    pub crossed_over: usize,
}

/// How many labels the grid over the ground would give.
///
/// The points are counted without being made, so a spacing of a hundredth of
/// a millimetre is refused rather than tried.
pub fn count_grid(difference: &Difference, settings: &GridSettings) -> Result<Count, Error> {
    let labels = grid_points(difference, settings, None)?;
    Ok(Count { labels, crossed_over: 0 })
}

/// How many labels the road would give.
///
/// Only the labels where the difference surface is, and inside the boundary
/// when there is one, are counted. The offsets that cross over the centre of
/// a tight curve are left out and counted as well.
pub fn count_road(
    difference: &Difference,
    alignment: &dyn Alignment,
    settings: &RoadSettings,
) -> Result<Count, Error> {
    let (labels, crossed_over) = road_points(difference, alignment, settings, None)?;
    Ok(Count { labels, crossed_over })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::cutfill::labels::{labels_grid, labels_road, Offsets, RoadSettings};
    use crate::modules::civil::cutfill::test_support::{flat_tin, StraightAndArc};

    const EAST: f64 = 500_000.0;
    const NORTH: f64 = 6_900_000.0;

    fn ground() -> Difference {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 110.0);
        Difference::new(&initial, &final_surface, 1.0).unwrap()
    }


    /// A large flat ground for the roads: the road runs off the small one.
    fn road_ground() -> Difference {
        let initial = flat_tin(EAST - 200.0, NORTH - 200.0, 40, 40, 50.0, 50.0, 100.0);
        let final_surface = flat_tin(EAST - 200.0, NORTH - 200.0, 40, 40, 50.0, 50.0, 110.0);
        Difference::new(&initial, &final_surface, 1.0).unwrap()
    }

    #[test]
    fn the_count_of_the_grid_is_the_number_of_labels() {
        let settings = GridSettings {
            spacing_east: 10.0,
            spacing_north: 10.0,
            rotation_deg: 0.0,
            origin_east: EAST,
            origin_north: NORTH,
            boundary: None,
        };
        let count = count_grid(&ground(), &settings).unwrap();
        assert_eq!(count.labels, labels_grid(&ground(), &settings).unwrap().len());
    }

    #[test]
    fn the_count_of_the_road_is_the_number_of_labels() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 100.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 3.5, width: 7.0 },
        };
        let count = count_road(&road_ground(), &road, &settings).unwrap();
        let labels = labels_road(&road_ground(), &road, &settings).unwrap();
        assert_eq!(count.labels, labels.labels.len());
        assert_eq!(count.crossed_over, labels.crossed_over);
    }

    #[test]
    fn a_silly_spacing_is_refused_and_does_not_hang() {
        let settings = GridSettings {
            spacing_east: 0.0001,
            spacing_north: 0.0001,
            rotation_deg: 0.0,
            origin_east: EAST,
            origin_north: NORTH,
            boundary: None,
        };
        let error = count_grid(&ground(), &settings).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn a_silly_offset_spacing_is_refused_and_does_not_hang() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 50.0,
            chainage_start: 0.0,
            chainage_end: 100.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 1e-15, width: 1000.0 },
        };
        let error = count_road(&road_ground(), &road, &settings).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn a_silly_chainage_spacing_is_refused_and_does_not_hang() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 0.0001,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 3.5, width: 7.0 },
        };
        let error = count_road(&road_ground(), &road, &settings).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }
}
