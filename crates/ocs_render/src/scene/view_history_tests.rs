use super::*;

const TILE: Pane = Pane::Tile(0);

fn view(distance: f32) -> View {
    View::Camera(Camera {
        distance,
        ..Camera::default()
    })
}

fn distance(view: Option<View>) -> Option<f32> {
    match view? {
        View::Camera(camera) => Some(camera.distance),
        View::Viewport(_) => panic!("a camera"),
    }
}

/// A list on which the view went from 1 to 2 to 3, and is 4 now.
fn moved() -> ViewHistory {
    let mut history = ViewHistory::default();
    for d in [1.0, 2.0, 3.0] {
        history.remember("Model", TILE, view(d), None);
    }
    history
}

#[test]
fn steps_back_to_the_first_view_and_forward_to_the_last() {
    let mut h = moved();
    for (now, want) in [
        (4.0, Some(3.0)),
        (3.0, Some(2.0)),
        (2.0, Some(1.0)),
        (1.0, None),
    ] {
        assert_eq!(distance(h.previous("Model", TILE, view(now))), want);
    }
    for (now, want) in [
        (1.0, Some(2.0)),
        (2.0, Some(3.0)),
        (3.0, Some(4.0)),
        (4.0, None),
    ] {
        assert_eq!(distance(h.next("Model", TILE, view(now))), want);
    }
    assert_eq!(distance(h.previous("Model", TILE, view(4.0))), Some(3.0));
}

#[test]
fn a_move_after_a_step_back_ends_the_way_forward() {
    let mut h = moved();
    h.previous("Model", TILE, view(4.0));
    h.remember("Model", TILE, view(3.0), None);
    // The view is 9 now: neither forward nor back may show 4 again.
    assert_eq!(distance(h.next("Model", TILE, view(9.0))), None);
    assert_eq!(distance(h.previous("Model", TILE, view(9.0))), Some(3.0));
    assert_eq!(distance(h.next("Model", TILE, view(3.0))), Some(9.0));
    assert_eq!(distance(h.next("Model", TILE, view(9.0))), None);
}

#[test]
fn a_press_that_moves_nothing_is_no_step_and_keeps_the_way_forward() {
    let mut h = moved();
    h.previous("Model", TILE, view(4.0));
    h.remember("Model", TILE, view(3.0), None);
    h.remember("Model", TILE, view(3.0), None);
    assert_eq!(distance(h.next("Model", TILE, view(3.0))), Some(4.0));
    assert_eq!(distance(h.previous("Model", TILE, view(4.0))), Some(3.0));
    assert_eq!(distance(h.previous("Model", TILE, view(3.0))), Some(2.0));
}

#[test]
fn wheel_steps_in_quick_succession_are_one_move() {
    let mut h = ViewHistory::default();
    let start = Instant::now();
    let at = |ms| Some(start + Duration::from_millis(ms));
    // Each step is close to the one before it, the last is not.
    for (d, ms) in [(1.0, 0), (2.0, 900), (3.0, 1800), (4.0, 2800)] {
        h.remember("Model", TILE, view(d), at(ms));
    }
    assert_eq!(distance(h.previous("Model", TILE, view(5.0))), Some(4.0));
    assert_eq!(distance(h.previous("Model", TILE, view(4.0))), Some(1.0));
}

#[test]
fn a_wheel_step_after_another_move_or_a_step_back_is_a_move_of_its_own() {
    let start = Some(Instant::now());
    let mut h = ViewHistory::default();
    h.remember("Model", TILE, view(1.0), start);
    h.remember("Model", TILE, view(2.0), None);
    h.remember("Model", TILE, view(3.0), start);
    assert_eq!(distance(h.previous("Model", TILE, view(4.0))), Some(3.0));
    h.remember("Model", TILE, view(3.0), start);
    assert_eq!(distance(h.previous("Model", TILE, view(8.0))), Some(3.0));
    // After a step forward too.
    assert_eq!(distance(h.next("Model", TILE, view(3.0))), Some(8.0));
    h.remember("Model", TILE, view(8.0), start);
    assert_eq!(distance(h.previous("Model", TILE, view(9.0))), Some(8.0));
}

#[test]
fn layouts_tiles_and_viewports_keep_their_own_lists() {
    let mut h = moved();
    let viewport = Pane::Viewport(Handle::new(0x2a));
    h.remember("Plan", TILE, view(20.0), None);
    h.remember("Plan", viewport, view(30.0), None);
    assert_eq!(
        distance(h.previous("Model", Pane::Tile(1), view(4.0))),
        None
    );
    assert_eq!(
        distance(h.previous("Plan", viewport, view(31.0))),
        Some(30.0)
    );
    assert_eq!(distance(h.previous("Plan", viewport, view(30.0))), None);
    assert_eq!(distance(h.previous("Plan", TILE, view(21.0))), Some(20.0));
    assert_eq!(distance(h.previous("Model", TILE, view(4.0))), Some(3.0));
}

#[test]
fn the_list_goes_with_a_renamed_layout_and_ends_with_a_deleted_one() {
    let mut h = ViewHistory::default();
    h.remember("Old", TILE, view(1.0), None);
    h.rename_layout("Old", "New");
    assert_eq!(distance(h.previous("Old", TILE, view(2.0))), None);
    h.forget_layout("Other");
    assert_eq!(distance(h.previous("New", TILE, view(2.0))), Some(1.0));
    h.remember("New", TILE, view(1.0), None);
    h.forget_layout("New");
    assert_eq!(distance(h.previous("New", TILE, view(2.0))), None);
}

#[test]
fn a_full_list_drops_its_oldest_view() {
    let mut h = ViewHistory::default();
    for d in 0..=LIMIT {
        h.remember("Model", TILE, view(d as f32 + 1.0), None);
    }
    let mut now = view(1000.0);
    let mut seen = Vec::new();
    while let Some(view) = h.previous("Model", TILE, now) {
        seen.push(distance(Some(view.clone())).unwrap());
        now = view;
    }
    assert_eq!(seen.len(), LIMIT);
    assert_eq!(seen.last(), Some(&2.0));
}

#[test]
fn a_camera_is_the_same_view_only_when_all_of_the_view_is_equal() {
    use crate::scene::view::camera::Projection;
    let camera = Camera::default();
    let changes: [fn(&mut Camera); 7] = [
        |c| c.target.x += 1.0,
        |c| c.rotation = glam::Quat::from_rotation_z(1.0),
        |c| c.distance += 1.0,
        |c| c.fov_y += 0.1,
        |c| c.lens += 1.0,
        |c| c.projection = Projection::Perspective,
        |c| c.clip_depth.0 = Some(1.0),
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut other = camera.clone();
        change(&mut other);
        assert!(!camera.same_view(&other), "change {i}");
        let bounds = Some((glam::DVec3::ZERO, glam::DVec3::ONE));
        other.model_bounds = bounds;
        other.stale_bounds = bounds;
        other.depth_half_range = 7.0;
        other.restore_view(&camera);
        assert!(other.same_view(&camera), "change {i}");
        assert_eq!((other.model_bounds, other.stale_bounds), (bounds, bounds));
        assert_eq!(other.depth_half_range, 7.0);
    }
}

#[test]
fn a_viewport_shows_a_kept_view_again_and_keeps_its_place_on_the_sheet() {
    let mut viewport = Viewport::new();
    let before = ViewportView::of(&viewport);
    viewport.center.x += 5.0;
    viewport.view_center.x += 1.0;
    viewport.view_direction = Vector3::UNIT_X;
    viewport.view_target.y += 1.0;
    viewport.lens_length += 1.0;
    viewport.front_clip_z += 1.0;
    viewport.back_clip_z += 1.0;
    viewport.view_height += 1.0;
    viewport.twist_angle += 1.0;
    viewport.custom_scale += 1.0;
    viewport.status.perspective = !viewport.status.perspective;
    let after = ViewportView::of(&viewport);
    assert!(!View::Viewport(before.clone()).same(&View::Viewport(after)));
    let place = viewport.center;
    before.show_in(&mut viewport);
    assert!(View::Viewport(ViewportView::of(&viewport)).same(&View::Viewport(before)));
    assert_eq!(viewport.center, place);
}
