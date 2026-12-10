//! An OLE frame stores four corners: the upper-left and lower-right ones as
//! entity fields and the upper-right and lower-left ones in its frame header.
//! Other programs place the picture from all four, so every edit must keep
//! them a rectangle (#4641).

use document::entities::{Ole2Frame, OleFrameEnvelope};
use document::Vector3;

use super::*;
use crate::entities::object::GripApply;
use crate::entities::transform::EntityTransform;

/// A 40 x 30 frame with its upper-left corner at (10, 50, 2), as a file holds it.
fn frame() -> Ole2Frame {
    let mut ole = Ole2Frame::new();
    ole.upper_left_corner = Vector3::new(10.0, 50.0, 2.0);
    ole.lower_right_corner = Vector3::new(50.0, 20.0, 2.0);
    ole.envelope = OleFrameEnvelope::Geometry {
        marker: 0x5581,
        upper_right: Vector3::new(50.0, 50.0, 2.0),
        lower_left: Vector3::new(10.0, 20.0, 2.0),
        extension_records: Vec::new(),
    };
    ole
}

/// The header's upper-right and lower-left corners.
fn header_corners(ole: &Ole2Frame) -> (Vector3, Vector3) {
    match &ole.envelope {
        OleFrameEnvelope::Geometry {
            upper_right,
            lower_left,
            ..
        } => (*upper_right, *lower_left),
        other => panic!("frame header lost: {other:?}"),
    }
}

/// Asserts the four corners are the rectangle `(x0, y0)`-`(x1, y1)` at `z`.
fn assert_rectangle(ole: &Ole2Frame, x0: f64, y0: f64, x1: f64, y1: f64, z: f64) {
    let (upper_right, lower_left) = header_corners(ole);
    let close = |a: Vector3, b: Vector3| (a - b).length() < 1e-9;
    let expected = [
        ("upper-left", ole.upper_left_corner, Vector3::new(x0, y1, z)),
        ("upper-right", upper_right, Vector3::new(x1, y1, z)),
        (
            "lower-right",
            ole.lower_right_corner,
            Vector3::new(x1, y0, z),
        ),
        ("lower-left", lower_left, Vector3::new(x0, y0, z)),
    ];
    for (name, got, want) in expected {
        assert!(
            close(got, want),
            "{name} corner is {got:?}, expected {want:?}"
        );
    }
}

#[test]
fn moving_a_frame_moves_all_four_corners() {
    let mut ole = frame();
    apply_transform(
        &mut ole,
        &EntityTransform::Translate(glam::DVec3::new(5.0, -7.0, 1.0)),
    );
    assert_rectangle(&ole, 15.0, 13.0, 55.0, 43.0, 3.0);
}

#[test]
fn scaling_a_frame_scales_all_four_corners() {
    let mut ole = frame();
    apply_transform(
        &mut ole,
        &EntityTransform::Scale {
            center: glam::DVec3::new(10.0, 20.0, 2.0),
            factor: 2.0,
        },
    );
    assert_rectangle(&ole, 10.0, 20.0, 90.0, 80.0, 2.0);
}

#[test]
fn dragging_a_corner_grip_keeps_a_rectangle() {
    let mut ole = frame();
    apply_grip(
        &mut ole,
        1,
        GripApply::Absolute(glam::DVec3::new(70.0, 0.0, 2.0)),
    );
    assert_rectangle(&ole, 10.0, 0.0, 70.0, 50.0, 2.0);

    let mut ole = frame();
    apply_grip(
        &mut ole,
        0,
        GripApply::Absolute(glam::DVec3::new(0.0, 60.0, 2.0)),
    );
    assert_rectangle(&ole, 0.0, 20.0, 50.0, 60.0, 2.0);
}

#[test]
fn dragging_the_center_grip_moves_all_four_corners() {
    let mut ole = frame();
    apply_grip(
        &mut ole,
        2,
        GripApply::Translate(glam::DVec3::new(-4.0, 6.0, 0.0)),
    );
    assert_rectangle(&ole, 6.0, 26.0, 46.0, 56.0, 2.0);
}

#[test]
fn position_and_size_properties_keep_a_rectangle() {
    let mut ole = frame();
    apply_geom_prop(&mut ole, "ole_x", "100");
    assert_rectangle(&ole, 100.0, 20.0, 140.0, 50.0, 2.0);
    apply_geom_prop(&mut ole, "ole_y", "-10");
    assert_rectangle(&ole, 100.0, -10.0, 140.0, 20.0, 2.0);
    apply_geom_prop(&mut ole, "ole_width", "60");
    assert_rectangle(&ole, 100.0, -10.0, 160.0, 20.0, 2.0);
    apply_geom_prop(&mut ole, "ole_height", "10");
    assert_rectangle(&ole, 100.0, 10.0, 160.0, 20.0, 2.0);
    apply_geom_prop(&mut ole, "ole_z", "5");
    assert_rectangle(&ole, 100.0, 10.0, 160.0, 20.0, 5.0);
}

#[test]
fn set_size_keeps_a_rectangle() {
    let mut ole = frame();
    set_size(&mut ole, 20.0, 10.0);
    assert_rectangle(&ole, 10.0, 40.0, 30.0, 50.0, 2.0);
}
