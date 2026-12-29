//! In the block editor the objects of the edited block are drawn by
//! themselves. Switching one of their layers off, or back on, takes them out
//! of the drawing, or brings them back, at once; a new layer colour shows at
//! once too.

use document::entities::{Circle, Insert, Line};
use document::tables::Layer;
use document::types::{Color, Vector3};
use document::EntityType;

use super::*;

fn on_layer(mut entity: EntityType, layer: &str) -> EntityType {
    entity.common_mut().layer = layer.to_string();
    entity
}

fn circle(radius: f64) -> EntityType {
    EntityType::Circle(Circle::from_center_radius(Vector3::ZERO, radius))
}

/// Block `AB` holds a circle on layer A, a circle on layer B and a
/// reference to block `CC`, whose line is on layer C. `AB` is inserted once
/// in model space and open in the block editor.
fn editing_ab() -> (Scene, [Handle; 3]) {
    let mut scene = Scene::new();
    for name in ["A", "B", "C"] {
        scene.session.document.layers.add(Layer::new(name)).unwrap();
    }
    scene
        .define_block_from_owned_entities(
            vec![on_layer(
                EntityType::Line(Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(3.0, 0.0, 0.0),
                )),
                "C",
            )],
            "CC",
            glam::DVec3::ZERO,
        )
        .expect("CC is created");
    let members = scene
        .define_block_from_owned_entities(
            vec![
                on_layer(circle(1.0), "A"),
                on_layer(circle(2.0), "B"),
                EntityType::Insert(Box::new(Insert::new("CC", Vector3::ZERO))),
            ],
            "AB",
            glam::DVec3::ZERO,
        )
        .expect("AB is created");
    scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "AB",
        Vector3::new(50.0, 0.0, 0.0),
    ))));
    let definition = scene
        .session
        .document
        .block_records
        .get("AB")
        .expect("AB exists")
        .handle;
    // As BEDIT opens the block.
    scene.block_edit.block_edit_block = Some(definition);
    scene.bump_active_space();
    (scene, [members[0], members[1], members[2]])
}

fn switch(scene: &mut Scene, layer: &str, on: bool) {
    let entry = scene
        .session
        .document
        .layers
        .get_mut(layer)
        .expect("the layer exists");
    if on {
        entry.turn_on();
    } else {
        entry.turn_off();
    }
    scene.invalidate_layer_visibility(&[layer.to_string()]);
}

/// The entities the block editor draws something for, sorted.
fn drawn(scene: &Scene) -> Vec<Handle> {
    let wires = scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0);
    let mut out: Vec<Handle> = wires
        .wires
        .iter()
        .filter(|wire| !wire.points.is_empty() || !wire.tangent_geoms.is_empty())
        .filter_map(|wire| Scene::handle_from_wire_name(&wire.name))
        .collect();
    drop(wires);
    out.sort_unstable();
    out.dedup();
    out
}

fn sorted(mut handles: Vec<Handle>) -> Vec<Handle> {
    handles.sort_unstable();
    handles
}

#[test]
fn a_layer_switched_off_in_the_block_editor_hides_its_objects_at_once() {
    let (mut scene, [on_a, on_b, cc]) = editing_ab();
    assert_eq!(
        drawn(&scene),
        sorted(vec![on_a, on_b, cc]),
        "the editor draws the whole block"
    );

    switch(&mut scene, "A", false);
    assert_eq!(
        drawn(&scene),
        sorted(vec![on_b, cc]),
        "the circle on layer A is hidden"
    );

    switch(&mut scene, "A", true);
    assert_eq!(
        drawn(&scene),
        sorted(vec![on_a, on_b, cc]),
        "the circle on layer A is back"
    );
}

#[test]
fn a_layer_switched_off_inside_a_nested_block_hides_it_in_the_block_editor() {
    let (mut scene, [on_a, on_b, cc]) = editing_ab();

    switch(&mut scene, "C", false);
    assert_eq!(
        drawn(&scene),
        sorted(vec![on_a, on_b]),
        "the line of CC on layer C is hidden"
    );

    switch(&mut scene, "C", true);
    assert_eq!(
        drawn(&scene),
        sorted(vec![on_a, on_b, cc]),
        "the line of CC is back"
    );
}

#[test]
fn a_layer_switched_off_in_the_block_editor_also_hides_it_in_model_space_after_closing() {
    let (mut scene, _) = editing_ab();
    let model = |scene: &Scene| {
        scene
            .model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0)
            .wires
            .iter()
            .filter(|wire| Scene::handle_from_wire_name(&wire.name).is_some())
            .map(|wire| wire.tangent_geoms.len() + wire.points.len())
            .sum::<usize>()
    };
    switch(&mut scene, "A", false);
    // Close the editor without saving, as BCLOSE does.
    scene.block_edit.block_edit_block = None;
    scene.bump_active_space();
    let hidden = model(&scene);
    switch(&mut scene, "A", true);
    let shown = model(&scene);
    assert!(
        hidden < shown,
        "the reference to AB leaves out the circle on layer A: {hidden} drawn with A off, {shown} with A on"
    );
}

/// The colour the block editor draws `handle` in.
fn colour_of(scene: &Scene, handle: Handle) -> [f32; 4] {
    let wires = scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0);
    let colour = wires
        .wires
        .iter()
        .find(|wire| {
            Scene::handle_from_wire_name(&wire.name) == Some(handle)
                && !wire.tangent_geoms.is_empty()
        })
        .map(|wire| wire.color)
        .expect("the block editor draws it");
    drop(wires);
    colour
}

#[test]
fn a_new_layer_colour_shows_at_once_in_the_block_editor() {
    let (mut scene, [on_a, on_b, _]) = editing_ab();
    let before = colour_of(&scene, on_a);
    let other = colour_of(&scene, on_b);

    scene
        .session
        .document
        .layers
        .get_mut("A")
        .expect("the layer exists")
        .color = Color::Index(3);
    scene.invalidate_layer_dependencies(&["A".to_string()]);

    assert_ne!(
        colour_of(&scene, on_a),
        before,
        "the circle on layer A takes the new colour"
    );
    assert_eq!(
        colour_of(&scene, on_b),
        other,
        "the circle on layer B keeps its colour"
    );
}
