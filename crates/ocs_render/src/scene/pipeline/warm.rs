//! The viewport's shaders and pipelines, built while the Start page is up.
//!
//! The first drawing of a session used to build all of them on the render
//! thread before its first frame. On DX12, whose shaders go through a slow
//! compiler, that held the window for about four seconds after "New Drawing".
//! The Start page has a one pixel [`WarmViewports`] widget, which gets hold of
//! the device and builds them on a worker. The first viewport takes what the
//! worker made, or waits for the rest of it.

use super::{SharedGpuObjects, SHARED_GPU_OBJECTS};
use iced::wgpu;
use iced::widget::shader;
use iced::{mouse, Rectangle};

type Built = Option<(wgpu::Device, SharedGpuObjects)>;

struct Worker {
    /// Which [`start`] made it.
    turn: u64,
    device: wgpu::Device,
    thread: std::thread::JoinHandle<Built>,
}

/// The worker of the last device warmed, until a viewport takes its objects.
static WORKER: std::sync::Mutex<Option<Worker>> = std::sync::Mutex::new(None);

/// Starts building the objects every viewport of `device` shares, until the
/// result is dropped.
fn start(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> WarmPipeline {
    static TURNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let turn = TURNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let worker = {
        let (device, queue) = (device.clone(), queue.clone());
        std::thread::Builder::new().name("ocs-gpu-warm".into()).spawn(move || {
            let started = iced::time::Instant::now();
            // Only what they leave in the shared store is wanted.
            drop(super::Pipeline::new(&device, &queue, format));
            drop(super::viewcube::ViewCubePipeline::new(&device, &queue, format));
            crate::perf_record_diagnostic!("[perf] gpu-warm built {:.1}ms", started.elapsed().as_secs_f64() * 1000.0);
            SHARED_GPU_OBJECTS.take()
        })
    };
    if let (Ok(thread), Ok(mut slot)) = (worker, WORKER.lock()) {
        *slot = Some(Worker { turn, device: device.clone(), thread });
    }
    WarmPipeline { turn }
}

/// Puts the objects built ahead for `device` in this thread's store, waiting
/// for a worker that is still at it. Without one, or when it failed, the
/// caller builds them itself.
pub(super) fn take(device: &wgpu::Device) {
    let worker = match WORKER.lock() {
        Ok(mut slot) => slot.take_if(|worker| worker.device == *device),
        Err(_) => None,
    };
    let Some(worker) = worker else {
        return;
    };
    let started = iced::time::Instant::now();
    if let Ok(Some((owner, built))) = worker.thread.join() {
        SHARED_GPU_OBJECTS.with_borrow_mut(|objects| match objects {
            Some((device, shared)) if *device == owner => shared.add(built),
            _ => *objects = Some((owner, built)),
        });
    }
    crate::perf_record_diagnostic!("[perf] gpu-warm taken after {:.1}ms", started.elapsed().as_secs_f64() * 1000.0);
}

/// Draws nothing: its pipeline is made as soon as there is a device, and
/// starts the worker.
pub struct WarmViewports;

#[derive(Debug)]
pub struct WarmPrimitive;

pub struct WarmPipeline {
    /// `u64::MAX` when no worker was started.
    turn: u64,
}

/// Goes with its device. After a lost device the program makes a new one from
/// a new instance, and wgpu calls the two equal: their ids start over.
impl Drop for WarmPipeline {
    fn drop(&mut self) {
        if let Ok(mut slot) = WORKER.lock() {
            slot.take_if(|worker| worker.turn == self.turn);
        }
    }
}

impl<Msg> shader::Program<Msg> for WarmViewports {
    type State = ();
    type Primitive = WarmPrimitive;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> WarmPrimitive {
        WarmPrimitive
    }
}

impl shader::Primitive for WarmPrimitive {
    type Pipeline = WarmPipeline;

    fn prepare(
        &self,
        _: &mut WarmPipeline,
        _: &wgpu::Device,
        _: &wgpu::Queue,
        _: &Rectangle,
        _: &shader::Viewport,
    ) {
    }

    fn draw(&self, _: &WarmPipeline, _: &mut wgpu::RenderPass<'_>) -> bool {
        true
    }
}

impl shader::Pipeline for WarmPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        // Before the worker: an error on a device without a handler ends the
        // program.
        super::install_gpu_error_handler(device);
        super::init_msaa_samples(device);
        // OpenGL has one context, which a thread holds while a shader compiles.
        // The window waits a second for it on Windows, and then the program
        // ends: an old card may take longer than that.
        if device.adapter_info().backend == wgpu::Backend::Gl {
            return Self { turn: u64::MAX };
        }
        start(device, queue, format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::executor::block_on;

    /// Two devices of one instance.
    fn devices() -> [(wgpu::Device, wgpu::Queue); 2] {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        [(); 2].map(|()| {
            let adapter = block_on(instance.request_adapter(&Default::default())).expect("a GPU adapter");
            block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_limits: adapter.limits(),
                ..Default::default()
            }))
            .expect("a device")
        })
    }

    fn kept(device: &wgpu::Device) -> [usize; 4] {
        SHARED_GPU_OBJECTS.with_borrow(|objects| {
            objects.as_ref().filter(|(owner, _)| owner == device).map_or([0; 4], |(_, shared)| {
                [
                    shared.shaders.len(),
                    shared.bind_group_layouts.len(),
                    shared.pipeline_layouts.len(),
                    shared.render_pipelines.len(),
                ]
            })
        })
    }

    /// The first viewport finds every object made: it adds none of its own.
    /// Another device's viewport leaves the worker alone, and a worker whose
    /// device is gone is not taken.
    #[test]
    #[ignore = "requires a GPU adapter"]
    fn the_first_viewport_builds_nothing_after_the_start_page() {
        let format = wgpu::TextureFormat::Bgra8UnormSrgb;
        let [(device, queue), (other, _)] = devices();
        super::super::init_msaa_samples(&device);
        drop(start(&device, &queue, format));
        take(&device);
        assert_eq!(kept(&device), [0; 4]);
        let _warm = start(&device, &queue, format);
        take(&other);
        assert_eq!(kept(&device), [0; 4]);
        take(&device);
        let warmed = kept(&device);
        assert!(warmed.iter().all(|count| *count > 0), "{warmed:?}");
        drop(super::super::Pipeline::new(&device, &queue, format));
        drop(super::super::viewcube::ViewCubePipeline::new(&device, &queue, format));
        assert_eq!(kept(&device), warmed);
    }
}
