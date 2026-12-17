//! Viewports at one scale draw the objects the scale reaches alike, whatever
//! other layers each one freezes: their overlays share those parts, which the
//! GPU then holds once.

use document::entities::{Line, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::{add_fence_linetype, add_layer, frame};
use crate::scene::model::wire_model::WireModel;
use crate::scene::view::render::ArenaBase;
use crate::scene::Scene;

/// Long fence lines, each walked into thousands of dashes and glyphs.
const FENCES: u32 = 12;

/// Fences in the model beside a line on each of two other layers, and a sheet
/// of four viewports: three at 1:1 (freezing one layer, the other, nothing)
/// and one at 1:2.
fn sheet() -> (Scene, Vec<Handle>) {
    let mut scene = Scene::new();
    add_fence_linetype(&mut scene);
    add_layer(&mut scene, "FENCE_L");
    let other = add_layer(&mut scene, "OTHER");
    let spare = add_layer(&mut scene, "SPARE");
    for index in 0..FENCES {
        let y = f64::from(index) * 3.0;
        let mut fence = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(2000.0, y, 0.0));
        fence.common.layer = "FENCE_L".to_string();
        fence.common.linetype = "FENCE".to_string();
        scene.add_entity(EntityType::Line(fence));
    }
    for (layer, y) in [("OTHER", 60.0), ("SPARE", 70.0)] {
        let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(10.0, y, 0.0));
        line.common.layer = layer.to_string();
        scene.add_entity(EntityType::Line(line));
    }

    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    scene.session.document.header.paper_space_linetype_scaling = true;
    let mut viewports = Vec::new();
    for (index, (ratio, frozen)) in [(1.0, vec![other]), (1.0, vec![spare]), (1.0, vec![]), (2.0, vec![other])]
        .into_iter()
        .enumerate()
    {
        scene.add_scale(&format!("1:{ratio}"), 1.0, ratio);
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(45.0 * index as f64, 0.0, 0.0);
        viewport.width = 40.0;
        viewport.height = 40.0;
        viewport.view_target = Vector3::new(20.0, 20.0, 0.0);
        viewport.view_height = 40.0 * ratio;
        viewport.custom_scale = 1.0 / ratio;
        viewport.frozen_layers = frozen;
        viewports.push(scene.add_entity(EntityType::Viewport(Box::new(viewport))));
    }
    (scene, viewports)
}

/// Whether `wire` draws one of the fences.
fn is_fence(scene: &Scene, wire: &WireModel) -> bool {
    Scene::handle_from_wire_name(&wire.name)
        .and_then(|handle| scene.session.document.get_entity(handle))
        .is_some_and(|entity| entity.common().layer == "FENCE_L")
}

/// The key of the part of `base`'s overlay that draws the fences, checking
/// that every fence wire is in it and none in the view's own wires.
fn fence_part(scene: &Scene, base: &ArenaBase, index: usize) -> u64 {
    let fence = |range: std::ops::Range<usize>| {
        base.overlay[range].iter().filter(|wire| is_fence(scene, wire)).count()
    };
    let own_start = base.overlay_parts.last().map_or(0, |part| part.range.end);
    assert_eq!(fence(own_start..base.overlay.len()), 0, "viewport {index}: no fence wire is its own");
    let parts: Vec<u64> = base
        .overlay_parts
        .iter()
        .filter(|part| fence(part.range.clone()) > 0)
        .map(|part| part.key)
        .collect();
    assert_eq!(parts.len(), 1, "viewport {index}: one part draws the fences");
    parts[0]
}

#[test]
fn viewports_at_one_scale_share_the_part_the_scale_reaches() {
    let (scene, viewports) = sheet();
    let primitive = frame(&scene);
    let bases: Vec<&ArenaBase> = primitive
        .viewports
        .iter()
        .filter_map(|viewport| viewport.arena_base.as_ref())
        .collect();
    assert_eq!(bases.len(), viewports.len(), "every model viewport draws from the base");
    let keys: Vec<u64> = bases.iter().enumerate().map(|(index, base)| fence_part(&scene, base, index)).collect();
    assert_eq!(keys[0], keys[1], "freezing another layer does not change the fences");
    assert_eq!(keys[0], keys[2], "nor does freezing none");
    assert_ne!(keys[0], keys[3], "another scale walks the fences apart");
}

#[test]
fn a_shared_part_leaves_no_wire_of_the_overlay_out() {
    let (scene, _) = sheet();
    let primitive = frame(&scene);
    for (index, base) in primitive
        .viewports
        .iter()
        .filter_map(|viewport| viewport.arena_base.as_ref())
        .enumerate()
    {
        let mut covered = 0;
        let mut next = 0;
        for part in base.overlay_parts.iter() {
            assert_eq!(part.range.start, next, "viewport {index}: the parts run one after another");
            covered += part.range.len();
            next = part.range.end;
        }
        assert!(covered > 0, "viewport {index}: the fences are a shared part");
        assert!(next <= base.overlay.len(), "viewport {index}");
    }
}
