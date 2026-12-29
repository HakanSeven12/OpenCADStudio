//! Texts on the layers a plugin asked a halo for (plugin API v113).

use super::pipeline::text_gpu::{append_glyphs, corners_drawn};
use super::*;
use document::entities::{AttributeEntity, Insert, Text};
use document::tables::Layer;
use document::types::Vector3;
use std::collections::BTreeSet;

fn text(value: &str, layer: &str) -> EntityType {
    let mut text = Text::with_value(value, Vector3::new(1.0, 1.0, 0.0));
    text.height = 1.0;
    text.common.layer = layer.into();
    EntityType::Text(Box::new(text))
}

fn place(scene: &mut Scene, block: &str, layer: &str, x: f64) -> Insert {
    let mut insert = Insert::new(block, Vector3::new(x, 0.0, 0.0));
    insert.common.layer = layer.into();
    scene.add_entity(EntityType::Insert(Box::new(insert.clone())));
    insert
}

/// Texts of every kind on NUMBERS, and as many on OTHER.
fn drawing() -> Scene {
    let mut scene = Scene::new();
    for layer in ["NUMBERS", "OTHER", "PLAN|NAMES"] {
        let _ = scene.session.document.layers.add(Layer::new(layer));
    }
    let define = |scene: &mut Scene, name: &str, members: Vec<EntityType>| {
        scene.define_block_from_owned_entities(members, name, glam::DVec3::ZERO).expect("defined");
    };
    define(&mut scene, "TAG", vec![text("in", "0"), text("own", "NUMBERS")]);
    let mut nested = Insert::new("TAG", Vector3::new(0.0, 5.0, 0.0));
    nested.common.layer = "0".into();
    define(&mut scene, "SIGN", vec![EntityType::Insert(Box::new(nested))]);
    define(&mut scene, "PLAN", vec![text("street", "PLAN|NAMES")]);
    for layer in ["NUMBERS", "OTHER"] {
        scene.add_entity(text(&format!("plain {layer}"), layer));
        for x in [10.0, 20.0] {
            place(&mut scene, "TAG", layer, x);
            place(&mut scene, "SIGN", layer, x + 40.0);
        }
        let mut carrier = Insert::new("PLAN", Vector3::new(90.0, 0.0, 0.0));
        carrier.common.layer = layer.into();
        let mut attribute = AttributeEntity::new("NO".into(), format!("attribute {layer}"));
        attribute.common.layer = "0".into();
        attribute.height = 1.0;
        carrier.attributes.push(attribute);
        scene.add_entity(EntityType::Insert(Box::new(carrier)));
    }
    scene
}

fn ask(scene: &mut Scene, layers: &[&str]) {
    let layers: Vec<String> = layers.iter().map(|layer| layer.to_string()).collect();
    let changed = scene.session.visibility.text_halos.set("plugin", &layers);
    scene.invalidate_layer_dependencies(&changed);
}

/// Every text the model draws with whether it has a halo, and its glyphs.
fn drawn(scene: &Scene) -> (BTreeSet<(String, bool)>, usize) {
    let wires = scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0);
    let (mut texts, mut corners) = (BTreeSet::new(), 0);
    let mut visit = |wire: &WireModel| {
        let run: String = wire.searchable_text.iter().map(|run| run.text.as_str()).collect();
        let layer = wire.effective_layer_str().unwrap_or("its own");
        texts.insert((format!("{run} on {layer}"), wire.text_halo()));
        let mut glyphs = Vec::new();
        append_glyphs(wire, &mut glyphs);
        assert_eq!(glyphs.len(), corners_drawn(wire));
        corners += glyphs.len();
    };
    for wire in crate::display::instance_model::expand_stubs(&wires.wires).iter() {
        if !wire.text_verts.is_empty() {
            visit(wire);
        }
    }
    (texts, corners)
}

fn with_halo(texts: &BTreeSet<(String, bool)>) -> BTreeSet<&str> {
    texts.iter().filter(|(_, halo)| *halo).map(|(text, _)| text.as_str()).collect()
}

/// The halo goes by the layer a text shows on, in a block and an external
/// reference as well, and leaves nothing behind once it is taken back.
#[test]
fn every_text_on_a_named_layer_has_a_halo_until_that_is_taken_back() {
    let mut scene = drawing();
    let before = drawn(&scene);
    assert!(before.0.len() >= 8 && with_halo(&before.0).is_empty(), "{:?}", before.0);

    ask(&mut scene, &["numbers"]);
    let (texts, corners) = drawn(&scene);
    let expected: BTreeSet<&str> =
        before.0.iter().map(|(text, _)| text.as_str()).filter(|text| text.contains("NUMBERS")).collect();
    assert_eq!(with_halo(&texts), expected);
    assert!(expected.len() >= 4, "{expected:?}");
    assert!(corners > before.1);

    ask(&mut scene, &["PLAN|NAMES"]);
    let (texts, _) = drawn(&scene);
    assert_eq!(with_halo(&texts), BTreeSet::from(["street on PLAN|NAMES"]));

    ask(&mut scene, &[]);
    assert_eq!(drawn(&scene), before);
}

/// A text that comes on the layer later, or leaves it, follows.
#[test]
fn a_text_moved_to_or_from_a_named_layer_follows() {
    let mut scene = drawing();
    ask(&mut scene, &["NUMBERS"]);
    drawn(&scene);
    let handle = scene.add_entity(text("late", "NUMBERS"));
    let late = |scene: &Scene| {
        let (texts, _) = drawn(scene);
        texts.into_iter().find(|(text, _)| text.starts_with("late")).expect("drawn").1
    };
    assert!(late(&scene));
    let mut moved = scene.session.document.get_entity(handle).expect("there").clone();
    moved.common_mut().layer = "OTHER".into();
    scene.update_entity(moved);
    assert!(!late(&scene));
}

/// All halos of a text lie under all its letters, which are drawn as ever.
#[test]
fn the_halos_of_a_text_come_before_its_letters() {
    let mut scene = drawing();
    let glyphs = |scene: &Scene| {
        let wires = scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0);
        let wire = wires.wires.iter().find(|wire| wire.searchable_text.iter().any(|run| run.text == "plain NUMBERS")).expect("a text").clone();
        let mut glyphs = Vec::new();
        append_glyphs(&wire, &mut glyphs);
        glyphs
    };
    let plain = glyphs(&scene);
    ask(&mut scene, &["NUMBERS"]);
    let all = glyphs(&scene);
    let (halos, letters) = all.split_at(plain.len());
    let bytes = |glyphs: &[pipeline::text_gpu::TextVertex]| bytemuck::cast_slice::<_, u8>(glyphs).to_vec();
    assert_eq!(bytes(letters), bytes(&plain));
    assert!(halos.iter().zip(&plain).all(|(halo, letter)| {
        halo.bg_rule == letter.bg_rule + 8.0 && halo.pos == letter.pos && halo.uv == letter.uv
    }));
}
