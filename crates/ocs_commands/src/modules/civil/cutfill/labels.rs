//! The places where the labels go: on a grid over the ground, or along a road.

use ocs_tin::Vector2;

use crate::modules::civil::cutfill::alignment::{heading_of, right_of, Alignment};
use crate::modules::civil::cutfill::error::Error;
use crate::modules::civil::cutfill::geom::{point_in_polygon, turn};
use crate::modules::civil::cutfill::surface::Difference;

/// The most labels a setting may give, so that a silly spacing is refused
/// rather than tried.
pub const MAX_LABELS: usize = 1_000_000;

/// The biggest count of steps the machine can hold, so that the arithmetic
/// on it cannot overflow.
const MAX_INDEX: f64 = 9.0e15;

/// A place to put a label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    /// The chainage along the alignment, for a label beside a road.
    pub chainage: Option<f64>,
    /// The offset from the alignment, left negative, for a label beside a
    /// road.
    pub offset: Option<f64>,
    /// The easting of the label.
    pub east: f64,
    /// The northing of the label.
    pub north: f64,
    /// The direction of the road there, for a label beside a road.
    pub direction: Option<[f64; 2]>,
    /// The angle the text of the label is turned by, anticlockwise from east.
    pub rotation_deg: f64,
}

/// Where the labels go on a grid over the ground.
///
/// The grid has its own coordinates, which are whole multiples of the
/// spacings; the rotation turns the grid and the text of the labels with it.
#[derive(Clone, Debug, PartialEq)]
pub struct GridSettings {
    /// The spacing between the labels along the grid.
    pub spacing_east: f64,
    /// The spacing between the labels across the grid.
    pub spacing_north: f64,
    /// The angle the grid is turned by, anticlockwise from east.
    pub rotation_deg: f64,
    /// The easting the grid starts at.
    pub origin_east: f64,
    /// The northing the grid starts at.
    pub origin_north: f64,
    /// A closed boundary the labels must be inside; none for the whole ground.
    pub boundary: Option<Vec<Vector2>>,
}

/// Where the labels go along a road.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadSettings {
    /// The distance between the chainages.
    pub chainage_spacing: f64,
    /// The chainage the labels start at.
    pub chainage_start: f64,
    /// The chainage the labels end at.
    pub chainage_end: f64,
    /// The offsets from the alignment the labels are put at.
    pub offsets: Offsets,
    /// A closed boundary the labels must be inside; none for the whole
    /// ground.
    pub boundary: Option<Vec<Vector2>>,
}

/// The offsets the labels are put at from the alignment.
#[derive(Clone, Debug, PartialEq)]
pub enum Offsets {
    /// Every `spacing` metres out to `width` metres either side of the
    /// alignment: 0, plus and minus the spacing, and so on.
    Even { spacing: f64, width: f64 },
    /// The offsets as they are typed: -7.0, -3.5, 0, 3.5, 7.0 for instance.
    List(Vec<f64>),
}

/// The labels along a road, and the ones left out.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadLabels {
    /// The places the labels go.
    pub labels: Vec<Label>,
    /// The offsets left out because they crossed over on the inside of a
    /// tight curve.
    pub crossed_over: usize,
}

/// The places where the labels go on a grid over the ground.
///
/// Only where the difference surface is, and inside the boundary when there
/// is one. The points come back in the order they would be drawn: north
/// first, then east.
pub fn labels_grid(difference: &Difference, settings: &GridSettings) -> Result<Vec<Label>, Error> {
    let mut labels = Vec::new();
    grid_points(difference, settings, Some(&mut labels))?;
    Ok(labels)
}

/// The places where the labels go along a road.
///
/// The chainages are whole multiples of the spacing inside the range given,
/// and the offsets are to the left (negative) and to the right (positive).
/// Only where the difference surface is, and inside the boundary when there
/// is one, as the labels on a grid are.
/// On the inside of a tight curve the offsets past the radius cross over
/// the centre of the curve: those are left out and counted.
pub fn labels_road(
    difference: &Difference,
    alignment: &dyn Alignment,
    settings: &RoadSettings,
) -> Result<RoadLabels, Error> {
    let mut labels = Vec::new();
    let (_, crossed_over) = road_points(difference, alignment, settings, Some(&mut labels))?;
    Ok(RoadLabels { labels, crossed_over })
}

/// The places where the labels go along a road, counted without being made
/// when there is nowhere to put them.
pub(crate) fn road_points(
    difference: &Difference,
    alignment: &dyn Alignment,
    settings: &RoadSettings,
    labels: Option<&mut Vec<Label>>,
) -> Result<(usize, usize), Error> {
    let chainages = chainages(alignment, settings)?;
    let offsets = offsets(&settings.offsets)?;
    let total = chainages.len().saturating_mul(offsets.len());
    if total > MAX_LABELS {
        return Err(too_many(total));
    }
    let mut found: Vec<Label> = Vec::new();
    let mut count = 0;
    let mut crossed_over = 0;
    let elevations = difference.elevations();
    for chainage in chainages {
        let Some(point) = alignment.at(chainage) else { continue };
        let curvature = alignment.curvature(chainage);
        for offset in &offsets {
            if crosses_over(*offset, curvature) {
                crossed_over += 1;
                continue;
            }
            // The offset is positive to the right of the road, so the
            // point moves to the right for a positive offset.
            let right = right_of(point.direction);
            let east = point.east + offset * right[0];
            let north = point.north + offset * right[1];
            // Only where the ground is, and inside the boundary when there
            // is one.
            if elevations.at(east, north).is_none() {
                continue;
            }
            if let Some(boundary) = &settings.boundary {
                if !point_in_polygon(Vector2::new(east, north), boundary) {
                    continue;
                }
            }
            count += 1;
            if labels.is_none() {
                continue;
            }
            found.push(Label {
                chainage: Some(chainage),
                offset: Some(*offset),
                east,
                north,
                direction: Some(point.direction),
                rotation_deg: text_rotation(point.direction),
            });
        }
    }
    found.sort_by(|a, b| {
        a.chainage
            .partial_cmp(&b.chainage)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.offset.partial_cmp(&b.offset).unwrap_or(std::cmp::Ordering::Equal))
    });
    if let Some(out) = labels {
        out.extend(found);
    }
    Ok((count, crossed_over))
}

/// The chainages the labels are put at: whole multiples of the spacing inside
/// the range given and inside the alignment.
///
/// A small part of one step is allowed at both ends of the range, so that
/// the last chainage is not lost to the rounding of the machine, and the
/// chainages never fall outside the alignment.
pub(crate) fn chainages(alignment: &dyn Alignment, settings: &RoadSettings) -> Result<Vec<f64>, Error> {
    if !(settings.chainage_spacing > 0.0 && settings.chainage_spacing.is_finite()) {
        return Err(Error::Settings("the chainage spacing must be a positive number".into()));
    }
    if !settings.chainage_start.is_finite() || !settings.chainage_end.is_finite() {
        return Err(Error::Settings("the chainage range must be numbers".into()));
    }
    let first = settings.chainage_start.max(alignment.start());
    let last = settings.chainage_end.min(alignment.end());
    if last < first {
        return Ok(Vec::new());
    }
    let spacing = settings.chainage_spacing;
    let factor = clean_factor(spacing);
    let from = (first / spacing - STEP_SLACK).ceil();
    let to = (last / spacing + STEP_SLACK).floor();
    // The numbers have to fit in the machine before the chainages are
    // counted.
    if !from.is_finite() || !to.is_finite() || from.abs() > MAX_INDEX || to.abs() > MAX_INDEX {
        return Err(too_big("the chainage range is too big to work with"));
    }
    if to < from {
        return Ok(Vec::new());
    }
    let count = (to - from + 1.0) * offsets(&settings.offsets)?.len() as f64;
    if count > MAX_LABELS as f64 {
        return Err(too_many(count as usize));
    }
    let (from, to) = (from as i64, to as i64);
    let mut out = Vec::with_capacity((to - from + 1) as usize);
    for k in from..=to {
        let chainage = clean(k as f64 * spacing, factor);
        // The chainage never falls outside the alignment.
        if chainage < alignment.start() || chainage > alignment.end() {
            continue;
        }
        out.push(chainage);
    }
    Ok(out)
}

/// The offsets the labels are put at.
pub(crate) fn offsets(settings: &Offsets) -> Result<Vec<f64>, Error> {
    match settings {
        Offsets::Even { spacing, width } => {
            if !(*spacing > 0.0 && spacing.is_finite()) {
                return Err(Error::Settings("the offset spacing must be a positive number".into()));
            }
            if !(*width >= 0.0 && width.is_finite()) {
                return Err(Error::Settings("the offset width must be a number of metres".into()));
            }
            // The number of offsets is worked out and checked before any
            // of them is made, so a silly spacing is refused rather than
            // tried.
            let steps = width / spacing;
            if !steps.is_finite() || 2.0 * steps + 1.0 > MAX_LABELS as f64 {
                return Err(too_many(2.0 * steps + 1.0));
            }
            // A small part of one step is allowed at the ends, so that
            // the width is not lost to the rounding of the machine.
            let steps = (steps + STEP_SLACK).floor() as i64;
            let factor = clean_factor(*spacing);
            let mut out = Vec::with_capacity((2 * steps + 1) as usize);
            for k in -steps..=steps {
                out.push(clean(k as f64 * spacing, factor));
            }
            Ok(out)
        }
        Offsets::List(list) => {
            for offset in list {
                if !offset.is_finite() {
                    return Err(Error::Settings("the offsets must be numbers".into()));
                }
            }
            Ok(list.clone())
        }
    }
}


/// How near a number has to be to a whole number of steps to count as one:
/// a billionth of a step. It is enough to put back what the rounding of the
/// machine takes off, and small enough not to reach the next step.
const STEP_SLACK: f64 = 1e-9;

/// The factor that turns a whole number of steps into a whole number: ten
/// to the power of the decimals of the step, and four more so that the
/// rounding of the machine is well inside the last digit.
///
/// The decimals of the step are found by trying the places it could be
/// written to: a tenth of a metre has one, 1.2 metres has one as well, and
/// a whole metre has none.
fn clean_factor(step: f64) -> f64 {
    let mut factor = 1.0;
    for _ in 0..=9 {
        if (step * factor).round() / factor == step {
            break;
        }
        factor *= 10.0;
    }
    factor * 10_000.0
}

/// A whole number of steps with the rounding of the machine taken off: six
/// steps of 1.2 metres come out as 7.2 and not as 7.199999999999999.
fn clean(value: f64, factor: f64) -> f64 {
    let scaled = value * factor;
    if !scaled.is_finite() {
        return value;
    }
    scaled.round() / factor
}

/// Whether an offset crosses over the centre of a curve.
pub(crate) fn crosses_over(offset: f64, curvature: f64) -> bool {
    if curvature > 0.0 {
        // Turning left: the centre is on the left, so an offset further left
        // than the radius is past it.
        offset <= -1.0 / curvature
    } else if curvature < 0.0 {
        // Turning right: the centre is on the right.
        offset >= 1.0 / -curvature
    } else {
        false
    }
}

/// The angle the text of a label is turned by: the direction of the road,
/// but never upside down.
pub fn text_rotation(direction: [f64; 2]) -> f64 {
    let mut angle = heading_of(direction);
    if angle > 90.0 {
        angle -= 180.0;
    }
    if angle < -90.0 {
        angle += 180.0;
    }
    angle
}

/// The points of the grid that are on the ground, and inside the boundary
/// when there is one.
pub(crate) fn grid_points(
    difference: &Difference,
    settings: &GridSettings,
    labels: Option<&mut Vec<Label>>,
) -> Result<usize, Error> {
    if !(settings.spacing_east > 0.0 && settings.spacing_east.is_finite()) {
        return Err(Error::Settings("the east spacing must be a positive number".into()));
    }
    if !(settings.spacing_north > 0.0 && settings.spacing_north.is_finite()) {
        return Err(Error::Settings("the north spacing must be a positive number".into()));
    }
    if !settings.rotation_deg.is_finite() {
        return Err(Error::Settings("the rotation must be a number of degrees".into()));
    }
    let Some(bounds) = difference.bounds() else {
        return Ok(0);
    };
    let easting = turn([1.0, 0.0], settings.rotation_deg);
    let northing = turn([0.0, 1.0], settings.rotation_deg);
    let origin = [settings.origin_east, settings.origin_north];
    // The corners of the ground, in the grid's own coordinates.
    let corners = [
        [bounds[0], bounds[1]],
        [bounds[2], bounds[1]],
        [bounds[2], bounds[3]],
        [bounds[0], bounds[3]],
    ];
    let local: Vec<[f64; 2]> = corners
        .iter()
        .map(|c| {
            let d = [c[0] - origin[0], c[1] - origin[1]];
            [d[0] * easting[0] + d[1] * easting[1], d[0] * northing[0] + d[1] * northing[1]]
        })
        .collect();
    let u_min = local.iter().fold(f64::MAX, |m, c| m.min(c[0]));
    let u_max = local.iter().fold(f64::MIN, |m, c| m.max(c[0]));
    let v_min = local.iter().fold(f64::MAX, |m, c| m.min(c[1]));
    let v_max = local.iter().fold(f64::MIN, |m, c| m.max(c[1]));
    let from = [
        (u_min / settings.spacing_east).floor(),
        (v_min / settings.spacing_north).floor(),
    ];
    let to = [
        (u_max / settings.spacing_east).ceil(),
        (v_max / settings.spacing_north).ceil(),
    ];
    // The numbers have to fit in the machine before the grid is counted.
    for k in 0..2 {
        if !from[k].is_finite() || !to[k].is_finite() || from[k].abs() > MAX_INDEX || to[k].abs() > MAX_INDEX {
            return Err(too_big("the grid spacing is too small to work with"));
        }
    }
    let columns = to[0] - from[0] + 1.0;
    let rows = to[1] - from[1] + 1.0;
    if columns * rows > MAX_LABELS as f64 {
        return Err(too_many(columns * rows));
    }
    let from = [from[0] as i64, from[1] as i64];
    let to = [to[0] as i64, to[1] as i64];
    let elevations = difference.elevations();
    let mut found: Vec<Label> = Vec::new();
    let mut count = 0;
    for i in from[0]..=to[0] {
        for j in from[1]..=to[1] {
            let u = i as f64 * settings.spacing_east;
            let v = j as f64 * settings.spacing_north;
            let east = origin[0] + u * easting[0] + v * northing[0];
            let north = origin[1] + u * easting[1] + v * northing[1];
            if elevations.at(east, north).is_none() {
                continue;
            }
            if let Some(boundary) = &settings.boundary {
                if !point_in_polygon(Vector2::new(east, north), boundary) {
                    continue;
                }
            }
            count += 1;
            if labels.is_none() {
                continue;
            }
            found.push(Label {
                chainage: None,
                offset: None,
                east,
                north,
                direction: None,
                rotation_deg: settings.rotation_deg,
            });
        }
    }
    found.sort_by(|a, b| {
        a.north
            .partial_cmp(&b.north)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.east.partial_cmp(&b.east).unwrap_or(std::cmp::Ordering::Equal))
    });
    if let Some(out) = labels {
        out.extend(found);
    }
    Ok(count)
}

/// The refusal of a setting that would give too many labels.
pub(crate) fn too_many(count: impl std::fmt::Display) -> Error {
    Error::Settings(format!("that spacing would give {count} labels, which is more than the {MAX_LABELS} allowed"))
}

/// The refusal of a setting whose numbers do not fit in the machine.
pub(crate) fn too_big(message: &str) -> Error {
    Error::Settings(message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::cutfill::alignment::RoadPoint;
    use crate::modules::civil::cutfill::test_support::{flat_tin, Arc, StraightAndArc};
    use ocs_survey::conform::string::{DesignString, Vertex};

    const EAST: f64 = 500_000.0;
    const NORTH: f64 = 6_900_000.0;

    /// A flat surface twenty metres square.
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

    fn grid(spacing: f64) -> GridSettings {
        GridSettings {
            spacing_east: spacing,
            spacing_north: spacing,
            rotation_deg: 0.0,
            origin_east: EAST,
            origin_north: NORTH,
            boundary: None,
        }
    }

    #[test]
    fn the_labels_of_a_grid_land_on_the_grid() {
        let labels = labels_grid(&ground(), &grid(10.0)).unwrap();
        assert_eq!(labels.len(), 9);
        for label in &labels {
            let e = (label.east - EAST) / 10.0;
            let n = (label.north - NORTH) / 10.0;
            assert!((e - e.round()).abs() < 1e-9, "{label:?}");
            assert!((n - n.round()).abs() < 1e-9, "{label:?}");
        }
    }

    #[test]
    fn a_turned_grid_is_turned() {
        let mut settings = grid(10.0);
        settings.rotation_deg = 90.0;
        settings.origin_east = EAST;
        settings.origin_north = NORTH;
        let labels = labels_grid(&ground(), &settings).unwrap();
        assert_eq!(labels.len(), 9);
        // A quarter turn puts the grid's own eastings up the north, so the
        // round coordinates are the grid's and not the drawing's.
        let easting = turn([1.0, 0.0], 90.0);
        let northing = turn([0.0, 1.0], 90.0);
        for label in &labels {
            let d = [label.east - EAST, label.north - NORTH];
            let u = d[0] * easting[0] + d[1] * easting[1];
            let v = d[0] * northing[0] + d[1] * northing[1];
            assert!((u / 10.0 - (u / 10.0).round()).abs() < 1e-9, "{label:?}");
            assert!((v / 10.0 - (v / 10.0).round()).abs() < 1e-9, "{label:?}");
        }
        assert!((labels[0].rotation_deg - 90.0).abs() < 1e-9);
    }

    #[test]
    fn the_labels_are_only_where_the_ground_is() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST + 5.0, NORTH, 2, 2, 10.0, 10.0, 110.0);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let mut settings = grid(10.0);
        settings.origin_east = EAST - 10.0;
        settings.origin_north = NORTH;
        let labels = labels_grid(&difference, &settings).unwrap();
        // Only the part where the two surfaces overlap.
        assert!(labels.len() < 9, "{:?}", labels.len());
        for label in &labels {
            assert!(label.east >= EAST + 5.0 - 1e-9, "{label:?}");
        }
    }

    #[test]
    fn a_boundary_keeps_the_labels_inside() {
        let mut settings = grid(10.0);
        settings.boundary = Some(vec![
            Vector2::new(EAST + 5.0, NORTH),
            Vector2::new(EAST + 15.0, NORTH),
            Vector2::new(EAST + 15.0, NORTH + 10.0),
            Vector2::new(EAST + 5.0, NORTH + 10.0),
        ]);
        let labels = labels_grid(&ground(), &settings).unwrap();
        assert_eq!(labels.len(), 2);
        for label in &labels {
            assert!(label.east >= EAST + 5.0 - 1e-9 && label.east <= EAST + 15.0 + 1e-9, "{label:?}");
        }
    }

    #[test]
    fn a_silly_spacing_is_refused_rather_than_tried() {
        let error = labels_grid(&ground(), &grid(0.0001)).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn a_spacing_of_zero_is_refused() {
        let error = labels_grid(&ground(), &grid(0.0)).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn the_labels_of_a_road_are_at_round_chainages_and_offsets() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 100.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 3.5, width: 7.0 },
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        assert_eq!(out.crossed_over, 0);
        // Ten chainages inside the road, five offsets each.
        assert_eq!(out.labels.len(), 50);
        for label in &out.labels {
            let chainage = label.chainage.unwrap();
            assert!((chainage / 100.0 - (chainage / 100.0).round()).abs() < 1e-9, "{label:?}");
            let offset = label.offset.unwrap();
            assert!((offset / 3.5 - (offset / 3.5).round()).abs() < 1e-9, "{label:?}");
            assert!(offset.abs() <= 7.0 + 1e-9);
        }
    }

    #[test]
    fn the_left_of_the_road_is_negative() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 100.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::List(vec![-7.0, -3.5, 0.0, 3.5, 7.0]),
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        // On the straight the road runs east, so the left is north.
        let offsets: Vec<f64> = out
            .labels
            .iter()
            .filter(|l| l.chainage == Some(0.0))
            .map(|l| l.offset.unwrap())
            .collect();
        assert_eq!(offsets, vec![-7.0, -3.5, 0.0, 3.5, 7.0]);
        for label in out.labels.iter().filter(|l| l.chainage == Some(0.0)) {
            // The road runs east, so the right of it is south: a positive
            // offset is to the south and a negative one to the north.
            let offset = label.offset.unwrap();
            assert!((label.north - (NORTH - offset)).abs() < 1e-9, "{label:?}");
            assert!((label.east - EAST).abs() < 1e-9, "{label:?}");
        }
    }

    #[test]
    fn the_offsets_past_the_radius_of_a_tight_curve_are_left_out() {
        // A circle five metres across turning left: the offsets five metres
        // to the left and more are past its centre.
        let road = StraightAndArc::new(EAST, NORTH, 0.0, 5.0, 180.0, 0.0);
        let settings = RoadSettings {
            chainage_spacing: 5.0,
            chainage_start: 5.0,
            chainage_end: 10.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 5.0, width: 10.0 },
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        assert!(out.crossed_over > 0, "{:?}", out.crossed_over);
        for label in &out.labels {
            assert!(label.offset.unwrap() > -5.0, "{label:?}");
        }
    }

    #[test]
    fn the_offsets_past_the_centre_of_a_curve_are_left_out_at_its_ends() {
        // A circle ten metres across turning left: the offsets ten metres to
        // the left and more are past its centre. The first and the last
        // chainage are no different from the others.
        let road = Arc::new(EAST, NORTH, 10.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 25.0,
            chainage_start: 0.0,
            chainage_end: 100.0,
            boundary: None,
            offsets: Offsets::List(vec![-12.0, -3.5, 0.0, 3.5, 12.0]),
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        // Five chainages, and at each of them the offset past the centre.
        assert_eq!(out.crossed_over, 5, "{:?}", out.crossed_over);
        assert_eq!(out.labels.len(), 20, "{:?}", out.labels.len());
        for label in &out.labels {
            assert!(label.offset.unwrap() > -10.0, "{label:?}");
        }
    }

    #[test]
    fn the_labels_of_a_road_are_only_where_the_ground_is() {
        // The road runs off the small ground, and the labels off it are
        // left out.
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 100.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            offsets: Offsets::List(vec![0.0]),
            boundary: None,
        };
        let out = labels_road(&ground(), &road, &settings).unwrap();
        assert!(out.labels.len() < 10, "{:?}", out.labels.len());
        for label in &out.labels {
            assert!(label.east >= EAST - 1e-9 && label.east <= EAST + 20.0 + 1e-9, "{label:?}");
            assert!(label.north >= NORTH - 1e-9 && label.north <= NORTH + 20.0 + 1e-9, "{label:?}");
        }
    }

    #[test]
    fn a_boundary_keeps_the_labels_of_a_road_inside() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let mut settings = RoadSettings {
            chainage_spacing: 100.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            offsets: Offsets::List(vec![0.0]),
            boundary: None,
        };
        let all = labels_road(&road_ground(), &road, &settings).unwrap();
        settings.boundary = Some(vec![
            Vector2::new(EAST, NORTH),
            Vector2::new(EAST + 40.0, NORTH),
            Vector2::new(EAST + 40.0, NORTH + 20.0),
            Vector2::new(EAST, NORTH + 20.0),
        ]);
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        assert!(out.labels.len() < all.labels.len(), "{:?}", out.labels.len());
        for label in &out.labels {
            assert!(label.east <= EAST + 40.0 + 1e-9, "{label:?}");
            assert!(label.north <= NORTH + 20.0 + 1e-9, "{label:?}");
        }
    }

    #[test]
    fn the_text_of_a_road_label_is_never_upside_down() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 50.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::List(vec![0.0]),
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        for label in &out.labels {
            assert!(label.rotation_deg > -90.0 && label.rotation_deg <= 90.0, "{label:?}");
        }
    }

    #[test]
    fn a_chainage_spacing_of_zero_is_refused() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 0.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::List(vec![0.0]),
        };
        let error = labels_road(&road_ground(), &road, &settings).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }
    #[test]
    fn the_programs_own_alignment_can_be_used() {
        let vertices = vec![
            Vertex { east: EAST, north: NORTH, level: 100.0, bulge: 0.0 },
            Vertex { east: EAST + 100.0, north: NORTH, level: 100.0, bulge: 0.5 },
            Vertex { east: EAST + 200.0, north: NORTH + 100.0, level: 100.0, bulge: 0.0 },
        ];
        let road = DesignString::new(&vertices, false).expect("the string is good");
        let settings = RoadSettings {
            chainage_spacing: 50.0,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::List(vec![-5.0, 0.0, 5.0]),
        };
        let out = labels_road(&road_ground(), &road, &settings).expect("the labels are good");
        assert!(!out.labels.is_empty());
        // The label on the centreline at the start is on the straight, which
        // runs east.
        let first = out
            .labels
            .iter()
            .find(|l| l.chainage == Some(0.0) && l.offset == Some(0.0))
            .expect("there is a label at the start");
        assert!((first.east - EAST).abs() < 1e-6, "{first:?}");
        assert!((first.north - NORTH).abs() < 1e-6, "{first:?}");
        // The last one is past the bend.
        let last = out.labels.last().expect("there are labels");
        assert!(last.chainage.unwrap() > 100.0, "{last:?}");
    }

    #[test]
    fn the_last_offset_is_not_lost_to_the_rounding_of_the_machine() {
        // Three steps of a tenth of a metre: dividing the width by the
        // spacing gives 2.9999999999999996, and the offset at the width was
        // lost.
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 50.0,
            chainage_start: 0.0,
            chainage_end: 0.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 0.1, width: 0.3 },
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        let offsets: Vec<f64> = out.labels.iter().map(|l| l.offset.unwrap()).collect();
        assert_eq!(offsets, vec![-0.3, -0.2, -0.1, 0.0, 0.1, 0.2, 0.3]);
    }

    #[test]
    fn an_offset_is_the_number_that_was_asked_for() {
        // Six steps of 1.2 metres is 7.2, and not 7.199999999999999.
        let out = offsets(&Offsets::Even { spacing: 1.2, width: 7.2 }).unwrap();
        assert_eq!(*out.last().unwrap(), 7.2);
        assert_eq!(out.first().unwrap(), &-7.2);
    }

    #[test]
    fn the_last_chainage_is_not_lost_to_the_rounding_of_the_machine() {
        // Every tenth of a metre to three tenths: four places, not three.
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 0.1,
            chainage_start: 0.0,
            chainage_end: 0.3,
            boundary: None,
            offsets: Offsets::List(vec![0.0]),
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        let chainages: Vec<f64> = out.labels.iter().map(|l| l.chainage.unwrap()).collect();
        assert_eq!(chainages, vec![0.0, 0.1, 0.2, 0.3]);
    }

    /// A straight line as long as it is told to be.
    struct LongLine {
        end: f64,
    }

    impl Alignment for LongLine {
        fn start(&self) -> f64 {
            0.0
        }

        fn end(&self) -> f64 {
            self.end
        }

        fn at(&self, chainage: f64) -> Option<RoadPoint> {
            if !(0.0..=self.end).contains(&chainage) {
                return None;
            }
            Some(RoadPoint { east: EAST + chainage, north: NORTH, direction: [1.0, 0.0] })
        }
    }

    #[test]
    fn a_silly_offset_spacing_is_refused_before_anything_is_made() {
        // A spacing of a femto-metre to a width of a kilometre would give
        // two billion offsets.
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 50.0,
            chainage_start: 0.0,
            chainage_end: 100.0,
            boundary: None,
            offsets: Offsets::Even { spacing: 1e-15, width: 1000.0 },
        };
        let error = labels_road(&road_ground(), &road, &settings).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn a_chainage_range_too_big_to_count_is_refused() {
        // A line a million million metres long with a spacing of a millionth
        // of a metre: the count of the chainages does not fit in the
        // machine.
        let road = LongLine { end: 1e18 };
        let settings = RoadSettings {
            chainage_spacing: 1e-6,
            chainage_start: 0.0,
            chainage_end: 1e18,
            boundary: None,
            offsets: Offsets::List(vec![0.0]),
        };
        let error = labels_road(&road_ground(), &road, &settings).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn a_grid_spacing_too_small_to_count_is_refused() {
        let error = labels_grid(&ground(), &grid(1e-300)).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }

    #[test]
    fn every_chainage_is_inside_the_alignment() {
        let road = StraightAndArc::new(EAST, NORTH, 100.0, 500.0, 90.0, 100.0);
        let settings = RoadSettings {
            chainage_spacing: 0.1,
            chainage_start: 0.0,
            chainage_end: 1000.0,
            boundary: None,
            offsets: Offsets::List(vec![0.0]),
        };
        let out = labels_road(&road_ground(), &road, &settings).unwrap();
        assert!(!out.labels.is_empty());
        for label in &out.labels {
            let chainage = label.chainage.unwrap();
            assert!(chainage >= road.start() && chainage <= road.end(), "{label:?}");
            // The alignment knows the place at that chainage.
            assert!(road.at(chainage).is_some(), "{label:?}");
        }
    }
}
