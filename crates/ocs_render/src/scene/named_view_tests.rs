//! A saved view comes back as it was, whichever way it looks.

use super::*;
use glam::{DVec3, Quat, Vec3};

/// Every view comes back as it was saved, level or turned about its axis. One
/// that was neither a plan nor turned came back turned.
#[test]
fn a_named_view_comes_back_as_it_was_saved() {
    let iso = view::camera::yaw_pitch_to_quat(-0.25 * std::f32::consts::PI, 0.6155, 0.0);
    let views = [
        ("plan", Quat::IDENTITY),
        ("turned plan", Quat::from_rotation_z(0.4)),
        ("below", Quat::from_rotation_x(std::f32::consts::PI)),
        ("front", Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        ("left", view::camera::yaw_pitch_to_quat(-std::f32::consts::FRAC_PI_2, 0.0, 0.0)),
        ("back", view::camera::yaw_pitch_to_quat(std::f32::consts::PI, 0.0, 0.0)),
        ("isometric", iso),
        ("turned isometric", iso * Quat::from_rotation_z(-2.5)),
    ];
    for (name, rotation) in views {
        let mut scene = Scene::new();
        let (target, distance) = (DVec3::new(500_000.0, 4_000_000.0, 12.0), 80.0);
        {
            let mut camera = scene.view_state.camera.borrow_mut();
            (camera.rotation, camera.target, camera.distance) = (rotation, target, distance);
        }
        let saved = scene.current_as_named_view(name);
        assert_eq!(saved.twist_angle != 0.0, name.starts_with("turned"), "{name}");
        {
            let mut camera = scene.view_state.camera.borrow_mut();
            (camera.rotation, camera.target) = (Quat::from_rotation_y(1.0), DVec3::ZERO);
        }
        scene.restore_named_view(&saved);
        let camera = scene.view_state.camera.borrow();
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            let off = (camera.rotation * axis).distance(rotation * axis);
            assert!(off < 1e-5, "{name}: {axis} is {off} away");
        }
        assert!(camera.target.distance(target) < 1e-6, "{name}: {}", camera.target);
        assert!((camera.distance - distance).abs() < 1e-3, "{name}: {}", camera.distance);
        // The cube of the view and a saved VPORT go by these.
        let turn = view::camera::yaw_pitch_to_quat(camera.yaw, camera.pitch, camera.roll());
        assert!((turn * Vec3::X).distance(rotation * Vec3::X) < 1e-5, "{name}");
    }
}

/// The centre of a view is an offset across the screen and up it, which run
/// level and upright in a view that is not turned.
#[test]
fn a_named_view_is_centred_along_its_own_axes() {
    let mut view = document::tables::View::new("ISO");
    view.direction = document::types::Vector3::new(-1.0, -1.0, 1.0);
    view.target = document::types::Vector3::new(7.0, 8.0, 9.0);
    view.center = document::types::Vector3::new(3.0, 5.0, 0.0);
    let right = DVec3::new(1.0, -1.0, 0.0).normalize();
    let up = DVec3::new(1.0, 1.0, 2.0).normalize();
    let want = DVec3::new(7.0, 8.0, 9.0) + right * 3.0 + up * 5.0;
    assert!(named_view_center(&view).distance(want) < 1e-9);
}

/// A window is saved as a plan, turned only as the plan it was picked in.
#[test]
fn a_window_is_saved_as_a_plan_view() {
    let scene = Scene::new();
    let tilt = Quat::from_rotation_x(1.0);
    for (rotation, twist) in
        [(Quat::from_rotation_z(0.4), true), (tilt * Quat::from_rotation_z(0.4), false)]
    {
        scene.view_state.camera.borrow_mut().rotation = rotation;
        let view = scene.window_as_named_view("W", (1.0, 2.0), (5.0, 9.0));
        assert_eq!(view.twist_angle != 0.0, twist);
        assert_eq!([view.direction.x, view.direction.y, view.direction.z], [0.0, 0.0, 1.0]);
        assert_eq!([view.target.x, view.target.y, view.width, view.height], [3.0, 5.5, 4.0, 7.0]);
    }
}
