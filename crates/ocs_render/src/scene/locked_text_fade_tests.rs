//! LAYLOCKFADECTL fades every glyph of a text on a locked layer, or of a text
//! under a block reference on one: also the runs in a colour of their own (an
//! inline `\C`), which kept their full colour beside the faded rest.

use document::entities::{Insert, MText, Viewport};
use document::tables::{BlockRecord, Layer};
use document::types::{Color, Vector3};
use document::{Document, EntityType};

use crate::display::tess_util::aci_to_rgba;
use crate::scene::cache::block_cache::{fade_toward_bg, layer_lock_fade};
use crate::scene::Scene;

/// A red run in a cyan text.
const TEXT: &str = r"{\C1;RED} CYAN";

/// Layers FREE and LOCKED (locked), both cyan, and a block `B`.
fn document() -> Document {
    let mut document = Document::new();
    for name in ["FREE", "LOCKED"] {
        let mut layer = Layer::new(name);
        layer.color = Color::Index(4);
        layer.flags.locked = name == "LOCKED";
        document.layers.add(layer).unwrap();
    }
    let mut block = BlockRecord::new("B");
    block.handle = document.allocate_handle();
    document.block_records.add(block).unwrap();
    document
}

fn mtext(layer: &str, x: f64) -> MText {
    let mut text = MText::with_value(TEXT, Vector3::new(x, 0.0, 0.0));
    text.height = 2.5;
    text.common.layer = layer.to_string();
    text
}

/// Every glyph colour the scene draws, and the scene.
fn glyph_colours(document: Document) -> (Vec<[f32; 3]>, Scene) {
    let mut scene = Scene::new();
    scene.session.document = document;
    let colours = scene
        .entity_wires()
        .iter()
        .flat_map(|wire| wire.text_verts.iter())
        .map(|vertex| [vertex.color[0], vertex.color[1], vertex.color[2]])
        .collect();
    (colours, scene)
}

fn rgb(color: [f32; 4]) -> [f32; 3] {
    [color[0], color[1], color[2]]
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
}

#[test]
fn a_text_on_a_locked_layer_fades_its_inline_coloured_run() {
    let mut document = document();
    document.add_entity(EntityType::MText(Box::new(mtext("LOCKED", 0.0)))).unwrap();
    let (colours, scene) = glyph_colours(document);
    let red = aci_to_rgba(&Color::Index(1));
    let faded = rgb(layer_lock_fade(red, scene.current_bg(), scene.display_settings.display_options));
    assert!(!colours.iter().any(|c| close(*c, rgb(red))), "a glyph kept the full red: {colours:?}");
    assert!(colours.iter().any(|c| close(*c, faded)), "no glyph in the faded red: {colours:?}");
}

#[test]
fn a_text_under_a_reference_on_a_locked_layer_fades_its_inline_coloured_run() {
    let mut document = document();
    let owner = document.block_records.get("B").unwrap().handle;
    let mut text = mtext("FREE", 0.0);
    text.common.owner_handle = owner;
    document.add_entity(EntityType::MText(Box::new(text))).unwrap();
    for (layer, x) in [("LOCKED", 0.0), ("FREE", 50.0)] {
        let mut insert = Insert::new("B", Vector3::new(x, 0.0, 0.0));
        insert.common.layer = layer.to_string();
        document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    }
    let (colours, scene) = glyph_colours(document);
    let red = aci_to_rgba(&Color::Index(1));
    let faded = rgb(fade_toward_bg(red, scene.current_bg()));
    assert!(colours.iter().any(|c| close(*c, rgb(red))), "the reference on FREE keeps the red: {colours:?}");
    assert!(colours.iter().any(|c| close(*c, faded)), "the reference on LOCKED fades the red: {colours:?}");
}

#[test]
fn a_text_under_a_single_reference_on_a_locked_layer_fades_once() {
    let mut document = document();
    let owner = document.block_records.get("B").unwrap().handle;
    let mut text = mtext("FREE", 0.0);
    text.common.owner_handle = owner;
    document.add_entity(EntityType::MText(Box::new(text))).unwrap();
    let mut insert = Insert::new("B", Vector3::ZERO);
    insert.common.layer = "LOCKED".to_string();
    document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let (colours, scene) = glyph_colours(document);
    let red = aci_to_rgba(&Color::Index(1));
    let once = rgb(fade_toward_bg(red, scene.current_bg()));
    assert!(colours.iter().any(|c| close(*c, once)), "the red run fades once: {colours:?}");
    let twice = rgb(fade_toward_bg(fade_toward_bg(red, scene.current_bg()), scene.current_bg()));
    assert!(!colours.iter().any(|c| close(*c, twice)), "a glyph faded twice: {colours:?}");
}

/// Through a viewport of a sheet the members of the reference fade once: the
/// reference's own pass on a locked layer must not fade them again.
#[test]
fn a_viewport_fades_the_text_of_a_reference_on_a_locked_layer_once() {
    let mut document = document();
    let owner = document.block_records.get("B").unwrap().handle;
    let mut text = mtext("FREE", 0.0);
    text.common.owner_handle = owner;
    document.add_entity(EntityType::MText(Box::new(text))).unwrap();
    let mut insert = Insert::new("B", Vector3::ZERO);
    insert.common.layer = "LOCKED".to_string();
    document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let mut scene = Scene::new();
    scene.session.document = document;
    scene.add_layout("P1").unwrap();
    scene.session.current_layout = "P1".to_string();
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 100.0;
    let viewport = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "P1")
        .unwrap();
    scene.bump_geometry();
    let colours: Vec<[f32; 3]> = scene
        .model_wires_for_viewport_arc(viewport, 0.0)
        .wires
        .iter()
        .flat_map(|wire| wire.text_verts.iter())
        .map(|vertex| [vertex.color[0], vertex.color[1], vertex.color[2]])
        .collect();
    let red = aci_to_rgba(&Color::Index(1));
    let bg = scene.current_bg();
    let twice = rgb(fade_toward_bg(fade_toward_bg(red, bg), bg));
    assert!(!colours.is_empty(), "the viewport draws the text");
    assert!(!colours.iter().any(|c| close(*c, twice)), "a glyph faded twice: {colours:?}");
}
