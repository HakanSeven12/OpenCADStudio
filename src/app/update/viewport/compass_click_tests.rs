//! The compass letters around the ViewCube, clicked through the area that
//! covers the cube and its ring.
use super::*;
use crate::ui::messages::ViewCubeMsg;

/// The view a click `right` and `down` of the cube's centre gives, as the
/// direction towards the eye, from a plan view.
fn eye_after_click(right: f32, down: f32) -> glam::Vec3 {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.tabs[i].scene.view_state.camera.borrow_mut().home_view(glam::Mat4::IDENTITY);
    let centre = VIEWCUBE_REGION_PX * 0.5;
    let at = Point::new(centre + right, centre + down);
    let _ = app.update(Message::ViewCube(ViewCubeMsg::CursorMoved(at, None)));
    let _ = app.on_viewport_click(None);
    let eye = app.tabs[i].scene.active_gaze_dir();
    eye.round()
}

#[test]
fn each_compass_letter_shows_its_own_side() {
    let ring = VIEWCUBE_REGION_PX * 0.5 * 0.785;
    assert_eq!(eye_after_click(0.0, -ring), glam::Vec3::Y, "N");
    assert_eq!(eye_after_click(ring, 0.0), glam::Vec3::X, "E");
    assert_eq!(eye_after_click(0.0, ring), glam::Vec3::NEG_Y, "S");
    assert_eq!(eye_after_click(-ring, 0.0), glam::Vec3::NEG_X, "W");
}

#[test]
fn a_click_beside_the_cube_leaves_the_view_alone() {
    let beside = VIEWCUBE_REGION_PX * 0.5 * 0.95;
    assert_eq!(eye_after_click(-beside, beside), glam::Vec3::Z);
}
