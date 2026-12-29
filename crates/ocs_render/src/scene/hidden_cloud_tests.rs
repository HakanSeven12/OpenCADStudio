//! What the views of a large plan keep between frames, when one of them hides
//! a point cloud: its frame must not come back out of a set the views share.

use document::entities::{Insert, Line, ViewportRenderMode};
use document::types::Vector3;
use document::tables::BlockRecord;
use document::{EntityType, Handle};
use iced::{Rectangle, Size};

use crate::scene::view::render::ViewportData;
use crate::scene::view::render::Primitive;
use crate::scene::Scene;

/// More placements than a view draws without a window of its own.
const SIDE: u32 = 95;

/// A faded reference placed over and over, a line that stands for the frame
/// of a cloud (what is hidden goes by handle alone) and another line, in two
/// views side by side.
fn large_plan() -> (Scene, [Handle; 2]) {
    let mut scene = Scene::new();
    let line = |x: f64| Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x, 90.0, 0.0));
    let mut site = BlockRecord::new("SITE");
    site.flags.is_xref = true;
    site.handle = scene.session.document.allocate_handle();
    let mut member = line(0.0);
    member.common.owner_handle = site.handle;
    scene.session.document.block_records.add(site).unwrap();
    scene.session.document.add_entity(EntityType::Line(member)).unwrap();
    for index in 0..SIDE * SIDE {
        let at = Vector3::new(f64::from(index % SIDE), f64::from(index / SIDE), 0.0);
        scene.add_entity(EntityType::Insert(Box::new(Insert::new("SITE", at))));
    }
    let lines = [20.0, 40.0].map(|x| scene.add_entity(EntityType::Line(line(x))));
    scene.bump_geometry();
    scene.display_settings.display_options.xref = 50;
    scene.fit_all();
    scene.split_active_pane(false);
    (scene, lines)
}

fn drawn(scene: &Scene, tile: usize) -> Primitive {
    let bounds = Rectangle::with_size(Size::new(800.0, 800.0));
    scene.build_viewport_for_pane(bounds, tile, ViewportRenderMode::Wireframe2D, false, true, [1.0; 4])
}

/// Whether the view draws `handle`: from the set it shares with the others,
/// less what it hides of that, or from its own wires.
fn draws(view: &ViewportData, handle: Handle) -> bool {
    let has = |wires: &[crate::scene::WireModel]| {
        wires.iter().any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
    };
    let base = view.arena_base.as_ref().expect("a large plan draws from a shared set");
    let hidden = base.hidden.as_ref().is_some_and(|hidden| hidden.contains(&handle));
    (has(&base.wires.upgrade().expect("held")) && !hidden) || has(&base.overlay)
}

#[test]
fn a_view_of_a_large_plan_takes_no_hidden_frame_from_the_set_it_shares() {
    let (mut scene, [cloud, line]) = large_plan();
    let seen = |scene: &Scene| {
        [0, 1].map(|tile| {
            let primitive = drawn(scene, tile);
            let view = &primitive.viewports[0];
            [draws(view, cloud), draws(view, line)]
        })
    };
    let ids = |scene: &Scene| {
        [0, 1].map(|tile| {
            let primitive = drawn(scene, tile);
            let base = primitive.viewports[0].arena_base.as_ref().unwrap();
            (base.overlay_id, base.hidden_sig)
        })
    };
    assert_eq!(seen(&scene), [[true, true], [true, true]]);
    assert!(scene.set_hidden_clouds_of(1, [cloud].into()));
    assert_eq!(seen(&scene), [[true, true], [false, true]]);
    let [first, second] = ids(&scene);
    assert_ne!(first.0, second.0, "no view draws the upload of the other");
    assert_ne!(first.1, second.1);
    // The other way round, then neither: each after what was kept before.
    assert!(scene.set_hidden_clouds_of(0, [cloud].into()));
    assert!(scene.set_hidden_clouds_of(1, Default::default()));
    assert_eq!(seen(&scene), [[false, true], [true, true]]);
    assert!(scene.set_hidden_clouds_of(0, Default::default()));
    assert_eq!(seen(&scene), [[true, true], [true, true]]);
}

/// The copy of a view that hides something counts as memory of the views,
/// and goes when idle ones are given up.
#[test]
fn the_wires_of_a_view_that_hides_go_with_the_idle_ones() {
    let (mut scene, [cloud, _]) = large_plan();
    scene.set_hidden_clouds_of(1, [cloud].into());
    drop(drawn(&scene, 1));
    assert!(scene.hidden_cloud_wire_bytes() > 0);
    scene.discard_views_beside_model();
    assert_eq!(scene.hidden_cloud_wire_bytes(), 0);
    let primitive = drawn(&scene, 1);
    assert!(!draws(&primitive.viewports[0], cloud));
}
