//! The shape of an ordinate dimension's leader.
use super::*;

use document::tables::DimStyle as DimStyleRecord;

// An arrow size of 2.5 gives a dogleg of 5; the extension offset is 0.625.
fn drawing() -> Document {
    let mut doc = Document::default();
    let mut style = DimStyleRecord::new("Ordinates");
    style.dimtxt = 2.5;
    style.dimasz = 2.5;
    style.dimgap = 0.625;
    style.dimexo = 0.625;
    style.dimtad = 0;
    doc.dim_styles.add(style).unwrap();
    doc
}

fn turn(point: (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (point.0 * cos - point.1 * sin, point.0 * sin + point.1 * cos)
}

/// The corners of the leader OCS draws for an ordinate read in a UCS turned
/// by `ucs_degrees`, given in that UCS. With DIMTAD 0 the leader stops at its
/// end, so the extension lines are the leader alone.
fn leader(feature: (f64, f64), end: (f64, f64), is_x: bool, ucs_degrees: f64) -> Vec<(f64, f64)> {
    let doc = drawing();
    let feature = turn(feature, ucs_degrees);
    let end = turn(end, ucs_degrees);
    let mut dimension = DimensionOrdinate::new(
        Vector3::new(feature.0, feature.1, 0.0),
        Vector3::new(end.0, end.1, 0.0),
        is_x,
    );
    dimension.base.style_name = "Ordinates".to_string();
    dimension.base.horizontal_direction = -ucs_degrees.to_radians();
    let dimension = Dimension::Ordinate(dimension);
    let geometry = baked_dimension_geometry(
        &dimension,
        &doc,
        1.0,
        &ArrowKind::None,
        &ArrowKind::None,
        1.0,
    );
    let mut corners: Vec<(f64, f64)> = Vec::new();
    for point in geometry
        .ext_lines
        .iter()
        .filter(|point| point.iter().all(|value| value.is_finite()))
    {
        let world = (
            geometry.origin.x + point[0] as f64,
            geometry.origin.y + point[1] as f64,
        );
        let corner = turn(world, -ucs_degrees);
        let repeated = corners.last().is_some_and(|last| {
            (last.0 - corner.0).abs() < 1.0e-4 && (last.1 - corner.1).abs() < 1.0e-4
        });
        if !repeated {
            corners.push(corner);
        }
    }
    corners
}

fn assert_leader(actual: Vec<(f64, f64)>, expected: [(f64, f64); 4], what: &str) {
    let matches = actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a.0 - e.0).abs() < 1.0e-3 && (a.1 - e.1).abs() < 1.0e-3);
    let shown: Vec<String> = actual
        .iter()
        .map(|(x, y)| format!("({x:.3}, {y:.3})"))
        .collect();
    assert!(
        matches,
        "{what}: leader {}, expected {expected:?}",
        shown.join(" ")
    );
}

#[test]
fn x_ordinate_in_line_with_its_feature_is_straight() {
    assert_leader(
        leader((10.0, 10.0), (10.0, -20.0), true, 0.0),
        [(10.0, 9.375), (10.0, -10.0), (10.0, -15.0), (10.0, -20.0)],
        "X ordinate in line",
    );
}

#[test]
fn y_ordinate_in_line_with_its_feature_is_straight() {
    assert_leader(
        leader((70.0, 40.0), (100.0, 40.0), false, 0.0),
        [(70.625, 40.0), (90.0, 40.0), (95.0, 40.0), (100.0, 40.0)],
        "Y ordinate in line",
    );
}

#[test]
fn offset_x_ordinate_ends_on_a_leg_along_its_axis() {
    assert_leader(
        leader((30.0, 10.0), (40.0, -20.0), true, 0.0),
        [(30.0, 9.375), (30.0, -10.0), (40.0, -15.0), (40.0, -20.0)],
        "X ordinate offset to the right",
    );
    assert_leader(
        leader((50.0, 10.0), (48.0, -20.0), true, 0.0),
        [(50.0, 9.375), (50.0, -10.0), (48.0, -15.0), (48.0, -20.0)],
        "X ordinate offset to the left",
    );
}

#[test]
fn offset_y_ordinate_ends_on_a_leg_along_its_axis() {
    assert_leader(
        leader((10.0, 30.0), (-20.0, 40.0), false, 0.0),
        [(9.375, 30.0), (-10.0, 30.0), (-15.0, 40.0), (-20.0, 40.0)],
        "Y ordinate offset upwards",
    );
}

#[test]
fn offset_ordinate_in_a_turned_ucs_ends_along_that_ucs() {
    assert_leader(
        leader((30.0, 10.0), (40.0, -20.0), true, 30.0),
        [(30.0, 9.375), (30.0, -10.0), (40.0, -15.0), (40.0, -20.0)],
        "X ordinate in UCS 30",
    );
}
