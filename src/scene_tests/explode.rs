use crate::scene::explode::*;
use document::entities::DimensionLinear;
use ocs_geom::geom2d::normalize_angle as norm_angle;
use document::entities::EntityCommon;
use document::entities::{
    Arc as ArcEnt, AttributeDefinition, AttributeEntity, Block, BlockEnd, Circle as CircleEnt,
    Dimension, Line as LineEnt, LwPolyline, MLine, Text,
};
use document::entities::{Polyline, Polyline2D};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use crate::entities::transform::WorkingPlane;
use crate::entities::curve::lwpolyline_world_xy;
use glam::DVec3;

/// EXPLODE of a linear dimension in a working plane off world Z leaves
/// its lines in that plane. Turned 90° about X, the dimension has to
/// explode into the same lines turned with it; its offset, now along Z,
/// used to be read in world XY only.
#[test]
fn exploding_a_linear_dimension_off_world_z_keeps_its_plane() {
    use crate::command::EntityTransform;
    let doc = Document::new();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    let flat = Dimension::Linear(d);
    let turn = glam::DQuat::from_axis_angle(DVec3::X, std::f64::consts::FRAC_PI_2);
    let expected: Vec<(DVec3, DVec3)> = exploded_segments(&flat, &doc)
        .into_iter()
        .map(|(a, b)| (turn * a, turn * b))
        .collect();
    assert!(!expected.is_empty(), "the dimension explodes into no lines");

    let mut turned = EntityType::Dimension(Box::new(flat));
    crate::entities::dispatch::apply_transform(
        &mut turned,
        &EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::X,
            angle_rad: std::f64::consts::FRAC_PI_2,
        },
    );
    let EntityType::Dimension(turned) = turned else {
        panic!("dimension expected");
    };
    let lines = exploded_segments(&turned, &doc);
    assert_eq!(lines.len(), expected.len(), "line count");
    for (index, (got, want)) in lines.iter().zip(&expected).enumerate() {
        assert!(
            got.0.abs_diff_eq(want.0, 1e-9) && got.1.abs_diff_eq(want.1, 1e-9),
            "line {index}: expected {want:?}, got {got:?}"
        );
    }
}

/// The line segments EXPLODE turns the dimension into.
fn exploded_segments(dim: &Dimension, doc: &Document) -> Vec<(DVec3, DVec3)> {
    let point = |v: Vector3| DVec3::new(v.x, v.y, v.z);
    explode_dimension(dim, doc)
        .into_iter()
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some((point(line.start), point(line.end))),
            _ => None,
        })
        .collect()
}
