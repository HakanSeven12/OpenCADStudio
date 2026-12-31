//! Headless `wgpu` off-screen rendering worker for WYSIWYG `capture` (`renderer: "gpu"` / `"auto"`).
//!
//! Runs all `wgpu::Device` / `MultiPipeline` work on one dedicated native worker thread so:
//! 1. Thread-local raster tile caches (`image_gpu::TILES`) stay completely isolated from the GUI thread.
//! 2. Parallel off-screen captures and tests serialize safely on one adapter/device.
//! 3. Shader pipeline compilation amortizes once per process.

use crate::scene::pipeline::MultiPipeline;
use crate::scene::view::render::Primitive;
use iced::wgpu;
use std::sync::{mpsc, OnceLock};

pub(super) struct GpuRenderOutput {
    pub image: image::RgbaImage,
    pub adapter_name: String,
    pub software: bool,
    /// The mesh depth of the viewport the job asked for, read back from the
    /// same render as `image`.
    pub depth: Option<DepthReadback>,
}

/// The mesh depth a render left for one viewport: `width` × `height`
/// values (`Depth32Float`, 0 near to 1 far), rows from the top, whose
/// texel (0, 0) is pixel `origin` of the rendered image.
pub(super) struct DepthReadback {
    pub depth: Vec<f32>,
    pub width: u32,
    pub height: u32,
    pub origin: [u32; 2],
}

struct GpuJob {
    primitive: Primitive,
    width: u32,
    height: u32,
    clear_color: [f32; 4],
    /// The render instance of a viewport whose mesh depth to read back.
    depth_of: Option<u64>,
    reply: mpsc::Sender<Result<GpuRenderOutput, String>>,
}

struct OffscreenGpuClient {
    tx: mpsc::Sender<GpuJob>,
    /// The device reads back the mesh depth of a render.
    reads_mesh_depth: bool,
}

struct HeadlessGpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: MultiPipeline,
    reads_mesh_depth: bool,
    adapter_name: String,
    software: bool,
}

static GPU_CLIENT: OnceLock<Result<OffscreenGpuClient, String>> = OnceLock::new();

fn try_create_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), String> {
    let limits_candidates = [
        wgpu::Limits::default().using_resolution(adapter.limits()),
        wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
    ];
    let mut last_err = String::from("No compatible wgpu device limits found");
    for required_limits in limits_candidates {
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("ocs-offscreen-capture"),
            required_features: wgpu::Features::empty(),
            required_limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        })) {
            Ok(pair) => return Ok(pair),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

fn acquire_headless_context() -> Result<HeadlessGpuContext, String> {
    let backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::GL | wgpu::Backends::METAL;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    let instance = wgpu::Instance::new(desc);

    let mut candidates: Vec<wgpu::Adapter> = Vec::new();
    // The same adapter the window asks for (bootstrap.rs), so a capture
    // draws on the GPU the window does (#5200).
    if let Ok(hw) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    })) {
        candidates.push(hw);
    }
    if let Ok(sw) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::None,
        force_fallback_adapter: true,
        compatible_surface: None,
    })) {
        let already = candidates
            .iter()
            .any(|a| a.get_info() == sw.get_info());
        if !already {
            candidates.push(sw);
        }
    }
    if candidates.is_empty() {
        for adapter in pollster::block_on(instance.enumerate_adapters(backends)) {
            candidates.push(adapter);
        }
    }
    if candidates.is_empty() {
        return Err("No hardware or software wgpu adapter available".to_string());
    }

    let mut errors = Vec::new();
    for adapter in candidates {
        let info = adapter.get_info();
        let software = matches!(info.device_type, wgpu::DeviceType::Cpu)
            || info.name.to_ascii_lowercase().contains("microsoft basic render")
            || info.name.to_ascii_lowercase().contains("llvmpipe")
            || info.name.to_ascii_lowercase().contains("lavapipe")
            || info.name.to_ascii_lowercase().contains("swiftshader");
        match try_create_device(&adapter) {
            Ok((device, queue)) => {
                device.on_uncaptured_error(std::sync::Arc::new(|err: wgpu::Error| {
                    eprintln!("[offscreen-gpu] uncaptured wgpu error: {err}");
                }));
                // OCS shaders emit sRGB-encoded floats directly (GAMMA_CORRECTION=false),
                // so target format MUST be non-sRGB Rgba8Unorm.
                let mut pipeline =
                    MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
                // A plot reads back the mesh depth of a shaded viewport to
                // hide the edges it draws over its raster; GL cannot copy a
                // depth texture, and its plots keep the raster alone.
                let reads_mesh_depth = adapter
                    .get_downlevel_capabilities()
                    .flags
                    .contains(wgpu::DownlevelFlags::DEPTH_TEXTURE_AND_BUFFER_COPIES);
                if reads_mesh_depth {
                    pipeline.enable_mesh_depth_copy();
                }
                return Ok(HeadlessGpuContext {
                    device,
                    queue,
                    pipeline,
                    reads_mesh_depth,
                    adapter_name: format!("{} ({:?})", info.name, info.backend),
                    software,
                });
            }
            Err(err) => errors.push(format!("{}: {err}", info.name)),
        }
    }
    Err(format!(
        "Failed to initialize headless wgpu device ({})",
        errors.join("; ")
    ))
}

/// The sizes of the buffer a rendered image is read back through.
struct ReadbackLayout {
    /// Bytes of a row of the image, and of the buffer.
    unpadded_bpr: u32,
    padded_bpr: u32,
    buffer_size: u64,
}

impl ReadbackLayout {
    fn new(limits: &wgpu::Limits, width: u32, height: u32) -> Result<Self, String> {
        let unpadded_bpr = width
            .checked_mul(4)
            .ok_or_else(|| "Image byte width overflow".to_string())?;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr
            .div_ceil(align)
            .checked_mul(align)
            .ok_or_else(|| "Padded image row stride overflow".to_string())?;
        let buffer_size = u64::from(padded_bpr)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "Image readback buffer size overflow".to_string())?;
        if buffer_size > limits.max_buffer_size {
            return Err(format!(
                "Off-screen capture readback buffer {buffer_size} exceeds device max_buffer_size {}",
                limits.max_buffer_size
            ));
        }
        Ok(Self {
            unpadded_bpr,
            padded_bpr,
            buffer_size,
        })
    }
}

/// The copy of a viewport's mesh depth on its way back from the GPU.
struct DepthCopy {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    row_bytes: u32,
    origin: [u32; 2],
}

impl DepthCopy {
    fn record(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &crate::scene::pipeline::MeshDepthSource<'_>,
    ) -> Self {
        // A depth copy must cover the whole texture (wgpu refuses a
        // part of one); the rows past `source.width` are dropped on
        // reading.
        let (full_w, full_h) = (source.texture.width(), source.texture.height());
        let row_bytes = (full_w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ocs-offscreen-depth-readback"),
            size: u64::from(row_bytes) * u64::from(full_h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: source.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::DepthOnly,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(full_h),
                },
            },
            wgpu::Extent3d {
                width: full_w,
                height: full_h,
                depth_or_array_layers: 1,
            },
        );
        let (width, height) = (source.width.min(full_w), source.height.min(full_h));
        Self {
            buffer,
            width,
            height,
            row_bytes,
            origin: source.origin,
        }
    }

    /// Reads the depths out of the mapped buffer.
    fn read(self) -> DepthReadback {
        let mut depth = Vec::with_capacity(self.width as usize * self.height as usize);
        {
            let view = self.buffer.slice(..).get_mapped_range();
            for row in 0..self.height as usize {
                let start = row * self.row_bytes as usize;
                depth.extend(
                    view[start..start + self.width as usize * 4]
                        .as_chunks::<4>().0.iter()
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                );
            }
        }
        self.buffer.unmap();
        DepthReadback {
            depth,
            width: self.width,
            height: self.height,
            origin: self.origin,
        }
    }
}

/// Asks to map a buffer for reading; the receiver tells when it is.
fn map_for_read(buffer: &wgpu::Buffer) -> mpsc::Receiver<Result<(), wgpu::BufferAsyncError>> {
    let (tx, rx) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    rx
}

fn clear_target(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, color: [f32; 4]) {
    let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("ocs-offscreen-clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(color[0]),
                    g: f64::from(color[1]),
                    b: f64::from(color[2]),
                    a: f64::from(color[3]),
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}

/// Draws the job and reads back its pixels, rows packed, with the mesh depth it
/// asked for.
fn render_and_read(
    ctx: &mut HeadlessGpuContext,
    job: &GpuJob,
    layout: &ReadbackLayout,
) -> Result<(Vec<u8>, Option<DepthReadback>), String> {
    let (width, height) = (job.width, job.height);
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ocs-offscreen-color"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());

    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
    };
    let clip = iced::Rectangle {
        x: 0,
        y: 0,
        width,
        height,
    };

    job.primitive
        .prepare_offscreen(&mut ctx.pipeline, &ctx.device, &ctx.queue, &bounds);

    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ocs-offscreen-encoder"),
        });

    clear_target(&mut encoder, &view, job.clear_color);

    job.primitive
        .render_offscreen(&ctx.pipeline, &mut encoder, &view, &clip);

    // The mesh depth of one viewport, copied out of the same encoder, so
    // it is the depth this very image was drawn with.
    let depth_copy = job
        .depth_of
        .and_then(|instance| ctx.pipeline.mesh_depth_source(instance))
        .filter(|source| source.width > 0 && source.height > 0)
        .map(|source| DepthCopy::record(&ctx.device, &mut encoder, &source));

    let readback = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ocs-offscreen-readback"),
        size: layout.buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(layout.padded_bpr),
                rows_per_image: Some(height),
            },
        },
        extent,
    );

    ctx.queue.submit([encoder.finish()]);

    let map_rx = map_for_read(&readback);
    let depth_map_rx = depth_copy.as_ref().map(|copy| map_for_read(&copy.buffer));
    ctx.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("wgpu device poll failed: {e}"))?;
    map_rx
        .recv()
        .map_err(|e| format!("wgpu readback channel failed: {e}"))?
        .map_err(|e| format!("wgpu buffer map failed: {e}"))?;
    let depth = match (depth_copy, depth_map_rx) {
        (Some(copy), Some(rx)) => {
            rx.recv()
                .map_err(|e| format!("wgpu depth readback channel failed: {e}"))?
                .map_err(|e| format!("wgpu depth buffer map failed: {e}"))?;
            Some(copy.read())
        }
        _ => None,
    };

    let packed = {
        let view = readback.slice(..).get_mapped_range();
        let row_bytes = layout.unpadded_bpr as usize;
        let stride = layout.padded_bpr as usize;
        let mut out = vec![0u8; row_bytes * height as usize];
        for row in 0..height as usize {
            let src_start = row * stride;
            let dst_start = row * row_bytes;
            out[dst_start..dst_start + row_bytes]
                .copy_from_slice(&view[src_start..src_start + row_bytes]);
        }
        out
    };
    readback.unmap();
    Ok((packed, depth))
}

fn execute_job(ctx: &mut HeadlessGpuContext, job: &GpuJob) -> Result<GpuRenderOutput, String> {
    let (width, height) = (job.width, job.height);
    if width == 0 || height == 0 {
        return Err("Off-screen capture dimensions must be non-zero".to_string());
    }
    let limits = ctx.device.limits();
    let max_dim = limits.max_texture_dimension_2d;
    if width > max_dim || height > max_dim {
        return Err(format!(
            "Off-screen capture {width}x{height} exceeds max texture dimension {max_dim}"
        ));
    }
    let layout = ReadbackLayout::new(&limits, width, height)?;

    let validation_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let oom_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Internal);

    let render_res = render_and_read(ctx, job, &layout);

    // Always pop pushed error scopes in reverse LIFO order even when the body returns early.
    let internal_err = pollster::block_on(internal_scope.pop());
    let oom_err = pollster::block_on(oom_scope.pop());
    let validation_err = pollster::block_on(validation_scope.pop());

    if let Some(err) = oom_err {
        return Err(format!("wgpu out-of-memory error: {err}"));
    }
    if let Some(err) = internal_err {
        return Err(format!("wgpu internal error: {err}"));
    }
    if let Some(err) = validation_err {
        return Err(format!("wgpu validation error: {err}"));
    }
    let (packed, depth) = render_res?;

    let image = image::RgbaImage::from_raw(width, height, packed)
        .ok_or_else(|| "Rendered GPU image buffer size mismatch".to_string())?;
    Ok(GpuRenderOutput {
        image,
        adapter_name: ctx.adapter_name.clone(),
        software: ctx.software,
        depth,
    })
}

fn gpu_client() -> Result<&'static OffscreenGpuClient, String> {
    let res = GPU_CLIENT.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<GpuJob>();
        let (init_tx, init_rx) = mpsc::channel::<Result<bool, String>>();
        std::thread::Builder::new()
            .name("ocs-offscreen-wgpu".to_string())
            .spawn(move || {
                let mut ctx = match acquire_headless_context() {
                    Ok(ctx) => {
                        let _ = init_tx.send(Ok(ctx.reads_mesh_depth));
                        ctx
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    let result = execute_job(&mut ctx, &job);
                    // Each capture is drawn whole from its scene: give back what
                    // it uploaded before answering, so captures in a row do not
                    // pile up render targets and raster tiles on the device.
                    ctx.pipeline.release_after_capture(&ctx.device);
                    let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());
                    // A device that ran out of memory may stay unusable; start
                    // the next capture on a new one instead of failing them all.
                    let device_failed = matches!(
                        &result,
                        Err(err) if err.starts_with("wgpu out-of-memory")
                            || err.starts_with("wgpu internal error")
                    );
                    let _ = job.reply.send(result);
                    if device_failed {
                        match acquire_headless_context() {
                            Ok(fresh) => ctx = fresh,
                            Err(err) => {
                                eprintln!("[offscreen-gpu] could not rebuild the device: {err}");
                            }
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn headless wgpu worker thread: {e}"))?;
        let reads_mesh_depth = init_rx
            .recv()
            .map_err(|e| format!("Headless wgpu worker exited before initialization: {e}"))??;
        Ok(OffscreenGpuClient { tx, reads_mesh_depth })
    });
    res.as_ref().map_err(|e| e.clone())
}

pub(in crate::app) fn gpu_available() -> bool {
    gpu_client().is_ok()
}

/// Whether a render's mesh depth can be read back, to hide the vector edges
/// of a shaded viewport plot by. Not on GL.
pub(in crate::app) fn gpu_reads_mesh_depth() -> bool {
    gpu_client().is_ok_and(|client| client.reads_mesh_depth)
}

pub(super) fn gpu_unavailable_reason() -> String {
    match gpu_client() {
        Ok(_) => String::new(),
        Err(err) => err,
    }
}

pub(super) fn render_primitive_rgba(
    primitive: Primitive,
    width: u32,
    height: u32,
    clear_color: [f32; 4],
) -> Result<GpuRenderOutput, String> {
    render_primitive_rgba_with_depth(primitive, width, height, clear_color, None)
}

/// [`render_primitive_rgba`], also reading back the mesh depth the render
/// left for the viewport drawn as render instance `depth_of`.
pub(super) fn render_primitive_rgba_with_depth(
    primitive: Primitive,
    width: u32,
    height: u32,
    clear_color: [f32; 4],
    depth_of: Option<u64>,
) -> Result<GpuRenderOutput, String> {
    let client = gpu_client()?;
    let (reply_tx, reply_rx) = mpsc::channel();
    client
        .tx
        .send(GpuJob {
            primitive,
            width,
            height,
            clear_color,
            depth_of,
            reply: reply_tx,
        })
        .map_err(|_| "Headless wgpu worker thread stopped unexpectedly".to_string())?;
    reply_rx
        .recv()
        .map_err(|_| "Headless wgpu worker closed reply channel".to_string())?
}
