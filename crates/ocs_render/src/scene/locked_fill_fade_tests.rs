//! LAYLOCKFADECTL fades a fill as it fades the lines and the text: a fill on a
//! locked layer, a fill of a block reference on a locked layer, and a fill
//! under a nested reference on one, toward the background.

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge};
use document::types::{Color, Vector2, Vector3};
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::add_layer;
use crate::scene::cache::block_cache::layer_lock_fade;
use crate::scene::Scene;

fn square(layer: &str, x: f64) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.common.layer = layer.to_string();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[x, 0.0], [x + 1.0, 0.0], [x + 1.0, 1.0], [x, 1.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    EntityType::Hatch(Box::new(hatch))
}

fn reference(scene: &mut Scene, block: &str, layer: &str, x: f64) -> Handle {
    let mut insert = Insert::new(block, Vector3::new(x, 0.0, 0.0));
    insert.common.layer = layer.to_string();
    scene.add_entity(EntityType::Insert(Box::new(insert)))
}

/// Red layers FREE and LOCKED (locked). Block FILL holds a fill on FREE; block
/// NEST holds a reference to FILL on LOCKED.
fn scene() -> Scene {
    let mut scene = Scene::new();
    for name in ["FREE", "LOCKED"] {
        add_layer(&mut scene, name);
        let layer = scene.session.document.layers.get_mut(name).unwrap();
        layer.color = Color::Index(1);
        layer.flags.locked = name == "LOCKED";
    }
    scene.define_block_raw("FILL", Vector3::ZERO, vec![square("FREE", 0.0)]);
    let mut nested = Insert::new("FILL", Vector3::ZERO);
    nested.common.layer = "LOCKED".to_string();
    scene.define_block_raw("NEST", Vector3::ZERO, vec![EntityType::Insert(Box::new(nested))]);
    scene
}

/// The colour of each fill Model draws, with the top-level object that draws
/// it: the fill itself, or the reference that places it.
fn fills(scene: &Scene) -> Vec<(Handle, [f32; 4])> {
    let block = scene.content_render_block_handle();
    let spec = scene.view_spec(block, None, None, None, None);
    let (models, hosts) = scene.synced_hatch_models_hosted(&spec, false);
    models
        .into_iter()
        .zip(hosts)
        .map(|(model, host)| (host, model.color))
        .collect()
}

fn color_of(fills: &[(Handle, [f32; 4])], host: Handle) -> [f32; 4] {
    fills
        .iter()
        .find(|(h, _)| *h == host)
        .map(|(_, color)| *color)
        .expect("the fill is drawn")
}

fn assert_close(got: [f32; 4], want: [f32; 4], what: &str) {
    assert!(
        got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-4),
        "{what}: drawn {got:?}, expected {want:?}"
    );
}

#[test]
fn a_fill_on_a_locked_layer_fades_toward_the_background() {
    let mut scene = scene();
    let free = scene.add_entity(square("FREE", 0.0));
    let locked = scene.add_entity(square("LOCKED", 2.0));
    let drawn = fills(&scene);
    let free_color = color_of(&drawn, free);
    let faded = layer_lock_fade(free_color, scene.current_bg(), scene.display_settings.display_options);
    assert_ne!(free_color, faded, "the fade changes the colour");
    assert_close(color_of(&drawn, locked), faded, "fill on the locked layer");
}

#[test]
fn the_fills_of_a_reference_on_a_locked_layer_fade_at_any_depth() {
    let mut scene = scene();
    let free = reference(&mut scene, "FILL", "FREE", 0.0);
    let locked = reference(&mut scene, "FILL", "LOCKED", 2.0);
    let nested = reference(&mut scene, "NEST", "FREE", 4.0);
    let drawn = fills(&scene);
    let free_color = color_of(&drawn, free);
    let faded = layer_lock_fade(free_color, scene.current_bg(), scene.display_settings.display_options);
    assert_ne!(free_color, faded, "the fade changes the colour");
    assert_close(color_of(&drawn, locked), faded, "fill of a reference on the locked layer");
    assert_close(color_of(&drawn, nested), faded, "fill under a nested reference on the locked layer");
}
