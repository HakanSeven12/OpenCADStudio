//! A fill under 2 px on screen is drawn as the pixels its box covers, in its
//! colour, instead of being left out: seen from afar, a drawing keeps the
//! fills it is made of. Fills of 2 px and more draw their triangles as
//! before. The storage-buffer hatch pass only: the texture-packed one never
//! left a fill out.
use super::*;
use crate::scene::model::hatch_model::{HatchPattern, PatFamily};
use crate::scene::view::camera::Camera;
use iced::futures::executor::block_on;

const SIZE: u32 = 256;

/// A square fill of side `side` centred on (`x`, `y`).
fn square(x: f32, y: f32, side: f32, pattern: HatchPattern, color: [f32; 4]) -> HatchModel {
    let h = side * 0.5;
    HatchModel {
        entity: None,
        effective_layer: None,
        pattern_origin: None,
        render_instance: None,
        world_origin: [0.0, 0.0],
        boundary: std::sync::Arc::new(vec![
            [x - h, y - h],
            [x + h, y - h],
            [x + h, y + h],
            [x - h, y + h],
        ]),
        boundary_wcs: None,
        fill_plane: None,
        fill_plane_boundary: None,
        boundary_exterior: None,
        boundary_sources: None,
        boundary_paths: None,
        style: document::entities::HatchStyleType::Normal,
        pattern,
        name: "FILL".into(),
        color,
        aci: 3,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.0,
    }
}

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// The frame `hatches` draw on a black `SIZE` x `SIZE` target showing the
/// drawing from (0, 0) to (100, 100), with the frame uniforms changed by
/// `style` first, and where each world point lands in it.
struct Frame {
    rgba: Vec<u8>,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    size: u32,
}

impl Frame {
    fn draw(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: Vec<HatchModel>,
        style: impl FnOnce(&mut Uniforms),
    ) -> Self {
        Self::draw_on(device, queue, hatches, 100.0, style)
    }

    /// [`Self::draw`] of a view `span` units across.
    fn draw_on(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: Vec<HatchModel>,
        span: f32,
        style: impl FnOnce(&mut Uniforms),
    ) -> Self {
        let mut pipeline = Pipeline::new(device, queue, wgpu::TextureFormat::Rgba8Unorm);
        let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
        let mut camera = Camera::default();
        camera.fit_to_bounds(
            glam::Vec3::new(0.0, 0.0, 0.0),
            glam::Vec3::new(span, span, 0.0),
            1.0,
        );
        let mut uniforms = Uniforms::new(&camera, bounds, false);
        style(&mut uniforms);
        let view_rot = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        pipeline.ensure_depth_texture(device, Size::new(SIZE, SIZE));
        pipeline.upload_uniforms(device, queue, &uniforms);
        pipeline.upload_hatches(device, queue, &hatches);
        pipeline.compute_hatch_lod(queue, view_rot, eye, SIZE, SIZE);
        let extent = wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hatch dots"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hatch dots readback"),
            size: (SIZE * SIZE * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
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
            RenderPlace { raster: bounds, surface_dest: rect, surface_clip: rect },
            [0., 0., 0., 1.],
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
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            tx.send(r).unwrap();
        });
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let rgba = readback.slice(..).get_mapped_range().to_vec();
        readback.unmap();
        Self {
            rgba,
            view_rot,
            eye,
            size: SIZE,
        }
    }

    /// The pixel position of world point (`x`, `y`).
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let ndc = crate::scene::view::projection::project_ndc(
            self.view_rot,
            self.eye,
            glam::DVec3::new(f64::from(x), f64::from(y), 0.0),
        )
        .expect("on screen");
        [
            (ndc.x + 1.0) * 0.5 * self.size as f32,
            (1.0 - ndc.y) * 0.5 * self.size as f32,
        ]
    }

    fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.size as usize + x) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// The pixels whose centres lie within `reach` px of world point
    /// (`x`, `y`).
    fn around(&self, x: f32, y: f32, reach: f32) -> Vec<[u8; 4]> {
        let [px, py] = self.at(x, y);
        let mut out = Vec::new();
        for j in 0..self.size as usize {
            for i in 0..self.size as usize {
                let (cx, cy) = (i as f32 + 0.5, j as f32 + 0.5);
                if (cx - px).abs() <= reach && (cy - py).abs() <= reach {
                    out.push(self.pixel(i, j));
                }
            }
        }
        out
    }

    fn lit(&self) -> Vec<([f32; 2], [u8; 4])> {
        let mut out = Vec::new();
        for j in 0..self.size as usize {
            for i in 0..self.size as usize {
                let p = self.pixel(i, j);
                if p[0] > 8 || p[1] > 8 || p[2] > 8 {
                    out.push(([i as f32 + 0.5, j as f32 + 0.5], p));
                }
            }
        }
        out
    }
}

fn device() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device")
}

#[test]
#[ignore = "requires a GPU adapter"]
fn tiny_solid_fills_light_a_pixel_in_their_colour() {
    let (device, queue) = device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    // About 0.43 units a pixel: sides of 0.13, 0.35 and 0.7 units are about
    // 0.3, 0.8 and 1.6 px, at places off the pixel grid.
    let mut centres = Vec::new();
    for (row, side) in [0.13f32, 0.35, 0.7].into_iter().enumerate() {
        for column in 0..16 {
            let x = 6.0 + column as f32 * 5.7 + row as f32 * 0.11;
            let y = 20.0 + row as f32 * 25.0 + column as f32 * 0.07;
            centres.push((x, y, side));
        }
    }
    let hatches = centres
        .iter()
        .map(|&(x, y, side)| square(x, y, side, HatchPattern::Solid, GREEN))
        .collect();
    let frame = Frame::draw(&device, &queue, hatches, |_| {});
    for &(x, y, side) in &centres {
        assert!(
            frame
                .around(x, y, 1.0)
                .iter()
                .any(|p| p[1] >= 250 && p[0] <= 5 && p[2] <= 5),
            "a fill of {side} units at ({x}, {y}) lights a pixel in its colour"
        );
    }
    for (pixel, colour) in frame.lit() {
        assert!(
            centres.iter().any(|&(x, y, _)| {
                let [px, py] = frame.at(x, y);
                (pixel[0] - px).abs() <= 2.0 && (pixel[1] - py).abs() <= 2.0
            }),
            "pixel {pixel:?} lit {colour:?} away from every fill"
        );
    }
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_tiny_see_through_fill_blends_once() {
    let (device, queue) = device();
    // A 48-sided disc 0.2 units across, half see-through, over black.
    let disc: Vec<[f32; 2]> = (0..48)
        .map(|k| {
            let a = k as f32 / 48.0 * std::f32::consts::TAU;
            [50.0 + 0.1 * a.cos(), 50.0 + 0.1 * a.sin()]
        })
        .collect();
    let mut fill = square(0.0, 0.0, 1.0, HatchPattern::Solid, [1.0, 1.0, 1.0, 0.5]);
    fill.boundary = std::sync::Arc::new(disc);
    let frame = Frame::draw(&device, &queue, vec![fill], |u| {
        u.transparency_enable = 1.0;
    });
    let brightest = frame
        .around(50.0, 50.0, 1.0)
        .iter()
        .map(|p| p[0])
        .max()
        .unwrap_or(0);
    assert!(
        (116..=140).contains(&brightest),
        "the disc's pixel is {brightest}: half of white over black once, not 0 nor twice"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn copies_of_a_tiny_fill_light_their_pixels() {
    let (device, queue) = device();
    let source = crate::scene::model::instance_model::RenderInstance {
        source_id: 7,
        translation: [0.0; 3],
    };
    let copies = [[20.0f32, 30.0], [55.0, 62.0], [80.0, 41.0]];
    let hatches = copies
        .iter()
        .map(|&[x, y]| {
            let mut fill = square(20.0, 30.0, 0.3, HatchPattern::Solid, GREEN);
            fill.render_instance = Some(crate::scene::model::instance_model::RenderInstance {
                translation: [f64::from(x - 20.0), f64::from(y - 30.0), 0.0],
                ..source
            });
            fill
        })
        .collect();
    let frame = Frame::draw(&device, &queue, hatches, |_| {});
    for [x, y] in copies {
        assert!(
            frame.around(x, y, 1.0).iter().any(|p| p[1] >= 250),
            "the copy at ({x}, {y}) lights a pixel"
        );
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_tiny_pattern_fill_draws_its_tone() {
    let (device, queue) = device();
    // Lines 3 units apart (about 7 px), in a fill 0.35 units (0.8 px) wide:
    // the dot shows the hatch's tone, at least half of its colour.
    let lines = HatchPattern::Pattern(vec![PatFamily {
        angle_deg: 0.0,
        x0: 0.0,
        y0: 0.0,
        dx: 0.0,
        dy: 3.0,
        dashes: Vec::new(),
    }]);
    let frame = Frame::draw(
        &device,
        &queue,
        vec![square(40.3, 60.2, 0.35, lines, [1.0, 1.0, 1.0, 1.0])],
        |_| {},
    );
    let brightest = frame
        .around(40.3, 60.2, 1.0)
        .iter()
        .map(|p| p[0])
        .max()
        .unwrap_or(0);
    assert!(
        (100..=160).contains(&brightest),
        "the tiny hatch's pixel is {brightest}"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn fills_of_two_pixels_and_up_draw_as_before() {
    let (device, queue) = device();
    // 6 units: about 14 px.
    let frame = Frame::draw(
        &device,
        &queue,
        vec![square(50.0, 50.0, 6.0, HatchPattern::Solid, GREEN)],
        |_| {},
    );
    let [cx, cy] = frame.at(50.0, 50.0);
    let [ex, _] = frame.at(53.0, 50.0);
    let half = ex - cx;
    for (pixel, _) in frame.lit() {
        assert!(
            (pixel[0] - cx).abs() <= half + 1.0 && (pixel[1] - cy).abs() <= half + 1.0,
            "pixel {pixel:?} lit outside the square"
        );
    }
    assert!(frame
        .around(50.0, 50.0, half - 1.5)
        .iter()
        .all(|p| p[1] >= 250));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_dot_on_a_pixel_edge_lights_exactly_its_pixels() {
    let (device, queue) = device();
    // The view's centre, (50, 50), falls on the corner of four pixels of a
    // target of an even size: a dot centred there must light one pixel (a
    // box under 1.5 px) or two by two (up to 2 px), never none or one more.
    // With 90 units across, a pixel is no power of two of the view's units.
    for (span, side, n) in [
        (100.0f32, 0.3f32, 1usize),
        (100.0, 0.75, 2),
        (90.0, 0.3, 1),
        (90.0, 0.6, 2),
    ] {
        let mid = span * 0.5;
        let frame = Frame::draw_on(
            &device,
            &queue,
            vec![square(mid, mid, side, HatchPattern::Solid, GREEN)],
            span,
            |_| {},
        );
        let [cx, cy] = frame.at(mid, mid);
        assert_eq!((cx, cy), (128.0, 128.0), "the centre lies on a pixel corner");
        let lit = frame
            .around(mid, mid, 3.0)
            .iter()
            .filter(|p| p[1] >= 250)
            .count();
        assert_eq!(
            lit,
            n * n,
            "a box of {side} units in {span} lights {n} x {n} pixels"
        );
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_tiny_pattern_without_spacing_draws_no_dot() {
    let (device, queue) = device();
    // A family with no spacing draws no line at any size: its dot neither.
    let flat = HatchPattern::Pattern(vec![PatFamily {
        angle_deg: 90.0,
        x0: 0.0,
        y0: 0.0,
        dx: 2.0,
        dy: 0.0,
        dashes: Vec::new(),
    }]);
    let frame = Frame::draw(
        &device,
        &queue,
        vec![square(40.3, 60.2, 0.35, flat, [1.0, 1.0, 1.0, 1.0])],
        |_| {},
    );
    assert!(frame.lit().is_empty(), "nothing drawn");
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_selected_tiny_fill_rings_its_dot_without_another_pass() {
    let (device, queue) = device();
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut camera = Camera::default();
    camera.fit_to_bounds(
        glam::Vec3::new(0.0, 0.0, 0.0),
        glam::Vec3::new(100.0, 100.0, 0.0),
        1.0,
    );
    let view_rot = camera.view_proj_rte(bounds);
    let eye = camera.eye();
    let tiny = square(40.3, 60.2, 0.3, HatchPattern::Solid, GREEN);
    let large = square(40.0, 60.0, 5.0, HatchPattern::Solid, GREEN);
    pipeline.upload_hatches(&device, &queue, &[tiny.clone(), large.clone()]);
    pipeline.compute_hatch_lod(&queue, view_rot, eye, SIZE, SIZE);
    // Selected with the view at rest: the halo takes the dot the view draws,
    // with no other visibility pass.
    pipeline.prepare_selection_hatches(&device, &queue, &std::sync::Arc::new(vec![tiny]));
    assert_eq!(pipeline.hatch_gpu.selection_states(), vec![2]);
    pipeline.prepare_selection_hatches(&device, &queue, &std::sync::Arc::new(vec![large]));
    assert_eq!(pipeline.hatch_gpu.selection_states(), vec![1]);
}

/// A family whose lines step against their own perpendicular fills the
/// boundary to its corners, as the same lines counted the other way do.
#[test]
fn a_family_stepping_backwards_keeps_its_outermost_lines() {
    let lines = |step: f32| {
        let family = PatFamily {
            angle_deg: 45.0,
            x0: 0.0,
            y0: 0.0,
            dx: 0.0,
            dy: step,
            dashes: Vec::new(),
        };
        let hatch = square(3.0, 2.0, 10.0, HatchPattern::Pattern(vec![family]), [1.0; 4]);
        let mut ends: Vec<[i64; 4]> = hatch
            .pattern_segments_for_plot()
            .into_iter()
            .map(|[a, b]| [a[0], a[1], b[0], b[1]].map(|v| (v * 1000.0).round() as i64))
            .collect();
        ends.sort_unstable();
        ends
    };
    let forwards = lines(1.0);
    assert_eq!(forwards.len(), 14);
    assert_eq!(lines(-1.0), forwards);
}
