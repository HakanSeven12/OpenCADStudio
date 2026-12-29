//! Seen straight from above, ground the drawing lies on hides none of it.

use super::gpu_tests::{draw_offscreen, test_device, OFFSCREEN_SIDE};
use super::*;
use crate::scene::backdrop::BACKDROP_APP;
use crate::scene::Scene;
use document::entities::{Insert, Line, Mesh, ViewportRenderMode};
use document::types::{Color, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::EntityType;
use iced::futures::executor::block_on;

/// A level square from `x` to 20 at height `z`.
fn slab(x: f64, z: f64, [r, g, b]: [u8; 3]) -> EntityType {
    let corners = [[x, 0.0], [20.0, 0.0], [20.0, 20.0], [x, 20.0]];
    let mut slab = EntityType::Mesh(Box::new(Mesh::from_quads(
        corners.map(|[x, y]| Vector3::new(x, y, z)).to_vec(),
        &[(0, 1, 2, 3)],
    )));
    slab.common_mut().color = Color::Rgb { r, g, b };
    slab
}

fn marked(mut entity: EntityType) -> EntityType {
    let mut record = ExtendedDataRecord::new(BACKDROP_APP);
    record.add_value(XDataValue::Integer16(1));
    entity.common_mut().extended_data.add_record(record);
    entity
}

/// A red line over the middle of the view, on the plane of the drawing.
fn line() -> EntityType {
    let mut line = EntityType::Line(Line::from_points(
        Vector3::new(1.0, 10.0, 0.0),
        Vector3::new(19.0, 10.0, 0.0),
    ));
    line.common_mut().color = Color::Rgb { r: 255, g: 0, b: 0 };
    line
}

pub(super) struct Studio {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: MultiPipeline,
}

impl Studio {
    pub(super) fn new() -> Self {
        let (device, queue) = test_device();
        let pipeline = MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        Self { device, queue, pipeline }
    }

    /// The drawing with a block of `member`, seen from above (`tilt` 0) or
    /// from as many radians beside that.
    pub(super) fn picture(
        &mut self,
        entities: Vec<EntityType>,
        member: Option<EntityType>,
        mode: ViewportRenderMode,
        tilt: f32,
    ) -> Vec<u8> {
        let mut scene = Scene::new();
        if let Some(member) = member {
            scene.define_block_raw("GROUND", Vector3::ZERO, vec![member]);
        }
        for entity in entities {
            scene.add_entity(entity);
        }
        {
            let mut camera = scene.view_state.camera.borrow_mut();
            camera.rotation = glam::Quat::from_rotation_x(tilt);
            camera.fit_to_bounds(
                glam::Vec3::new(0.0, 0.0, -1.0),
                glam::Vec3::new(20.0, 20.0, 10.0),
                1.0,
            );
        }
        let side = OFFSCREEN_SIDE as f32;
        let frame = scene.build_viewports(
            Rectangle::with_size(Size::new(side, side)),
            mode,
            None,
            false,
            false,
            [1.0; 4],
        );
        draw_offscreen(&self.device, &self.queue, &mut self.pipeline, &frame)
    }
}

/// The pixels with the red of the line, which may share one with the ground.
fn red(pixels: &[u8]) -> usize {
    pixels
        .chunks(4)
        .filter(|pixel| pixel[0] > 80 && pixel[1] < 60)
        .count()
}

/// How much greener than blue the picture is at a place `x` of its width.
fn green_over_blue(pixels: &[u8], x: f32) -> i32 {
    let row = OFFSCREEN_SIDE / 4;
    let at = ((row * OFFSCREEN_SIDE + (x * OFFSCREEN_SIDE as f32) as u32) * 4) as usize;
    i32::from(pixels[at + 1]) - i32::from(pixels[at + 2])
}

#[test]
#[ignore = "requires a GPU adapter"]
fn ground_hides_nothing_of_the_drawing_seen_from_above() {
    use ViewportRenderMode::{FlatShaded, GouraudShadedWithEdges};
    const BLUE: [u8; 3] = [0, 0, 255];
    const GREEN: [u8; 3] = [0, 255, 0];
    let mut studio = Studio::new();
    let validation = studio.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let insert = || EntityType::Insert(Box::new(Insert::new("GROUND", Vector3::ZERO)));

    for mode in [FlatShaded, GouraudShadedWithEdges] {
        let high = || slab(0.0, 8.0, BLUE);
        let alone = studio.picture(vec![line()], None, mode, 0.0);
        assert!(red(&alone) > 100, "{mode:?}: the line shows, {} red", red(&alone));
        let hidden = studio.picture(vec![line(), high()], None, mode, 0.0);
        assert_eq!(red(&hidden), 0, "{mode:?}: a slab above a line hides it");
        for (name, entities, member) in [
            ("a marked slab", vec![line(), marked(high())], None),
            ("a marked slab in a block", vec![line(), insert()], Some(marked(high()))),
            ("a slab in a marked insert", vec![line(), marked(insert())], Some(high())),
        ] {
            let shown = studio.picture(entities, member, mode, 0.0);
            assert!(red(&shown) > 100, "{mode:?}: {name} hides the line, {} red", red(&shown));
        }

        let beside = studio.picture(vec![line(), marked(high())], None, mode, 0.3);
        assert_eq!(red(&beside), 0, "{mode:?}: from beside, a marked slab is where it is");

        let low = || marked(slab(0.0, 2.0, BLUE));
        let half = || marked(slab(10.0, 6.0, GREEN));
        for ground in [vec![low(), half()], vec![half(), low()]] {
            let ground = studio.picture(ground, None, mode, 0.0);
            assert!(green_over_blue(&ground, 0.3) < -20, "{mode:?}: the lower ground shows");
            assert!(green_over_blue(&ground, 0.7) > 20, "{mode:?}: the higher ground lies over it");
        }
    }
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}

/// Bare nets have no faces that tell their heights apart: of two edges on one
/// spot, seen from above, the one later in the draw order shows.
#[test]
#[ignore = "requires a GPU adapter"]
fn ground_in_a_wireframe_lies_in_its_draw_order_seen_from_above() {
    let (device, queue) = test_device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let mut studio = Studio { device, queue, pipeline };
    for mode in [ViewportRenderMode::Wireframe2D, ViewportRenderMode::Wireframe3D] {
        for red_height in [2.0, 6.0] {
            let red_net = || marked(slab(5.0, red_height, [255, 0, 0]));
            let green_net = || marked(slab(5.0, 8.0 - red_height, [0, 255, 0]));
            let last = red(&studio.picture(vec![green_net(), red_net()], None, mode, 0.0));
            let first = red(&studio.picture(vec![red_net(), green_net()], None, mode, 0.0));
            assert!(last > 40, "{mode:?}: the later net shows at height {red_height}, {last} red");
            assert!(first < last / 4, "{mode:?}: the later net covers one at {red_height}, {first} red");
        }
    }
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}
