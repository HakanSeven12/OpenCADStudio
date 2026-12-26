use super::run::miss_and_step;
use super::types::*;
use crate::cloud::Pose;
use crate::math::{Mat3, Vec3};

/// The step the fit takes must be the step the miss really takes.
///
/// The miss of the plane to plane measure is measured along the mean of
/// the two normals, and the normal of the scan to place turns with the
/// pose that is being fitted: the step has to know that, or the fit
/// takes steps in the wrong direction and stops early.
#[test]
fn the_step_follows_the_miss() {
    let pose = Pose {
        rotation: Mat3::rot_z(0.3).mul(&Mat3::rot_x(0.05)),
        shift: Vec3::new(1.0, 2.0, 3.0),
    };
    let local = Vec3::new(4.0, -1.0, 0.5);
    let local_normal = Vec3::new(0.2, 0.3, 0.9).normalize();
    let target = Vec3::new(5.1, 1.05, 3.4);
    let target_normal = Vec3::new(0.0, 0.0, 1.0);
    let step = 1e-5;
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    for free in [true, false] {
        for mean in [false, true] {
            for scale in [1.0, 0.9996] {
                let layout = Layout {
                    free_level: free,
                    with_scale: true,
                };
                let (_miss, jac) = miss_and_step(
                    layout,
                    pose,
                    scale,
                    local,
                    local_normal,
                    target,
                    target_normal,
                    mean,
                );
                let at = |pose: Pose, scale: f64| {
                    miss_and_step(
                        layout,
                        pose,
                        scale,
                        local,
                        local_normal,
                        target,
                        target_normal,
                        mean,
                    )
                    .0
                };
                // the shift
                for (axis, direction) in axes.iter().enumerate() {
                    let mut up = pose;
                    up.shift += *direction * step;
                    let mut down = pose;
                    down.shift -= *direction * step;
                    let got = (at(up, scale) - at(down, scale)) / (2.0 * step);
                    assert!(
                        (got - jac[axis]).abs() < 1e-6 * (1.0 + jac[axis].abs()),
                        "the shift {axis}: the step says {} but the miss gives {got}",
                        jac[axis]
                    );
                }
                // the turn
                for (axis, direction) in axes.iter().enumerate() {
                    if !free && axis != 2 {
                        continue;
                    }
                    let turn = *direction * step;
                    let mut up = pose;
                    up.rotation = if free {
                        Mat3::from_rotation_vector(turn).mul(&pose.rotation)
                    } else {
                        Mat3::rot_z(turn.z).mul(&pose.rotation)
                    };
                    let mut down = pose;
                    down.rotation = if free {
                        Mat3::from_rotation_vector(-turn).mul(&pose.rotation)
                    } else {
                        Mat3::rot_z(-turn.z).mul(&pose.rotation)
                    };
                    let got = (at(up, scale) - at(down, scale)) / (2.0 * step);
                    let column = if free { 3 + axis } else { 3 };
                    assert!(
                        (got - jac[column]).abs() < 1e-6 * (1.0 + jac[column].abs()),
                        "the turn {axis}: the step says {} but the miss gives {got}",
                        jac[column]
                    );
                }
                // the scale
                let column = layout.scale_at().expect("the scale is a parameter");
                let got = (at(pose, scale + step) - at(pose, scale - step)) / (2.0 * step);
                assert!(
                    (got - jac[column]).abs() < 1e-6 * (1.0 + jac[column].abs()),
                    "the scale: the step says {} but the miss gives {got}",
                    jac[column]
                );
            }
        }
    }
}

fn loose(direction: Vec3) -> WeakDirection {
    WeakDirection { slide: true, direction: direction.normalize(), accuracy: 1.0, along_overlap: None }
}

/// A bearing is counted from north towards east, and a line has two ends.
#[test]
fn a_loose_direction_is_named_by_its_bearing() {
    let bearing = |east: f64, north: f64| loose(Vec3::new(east, north, 0.0)).bearing().to_degrees();
    let (sin, cos) = 60f64.to_radians().sin_cos();
    assert!((bearing(sin, cos) - 60.0).abs() < 1e-9);
    assert!((bearing(-sin, -cos) - 60.0).abs() < 1e-9);
    assert!((bearing(-sin, cos) - 120.0).abs() < 1e-9);
    assert!(loose(Vec3::new(sin, cos, 0.0)).to_string().contains("60 degrees from the north"));
    assert_eq!(loose(Vec3::new(sin, cos, 0.0)).along_axis(), None);
    assert_eq!(loose(Vec3::new(0.02, -1.0, 0.0)).along_axis(), Some(WorldAxis::North));
    assert_eq!(loose(Vec3::X).along_axis(), Some(WorldAxis::East));
    assert_eq!(loose(Vec3::Z).along_axis(), Some(WorldAxis::Up));
}
