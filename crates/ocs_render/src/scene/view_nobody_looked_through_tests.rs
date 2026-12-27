use super::*;
use document::entities::Line;
use document::types::Vector3;

const CENTRE: (f64, f64) = (118_050.0, 432_025.0);

/// A model of one line on map coordinates, in a file whose view stands
/// `aside` of the line's centre and is 40 units high.
fn opened(aside: f64, measured: bool) -> Scene {
    opened_with(aside, measured, None)
}

fn opened_with(aside: f64, measured: bool, waiting: Option<Handle>) -> Scene {
    let mut scene = Scene::new();
    let line = Line::from_points(Vector3::new(118_000.0, 432_000.0, 0.0), Vector3::new(118_100.0, 432_050.0, 0.0));
    scene.add_entity(EntityType::Line(line));
    let document = &mut scene.session.document;
    let (low, high) = if measured { ((0.0, 0.0), (10.0, 10.0)) } else { ((1e20, 1e20), (-1e20, -1e20)) };
    document.header.model_space_extents_min = Vector3::new(low.0, low.1, 0.0);
    document.header.model_space_extents_max = Vector3::new(high.0, high.1, 0.0);
    let mut view = document::tables::VPort::new("*Active");
    view.view_target = Vector3::new(CENTRE.0 + aside, CENTRE.1, 0.0);
    view.view_height = 40.0;
    document.vports.add_or_replace(view);
    scene.models.pending_meshes.extend(waiting);
    scene.restore_saved_camera();
    scene.fit_a_view_nobody_looked_through();
    scene
}

fn distance_to_the_line(scene: &Scene) -> f64 {
    let target = scene.view_state.camera.borrow().target;
    (target.x - CENTRE.0).hypot(target.y - CENTRE.1)
}

#[test]
fn a_view_that_shows_nothing_of_a_model_nobody_measured_goes_to_the_model() {
    assert!(distance_to_the_line(&opened(-118_050.0, false)) < 1.0);
}

#[test]
fn a_view_on_the_model_stays() {
    let aside = distance_to_the_line(&opened(30.0, false));
    assert!((aside - 30.0).abs() < 1.0, "{aside}");
}

#[test]
fn a_view_saved_beside_a_measured_model_stays() {
    let aside = distance_to_the_line(&opened(-118_050.0, true));
    assert!(aside > 100_000.0, "{aside}");
}

/// The view may be on a solid that is still being meshed.
#[test]
fn a_view_stays_while_a_solid_is_being_meshed() {
    let aside = distance_to_the_line(&opened_with(-118_050.0, false, Some(Handle::new(0x500))));
    assert!(aside > 100_000.0, "{aside}");
}
