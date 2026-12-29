//! A layer frozen in a layout's sheet viewport (the paper itself, id 1) hides
//! the objects the sheet holds on that layer, in that layout only: lines and
//! texts, wipeouts, a viewport's frame. What a viewport on that layer shows of
//! the model stays, and another layout shows the layer.

use document::entities::{Line, Viewport, Wipeout};
use document::tables::Layer;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

use crate::scene::Scene;

const HIDDEN: &str = "HIDDEN ON THIS SHEET";

fn add_layer(scene: &mut Scene, name: &str) -> Handle {
    let document = &mut scene.session.document;
    let mut layer = Layer::new(name);
    layer.handle = document.allocate_handle();
    let handle = layer.handle;
    document.layers.add(layer).unwrap();
    handle
}

fn line(y: f64, layer: &str) -> EntityType {
    let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(100.0, y, 0.0));
    line.common.layer = layer.to_string();
    EntityType::Line(line)
}

fn named(scene: &Scene, handle: Handle) -> bool {
    let name = handle.value().to_string();
    scene.whole_hit_test_wires().wires.iter().any(|wire| wire.name == name)
}

/// The objects of the sheet `A`, whose sheet viewport freezes `HIDDEN`.
struct SheetA {
    kept: Handle,
    hidden: Handle,
    wipeout: Handle,
    viewport: Handle,
}

fn sheet_a(scene: &mut Scene) -> SheetA {
    scene.add_entity(line(0.0, "0"));
    let frozen = add_layer(scene, HIDDEN);
    scene.session.document.add_layout("A").expect("unique layout");
    scene.set_current_layout("A".to_string());
    scene.ensure_sheet_viewport("A");
    let kept = scene.add_entity(line(10.0, "0"));
    let hidden = scene.add_entity(line(20.0, HIDDEN));
    let mut mask = Wipeout::polygonal(
        &[
            Vector2::new(0.0, 30.0),
            Vector2::new(40.0, 30.0),
            Vector2::new(40.0, 50.0),
            Vector2::new(0.0, 50.0),
        ],
        0.0,
    );
    mask.common.layer = HIDDEN.to_string();
    let wipeout = scene.add_entity(EntityType::Wipeout(Box::new(mask)));
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(150.0, 50.0, 0.0);
    viewport.width = 60.0;
    viewport.height = 40.0;
    viewport.view_target = Vector3::new(50.0, 0.0, 0.0);
    viewport.view_height = 40.0;
    viewport.common.layer = HIDDEN.to_string();
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    let sheet = scene.current_layout_sheet_viewport_handle();
    match scene.session.document.get_entity_mut(sheet) {
        Some(EntityType::Viewport(sheet)) => sheet.frozen_layers = vec![frozen],
        _ => panic!("layout A has its sheet viewport"),
    }
    SheetA { kept, hidden, wipeout, viewport }
}

#[test]
fn a_layer_frozen_in_the_sheet_viewport_hides_the_sheet_objects_on_it() {
    let mut scene = Scene::new();
    let a = sheet_a(&mut scene);

    assert!(named(&scene, a.kept), "a line on another layer shows");
    assert!(!named(&scene, a.hidden), "a line on the frozen layer still shows on the sheet");
    assert!(!named(&scene, a.viewport), "the frame of a viewport on the frozen layer still shows");
    assert!(
        scene.paper_viewport_handles().2.contains(&a.viewport),
        "the viewport on the frozen layer stops showing the model"
    );
    let masks = |models: &[crate::scene::model::hatch_model::HatchModel]| {
        models.iter().any(|model| model.entity == Some(a.wipeout))
    };
    assert!(!masks(&scene.paper_canvas_wipeouts()), "a wipeout on the frozen layer still masks the sheet");
    assert!(!masks(&scene.paper_plot_wipeouts()), "a wipeout on the frozen layer still plots");
}

#[test]
fn a_layer_frozen_in_one_sheet_viewport_shows_on_another_sheet() {
    let mut scene = Scene::new();
    sheet_a(&mut scene);
    scene.session.document.add_layout("B").expect("unique layout");
    scene.set_current_layout("B".to_string());
    scene.ensure_sheet_viewport("B");
    let shown = scene.add_entity(line(20.0, HIDDEN));
    assert!(named(&scene, shown), "sheet B hides a layer only sheet A freezes");
}
