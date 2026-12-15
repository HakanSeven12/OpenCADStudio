//! Index colours on screen: the scene draws an index in the display palette,
//! not in the RGB its properties show, and a light sheet darkens the greys
//! that would fade into it.

use document::entities::{Line, MText};
use document::types::{Color, Vector3};
use document::{Document, EntityType, Handle};

use crate::display::wire_model::WireModel;
use crate::scene::view::render::resolve_rules_for_bg;
use crate::scene::Scene;

const DARK: [f32; 4] = [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

fn steps(rgb: [f32; 4]) -> [u8; 3] {
    [0, 1, 2].map(|i| (rgb[i] * 255.0).round() as u8)
}

/// One line per index, and the handle of each.
fn lines(indices: &[u8]) -> (Document, Vec<(u8, Handle)>) {
    let mut document = Document::new();
    let mut handles = Vec::new();
    for (row, index) in indices.iter().enumerate() {
        let y = row as f64 * 10.0;
        let mut line = Line::from_coords(0.0, y, 0.0, 100.0, y, 0.0);
        line.common.color = Color::Index(*index);
        let handle = document.add_entity(EntityType::Line(line)).unwrap();
        handles.push((*index, handle));
    }
    (document, handles)
}

fn wires(document: Document, bg: [f32; 4]) -> Vec<WireModel> {
    let mut scene = Scene::new();
    scene.session.document = document;
    let mut wires: Vec<WireModel> = scene.entity_wires().as_ref().clone();
    resolve_rules_for_bg(&mut wires, bg);
    wires
}

fn drawn(indices: &[u8], bg: [f32; 4]) -> Vec<(u8, [u8; 3])> {
    let (document, handles) = lines(indices);
    let wires = wires(document, bg);
    handles
        .iter()
        .map(|(index, handle)| {
            let wire = wires
                .iter()
                .find(|wire| wire.name == handle.value().to_string())
                .unwrap_or_else(|| panic!("no wire for index {index}"));
            (*index, steps(wire.color))
        })
        .collect()
}

#[test]
fn index_colours_draw_in_the_display_palette_on_a_dark_background() {
    let indices = [9, 12, 14, 16, 250, 251, 252, 253, 254, 255];
    let expected = [
        (9, [192, 192, 192]),
        (12, [165, 0, 0]),
        (14, [127, 0, 0]),
        (16, [76, 0, 0]),
        (250, [0, 0, 0]),
        (251, [101, 101, 101]),
        (252, [102, 102, 102]),
        (253, [153, 153, 153]),
        (254, [204, 204, 204]),
        (255, [255, 255, 255]),
    ];
    assert_eq!(drawn(&indices, DARK), expected);
}

#[test]
fn a_light_sheet_darkens_the_greys_and_drops_the_lift_of_dark_blues() {
    let indices = [7, 12, 129, 139, 149, 209, 250, 251, 252, 253, 254, 255];
    let expected = [
        (7, [0, 0, 0]),
        (12, [165, 0, 0]),
        (129, [19, 38, 33]),
        (139, [19, 38, 38]),
        (149, [19, 33, 38]),
        (209, [33, 19, 38]),
        (250, [0, 0, 0]),
        (251, [45, 45, 45]),
        (252, [91, 91, 91]),
        (253, [137, 137, 137]),
        (254, [183, 183, 183]),
        (255, [179, 179, 179]),
    ];
    assert_eq!(drawn(&indices, WHITE), expected);
}

#[test]
fn the_same_colour_chosen_by_value_keeps_it_on_a_light_sheet() {
    let mut document = Document::new();
    let mut line = Line::from_coords(0.0, 0.0, 0.0, 100.0, 0.0, 0.0);
    line.common.color = Color::Rgb { r: 101, g: 101, b: 101 };
    let handle = document.add_entity(EntityType::Line(line)).unwrap();
    let wires = wires(document, WHITE);
    let wire = wires
        .iter()
        .find(|wire| wire.name == handle.value().to_string())
        .unwrap();
    assert_eq!(steps(wire.color), [101, 101, 101]);
}

#[test]
fn an_inline_index_colour_follows_the_sheet_too() {
    let mut document = Document::new();
    let mut text = MText::with_value(r"{\C253;GREY}", Vector3::new(0.0, 0.0, 0.0));
    text.height = 2.5;
    document
        .add_entity(EntityType::MText(Box::new(text)))
        .unwrap();
    let wires = wires(document, WHITE);
    let colours: Vec<[u8; 3]> = wires
        .iter()
        .flat_map(|wire| wire.text_verts.iter())
        .map(|vertex| steps(vertex.color))
        .collect();
    assert!(!colours.is_empty(), "the text draws no glyph");
    assert!(
        colours.iter().all(|rgb| *rgb == [137, 137, 137]),
        "colour 253 on a light sheet: {colours:?}"
    );
}
