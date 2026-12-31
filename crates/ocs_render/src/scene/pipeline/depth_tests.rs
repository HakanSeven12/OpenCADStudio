//! Pixel regressions for projection and draw-order clipping, using the actual
//! wire pipelines in both storage and WebGL-compatible packed modes.
use super::*;
use crate::scene::view::camera::{Camera, Projection};
use iced::futures::executor::block_on;

const SIZE: u32 = 512;

fn pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &mut Pipeline,
    uniforms: &Uniforms,
    wires: &[WireModel],
    depths: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<u8> {
    pixels_with(device, queue, pipeline, uniforms, wires, depths, false)
}

fn pixels_with(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &mut Pipeline,
    uniforms: &Uniforms,
    wires: &[WireModel],
    depths: &crate::scene::slot_table::DrawDepthMap,
    mesh_wireframe: bool,
) -> Vec<u8> {
    let size = wgpu::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("draw-order regression"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("draw-order readback"),
        size: (SIZE * SIZE * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    pipeline.ensure_depth_texture(device, Size::new(SIZE, SIZE));
    pipeline.upload_uniforms(device, queue, uniforms);
    pipeline.gpu_wires = std::sync::Arc::new(WireGpu::from_batch(
        device,
        queue,
        wires,
        depths,
        pipeline.wire_const_bgl.as_ref(),
    ));
    let mut encoder = device.create_command_encoder(&Default::default());
    let rect = Rectangle {
        x: 0,
        y: 0,
        width: SIZE,
        height: SIZE,
    };
    pipeline.render(
        &mut encoder,
        &view,
        RenderPlace {
            raster: Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32)),
            surface_dest: rect,
            surface_clip: rect,
        },
        [0., 0., 0., 1.],
        SolidStyle { mesh_wireframe, ..Default::default() },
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
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let result = readback.slice(..).get_mapped_range().to_vec();
    readback.unmap();
    result
}

fn color_at(bytes: &[u8], ndc_x: f32) -> [u32; 3] {
    let x = ((ndc_x * 0.5 + 0.5) * SIZE as f32) as usize;
    let mut color = [0; 3];
    for col in x - 2..=x + 2 {
        let offset = (SIZE as usize / 2 * SIZE as usize + col) * 4;
        for c in 0..3 {
            color[c] += bytes[offset + c] as u32;
        }
    }
    color
}

/// #5966: a thin horizontal or vertical line shows wherever it falls between
/// the pixels, with smoothing on and off, on a scaled display and in a capture
/// of it. Sharp, it is one pixel wide.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_thin_line_shows_at_every_part_of_a_pixel() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let limits = adapter.limits();
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: limits,
        ..Default::default()
    }))
    .expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let mut camera = Camera::default();
    // One unit is one pixel of the target.
    let side = SIZE as f32;
    camera.fit_to_bounds(glam::Vec3::ZERO, glam::Vec3::new(side, side, 0.0), 1.0);
    // The target per logical pixel, and the logical size that goes with it.
    for scale in [1.0_f32, 1.25] {
        let logical = Rectangle::with_size(Size::new(side / scale, side / scale));
        let mut uniforms = Uniforms::new(&camera, logical, false);
        uniforms.pixel_scale[1] = scale;
        let per_pixel = f64::from(uniforms.world_per_pixel / scale);
        for sharp in [0.0, 1.0] {
            uniforms.view_tone[3] = sharp;
            for across in [false, true] {
                // Lines 12 pixels apart, each a 32nd of a pixel further.
                let place = |i: usize| ((20 + i * 12) as f64 + i as f64 / 32.0 - 256.0) * per_pixel;
                let lines: Vec<WireModel> = (0..33)
                    .map(|i| {
                        let (at, end) = (place(i) as f32, 200.0 * per_pixel as f32);
                        let centre = camera.target.as_vec3();
                        let ends = if across {
                            [[-end, at, 0.0], [end, at, 0.0]]
                        } else {
                            [[at, -end, 0.0], [at, end, 0.0]]
                        };
                        let points = ends.map(|p| (glam::Vec3::from(p) + centre).to_array());
                        WireModel::solid(i.to_string(), points.to_vec(), [1.0; 4], false)
                    })
                    .collect();
                let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &lines, &Default::default());
                let middle = SIZE as usize / 2;
                let light = |k: usize| {
                    let (row, col) = if across { (k, middle) } else { (middle, k) };
                    bytes[(row * SIZE as usize + col) * 4]
                };
                for i in 0..33 {
                    let at = 256.0 + place(i) / per_pixel;
                    let at = if across { SIZE as f64 - at } else { at };
                    let near: Vec<u8> = (at as usize - 4..at as usize + 4).map(light).collect();
                    let how = format!("scale {scale}, sharp {sharp}, across {across}, line {i}: {near:?}");
                    if sharp > 0.0 {
                        assert_eq!(near.iter().filter(|v| **v == 255).count(), 1, "{how}");
                        assert_eq!(near.iter().filter(|v| **v != 0).count(), 1, "{how}");
                    } else {
                        assert!(near.iter().max().is_some_and(|v| *v >= 120), "{how}");
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn wipeout_respects_close_block_draw_order() {
    use crate::scene::{model::wire_model::TangentGeom, Scene};
    use document::{entities::Wipeout, types::Vector2, EntityType};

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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        uniforms.view_rot = glam::Mat4::IDENTITY;
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        let mut scene = Scene::new();
        scene.add_entity(EntityType::Wipeout(Box::new(Wipeout::polygonal(
            &[
                Vector2::new(-0.7, -0.7),
                Vector2::new(0.7, -0.7),
                Vector2::new(0.7, 0.7),
                Vector2::new(-0.7, 0.7),
            ],
            0.5,
        ))));
        let mut masks = scene.wipeout_models_arc().as_ref().clone();
        assert_eq!(masks.len(), 1);
        masks[0].color = [0., 0., 0., 1.];
        masks[0].draw_depth = 0.1;
        pipeline.upload_wipeouts(&device, &queue, &masks);
        // Block children share a narrow sub-range of their insert's order.
        // The mask must hide earlier geometry without erasing later geometry.
        let depths = [(1, [0.0998, 0.]), (2, [0.1002, 0.])].into_iter().collect();
        for kind in ["line", "circle", "arc", "ellipse"] {
            let wires: Vec<_> = [(-0.3, 1), (0.3, 2)]
                .into_iter()
                .map(|(x, id)| {
                    let mut wire = WireModel::solid(id.to_string(), Vec::new(), [1.; 4], false);
                    let center = [x as f64 - 0.1, 0., 0.5];
                    let axis_x = [1., 0., 0.];
                    let axis_y = [0., 1., 0.];
                    match kind {
                        "circle" => wire.tangent_geoms.push(TangentGeom::PlanarCircle {
                            center,
                            axis_x,
                            axis_y,
                            radius: 0.1,
                        }),
                        "arc" => wire.tangent_geoms.push(TangentGeom::Arc {
                            center,
                            axis_x,
                            axis_y,
                            radius: 0.1,
                            start_angle: -std::f64::consts::FRAC_PI_2,
                            end_angle: std::f64::consts::FRAC_PI_2,
                        }),
                        "ellipse" => wire.tangent_geoms.push(TangentGeom::PlanarEllipse {
                            center,
                            major_axis: [0.1, 0., 0.],
                            normal: [0., 0., 1.],
                            minor_axis_ratio: 0.6,
                            start_param: 0.,
                            end_param: std::f64::consts::TAU,
                        }),
                        _ => wire.points = vec![[x, -0.65, 0.5], [x, 0.65, 0.5]].into(),
                    }
                    wire
                })
                .collect();
            pipeline.gpu_circles =
                std::sync::Arc::new(pipeline.upload_circles(&device, &queue, &wires, &depths));
            pipeline.gpu_ellipses =
                std::sync::Arc::new(pipeline.upload_ellipses(&device, &queue, &wires, &depths));
            let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
            assert_eq!(
                color_at(&bytes, -0.3),
                [0; 3],
                "mask must cover earlier {kind}"
            );
            assert_ne!(
                color_at(&bytes, 0.3),
                [0; 3],
                "mask erased later {kind}, packed={packed}"
            );
        }
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// #2801: a ray or xline running past the eye in perspective stays a thin
/// line. An end behind the eye used to flip through w <= 0 and spread the
/// line's band over much of the view.
#[test]
#[ignore = "requires a GPU adapter"]
fn perspective_line_through_the_eye_stays_thin() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let camera = Camera {
            distance: 100.0,
            fov_y: 0.8,
            rotation: glam::Quat::from_rotation_x(1.2),
            target: glam::DVec3::ZERO,
            projection: Projection::Perspective,
            ..Camera::default()
        };
        // In the ground plane, running from the view out past the eye's
        // back, as an xline under a tilted perspective view.
        let ahead = (camera.target - camera.eye()).with_z(0.0).normalize();
        let across = ahead.cross(glam::DVec3::Z) * 5.0;
        let a = (camera.target + across - ahead * 500.0).as_vec3().to_array();
        let b = (camera.target + across * 3.0 + ahead * 60.0).as_vec3().to_array();
        let wires = vec![WireModel::solid("1".into(), vec![a, b], [1.; 4], false)];
        let bytes = pixels(
            &device,
            &queue,
            &mut pipeline,
            &Uniforms::new(&camera, bounds, false),
            &wires,
            &[(1, [0., 0.])].into_iter().collect(),
        );
        if let Ok(path) = std::env::var("OCS_DEPTH_TEST_IMAGES") {
            let path = std::path::Path::new(&path);
            std::fs::create_dir_all(path).unwrap();
            let name = format!("through-eye-{}.png", if packed { "packed" } else { "storage" });
            image::save_buffer(path.join(name), &bytes, SIZE, SIZE, image::ColorType::Rgba8)
                .unwrap();
        }
        // The line runs top to bottom: no row may hold more than a few lit
        // pixels of it. Before, it widened towards the eye.
        let rows: Vec<usize> = bytes
            .chunks(SIZE as usize * 4)
            .map(|row| row.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count())
            .collect();
        assert!(rows.iter().sum::<usize>() > 0, "packed={packed}: the line is drawn");
        let widest = rows.iter().max().copied().unwrap_or(0);
        assert!(widest <= 3, "packed={packed}: {widest} pixels wide");
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn perspective_draw_order_keeps_flat_lines_visible() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut failures = Vec::new();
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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        for projection in [Projection::Orthographic, Projection::Perspective] {
            let camera = Camera {
                distance: 102.03651,
                fov_y: 0.47108996,
                rotation: glam::Quat::IDENTITY,
                target: glam::DVec3::ZERO,
                projection,
                ..Camera::default()
            };
            // Same 17-entity draw-order labels as the reported drawing. Its
            // missing line (45EB) occupies index 1 with depth -0.5794896.
            let depths = (0..17)
                .map(|i| {
                    (
                        i + 1,
                        [
                            (-800_000_000_i64 + 88_888_888 * (i + 1) as i64) as f32
                                / 1_073_741_824.,
                            0.,
                        ],
                    )
                })
                .collect();
            let wires: Vec<_> = (0..17)
                .map(|i| {
                    let x = (-0.8 + i as f32 * 0.1) * camera.ortho_size();
                    let h = camera.ortho_size() * 0.65;
                    WireModel::solid(
                        (i + 1).to_string(),
                        vec![[x, -h, 0.], [x, h, 0.]],
                        if i < 2 { [1., 0.3, 0.2, 1.] } else { [1.; 4] },
                        false,
                    )
                })
                .collect();
            let bytes = pixels(
                &device,
                &queue,
                &mut pipeline,
                &Uniforms::new(&camera, bounds, false),
                &wires,
                &depths,
            );
            if let Ok(path) = std::env::var("OCS_DEPTH_TEST_IMAGES") {
                let path = std::path::Path::new(&path);
                std::fs::create_dir_all(path).unwrap();
                image::save_buffer(
                    path.join(format!(
                        "{projection:?}-{}.png",
                        if packed { "packed" } else { "storage" }
                    )),
                    &bytes,
                    SIZE,
                    SIZE,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            for i in 0..17 {
                if color_at(&bytes, -0.8 + i as f32 * 0.1) == [0; 3] {
                    failures.push(format!("{projection:?}, packed={packed}, line {i}"));
                }
            }
        }
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
    assert!(
        failures.is_empty(),
        "visible lines were clipped: {failures:?}"
    );
}

#[test]
fn all_draw_order_shaders_validate() {
    for source in [
        draw_order_shader!("wire.wgsl"),
        draw_order_shader!("wire_indexed.wgsl"),
        draw_order_shader!("block_wire.wgsl"),
        draw_order_shader!("block_wire_storage.wgsl"),
        draw_order_shader!("circle.wgsl"),
        draw_order_shader!("ellipse.wgsl"),
        draw_order_shader!("text.wgsl"),
        draw_order_shader!("block_text.wgsl"),
        draw_order_shader!("face3d.wgsl"),
        draw_order_shader!("block_face3d.wgsl"),
        draw_order_shader!("hatch.wgsl"),
        draw_order_shader!("hatch_texture.wgsl"),
        draw_order_shader!("image.wgsl"),
        draw_order_shader!("point_cloud.wgsl"),
        draw_order_shader!("wipeout.wgsl"),
        draw_order_shader!("mesh.wgsl"),
        draw_order_shader!("silhouette.wgsl"),
        include_str!("../../../../../src/shaders/blit.wgsl"),
    ] {
        let module = naga::front::wgsl::parse_str(source).expect("composed shader parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("composed shader validates");
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn draw_order_preserves_clip_boundaries_sorting_and_mesh_occlusion() {
    use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};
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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        uniforms.view_rot = glam::Mat4::IDENTITY;
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        let line = |id: u64, x: f32, z: f32, color: [f32; 4]| {
            WireModel::solid(
                id.to_string(),
                vec![[x, -0.65, z], [x, 0.65, z]],
                color,
                false,
            )
        };
        // Both bias signs, the paper's -2 order, and already-clipped geometry.
        let cases = [
            (0.00001, 2., true),
            (0.00001, -2., true),
            (0.99999, 2., true),
            (0.99999, -2., true),
            (-0.00001, -2., false),
            (1.00001, 2., false),
            (0., 2., true),
            (1., -2., true),
            (0.5, 0., true),
        ];
        let wires: Vec<_> = cases
            .iter()
            .enumerate()
            .map(|(i, (z, _, _))| line(i as u64 + 1, -0.8 + i as f32 * 0.2, *z, [1.; 4]))
            .collect();
        let depths = cases
            .iter()
            .enumerate()
            .map(|(i, (_, order, _))| (i as u64 + 1, [*order, 0.]))
            .collect();
        let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
        for (i, (z, order, visible)) in cases.iter().enumerate() {
            assert_eq!(
                color_at(&bytes, -0.8 + i as f32 * 0.2) != [0; 3],
                *visible,
                "packed={packed}, depth={z}, order={order}"
            );
        }

        // Coplanar draw order must work close to both planes, for negative
        // ranks too, regardless of the order in which the GPU sees the wires.
        // Sharp lines: a smoothed one lets half of what is under it through.
        uniforms.view_tone[3] = 1.0;
        for z in [0.0001, 0.5, 0.9999] {
            for (back, front) in [(-0.7, 0.7), (-2., -0.9), (0.3, 0.8)] {
                let depths = crate::scene::slot_table::DrawDepthMap::from_iter([(1, [back, 0.]), (2, [front, 0.])]);
                let mut wires = [
                    line(1, 0., z, [1., 0., 0., 1.]),
                    line(2, 0., z, [0., 1., 0., 1.]),
                ];
                for _ in 0..2 {
                    let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
                    let [red, green, _] = color_at(&bytes, 0.);
                    assert!(
                        green > 0 && red == 0,
                        "draw order reversed at z={z}, packed={packed}"
                    );
                    wires.reverse();
                }
            }
        }

        // A real triangle mesh still occludes a wire behind it. A wire in front
        // stays visible: neutral draw order must retain geometric depth.
        pipeline.upload_mesh_batch(
            &device,
            &queue,
            &std::sync::Arc::new(vec![std::sync::Arc::new(MeshLodSet::from_single(MeshModel {
                name: "100".into(),
                verts: vec![
                    [-0.6, -0.8, 0.5],
                    [0.6, -0.8, 0.5],
                    [0.6, 0.8, 0.5],
                    [-0.6, 0.8, 0.5],
                ],
                verts_low: Vec::new(),
                normals: vec![[0., 0., 1.]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
                triangle_material_handles: Vec::new(),
                triangle_colors: Vec::new(),
                color: [0., 1., 0., 1.],
                selected: false,
            }))]),
            &Default::default(),
            &mut Default::default(),
        );
        let mesh_only = pixels(
            &device,
            &queue,
            &mut pipeline,
            &uniforms,
            &[],
            &Default::default(),
        );
        assert_ne!(
            color_at(&mesh_only, -0.3),
            [0; 3],
            "mesh must produce pixels"
        );
        let bytes = pixels(
            &device,
            &queue,
            &mut pipeline,
            &uniforms,
            &[
                line(1, -0.3, 0.6, [1., 0., 0., 1.]),
                line(2, 0.3, 0.4, [0., 0., 1., 1.]),
            ],
            &Default::default(),
        );
        assert_eq!(
            color_at(&bytes, -0.3),
            color_at(&mesh_only, -0.3),
            "mesh failed to occlude the rear wire, packed={packed}"
        );
        let [red, _, blue] = color_at(&bytes, 0.3);
        assert!(blue > red, "mesh hid the front wire, packed={packed}");
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// The page of a layout is its canvas: whatever the sheet holds is drawn on
/// it, at any Z. Paper space is seen straight down, and a sheet can hold
/// objects far off its plane (a legend placed at Z = -6040); the page,
/// drawn at Z = 0 with the lowest draw order, hid everything behind that
/// plane as soon as the depth range was sized to reach it.
#[test]
#[ignore = "requires a GPU adapter"]
fn layout_page_stays_behind_what_the_sheet_holds_at_any_depth() {
    use crate::scene::model::hatch_model::HatchPattern;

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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        uniforms.view_rot = glam::Mat4::IDENTITY;
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        // The page as `Scene::paper_sheet_fill` builds it: a white solid
        // fill on the sheet plane with draw order -2.
        let page = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: [0.0, 0.0],
            boundary: std::sync::Arc::new(vec![
                [-0.9, -0.9],
                [0.9, -0.9],
                [0.9, 0.9],
                [-0.9, 0.9],
                [-0.9, -0.9],
            ]),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: HatchPattern::Solid,
            name: "SOLID".into(),
            color: [1.0, 1.0, 1.0, 1.0],
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            draw_depth: -2.0,
        };
        pipeline.upload_hatches(&device, &queue, &[page]);
        pipeline.compute_hatch_lod(&queue, uniforms.view_rot, glam::DVec3::ZERO, SIZE, SIZE);
        // A red line on the sheet, halfway down the depth range: behind the
        // page's plane, in front of the far plane.
        let mut line = WireModel::solid("1".to_string(), Vec::new(), [1.0, 0.0, 0.0, 1.0], false);
        line.points = vec![[0.0, -0.65, 0.5], [0.0, 0.65, 0.5]].into();
        let depths = crate::scene::slot_table::DrawDepthMap::default();
        let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &[line], &depths);
        // The line is one pixel wide and may share it with the page: some
        // pixel of the middle row near x = 0 must be redder than the white
        // page.
        let row = SIZE as usize / 2 * SIZE as usize;
        let middle = SIZE as usize / 2;
        let line_drawn = (middle - 2..=middle + 2).any(|column| {
            let offset = (row + column) * 4;
            bytes[offset] > 200 && bytes[offset + 1] < 200 && bytes[offset + 2] < 200
        });
        assert!(
            line_drawn,
            "the line is hidden by the page {:?}, packed={packed}",
            color_at(&bytes, 0.0)
        );
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// A white SOLID fill over `x0..x1` × `-20..20` on the horizontal plane at
/// height `z`, optionally one copy of an instanced block expansion.
fn solid_fill_at(
    x0: f32,
    x1: f32,
    z: f64,
    instance: Option<crate::scene::model::instance_model::RenderInstance>,
) -> crate::scene::model::hatch_model::HatchModel {
    use crate::scene::model::hatch_model::{FillPlane, HatchModel, HatchPattern};
    let ring = vec![[x0, -20.0], [x1, -20.0], [x1, 20.0], [x0, 20.0]];
    HatchModel {
        entity: None,
        effective_layer: None,
        pattern_origin: None,
        render_instance: instance,
        world_origin: [0.0, 0.0],
        boundary: std::sync::Arc::new(ring.clone()),
        boundary_wcs: None,
        fill_plane: Some(FillPlane {
            origin: [0.0, 0.0, z],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
        }),
        fill_plane_boundary: Some(std::sync::Arc::new(ring)),
        boundary_exterior: None,
        boundary_sources: None,
        boundary_paths: None,
        style: document::entities::HatchStyleType::Normal,
        pattern: HatchPattern::Solid,
        name: "SOLID".into(),
        color: [1.0, 1.0, 1.0, 1.0],
        aci: 7,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.0,
    }
}

/// Sum of the RGB channels over the 5 × 5 pixels around an NDC point.
fn color_around(bytes: &[u8], ndc_x: f32, ndc_y: f32) -> u32 {
    let x = ((ndc_x * 0.5 + 0.5) * SIZE as f32) as usize;
    let y = ((0.5 - ndc_y * 0.5) * SIZE as f32) as usize;
    let mut sum = 0;
    for row in y - 2..=y + 2 {
        for col in x - 2..=x + 2 {
            let offset = (row * SIZE as usize + col) * 4;
            for &channel in &bytes[offset..offset + 3] {
                sum += u32::from(channel);
            }
        }
    }
    sum
}

/// A hatch is drawn on its own plane, not on Z = 0: a fill at elevation 500
/// and a block copy of it moved down by 200 show at those heights, in both
/// the storage-buffer and the packed hatch paths. The view puts height on
/// screen (screen y grows with world Y + Z), so a fill at the wrong height
/// lands somewhere else, and the per-frame cull must keep it.
#[test]
#[ignore = "requires a GPU adapter"]
fn hatch_fills_are_drawn_at_their_plane_height() {
    use crate::scene::model::instance_model::RenderInstance;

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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        // clip = (x / 100, (y + z - 400) / 400, 0.5, 1).
        uniforms.view_rot = glam::Mat4::from_cols(
            glam::Vec4::new(0.01, 0.0, 0.0, 0.0),
            glam::Vec4::new(0.0, 1.0 / 400.0, 0.0, 0.0),
            glam::Vec4::new(0.0, 1.0 / 400.0, 0.0, 0.0),
            glam::Vec4::new(0.0, -1.0, 0.5, 1.0),
        );
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        let source = RenderInstance {
            source_id: crate::scene::model::instance_model::next_source_id(),
            translation: [0.0; 3],
        };
        let copy = RenderInstance {
            translation: [60.0, 0.0, -200.0],
            ..source
        };
        let fills = [
            // A lone fill at Z = 500, and a block's fill at Z = 500 with one
            // copy moved to x + 60, Z = 300.
            solid_fill_at(-90.0, -70.0, 500.0, None),
            solid_fill_at(-40.0, -20.0, 500.0, Some(source)),
            solid_fill_at(20.0, 40.0, 300.0, Some(copy)),
        ];
        pipeline.upload_hatches(&device, &queue, &fills);
        // The per-frame cull must not drop a fill whose Z = 0 shadow is off
        // screen while the fill itself is on it.
        pipeline.compute_hatch_lod(&queue, uniforms.view_rot, glam::DVec3::ZERO, SIZE, SIZE);
        let bytes = pixels(
            &device,
            &queue,
            &mut pipeline,
            &uniforms,
            &[],
            &Default::default(),
        );
        // Z = 500 shows around screen y 0.25, Z = 300 around -0.25.
        for (what, x, y) in [
            ("the fill at Z = 500", -0.8, 0.25),
            ("the block fill at Z = 500", -0.3, 0.25),
            ("its copy at Z = 300", 0.3, -0.25),
        ] {
            assert!(
                color_around(&bytes, x, y) > 0,
                "{what} is not drawn at its height, packed={packed}"
            );
        }
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// Draw order sorts 2D among itself; it must not lift 2D in front of a filled
/// 3D mesh that really is in front of it. Seen along +Z (clip z = world z), a
/// mesh at Z = 0.5 covers x in -0.6..0.6. Behind it at Z = 0.51, a line and a
/// solid hatch carry a positive draw order, which moves them 0.02 towards the
/// camera, past the mesh. They stay hidden where the mesh covers them and show
/// beside it; a line lying on the mesh's face still shows (#3119).
#[test]
#[ignore = "requires a GPU adapter"]
fn meshes_hide_2d_behind_them_despite_draw_order() {
    use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};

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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        uniforms.view_rot = glam::Mat4::IDENTITY;
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        pipeline.upload_mesh_batch(
            &device,
            &queue,
            &std::sync::Arc::new(vec![std::sync::Arc::new(MeshLodSet::from_single(MeshModel {
                name: "100".into(),
                verts: vec![
                    [-0.6, -0.8, 0.5],
                    [0.6, -0.8, 0.5],
                    [0.6, 0.8, 0.5],
                    [-0.6, 0.8, 0.5],
                ],
                verts_low: Vec::new(),
                normals: vec![[0., 0., 1.]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
                triangle_material_handles: Vec::new(),
                triangle_colors: Vec::new(),
                color: [0., 1., 0., 1.],
                selected: false,
            }))]),
            &Default::default(),
            &mut Default::default(),
        );
        let mesh_only = pixels(
            &device,
            &queue,
            &mut pipeline,
            &uniforms,
            &[],
            &Default::default(),
        );
        let line = |id: u64, x: f32, z: f32| {
            WireModel::solid(
                id.to_string(),
                vec![[x, -0.65, z], [x, 0.65, z]],
                [1., 0., 0., 1.],
                false,
            )
        };
        let wires = [line(1, -0.3, 0.51), line(2, 0.8, 0.51), line(3, 0.3, 0.5)];
        let depths = (1..=3).map(|id| (id, [1.0, 0.])).collect();
        let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
        assert_eq!(
            color_at(&bytes, -0.3),
            color_at(&mesh_only, -0.3),
            "a line behind the mesh is drawn over it, packed={packed}"
        );
        let [red, ..] = color_at(&bytes, 0.8);
        assert!(red > 0, "a line beside the mesh is hidden, packed={packed}");
        let [red, ..] = color_at(&bytes, 0.3);
        assert!(
            red > 0,
            "a line on the mesh's face is hidden, packed={packed}"
        );

        let mut fill = solid_fill_at(-0.9, 0.9, 0.51, None);
        fill.boundary =
            std::sync::Arc::new(vec![[-0.9, -0.2], [0.9, -0.2], [0.9, 0.2], [-0.9, 0.2]]);
        fill.fill_plane_boundary = Some(fill.boundary.clone());
        fill.draw_depth = 1.0;
        pipeline.upload_hatches(&device, &queue, &[fill]);
        pipeline.compute_hatch_lod(&queue, uniforms.view_rot, glam::DVec3::ZERO, SIZE, SIZE);
        let bytes = pixels(
            &device,
            &queue,
            &mut pipeline,
            &uniforms,
            &[],
            &Default::default(),
        );
        assert_eq!(
            color_at(&bytes, 0.0),
            color_at(&mesh_only, 0.0),
            "a hatch behind the mesh is drawn over it, packed={packed}"
        );
        assert!(
            color_around(&bytes, 0.8, 0.0) > 0,
            "the hatch beside the mesh is hidden, packed={packed}"
        );
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// The 3-D wireframe lets true depth decide between objects at different
/// heights and keeps draw order only for objects in one plane. Seen along +Z
/// (clip z = world z), a solid hatch at Z = 0.5 drawn late (order 1.5) lies
/// under two lines: an edge of a 3D object a little above it (Z = 0.49, no
/// draw order) and a line on the hatch's own plane drawn after it (order
/// 1.6). With the whole order, as in the 2-D wireframe, the hatch moves 0.03
/// towards the camera and covers the edge above it; in the 3-D wireframe
/// both lines show over it.
#[test]
#[ignore = "requires a GPU adapter"]
fn the_3d_wireframe_keeps_draw_order_only_within_a_plane() {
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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        uniforms.view_rot = glam::Mat4::IDENTITY;
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        let mut fill = solid_fill_at(-0.9, 0.9, 0.5, None);
        fill.boundary =
            std::sync::Arc::new(vec![[-0.9, -0.2], [0.9, -0.2], [0.9, 0.2], [-0.9, 0.2]]);
        fill.fill_plane_boundary = Some(fill.boundary.clone());
        fill.color = [0.0, 0.0, 1.0, 1.0];
        fill.draw_depth = 1.5;
        pipeline.upload_hatches(&device, &queue, &[fill]);
        pipeline.compute_hatch_lod(&queue, uniforms.view_rot, glam::DVec3::ZERO, SIZE, SIZE);
        let line = |id: u64, x: f32, z: f32| {
            WireModel::solid(
                id.to_string(),
                vec![[x, -0.65, z], [x, 0.65, z]],
                [1., 0., 0., 1.],
                false,
            )
        };
        let wires = [line(1, -0.3, 0.49), line(2, 0.3, 0.5)];
        let depths = [(2, [1.6, 0.])].into_iter().collect();
        let red_at = |bytes: &[u8], x: f32| color_at(bytes, x)[0];

        let whole = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
        assert_eq!(
            red_at(&whole, -0.3),
            0,
            "with the whole draw order the later hatch covers the edge, packed={packed}"
        );

        pipeline.set_draw_order_share(&queue, [WIREFRAME_3D_DRAW_ORDER_SHARE, 0.0]);
        let wireframe_3d = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
        assert!(
            red_at(&wireframe_3d, -0.3) > 0,
            "the hatch covers an edge above it, packed={packed}"
        );
        assert!(
            red_at(&wireframe_3d, 0.3) > 0,
            "the hatch covers a line drawn after it on its plane, packed={packed}"
        );
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// Whether a pixel of the column through `ndc_x`, within three rows of
/// `ndc_y`, has the selection tint: blue, with little red.
fn highlight_around(bytes: &[u8], ndc_x: f32, ndc_y: f32) -> bool {
    let x = ((ndc_x * 0.5 + 0.5) * SIZE as f32) as usize;
    let y = ((0.5 - ndc_y * 0.5) * SIZE as f32) as usize;
    (y - 3..=y + 3).any(|row| {
        let offset = (row * SIZE as usize + x) * 4;
        let [red, _, blue] = [bytes[offset], bytes[offset + 1], bytes[offset + 2]];
        blue > 200 && red < 120
    })
}

/// In an orthographic view the selection pass draws a highlighted line a
/// pixel in front of where it lies. Seen along +Z (clip z = world z), two
/// white edges lie at Z = 0.5. The highlight of the first lies 0.4 px
/// behind it, as the chord of a thinned outline lies inside a curve, and
/// shows over it; the second lies 3 px behind, as a line behind another
/// does, and stays hidden. The same for a highlight that a block reference
/// places.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_highlight_shows_over_its_own_edge_but_not_over_one_in_front() {
    use crate::scene::model::instance_model::{next_source_id, RenderInstance};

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
        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
        uniforms.view_rot = glam::Mat4::IDENTITY;
        uniforms.eye_high = [0.; 3];
        uniforms.eye_low = [0.; 3];
        // A pixel of the view, in world units and in clip depth alike.
        let pixel = 2.0 / SIZE as f32;
        uniforms.world_per_pixel = pixel;
        let line = |id: u64, y: f32, z: f32, color: [f32; 4]| {
            WireModel::solid(
                id.to_string(),
                vec![[-0.8, y, z], [0.8, y, z]],
                color,
                false,
            )
        };
        let edges = [line(1, 0.3, 0.5, [1.; 4]), line(2, -0.3, 0.5, [1.; 4])];
        let depths = (1..=4).map(|id| (id, [0., 0.])).collect();
        for placed in [false, true] {
            let mut highlights = [
                line(3, 0.3, 0.5 + 0.4 * pixel, WireModel::SELECTED),
                line(4, -0.3, 0.5 + 3.0 * pixel, WireModel::SELECTED),
            ];
            for wire in &mut highlights {
                wire.selected = true;
                if placed {
                    wire.render_instance = Some(Box::new(RenderInstance {
                        source_id: next_source_id(),
                        translation: [0.; 3],
                    }));
                }
            }
            pipeline.upload_selected_wires(
                &device,
                &queue,
                HighlightSource {
                    wires: &[],
                    selected: &Default::default(),
                    hovered: &Default::default(),
                    hover_exclude: &Default::default(),
                    annotation_context_wires: &highlights,
                    depth_map: &depths,
                    selected_tint: Some(WireModel::SELECTED),
                },
                None,
            );
            let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &edges, &depths);
            assert!(
                highlight_around(&bytes, 0.0, 0.3),
                "a highlight 0.4 px behind its edge is hidden, packed={packed} placed={placed}"
            );
            assert!(
                !highlight_around(&bytes, 0.0, -0.3),
                "a highlight 3 px behind an edge shows, packed={packed} placed={placed}"
            );
        }
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// In the 2-D wireframe the order alone sets the depth, over the whole range
/// the draw order takes: `Scene::draw_depth_map` hands out orders from 0 to 2,
/// and a drawing read from a file spreads a block's members over all of it.
/// A wipeout late in a block's order hides what is drawn before it and none of
/// what is drawn after it, as one early in the order does.
#[test]
#[ignore = "requires a GPU adapter"]
fn wireframe_2d_wipeout_keeps_draw_order_late_in_a_block() {
    use crate::scene::Scene;
    use document::{entities::Wipeout, types::Vector2, EntityType};

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    pipeline.set_draw_order_share(&queue, [1.0, 1.0]);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
    uniforms.view_rot = glam::Mat4::IDENTITY;
    uniforms.eye_high = [0.; 3];
    uniforms.eye_low = [0.; 3];
    let mut scene = Scene::new();
    scene.add_entity(EntityType::Wipeout(Box::new(Wipeout::polygonal(
        &[
            Vector2::new(-0.7, -0.7),
            Vector2::new(0.7, -0.7),
            Vector2::new(0.7, 0.7),
            Vector2::new(-0.7, 0.7),
        ],
        0.5,
    ))));
    let wires: Vec<_> = [(-0.3, 1), (0.3, 2)]
        .into_iter()
        .map(|(x, id)| {
            let mut wire = WireModel::solid(id.to_string(), Vec::new(), [1.; 4], false);
            wire.points = vec![[x, -0.65, 0.5], [x, 0.65, 0.5]].into();
            wire
        })
        .collect();
    // The orders of a title block read from a file: a wipeout, the line drawn
    // before it and the one drawn after it. Early in the order too.
    for (mask, before, after) in [(1.5903, 1.5880, 1.5926), (0.4, 0.38, 0.42)] {
        let mut masks = scene.wipeout_models_arc().as_ref().clone();
        masks[0].color = [0., 0., 0., 1.];
        masks[0].draw_depth = mask;
        pipeline.upload_wipeouts(&device, &queue, &masks);
        let depths = [(1, [before, 0.]), (2, [after, 0.])].into_iter().collect();
        let bytes = pixels(&device, &queue, &mut pipeline, &uniforms, &wires, &depths);
        assert_eq!(
            color_at(&bytes, -0.3),
            [0; 3],
            "a wipeout at order {mask} must cover the line drawn before it"
        );
        assert_ne!(
            color_at(&bytes, 0.3),
            [0; 3],
            "a wipeout at order {mask} erased the line drawn after it"
        );
    }
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}

/// In the 2-D wireframe the order alone decides between a mesh and a picture
/// or a fill: a roof or a terrain net on real heights lies over what is drawn
/// before it and under what is drawn after it, however high it stands.
#[test]
#[ignore = "requires a GPU adapter"]
fn wireframe_2d_mesh_edges_follow_the_order_at_any_height() {
    use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
    uniforms.view_rot = glam::Mat4::IDENTITY;
    uniforms.eye_high = [0.; 3];
    uniforms.eye_low = [0.; 3];
    for height in [0.1, 0.4, 0.6, 0.9] {
        for (mesh_order, fill_order) in [(0.26, 1.0), (1.0, 0.26), (1.0, 1.7), (1.7, 1.0)] {
            let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            pipeline.set_draw_order_share(&queue, [1.0, 1.0]);
            pipeline.upload_mesh_batch(
                &device,
                &queue,
                &std::sync::Arc::new(vec![std::sync::Arc::new(MeshLodSet::from_single(MeshModel {
                    name: "100".into(),
                    verts: vec![
                        [-0.6, -0.8, height],
                        [0.6, -0.8, height],
                        [0.6, 0.8, height],
                        [-0.6, 0.8, height],
                    ],
                    verts_low: Vec::new(),
                    normals: vec![[0., 0., 1.]; 4],
                    indices: vec![0, 1, 2, 0, 2, 3],
                    triangle_material_handles: Vec::new(),
                    triangle_colors: Vec::new(),
                    color: [0., 1., 0., 1.],
                    selected: false,
                }))]),
                &std::sync::Arc::new([(100, [mesh_order, 0.0])].into_iter().collect()),
                &mut Default::default(),
            );
            let mut fill = solid_fill_at(-0.9, 0.0, 0.5, None);
            fill.boundary =
                std::sync::Arc::new(vec![[-0.9, -0.2], [0.0, -0.2], [0.0, 0.2], [-0.9, 0.2]]);
            fill.fill_plane_boundary = Some(fill.boundary.clone());
            fill.draw_depth = fill_order;
            pipeline.upload_hatches(&device, &queue, &[fill]);
            pipeline.compute_hatch_lod(&queue, uniforms.view_rot, glam::DVec3::ZERO, SIZE, SIZE);
            let bytes = pixels_with(
                &device,
                &queue,
                &mut pipeline,
                &uniforms,
                &[],
                &Default::default(),
                true,
            );
            assert_eq!(
                color_at(&bytes, -0.6) != color_at(&bytes, -0.8),
                mesh_order > fill_order,
                "an edge of order {mesh_order} at height {height} against a fill of order {fill_order}"
            );
            assert_ne!(
                color_at(&bytes, 0.6),
                [0; 3],
                "an edge at height {height} beside the fill is gone"
            );
        }
    }
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}
