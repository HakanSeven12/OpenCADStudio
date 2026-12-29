//! Viewports that freeze the same layers show the same text, at any scale:
//! the base's glyphs without those of the objects they hide. They draw it
//! from one set, uploaded once, as their wires draw one arena; each viewport
//! at another scale held a copy of its own.

use document::entities::{Line, Text, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::{add_fence_linetype, add_layer, frame};
use crate::scene::pipeline::text_gpu::TextVertex;
use crate::scene::Scene;

/// A note and a line on each of three layers in the model, one above the
/// other, a fence (a complex linetype, which every viewport walks at its own
/// scale) and a sheet of viewports onto them, each at the scale and freezing
/// the layers given, eight to a row.
fn sheet(views: &[(&[&str], f64)]) -> Scene {
    let mut scene = Scene::new();
    add_fence_linetype(&mut scene);
    let mut layers = std::collections::HashMap::new();
    for (index, name) in ["KEEP", "NOTES", "OTHER"].into_iter().enumerate() {
        layers.insert(name, add_layer(&mut scene, name));
        let y = 10.0 * index as f64;
        let mut text = Text::with_value(name, Vector3::new(0.0, y + 4.0, 0.0));
        text.height = 2.5;
        text.common.layer = name.to_string();
        scene.add_entity(EntityType::Text(Box::new(text)));
        let mut line = Line::from_points(
            Vector3::new(0.0, y + 2.0, 0.0),
            Vector3::new(20.0, y + 2.0, 0.0),
        );
        line.common.layer = name.to_string();
        scene.add_entity(EntityType::Line(line));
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
        viewport.frozen_layers = names
            .iter()
            .map(|name| layers[name])
            .collect::<Vec<Handle>>();
        scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    }
    scene
}

/// The heights of the notes a viewport's text draws (0 for KEEP, 10 for
/// NOTES, 20 for OTHER), each once; the fence's glyphs lie above them.
fn notes_drawn(glyphs: &[TextVertex]) -> Vec<i32> {
    let mut rows: Vec<i32> = glyphs
        .iter()
        .filter(|glyph| glyph.pos[1] < 30.0)
        .map(|glyph| (glyph.pos[1] / 10.0).floor() as i32 * 10)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

#[test]
fn viewports_freezing_the_same_layers_draw_one_text_set() {
    let scene = sheet(&[
        (&["NOTES"], 1.0),
        (&["NOTES"], 2.0),
        (&[], 1.0),
        (&["OTHER"], 1.0),
    ]);
    let primitive = frame(&scene);
    let views: Vec<_> = primitive
        .viewports
        .iter()
        .filter(|viewport| viewport.arena_base.is_some())
        .collect();
    assert_eq!(views.len(), 4, "every model viewport draws from the base");
    let text = |index: usize| {
        let base = views[index].arena_base.as_ref().unwrap();
        views[index]
            .text_verts
            .vertices()
            .chain(base.overlay_text.vertices())
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        notes_drawn(&text(0)),
        [0, 20],
        "a viewport freezing NOTES shows KEEP and OTHER"
    );
    assert_eq!(
        notes_drawn(&text(2)),
        [0, 10, 20],
        "one freezing nothing shows all three"
    );
    assert_eq!(
        notes_drawn(&text(3)),
        [0, 10],
        "one freezing OTHER shows KEEP and NOTES"
    );
    assert!(
        std::sync::Arc::ptr_eq(&views[0].text_verts, &views[1].text_verts),
        "the two viewports freezing NOTES draw one text set, whatever their scale"
    );
    assert!(!std::sync::Arc::ptr_eq(
        &views[0].text_verts,
        &views[3].text_verts
    ));
}

/// A viewport freezing another layer, then `count` viewports freezing NOTES,
/// each at a scale of its own (so each walks the fence apart).
fn many_notes_views(count: usize) -> Vec<(&'static [&'static str], f64)> {
    let mut views: Vec<(&'static [&'static str], f64)> = vec![(&["OTHER"], 1.0)];
    views.extend((0..count).map(|index| (&["NOTES"][..], 1.0 + 0.25 * index as f64)));
    views
}

#[test]
fn a_sheet_of_many_viewports_freezing_the_same_layers_draws_one_text_set() {
    // More views than the gathered sets used to be kept for: a set gathered
    // again midway was another copy, unknown to the views before it.
    let scene = sheet(&many_notes_views(21));
    let primitive = frame(&scene);
    let texts: Vec<_> = primitive
        .viewports
        .iter()
        .filter(|viewport| viewport.arena_base.is_some())
        .map(|viewport| std::sync::Arc::clone(&viewport.text_verts))
        .collect();
    assert_eq!(texts.len(), 22, "every viewport is on the canvas");
    let apart = texts[2..]
        .iter()
        .filter(|text| !std::sync::Arc::ptr_eq(text, &texts[1]))
        .count();
    assert_eq!(
        apart, 0,
        "the 21 viewports freezing NOTES draw one text set"
    );
}

/// The text bytes the GPU holds once a sheet freezing `frozen` is drawn.
#[cfg(not(target_arch = "wasm32"))]
fn text_bytes_on_the_gpu(
    device: &iced::wgpu::Device,
    queue: &iced::wgpu::Queue,
    views: &[(&[&str], f64)],
) -> u64 {
    use crate::scene::pipeline::MultiPipeline;

    let scene = sheet(views);
    let primitive = frame(&scene);
    assert_eq!(
        primitive
            .viewports
            .iter()
            .filter(|viewport| viewport.arena_base.is_some())
            .count(),
        views.len(),
        "every viewport is on the canvas"
    );
    let mut pipeline =
        MultiPipeline::new_headless(device, queue, iced::wgpu::TextureFormat::Rgba8Unorm);
    let bounds = iced::Rectangle::with_size(iced::Size::new(1000.0, 400.0));
    primitive.prepare_offscreen(&mut pipeline, device, queue, &bounds);
    pipeline.gpu_live_bytes().text
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a GPU adapter"]
fn viewports_freezing_the_same_layers_upload_their_text_once() {
    use iced::futures::executor::block_on;
    use iced::wgpu;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let two = text_bytes_on_the_gpu(&device, &queue, &[(&["OTHER"], 1.0), (&["NOTES"], 1.0)]);
    assert!(two > 0, "the notes are on the GPU");
    // The first viewport holds the arena the others draw and freezes another
    // layer: the text of the NOTES viewports is shared among themselves.
    let many = many_notes_views(21);
    assert_eq!(
        text_bytes_on_the_gpu(&device, &queue, &many),
        two,
        "21 viewports freezing NOTES hold the text of one"
    );
}
