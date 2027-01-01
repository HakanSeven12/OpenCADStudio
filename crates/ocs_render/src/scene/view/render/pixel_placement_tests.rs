use super::*;
use crate::scene::pipeline::{RenderPlace, SolidStyle};

#[test]
fn raster_and_blit_preserve_fractional_position_at_different_scales() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for x in [-17.37, 0.25, 13.61, 199.7] {
            for width in [0.4, 18.73, 181.83] {
                let rect = Rectangle {
                    x: x * scale,
                    y: 12.13 * scale,
                    width: width * scale,
                    height: 91.17 * scale,
                };
                let placement = physical_viewport(rect, Size::new(256, 256));
                assert!(placement.raster.x >= 0.0 && placement.raster.x < 1.0);
                assert!(
                    placement.raster.x + placement.raster.width
                        <= placement.size.width as f32 + 1e-5
                );
                if placement.surface.width == 0 {
                    continue;
                }
                // Follow a model point through rasterization, texture UV
                // crop, then the blit; paper geometry lands directly here.
                for u in [0.0, 0.1, 0.5, 0.9, 1.0] {
                    let texture_x = placement.raster.x + u * placement.raster.width;
                    let output_x = placement.surface.x as f32
                        + (texture_x / placement.size.width as f32 - placement.uv_offset[0])
                            / placement.uv_scale[0]
                            * placement.surface.width as f32;
                    assert!((output_x - (rect.x + u * rect.width)).abs() < 0.0001);
                }
                assert!(
                    (placement.uv_scale[0] * placement.size.width as f32
                        - placement.surface.width as f32)
                        .abs()
                        < 1e-5
                );
            }
        }
    }
}

#[test]
fn integer_translation_reuses_the_same_raster_placement() {
    let rect = Rectangle {
        x: 13.25,
        y: 27.5,
        width: 100.75,
        height: 51.25,
    };
    let first = physical_viewport(rect, Size::new(512, 512));
    let moved = physical_viewport(
        Rectangle {
            x: rect.x + 20.0,
            ..rect
        },
        Size::new(512, 512),
    );
    assert_eq!(first.raster, moved.raster);
    assert_eq!(first.size, moved.size);
    assert_eq!(first.uv_scale, moved.uv_scale);
    assert_eq!(moved.surface.x, first.surface.x + 20);
}

#[test]
fn viewcube_visibility_across_display_scales_and_bounds() {
    use crate::scene::pipeline::viewcube::viewcube_should_render;

    // Model space viewports across standard UI display scales and fractional layouts
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let window = Size::new((1920.0 * scale) as u32, (1080.0 * scale) as u32);
        let bounds = Rectangle {
            x: 0.0,
            y: 154.5,
            width: 1920.0,
            height: 800.3,
        };
        let rect = Rectangle {
            x: bounds.x * scale,
            y: bounds.y * scale,
            width: bounds.width * scale,
            height: bounds.height * scale,
        };
        let placement = physical_viewport(rect, window);
        let clip = Rectangle {
            x: (bounds.x * scale).round() as u32,
            y: (bounds.y * scale).round() as u32,
            width: (bounds.width * scale).round() as u32,
            height: (bounds.height * scale).round() as u32,
        };
        let clip_right = clip.x + clip.width;
        let clip_bottom = clip.y + clip.height;
        let left = placement.surface.x.max(clip.x);
        let top = placement.surface.y.max(clip.y);
        let surface_clip = Rectangle {
            x: left,
            y: top,
            width: (placement.surface.x + placement.surface.width)
                .min(clip_right)
                .saturating_sub(left),
            height: (placement.surface.y + placement.surface.height)
                .min(clip_bottom)
                .saturating_sub(top),
        };
        let viewcube_side = (crate::scene::VIEWCUBE_RENDER_PX.ceil() * scale).ceil() as u32;
        assert!(
            viewcube_should_render(placement.surface, surface_clip, &clip, viewcube_side),
            "ViewCube must be visible in model space at scale {scale}"
        );
    }

    // Paper space viewport scrolled off the top edge: should not render
    let clip: Rectangle<u32> = Rectangle {
        x: 0,
        y: 100,
        width: 1000,
        height: 800,
    };
    let scrolled_off_top: Rectangle<u32> = Rectangle {
        x: 50,
        y: 50,
        width: 400,
        height: 300,
    }; // y is above clip.y (100)
    let left = scrolled_off_top.x.max(clip.x);
    let top = scrolled_off_top.y.max(clip.y);
    let surface_clip = Rectangle {
        x: left,
        y: top,
        width: (scrolled_off_top.x + scrolled_off_top.width)
            .min(clip.x + clip.width)
            .saturating_sub(left),
        height: (scrolled_off_top.y + scrolled_off_top.height)
            .min(clip.y + clip.height)
            .saturating_sub(top),
    };
    assert!(
        !viewcube_should_render(scrolled_off_top, surface_clip, &clip, 120),
        "ViewCube must hide when top-right corner is off top of canvas"
    );

    // Paper space viewport scrolled off the right edge: should not render
    let scrolled_off_right: Rectangle<u32> = Rectangle {
        x: 800,
        y: 150,
        width: 400,
        height: 300,
    }; // x + w (1200) exceeds clip right (1000)
    let left = scrolled_off_right.x.max(clip.x);
    let top = scrolled_off_right.y.max(clip.y);
    let surface_clip = Rectangle {
        x: left,
        y: top,
        width: (scrolled_off_right.x + scrolled_off_right.width)
            .min(clip.x + clip.width)
            .saturating_sub(left),
        height: (scrolled_off_right.y + scrolled_off_right.height)
            .min(clip.y + clip.height)
            .saturating_sub(top),
    };
    assert!(
        !viewcube_should_render(scrolled_off_right, surface_clip, &clip, 120),
        "ViewCube must hide when top-right corner is off right of canvas"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn fractional_viewports_keep_wire_pixels_aligned_after_blitting() {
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
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline =
        crate::scene::pipeline::Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8Unorm);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pixel placement regression"),
        size: wgpu::Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pixel readback"),
        size: 256 * 256 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    for (x, width, parent_clip) in [
        (13.37, 181.83, false),
        (-12.61, 187.29, false),
        (19.75, 173.75, false),
        (13.37, 181.83, true),
        (-12.61, 187.29, true),
        (19.75, 173.75, true),
    ] {
        let rect = Rectangle {
            x,
            y: 18.37,
            width,
            height: 181.83,
        };
        let placement = physical_viewport(rect, Size::new(256, 256));
        pipeline.ensure_depth_texture(&device, placement.size);
        pipeline.upload_blit_uv(&queue, placement.uv_offset, placement.uv_scale);
        let mut uniforms = Uniforms::new(
            &Camera::default(),
            Rectangle::with_size(Size::new(width, rect.height)),
            false,
        );
        uniforms.eye_high = [0.0; 3];
        uniforms.eye_low = [0.0; 3];
        uniforms.view_rot = Mat4::IDENTITY;
        pipeline.upload_uniforms(&device, &queue, &uniforms);
        let u = 0.73;
        let ndc_x = 2.0 * u - 1.0;
        let wire = WireModel::solid(
            "alignment".into(),
            vec![[ndc_x, -0.8, 0.5], [ndc_x, 0.8, 0.5]],
            [1.0; 4],
            false,
        );
        pipeline.upload_preview_wires(&device, &queue, &[wire], &Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        let clip = if parent_clip {
            Rectangle {
                x: placement.surface.x + 11,
                y: 64,
                width: placement.surface.width - 22,
                height: 96,
            }
        } else {
            placement.surface
        };
        pipeline.render(
            &mut encoder,
            &view,
            RenderPlace {
                raster: placement.raster,
                surface_dest: placement.surface,
                surface_clip: clip,
            },
            [0.0, 0.0, 0.0, 1.0],
            SolidStyle::default(),
        );
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256 * 4),
                    rows_per_image: Some(256),
                },
            },
            wgpu::Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                tx.send(result).unwrap();
            });
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        {
            let bytes = readback.slice(..).get_mapped_range();
            let row = (rect.y + rect.height * 0.5) as usize;
            let expected = rect.x + u * rect.width;
            let row_has_wire = bytes[48 * 256 * 4..49 * 256 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3] != [0, 0, 0]);
            assert_eq!(
                row_has_wire, !parent_clip,
                "parent clip must exclude the wire at row 48"
            );
            let mut weight = 0.0;
            let mut center = 0.0;
            for column in (expected as usize - 4)..=(expected as usize + 4) {
                let value = bytes[(row * 256 + column) * 4] as f32;
                weight += value;
                center += (column as f32 + 0.5) * value;
            }
            assert!(weight > 0.0, "wire must produce pixels");
            assert!(
                (center / weight - expected).abs() < 0.25,
                "x={x}, width={width}, expected={expected}, actual={}",
                center / weight
            );
        }
        readback.unmap();
    }
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}
