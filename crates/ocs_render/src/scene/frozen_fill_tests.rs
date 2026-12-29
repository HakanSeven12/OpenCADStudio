//! A viewport freezing layers draws the fills of block references as a full
//! walk of the references with those layers frozen would: a reference on a
//! frozen layer, and a member on one at any depth, draw nothing.

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge, Viewport};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::add_layer;
use crate::scene::{HashSet, Scene};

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

struct Sheet {
    scene: Scene,
    /// Each viewport with the layers it freezes.
    viewports: Vec<(Handle, HashSet<Handle>)>,
    /// TREE on VISIBLE, TREE on FROZ, SIGN on VISIBLE, POST on VISIBLE, POST on FROZ.
    refs: [Handle; 5],
}

/// TREE fills on layer 0; SIGN fills on MEMB and on 0; POST holds a SIGN.
/// The sheet's viewports freeze nothing, FROZ, MEMB, and both.
fn sheet() -> Sheet {
    let mut scene = Scene::new();
    add_layer(&mut scene, "VISIBLE");
    let froz = add_layer(&mut scene, "FROZ");
    let memb = add_layer(&mut scene, "MEMB");
    scene.define_block_raw("TREE", Vector3::ZERO, vec![square("0", 0.0)]);
    scene.define_block_raw("SIGN", Vector3::ZERO, vec![square("MEMB", 0.0), square("0", 2.0)]);
    scene.define_block_raw(
        "POST",
        Vector3::ZERO,
        vec![EntityType::Insert(Box::new(Insert::new("SIGN", Vector3::new(0.0, 5.0, 0.0))))],
    );
    let refs = [
        reference(&mut scene, "TREE", "VISIBLE", 0.0),
        reference(&mut scene, "TREE", "FROZ", 10.0),
        reference(&mut scene, "SIGN", "VISIBLE", 20.0),
        reference(&mut scene, "POST", "VISIBLE", 30.0),
        reference(&mut scene, "POST", "FROZ", 40.0),
    ];
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewports = Vec::new();
    for (index, frozen) in [vec![], vec![froz], vec![memb], vec![froz, memb]].into_iter().enumerate() {
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(60.0 * index as f64, 0.0, 0.0);
        viewport.width = 50.0;
        viewport.height = 20.0;
        viewport.view_target = Vector3::new(25.0, 3.0, 0.0);
        viewport.view_height = 20.0;
        viewport.custom_scale = 1.0;
        viewport.frozen_layers = frozen.clone();
        let handle = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        viewports.push((handle, frozen.into_iter().collect()));
    }
    Sheet { scene, viewports, refs }
}

/// The references whose fills the viewport draws, one entry per fill.
fn hosts(scene: &Scene, viewport: Handle, frozen: &HashSet<Handle>) -> Vec<Handle> {
    let block = scene.content_render_block_handle();
    let spec = scene.view_spec(block, None, None, Some(frozen), Some(viewport));
    let mut hosts = scene.synced_hatch_models_hosted(&spec, false).1;
    hosts.sort();
    hosts
}

fn expected(refs: &[Handle; 5], counts: [usize; 5]) -> Vec<Handle> {
    let mut hosts: Vec<Handle> = refs
        .iter()
        .zip(counts)
        .flat_map(|(&host, count)| std::iter::repeat_n(host, count))
        .collect();
    hosts.sort();
    hosts
}

#[test]
fn a_viewport_freezing_layers_draws_the_fills_of_the_references_they_leave() {
    for indexed in [false, true] {
        let Sheet { scene, viewports, refs } = sheet();
        if indexed {
            *scene.caches.dependency_index_cache.borrow_mut() =
                Some(std::sync::Arc::new(scene.rebuild_dependency_index()));
        }
        let want = [[1, 1, 2, 2, 2], [1, 0, 2, 2, 0], [1, 1, 1, 1, 1], [1, 0, 1, 1, 0]];
        for ((viewport, frozen), counts) in viewports.iter().zip(want) {
            assert_eq!(
                hosts(&scene, *viewport, frozen),
                expected(&refs, counts),
                "fills per reference with {} layers frozen (layer index built: {indexed})",
                frozen.len(),
            );
        }
    }
}
