//! A SOLID seen through a viewport plots one fill.

use document::entities::{Solid, Viewport};
use document::types::Vector3;
use document::EntityType;

use crate::scene::Scene;

/// Its wire carries the fill. A second one under it made a transparent solid
/// plot darker than on screen, and than the same solid inside a block.
#[test]
fn a_solid_in_a_viewport_is_filled_once() {
    let mut scene = Scene::new();
    let solid = scene.add_entity(EntityType::Solid(Box::new(Solid::new(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(5.0, 0.0, 0.0),
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(5.0, 5.0, 0.0),
    ))));
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    viewport.width = 50.0;
    viewport.height = 20.0;
    viewport.view_height = 20.0;
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));

    let name = solid.value().to_string();
    let (_, model) = scene.plot_wire_groups(None);
    let filled = model.iter().filter(|wire| wire.name == name && !wire.fill_tris.is_empty());
    let (_, fills, ..) = scene.viewport_plot_fills();
    assert_eq!((filled.count(), fills.len()), (1, 0));
}
