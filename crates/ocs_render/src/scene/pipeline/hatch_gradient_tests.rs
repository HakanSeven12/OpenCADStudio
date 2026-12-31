//! A gradient fill is drawn in the colours its plot has ([`GradientBox::mix`]),
//! in every shape, in both the storage-buffer and the texture-packed hatch
//! shaders.
use super::hatch_tone_tests::{draw_frame, frame_camera, lines_hatch, FRAME_SIZE};
use super::*;
use crate::scene::model::hatch_model::{GradientKind, HatchPattern};
use iced::futures::executor::block_on;

/// Red to white at 30°, its light shifted, over 90 x 60 units.
fn gradient(kind: GradientKind, invert: bool) -> HatchModel {
    HatchModel {
        world_origin: [5.0, 20.0],
        boundary: vec![[0.0, 0.0], [90.0, 0.0], [90.0, 60.0], [0.0, 60.0]].into(),
        pattern: HatchPattern::Gradient {
            angle_deg: 30.0,
            color2: [1.0; 4],
            kind,
            invert,
            shift: 0.4,
            frame: None,
        },
        name: "GRADIENT".into(),
        color: [1.0, 0.0, 0.0, 1.0],
        ..lines_hatch(3.0)
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_gradient_is_drawn_in_the_shades_of_its_plot() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let camera = frame_camera();
    let bounds = Rectangle::with_size(Size::new(FRAME_SIZE as f32, FRAME_SIZE as f32));
    let to_clip = camera.view_proj_rte(bounds);
    for packed in [false, true] {
        let mut limits = adapter.limits();
        if packed {
            limits.max_storage_buffers_per_shader_stage = 0;
        }
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .expect("GPU device");
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        for (kind, invert) in GradientKind::CHOICES {
            let hatch = gradient(kind, invert);
            let frame = hatch.gradient_box(30.0).expect("an area");
            let picture = draw_frame(&device, &queue, hatch, |_| {});
            for (x, y) in (0..63).map(|k| (3.0 + 10.5 * (k % 9) as f64, 3.0 + 9.0 * (k / 9) as f64)) {
                let world = glam::DVec3::new(x + 5.0, y + 20.0, 0.0);
                let clip = to_clip * (world - camera.eye()).as_vec3().extend(1.0);
                let pixel = |ndc: f32| ((ndc + 1.0) * 0.5 * FRAME_SIZE as f32) as usize;
                let at = (pixel(-clip.y / clip.w) * FRAME_SIZE as usize + pixel(clip.x / clip.w)) * 4;
                let [u, w] = frame.along([x, y]);
                let light = (frame.mix(kind, invert, 0.4, u, w) * 255.0) as i32;
                let (red, green) = (picture[at], picture[at + 1]);
                assert!(
                    red == 255 && (green as i32 - light).abs() <= 5,
                    "{kind:?} {invert} at ({x}, {y}): red {red}, green {green}, not {light}, packed={packed}"
                );
            }
        }
        assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
    }
}
