//! The depth range of a view that goes from the 2D wireframe to another style.

use crate::app::OpenCADStudio;
use document::entities::{Line, ViewportRenderMode};
use document::types::Vector3;
use document::EntityType;

/// An edit drops the fitted depth range. A style that shows true heights gets
/// one of the drawing's own size again, so a height of ten units still counts.
#[test]
fn a_style_with_heights_fits_the_depth_range_to_the_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    app.tabs[i].is_start = false;
    let scene = &mut app.tabs[i].scene;
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(100.0, 100.0, 10.0),
    )));
    assert!(scene.view_state.camera.borrow().fitted_model_bounds().is_none());

    let _ = app.on_set_render_mode(ViewportRenderMode::Wireframe3D);

    let camera = app.tabs[i].scene.view_state.camera.borrow();
    let (low, high) = camera.fitted_model_bounds().expect("a fitted depth range");
    assert!(low.z <= 0.0 && high.z >= 10.0, "{low} to {high}");
}
