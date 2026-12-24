//! A visual style that paints faces in the background colour (Hidden,
//! Sketchy) leaves out solid and gradient hatch fills, opaque or not, and
//! keeps the lines of pattern hatches, in both the storage-buffer and the
//! texture-packed hatch shaders.
use super::hatch_tone_tests::{lines_hatch, lit_share_in_style};
use super::*;
use crate::scene::model::hatch_model::{GradientKind, HatchPattern};
use iced::futures::executor::block_on;

/// Face colour modes of a viewport's visual style.
const OBJECT_COLOR: f32 = 1.0;
const BACKGROUND_COLOR: f32 = 2.0;

fn solid() -> HatchModel {
    HatchModel {
        pattern: HatchPattern::Solid,
        name: "SOLID".into(),
        ..lines_hatch(3.0)
    }
}

fn see_through_solid() -> HatchModel {
    HatchModel {
        color: [1.0, 1.0, 1.0, 0.8],
        ..solid()
    }
}

fn gradient() -> HatchModel {
    HatchModel {
        pattern: HatchPattern::Gradient {
            angle_deg: 0.0,
            color2: [1.0, 1.0, 1.0, 1.0],
            kind: GradientKind::Linear,
            invert: false,
            shift: 0.0,
            frame: None,
        },
        name: "LINEAR".into(),
        ..solid()
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn background_coloured_faces_leave_out_hatch_fills_and_keep_pattern_lines() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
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
        let lit = |hatch: HatchModel, face_color_mode: f32| {
            lit_share_in_style(&device, &queue, hatch, |uniforms| {
                uniforms.visual_style[0] = face_color_mode;
            })
        };
        for (name, fill) in [
            ("a solid fill", solid()),
            ("a see-through solid fill", see_through_solid()),
            ("a gradient fill", gradient()),
        ] {
            let shown = lit(fill.clone(), OBJECT_COLOR);
            assert!(
                shown > 0.95,
                "{name} lights {shown} of its area with faces in their own colour, packed={packed}"
            );
            let hidden = lit(fill, BACKGROUND_COLOR);
            assert_eq!(
                hidden, 0.0,
                "{name} is drawn with faces in the background colour, packed={packed}"
            );
        }
        let lines = lit(lines_hatch(3.0), OBJECT_COLOR);
        let lines_hidden_style = lit(lines_hatch(3.0), BACKGROUND_COLOR);
        assert!(
            lines > 0.05 && (lines - lines_hidden_style).abs() < 1e-6,
            "pattern lines light {lines} of the area with faces in their own colour and \
             {lines_hidden_style} with faces in the background colour, packed={packed}"
        );
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}
