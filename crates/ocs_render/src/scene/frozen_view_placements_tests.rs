//! A viewport freezing layers draws a copy of the shared base's block, circle
//! and ellipse placements with the objects it hides left out. The copy depends
//! on the base and on those objects alone, so viewports hiding the same
//! objects draw one copy, at any scale; each held a copy of its own.

#![cfg(not(target_arch = "wasm32"))]

use document::entities::{Circle, Insert, Line, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::futures::executor::block_on;
use iced::wgpu;

use crate::scene::base_walk_tests::{add_fence_linetype, add_layer, frame};
use crate::scene::pipeline::MultiPipeline;
use crate::scene::Scene;

/// On each of three layers, 40 references to a block of a circle and a line
/// (a definition referenced more than once is drawn from the block uploads)
/// and a circle of its own; a fence with a complex linetype, which every
/// viewport walks at its own scale; and a sheet of viewports onto them, each
/// at the scale and freezing the layers given, eight to a row.
fn sheet(views: &[(&[&str], f64)]) -> Scene {
    let mut scene = Scene::new();
    add_fence_linetype(&mut scene);
    let mut layers = std::collections::HashMap::new();
    for (index, name) in ["KEEP", "NOTES", "OTHER"].into_iter().enumerate() {
        layers.insert(name, add_layer(&mut scene, name));
        let block = format!("TREE_{name}");
        scene
            .define_block_from_owned_entities(
                vec![
                    EntityType::Circle(Circle::from_center_radius(Vector3::ZERO, 0.4)),
                    EntityType::Line(Line::from_points(
                        Vector3::new(-0.4, 0.0, 0.0),
                        Vector3::new(0.4, 0.0, 0.0),
                    )),
                ],
                &block,
                glam::DVec3::ZERO,
            )
            .expect("the definition is created");
        let y = 10.0 * index as f64;
        for column in 0..40 {
            let mut tree = Insert::new(&block, Vector3::new(f64::from(column) * 0.5, y + 2.0, 0.0));
            tree.common.layer = name.to_string();
            scene.add_entity(EntityType::Insert(tree));
        }
        let mut circle = Circle::from_center_radius(Vector3::new(5.0, y + 5.0, 0.0), 1.0);
        circle.common.layer = name.to_string();
        scene.add_entity(EntityType::Circle(circle));
    }
    let mut fence = Line::from_points(Vector3::new(0.0, 35.0, 0.0), Vector3::new(20.0, 35.0, 0.0));
    fence.common.linetype = "FENCE".to_string();
    scene.add_entity(EntityType::Line(fence));
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    scene.session.document.header.paper_space_linetype_scaling = true;
    for (index, &(names, ratio)) in views.iter().enumerate() {
        scene.add_scale(&format!("1:{ratio}"), 1.0, ratio);
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(
            -30.0 + 24.0 * (index % 8) as f64,
            20.0 - 24.0 * (index / 8) as f64,
            0.0,
        );
        viewport.width = 20.0;
        viewport.height = 20.0;
        viewport.view_target = Vector3::new(10.0, 20.0, 0.0);
        viewport.view_height = 40.0 * ratio;
        viewport.custom_scale = 20.0 / (40.0 * ratio);
        viewport.frozen_layers = names.iter().map(|name| layers[name]).collect::<Vec<Handle>>();
        scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    }
    scene
}

/// The bytes the GPU holds for the block, circle and ellipse placements and
/// the wires once a sheet of `views` is prepared.
fn placement_bytes_on_the_gpu(device: &wgpu::Device, queue: &wgpu::Queue, views: &[(&[&str], f64)]) -> u64 {
    let scene = sheet(views);
    let primitive = frame(&scene);
    assert_eq!(
        primitive
            .viewports
            .iter()
            .filter(|viewport| viewport.arena_base.is_some())
            .count(),
        views.len(),
        "every viewport is on the canvas and draws from the base"
    );
    let mut pipeline = MultiPipeline::new_headless(device, queue, wgpu::TextureFormat::Rgba8Unorm);
    let bounds = iced::Rectangle::with_size(iced::Size::new(1000.0, 400.0));
    primitive.prepare_offscreen(&mut pipeline, device, queue, &bounds);
    let live = pipeline.gpu_live_bytes();
    live.wires + live.block_geometry
}

#[test]
#[ignore = "requires a GPU adapter"]
fn viewports_freezing_the_same_layers_draw_one_copy_of_the_placements() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let two = placement_bytes_on_the_gpu(&device, &queue, &[(&["OTHER"], 1.0), (&["NOTES"], 1.0)]);
    assert!(two > 0, "the placements are on the GPU");
    // One viewport freezing another layer, then eleven freezing NOTES, each
    // at a scale of its own (so each walks the fence apart).
    let mut many: Vec<(&[&str], f64)> = vec![(&["OTHER"], 1.0)];
    many.extend((0..11).map(|index| (&["NOTES"][..], 1.0 + 0.25 * f64::from(index))));
    assert_eq!(
        placement_bytes_on_the_gpu(&device, &queue, &many),
        two,
        "eleven viewports freezing NOTES hold the placements of one"
    );
}
