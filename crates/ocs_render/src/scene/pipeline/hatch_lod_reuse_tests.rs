//! A pan in a parallel view moves every fill across the screen by the same
//! amount and changes no fill's size. The visibility of the fills worked out
//! for one frame (dot under 2 px and offscreen cull, which keeps a margin of
//! [`OFFSCREEN_MARGIN_FRAC`] of the view on each side) therefore still holds
//! while the pan stays within that margin, and the pass over every fill need
//! not run again on each frame of it.

use super::*;
use glam::{DVec3, Mat4, Vec4};

const W: u32 = 1600;
const H: u32 = 900;

/// A top view 160 x 90 units wide: 10 px a unit.
fn parallel() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0 / 80.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / 45.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -0.0005, 0.0),
        Vec4::new(0.0, 0.0, 0.5, 1.0),
    )
}

fn view(view_rot: Mat4, eye: DVec3) -> HatchLodView {
    HatchLodView { view_rot, eye, clip: [W, H], fills: [1, 2] }
}

/// The box's projected pixel bounds `[min_x, min_y, max_x, max_y]`.
fn pixels(view_rot: Mat4, eye: DVec3, aabb: [f64; 4]) -> [f32; 4] {
    let [x0, y0, x1, y1] = aabb;
    let mut out = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let ndc = crate::scene::view::projection::project_ndc(view_rot, eye, DVec3::new(x, y, 0.0)).unwrap();
        let (px, py) = ((ndc.x + 1.0) * 0.5 * W as f32, (1.0 - ndc.y) * 0.5 * H as f32);
        out = [out[0].min(px), out[1].min(py), out[2].max(px), out[3].max(py)];
    }
    out
}

#[test]
fn a_pan_within_the_margin_keeps_the_fill_visibility() {
    let start = view(parallel(), DVec3::new(500.0, 300.0, 10.0));
    // 30 units right and 10 up: 300 px of 1600 and 100 of 900, inside the
    // 400 px and 225 px margins.
    let panned = view(parallel(), DVec3::new(530.0, 310.0, 10.0));
    assert!(start.still_holds(&panned));
    assert!(start.still_holds(&start));
}

#[test]
fn a_pan_past_the_margin_works_it_out_again() {
    let start = view(parallel(), DVec3::new(500.0, 300.0, 10.0));
    assert!(!start.still_holds(&view(parallel(), DVec3::new(541.0, 300.0, 10.0))));
    assert!(!start.still_holds(&view(parallel(), DVec3::new(500.0, 323.0, 10.0))));
}

#[test]
fn a_zoom_a_resize_or_new_fills_work_it_out_again() {
    let start = view(parallel(), DVec3::new(500.0, 300.0, 10.0));
    let zoomed = view(Mat4::from_scale(glam::Vec3::splat(1.1)) * parallel(), start.eye);
    assert!(!start.still_holds(&zoomed));
    let resized = HatchLodView { clip: [W + 1, H], ..start };
    assert!(!start.still_holds(&resized));
    let refilled = HatchLodView { fills: [3, 2], ..start };
    assert!(!start.still_holds(&refilled));
}

#[test]
fn a_perspective_view_works_it_out_again_on_any_pan() {
    let f = 1.0 / 0.4_f32.tan();
    let perspective = Mat4::from_cols(
        Vec4::new(f * H as f32 / W as f32, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -1.0, -1.0),
        Vec4::new(0.0, 0.0, -0.2, 0.0),
    );
    assert_ne!(perspective.row(3), Vec4::W);
    let start = view(perspective, DVec3::new(0.0, 0.0, 100.0));
    assert!(!start.still_holds(&view(perspective, DVec3::new(0.001, 0.0, 100.0))));
}

#[test]
fn a_fill_culled_before_a_pan_within_the_margin_stays_off_screen() {
    // A fill just past the right margin when the visibility was worked out:
    // the furthest pan the reuse allows (the whole margin) brings its left
    // edge to the screen's edge, not onto the screen.
    let eye0 = DVec3::new(0.0, 0.0, 10.0);
    let margin_units = (W as f64 * OFFSCREEN_MARGIN_FRAC as f64) / 10.0;
    let left = 80.0 + margin_units + 0.5;
    let fill = [left, -1.0, left + 2.0, 1.0];
    assert!(aabb_offscreen(fill, parallel(), eye0, W, H));
    let eye1 = DVec3::new(margin_units, 0.0, 10.0);
    assert!(view(parallel(), eye0).still_holds(&view(parallel(), eye1)));
    let [min_x, _, _, _] = pixels(parallel(), eye1, fill);
    assert!(min_x > W as f32, "the fill reaches x = {min_x} px of {W}");
}

#[test]
fn a_fill_under_two_pixels_in_view_is_drawn_as_a_dot() {
    // 10 px a unit: a box `px / 10` units wide is `px` pixels wide.
    let eye = DVec3::new(0.0, 0.0, 10.0);
    let state = |px: f64, x: f64| {
        let half = px / 20.0;
        let aabb = [x - half, -half, x + half, half];
        hatch_fill_state(aabb, aabb, parallel(), eye, W, H)
    };
    for px in [0.3, 0.8, 1.9] {
        assert_eq!(state(px, 0.0), 2, "a fill {px} px wide is drawn as a dot");
    }
    assert_eq!(state(5.0, 0.0), 1, "a fill 5 px wide draws its triangles");
    assert_eq!(state(0.8, 200.0), 0, "a fill off the screen is left out");
}

#[test]
fn a_level_fill_off_the_ground_is_measured_where_its_size_holds() {
    // A fill that lies level at some height has no cull box on Z = 0 (NaN):
    // a parallel view shows it at the size of its XY box at any height, a
    // perspective view does not.
    let eye = DVec3::new(0.0, 0.0, 10.0);
    let off_ground = [f64::NAN; 4];
    let tiny = [-0.04, -0.04, 0.04, 0.04];
    assert_eq!(hatch_fill_state(off_ground, tiny, parallel(), eye, W, H), 2);
    let large = [-5.0, -5.0, 5.0, 5.0];
    assert_eq!(hatch_fill_state(off_ground, large, parallel(), eye, W, H), 1);
    let f = 1.0 / 0.4_f32.tan();
    let perspective = Mat4::from_cols(
        Vec4::new(f * H as f32 / W as f32, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -1.0, -1.0),
        Vec4::new(0.0, 0.0, -0.2, 0.0),
    );
    assert_eq!(hatch_fill_state(off_ground, tiny, perspective, eye, W, H), 1);
    // Not level: no size box, drawn as it is.
    assert_eq!(hatch_fill_state(off_ground, off_ground, parallel(), eye, W, H), 1);
}
