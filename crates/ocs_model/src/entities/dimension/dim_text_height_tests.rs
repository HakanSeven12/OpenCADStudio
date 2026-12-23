// The text of a linear or aligned dimension stands at the height its line is
// drawn at, whatever plane the point that places the line was picked on
// (#5493).
use super::build::{aligned::aligned_dimension_entity, linear::linear_dimension_entity};
use super::*;
use document::EntityType;
use glam::DVec3;

fn text_z(dim: &Dimension) -> f64 {
    dimension_text_pos_f64(dim, None, 2.5, 1.0, None).z
}

fn dimension(entity: EntityType) -> Dimension {
    match entity {
        EntityType::Dimension(dim) => *dim,
        other => panic!("not a dimension: {other:?}"),
    }
}

#[test]
fn an_aligned_dimension_placed_from_the_ground_stays_at_its_points_height() {
    let dim = dimension(aligned_dimension_entity(
        DVec3::new(0.0, 30.0, 10.0),
        DVec3::new(20.0, 40.0, 10.0),
        DVec3::new(5.0, 45.0, 0.0),
        None,
    ));
    assert!((dim.base().definition_point.z - 10.0).abs() < 1e-9);
    assert!((text_z(&dim) - 10.0).abs() < 1e-9);
}

#[test]
fn a_dimension_already_stored_with_its_line_point_on_the_ground_reads_at_its_line() {
    let mut aligned =
        DimensionAligned::new(Vector3::new(0.0, 0.0, 10.0), Vector3::new(20.0, 0.0, 10.0));
    aligned.definition_point = Vector3::new(5.0, 8.0, 0.0);
    assert!((text_z(&Dimension::Aligned(aligned)) - 10.0).abs() < 1e-9);

    let mut linear =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 10.0), Vector3::new(20.0, 0.0, 10.0));
    linear.definition_point = Vector3::new(5.0, 8.0, 0.0);
    assert!((text_z(&Dimension::Linear(linear)) - 10.0).abs() < 1e-9);
}

#[test]
fn text_between_points_of_two_heights_stands_on_the_sloping_line() {
    let dim = dimension(linear_dimension_entity(
        DVec3::new(0.0, 0.0, 10.0),
        DVec3::new(20.0, 0.0, 0.0),
        DVec3::new(10.0, 8.0, 0.0),
        DVec3::X,
        None,
    ));
    assert!((text_z(&dim) - 5.0).abs() < 1e-9);
}
