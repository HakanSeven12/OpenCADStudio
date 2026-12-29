//! A block reference on a layer that is turned off still draws what its block
//! holds on layers that are on: only its members on layer 0, which show on
//! the reference's layer, go with it. The same holds for a reference or a
//! dimension nested inside a block. A frozen layer hides the whole reference.

use document::entities::{
    BoundaryEdge, BoundaryPath, Dimension, DimensionLinear, Hatch, Insert, Line, LwPolyline,
    LwVertex, PolylineEdge,
};
use document::tables::Layer;
use document::types::{Vector2, Vector3};
use document::EntityType;

use crate::scene::model::hatch_model::HatchModel;
use crate::scene::model::instance_model::expand_stubs;
use crate::scene::Scene;

fn line_on(layer: &str, y: f64) -> EntityType {
    let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(1.0, y, 0.0));
    line.common.layer = layer.to_string();
    EntityType::Line(line)
}

fn insert_on(block: &str, layer: &str) -> EntityType {
    let mut insert = Insert::new(block, Vector3::ZERO);
    insert.common.layer = layer.into();
    EntityType::Insert(Box::new(insert))
}

/// A dimension on `layer` whose picture block is `block`.
fn dimension_on(block: &str, layer: &str) -> EntityType {
    let mut dimension = DimensionLinear::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    dimension.base.block_name = block.to_string();
    dimension.base.common.layer = layer.into();
    EntityType::Dimension(Box::new(Dimension::Linear(dimension)))
}

/// Layers REF and PLAIN, OFF turned off and FROZEN frozen, and a block PARTS
/// of a line on PLAIN and a line on layer 0.
fn scene_with_parts() -> Scene {
    let mut scene = Scene::new();
    for name in ["REF", "PLAIN", "OFF", "FROZEN"] {
        let mut layer = Layer::new(name);
        layer.handle = scene.session.document.allocate_handle();
        layer.flags.off = name == "OFF";
        layer.flags.frozen = name == "FROZEN";
        scene.session.document.layers.add(layer).unwrap();
    }
    scene
        .define_block_from_owned_entities(
            vec![line_on("PLAIN", 0.0), line_on("0", 1.0)],
            "PARTS",
            glam::DVec3::ZERO,
        )
        .expect("the definition is created");
    scene
}

/// `scene` with `member` inside a block OUTER placed on REF.
fn nest(scene: &mut Scene, member: EntityType) {
    scene
        .define_block_from_owned_entities(vec![member], "OUTER", glam::DVec3::ZERO)
        .expect("the outer definition is created");
    scene.add_entity(insert_on("OUTER", "REF"));
}

/// The layers the model's lines show on.
fn layers_seen(scene: &Scene) -> Vec<String> {
    let wires = scene.entity_wires();
    let mut layers: Vec<String> = expand_stubs(&wires)
        .iter()
        .filter(|wire| !wire.points.is_empty())
        .filter_map(|wire| wire.effective_layer_str().map(str::to_string))
        .collect();
    layers.sort();
    layers.dedup();
    layers
}

#[test]
fn dimension_does_not_rebuild_a_picture_hidden_by_its_layer() {
    let mut scene = scene_with_parts();
    scene
        .define_block_from_owned_entities(
            vec![line_on("OFF", 0.0)],
            "HIDDEN_PICTURE",
            glam::DVec3::ZERO,
        )
        .expect("the picture block is created");
    scene.add_entity(dimension_on("HIDDEN_PICTURE", "OFF"));

    assert!(
        scene.entity_wires().iter().all(|wire| {
            wire.points.is_empty()
                && wire.fill_tris.is_empty()
                && wire.text_verts.is_empty()
        }),
        "an empty picture on an off layer must not fall back to rebuilt dimension lines"
    );
}

#[test]
fn a_picture_of_only_definition_points_is_rebuilt() {
    let mut scene = scene_with_parts();
    let point = document::entities::Point::at(Vector3::ZERO);
    scene
        .define_block_from_owned_entities(
            vec![EntityType::Point(point)],
            "POINT_PICTURE",
            glam::DVec3::ZERO,
        )
        .expect("the picture block is created");
    scene.add_entity(dimension_on("POINT_PICTURE", "0"));
    assert!(scene.entity_wires().iter().any(|wire| !wire.points.is_empty()));
}

#[test]
fn layoff_hides_lines_polylines_and_layer_zero_block_members() {
    for kind in ["line", "polyline", "block", "xref"] {
        let mut scene = scene_with_parts();
        match kind {
            "line" => {
                scene.add_entity(line_on("REF", 0.0));
            }
            "polyline" => {
                let mut polyline = LwPolyline::new();
                polyline.common.layer = "REF".into();
                polyline.vertices = vec![
                    LwVertex::new(document::types::Vector2::new(0.0, 0.0)),
                    LwVertex::new(document::types::Vector2::new(1.0, 0.0)),
                ];
                scene.add_entity(EntityType::LwPolyline(polyline));
            }
            "block" | "xref" => {
                scene
                    .define_block_from_owned_entities(
                        vec![line_on("0", 0.0)],
                        "LAYER_ZERO_MEMBER",
                        glam::DVec3::ZERO,
                    )
                    .unwrap();
                if kind == "xref" {
                    scene
                        .session
                        .document
                        .block_records
                        .iter_mut()
                        .find(|record| record.name == "LAYER_ZERO_MEMBER")
                        .unwrap()
                        .flags
                        .is_xref = true;
                }
                let mut insert = Insert::new("LAYER_ZERO_MEMBER", Vector3::ZERO);
                insert.common.layer = "REF".into();
                scene.add_entity(EntityType::Insert(Box::new(insert)));
            }
            _ => unreachable!(),
        }
        let drawn = |scene: &Scene| scene.entity_wires().iter().any(|wire| !wire.points.is_empty());
        assert!(drawn(&scene), "{kind} should initially be visible");

        scene.session.document.layers.get_mut("REF").unwrap().turn_off();
        scene.invalidate_layer_visibility(&["REF".into()]);
        assert!(!drawn(&scene), "LAYOFF must hide {kind} on REF");
    }
}

#[test]
fn a_reference_on_an_off_layer_draws_its_members_on_layers_that_are_on() {
    let mut scene = scene_with_parts();
    scene.add_entity(insert_on("PARTS", "OFF"));

    assert_eq!(
        layers_seen(&scene),
        ["PLAIN"],
        "the line on PLAIN shows; the line on layer 0 shows on OFF and is hidden"
    );
}

#[test]
fn a_nested_reference_on_an_off_layer_draws_its_members_on_layers_that_are_on() {
    let mut scene = scene_with_parts();
    nest(&mut scene, insert_on("PARTS", "OFF"));

    assert_eq!(layers_seen(&scene), ["PLAIN"]);
}

#[test]
fn a_nested_dimension_on_an_off_layer_draws_its_picture_on_layers_that_are_on() {
    let mut scene = scene_with_parts();
    nest(&mut scene, dimension_on("PARTS", "OFF"));

    assert_eq!(layers_seen(&scene), ["PLAIN"]);
}

#[test]
fn a_reference_on_a_frozen_layer_hides_all_its_members() {
    let mut scene = scene_with_parts();
    scene.add_entity(insert_on("PARTS", "FROZEN"));
    assert_eq!(layers_seen(&scene), Vec::<String>::new());

    let mut scene = scene_with_parts();
    nest(&mut scene, insert_on("PARTS", "FROZEN"));
    assert_eq!(layers_seen(&scene), Vec::<String>::new());
}

#[test]
fn layer_0_turned_off_leaves_a_reference_on_another_layer_whole() {
    let mut scene = scene_with_parts();
    scene.session.document.layers.get_mut("0").unwrap().flags.off = true;
    scene.add_entity(insert_on("PARTS", "REF"));

    assert_eq!(
        layers_seen(&scene),
        ["PLAIN", "REF"],
        "the line on layer 0 shows on REF"
    );
}

#[test]
fn turning_off_the_layer_of_a_drawn_reference_or_dimension_hides_its_layer_0_members() {
    for placed in [insert_on("PARTS", "REF"), dimension_on("PARTS", "REF")] {
        let mut scene = scene_with_parts();
        scene.add_entity(placed);
        assert_eq!(layers_seen(&scene), ["PLAIN", "REF"]);

        // #5351: the off toggle came after the first draw.
        scene.session.document.layers.get_mut("REF").unwrap().flags.off = true;
        scene.invalidate_layer_visibility(&["REF".to_string()]);
        assert_eq!(layers_seen(&scene), ["PLAIN"]);
    }
}

fn fill_on(layer: &str) -> EntityType {
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|(x, y)| Vector2::new(x, y))
            .to_vec(),
        true,
    )));
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.paths.push(path);
    hatch.common.layer = layer.to_string();
    EntityType::Hatch(Box::new(hatch))
}

/// A click finds the fills of a reference that are drawn, no others, and
/// knows the layer each shows on. A dimension follows the same rule.
#[test]
fn the_fills_a_click_finds_are_the_fills_drawn() {
    let sorted = |fills: &mut dyn Iterator<Item = &HatchModel>| {
        let mut layers: Vec<String> = fills
            .map(|fill| {
                fill.effective_layer
                    .as_deref()
                    .unwrap_or("none")
                    .to_string()
            })
            .collect();
        layers.sort();
        layers
    };
    // The layer of the reference, what is done to that layer (or "walk", a
    // LAYWALK that leaves it out), and the layers of the fills that show.
    let cases: [(&str, &str, &[&str]); 8] = [
        ("REF", "", &["PLAIN", "REF"]),
        ("OFF", "", &["PLAIN"]),
        ("FROZEN", "", &[]),
        ("REF", "walk", &[]),
        ("0", "", &["0", "PLAIN"]),
        ("0", "off", &["PLAIN"]),
        ("0", "freeze", &[]),
        ("0", "walk", &[]),
    ];
    for name in ["reference", "dimension"] {
        for (layer, change, want) in cases {
            let mut scene = scene_with_parts();
            scene
                .define_block_from_owned_entities(
                    vec![fill_on("PLAIN"), fill_on("0")],
                    "FILLS",
                    glam::DVec3::ZERO,
                )
                .expect("the definition is created");
            scene.add_entity(match name {
                "reference" => insert_on("FILLS", layer),
                _ => dimension_on("FILLS", layer),
            });
            let flags = &mut scene.session.document.layers.get_mut(layer).unwrap().flags;
            flags.off |= change == "off";
            flags.frozen |= change == "freeze";
            if change == "walk" {
                let plain = scene.session.document.layers.get("PLAIN").unwrap().handle;
                let space = scene.interaction_space_key_pub();
                scene
                    .session
                    .set_space_layer_walk(space, Some([plain].into_iter().collect()));
            }
            scene.bump_geometry();

            let what = format!("{name} on {layer} {change}");
            let clicked = scene.insert_hatches_for_click();
            assert_eq!(
                sorted(&mut clicked.values().flatten()),
                want,
                "clicked: {what}"
            );
            // The fills of a dimension are not drawn from this list.
            if name == "reference" {
                let drawn = scene.hatch_models_arc();
                assert_eq!(sorted(&mut drawn.iter()), want, "drawn: {what}");
            }
        }
    }
}
