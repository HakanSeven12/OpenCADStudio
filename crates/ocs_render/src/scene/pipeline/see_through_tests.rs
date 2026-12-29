//! What lies under a see-through line or fill shows through it, whatever kind
//! of object it is.

use super::gpu_tests::{draw_offscreen, test_device, OFFSCREEN_SIDE};
use super::*;
use crate::scene::Scene;
use document::entities::{
    BoundaryEdge, BoundaryPath, Circle, Hatch, Insert, Line, PolylineEdge, Text, ViewportRenderMode,
};
use document::types::{Color, Transparency, Vector2, Vector3};
use document::EntityType;
use iced::futures::executor::block_on;

/// A white text, circle and line.
fn plain() -> Vec<EntityType> {
    let mut text = Text::new();
    text.value = "HEM".into();
    text.height = 5.0;
    text.insertion_point = Vector3::new(1.0, 2.0, 0.0);
    let mut plain = vec![
        EntityType::Text(Box::new(text)),
        EntityType::Circle(Circle::from_center_radius(Vector3::new(14.0, 14.0, 0.0), 4.0)),
        EntityType::Line(Line::from_points(
            Vector3::new(1.0, 9.0, 0.0),
            Vector3::new(8.0, 19.0, 0.0),
        )),
    ];
    for entity in &mut plain {
        entity.common_mut().color = Color::Rgb { r: 255, g: 255, b: 255 };
    }
    plain
}

/// The block every picture's drawing has: the see-through lines and circle.
const BLOCK: &str = "RED";

#[derive(Clone, Copy, Debug)]
enum Red {
    Lines,
    Block,
    Fill,
}

/// Red, half see-through: lines and a circle, a block of those, or a fill.
fn see_through(kind: Red) -> Vec<EntityType> {
    if let Red::Block = kind {
        // The second copy, out of view, makes them share their lines.
        return [0.0, 500.0]
            .map(|x| EntityType::Insert(Box::new(Insert::new(BLOCK, Vector3::new(x, 0.0, 0.0)))))
            .to_vec();
    }
    let mut red = if let Red::Fill = kind {
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]
                .map(|[x, y]| Vector2::new(x, y))
                .to_vec(),
            true,
        )));
        hatch.paths.push(path);
        vec![EntityType::Hatch(Box::new(hatch))]
    } else {
        let mut lines: Vec<_> = (0..20)
            .map(|i| {
                let y = f64::from(i) + 0.3;
                EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y, 0.0),
                    Vector3::new(20.0, y, 0.0),
                ))
            })
            .collect();
        lines.push(EntityType::Circle(Circle::from_center_radius(
            Vector3::new(6.0, 4.0, 0.0),
            3.0,
        )));
        lines
    };
    for entity in &mut red {
        entity.common_mut().color = Color::Rgb { r: 255, g: 0, b: 0 };
        entity.common_mut().transparency = Transparency::new(128);
    }
    red
}

fn picture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &mut MultiPipeline,
    entities: impl IntoIterator<Item = EntityType>,
    name: &str,
) -> Vec<u8> {
    let mut scene = Scene::new();
    scene.define_block_raw(BLOCK, Vector3::ZERO, see_through(Red::Lines));
    for entity in entities {
        scene.add_entity(entity);
    }
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(0.0, 0.0, -1.0),
        glam::Vec3::new(20.0, 20.0, 1.0),
        1.0,
    );
    let side = OFFSCREEN_SIDE as f32;
    let frame = scene.build_viewports(
        Rectangle::with_size(Size::new(side, side)),
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        false,
        [1.0; 4],
    );
    let pixels = draw_offscreen(device, queue, pipeline, &frame);
    if let Ok(path) = std::env::var("OCS_DEPTH_TEST_IMAGES") {
        let path = std::path::Path::new(&path).join(format!("see-through-{name}.png"));
        image::save_buffer(path, &pixels, OFFSCREEN_SIDE, OFFSCREEN_SIDE, image::ColorType::Rgba8)
            .unwrap();
    }
    pixels
}

#[test]
#[ignore = "requires a GPU adapter"]
fn what_lies_under_a_see_through_object_shows_through_it() {
    let (device, queue) = test_device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline =
        MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    for kind in [Red::Lines, Red::Block, Red::Fill] {
        let mut draw = |entities: Vec<EntityType>, name: &str| {
            picture(&device, &queue, &mut pipeline, entities, &format!("{kind:?}-{name}"))
        };
        let red = draw(see_through(kind), "alone");
        for (i, object) in ["text", "circle", "line"].into_iter().enumerate() {
            let under = plain().swap_remove(i);
            let alone = draw(vec![under.clone()], object);
            let both = draw(std::iter::once(under).chain(see_through(kind)).collect(), "both");
            // Where the object is light and the red lies over it. The background
            // is dark: what is hidden has no more green than that.
            let crossings: Vec<_> = alone
                .chunks(4)
                .zip(red.chunks(4))
                .zip(both.chunks(4))
                .filter(|((alone, red), _)| alone[1] > 180 && red[0] > 100)
                .map(|(_, both)| both)
                .collect();
            assert!(crossings.len() > 5, "{kind:?} over {object}: {} pixels", crossings.len());
            let hidden = crossings.iter().filter(|both| both[1] < 70).count();
            assert_eq!(hidden, 0, "{kind:?} over {object}: hidden pixels of {}", crossings.len());
        }
        // White text on top only adds light: its smooth edges show the red,
        // not the dark background.
        let text = plain().swap_remove(0);
        let below = draw(see_through(kind).into_iter().chain([text]).collect(), "below");
        let darker = red
            .chunks(4)
            .zip(below.chunks(4))
            .filter(|(red, both)| both[0] < red[0].saturating_sub(10));
        assert_eq!(darker.count(), 0, "darker pixels around a text on {kind:?}");
    }
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}
