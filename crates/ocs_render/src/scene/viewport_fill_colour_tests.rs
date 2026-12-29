//! The fills a viewport plots take the layer overrides of that viewport, as
//! its lines do.

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, HatchPatternLine, Insert, PolylineEdge, Viewport};
use document::objects::{KnownXRecordKind, XRecordValue};
use document::types::{Color, Vector2, Vector3};
use document::EntityType;

use crate::scene::base_walk_tests::add_layer;
use crate::scene::Scene;

const RED: [f32; 3] = [1.0, 0.0, 0.0];

fn square(x: f64, pattern: bool) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = !pattern;
    hatch.common.layer = "FILL".into();
    if pattern {
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::ZERO,
            offset: Vector2::new(0.0, 1.0),
            dash_lengths: Vec::new(),
        }];
    }
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[x, 0.0], [x + 5.0, 0.0], [x + 5.0, 5.0], [x, 5.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    EntityType::Hatch(Box::new(hatch))
}

/// A sheet with one viewport onto a solid fill, a pattern and a block's fill
/// on layer FILL, red in that viewport only when `red`.
fn sheet(red: bool) -> Scene {
    let mut scene = Scene::new();
    let layer = add_layer(&mut scene, "FILL");
    scene.define_block_raw("TREE", Vector3::ZERO, vec![square(0.0, false)]);
    scene.add_entity(square(0.0, false));
    scene.add_entity(square(10.0, true));
    scene.add_entity(EntityType::Insert(Box::new(Insert::new("TREE", Vector3::new(20.0, 0.0, 0.0)))));
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    viewport.width = 50.0;
    viewport.height = 20.0;
    viewport.view_target = Vector3::new(12.0, 3.0, 0.0);
    viewport.view_height = 20.0;
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    if red {
        scene.session.document.set_layer_viewport_override(
            layer,
            KnownXRecordKind::LayerViewportColorOverride,
            viewport,
            XRecordValue::Int32(
                crate::scene::view::render::pack_layer_override_color(&Color::from_index(1)).unwrap(),
            ),
        );
    }
    scene
}

/// The plotted colour and index of the pattern and of the two solid fills.
fn plotted(scene: &Scene) -> Vec<([f32; 3], u8)> {
    let (patterns, fills, ..) = scene.viewport_plot_fills();
    assert_eq!((patterns.len(), fills.len()), (1, 2), "the pattern, and both solid fills");
    let rgb = |c: [f32; 4]| [c[0], c[1], c[2]];
    patterns
        .iter()
        .map(|(wire, _)| (rgb(wire.color), wire.aci))
        .chain(fills.iter().map(|fill| (rgb(fill.color), fill.aci)))
        .collect()
}

#[test]
fn fills_plot_in_the_layer_colour_of_their_viewport() {
    assert_eq!(plotted(&sheet(true)), [(RED, 1); 3]);
    assert!(
        plotted(&sheet(false)).iter().all(|&(rgb, aci)| rgb != RED && aci != 1),
        "without an override the layer's own colour"
    );
}
