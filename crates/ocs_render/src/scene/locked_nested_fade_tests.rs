//! LAYLOCKFADECTL through nested references: a reference on a locked layer
//! fades everything it draws, also the members of a reference it holds that
//! inherit that reference's own colour, and fades each of them once.

use document::entities::{Insert, Line};
use document::tables::{BlockRecord, Layer};
use document::types::{Color, Vector3};
use document::{Document, EntityType};

use crate::display::tess_util::aci_to_rgba;
use crate::scene::cache::block_cache::fade_toward_bg;
use crate::scene::Scene;

/// Layers LOCKED (locked) and FREE, both cyan, and RED. Block INNER draws a
/// ByBlock line; block OUTER holds INNER twice, once in red (on RED, ByLayer)
/// and once ByBlock; one reference to OUTER sits on LOCKED.
fn document() -> Document {
    let mut document = Document::new();
    for (name, color) in [("LOCKED", 4), ("FREE", 4), ("RED", 1)] {
        let mut layer = Layer::new(name);
        layer.color = Color::Index(color);
        layer.flags.locked = name == "LOCKED";
        document.layers.add(layer).unwrap();
    }
    for name in ["INNER", "OUTER"] {
        let mut block = BlockRecord::new(name);
        block.handle = document.allocate_handle();
        document.block_records.add(block).unwrap();
    }
    let inner = document.block_records.get("INNER").unwrap().handle;
    let outer = document.block_records.get("OUTER").unwrap().handle;
    let mut line = Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    line.common.layer = "FREE".to_string();
    line.common.color = Color::ByBlock;
    line.common.owner_handle = inner;
    document.add_entity(EntityType::Line(line)).unwrap();
    let mut red = Insert::new("INNER", Vector3::ZERO);
    red.common.layer = "RED".to_string();
    red.common.owner_handle = outer;
    document.add_entity(EntityType::Insert(Box::new(red))).unwrap();
    let mut byblock = Insert::new("INNER", Vector3::new(0.0, 5.0, 0.0));
    byblock.common.layer = "FREE".to_string();
    byblock.common.color = Color::ByBlock;
    byblock.common.owner_handle = outer;
    document.add_entity(EntityType::Insert(Box::new(byblock))).unwrap();
    let mut placed = Insert::new("OUTER", Vector3::ZERO);
    placed.common.layer = "LOCKED".to_string();
    document.add_entity(EntityType::Insert(Box::new(placed))).unwrap();
    document
}

fn rgb(color: [f32; 4]) -> [f32; 3] {
    [color[0], color[1], color[2]]
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
}

#[test]
fn a_reference_on_a_locked_layer_fades_the_colours_its_nested_references_pass_down_once() {
    let mut scene = Scene::new();
    scene.session.document = document();
    let colours: Vec<[f32; 3]> = scene
        .entity_wires()
        .iter()
        .filter(|wire| wire.points.len() >= 2)
        .map(|wire| rgb(wire.color))
        .collect();
    let bg = scene.current_bg();
    let red = aci_to_rgba(&Color::Index(1));
    let cyan = aci_to_rgba(&Color::Index(4));
    let faded_red = rgb(fade_toward_bg(red, bg));
    let faded_cyan = rgb(fade_toward_bg(cyan, bg));
    assert!(!colours.iter().any(|c| close(*c, rgb(red))), "a line kept the full red: {colours:?}");
    assert!(colours.iter().any(|c| close(*c, faded_red)), "the red reference's line fades: {colours:?}");
    assert!(colours.iter().any(|c| close(*c, faded_cyan)), "the ByBlock line fades once: {colours:?}");
    let twice = rgb(fade_toward_bg(fade_toward_bg(cyan, bg), bg));
    assert!(!colours.iter().any(|c| close(*c, twice)), "a line faded twice: {colours:?}");
}
