//! What the app knows about the graphics device: errors, adapter, missing renderer.

use super::*;

/// Send wgpu's uncaptured validation errors to stderr instead of the default
/// handler, which panics — and inside iced's main-thread redraw that panic
/// aborts the process, taking the user's unsaved work with it (#358). A bad
/// frame must degrade, not end the session.
///
/// The handler slot is per-device and single: this also catches iced's own draw
/// errors, and nothing else can report them, so it must stay loud enough to be
/// noticed. A validation error normally repeats on every frame, though, so a
/// plain print would flood stderr at refresh rate and bury the first (most
/// useful) message. Log the 1st, 2nd, 4th, 8th … occurrence instead: the error
/// is never hidden, the count shows it is ongoing, and the output stays finite.
///
/// Installed from `MultiPipeline::new`, which runs once per device — NOT from
/// `Pipeline::new`, which runs again for every pane `ensure_len` adds. If iced
/// ever rebuilds the device it builds a new `MultiPipeline` too, so the fresh
/// device is covered (and the throttle restarts with it).
static GPU_ERRORS_SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many uncaptured device errors have been reported since this device was
/// created.
///
/// Callers snapshot it around an allocation to find out whether what they just
/// built is usable. Best effort: wgpu surfaces some errors asynchronously, so a
/// move means "something failed", while no move is not proof that nothing did.
/// That is the right asymmetry here — the cost of believing a bad buffer is a
/// frozen viewport, the cost of rebuilding a good one is a frame.
pub fn gpu_errors_seen() -> usize {
    GPU_ERRORS_SEEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn install_gpu_error_handler(device: &wgpu::Device) {
    use std::sync::atomic::Ordering;
    GPU_ERRORS_SEEN.store(0, Ordering::Relaxed);
    device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
        let n = GPU_ERRORS_SEEN.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            eprintln!("[gpu] uncaptured wgpu error #{n} (frame degraded, session kept alive): {e}");
        }
    }));
}

/// The adapter wgpu ended up drawing on.
///
/// iced chooses it and names it only under `RUST_LOG`, so a fallback to a
/// software rasterizer used to be invisible: an NVIDIA userspace update
/// applied without a reboot left the Vulkan ICD unable to talk to the loaded
/// kernel module, wgpu quietly took Mesa's `llvmpipe`, and a day of pan/zoom
/// on the CPU read as a regression in the drawing code. `record_gpu_adapter`
/// now reports one `[gpu] adapter:` line per device and keeps a copy for the
/// app, which turns it into a [`GpuStatus`] the user can see.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuAdapter {
    pub name: String,
    pub backend: wgpu::Backend,
    pub device_type: wgpu::DeviceType,
}

impl GpuAdapter {
    /// A software rasterizer: every frame is drawn by the CPU, which on a
    /// large drawing is the difference between interactive and unusable.
    ///
    /// `DeviceType::Cpu` is what Vulkan says for llvmpipe, DX12 for WARP and
    /// GL for anything whose renderer string gives it away. WebGPU never says
    /// it — wgpu reports every browser adapter as `Other` (gfx-rs/wgpu#8819)
    /// — so the names browsers give their fallbacks are matched as well, the
    /// same way wgpu's own GL backend classifies them.
    pub fn is_software(&self) -> bool {
        if self.device_type == wgpu::DeviceType::Cpu {
            return true;
        }
        let name = self.name.to_ascii_lowercase();
        SOFTWARE_RASTERIZER_NAMES
            .iter()
            .any(|marker| name.contains(marker))
    }
}

/// Renderer names that mean "no GPU", lower-cased: Mesa's llvmpipe (also
/// exposed as lavapipe under Vulkan), Google's SwiftShader (Chrome's WebGL /
/// WebGPU fallback), and Microsoft's WARP, which DXGI names as a driver.
const SOFTWARE_RASTERIZER_NAMES: [&str; 5] = [
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swiftshader",
    "microsoft basic render",
];

/// What is drawing the scene, as far as the app can tell.
#[derive(Debug, Clone, PartialEq)]
pub enum GpuStatus {
    /// No scene frame has completed yet, so nothing is known.
    Unknown,
    /// A GPU, through wgpu. The normal case; nothing to say.
    Hardware(GpuAdapter),
    /// A CPU rasterizer, through wgpu — llvmpipe, WARP, SwiftShader. Every
    /// frame works, slowly, and the driver that should be here is not.
    Software(GpuAdapter),
    /// wgpu found no adapter at all. iced then draws the interface with
    /// tiny-skia and drops the scene primitive with a `log::warn!` nobody
    /// sees, so the viewport stays blank while everything else works.
    NoRenderer,
}

impl GpuStatus {
    /// True when the user should be told: the scene is slow or missing.
    pub fn is_degraded(&self) -> bool {
        matches!(self, Self::Software(_) | Self::NoRenderer)
    }

    /// A stable name for "this situation", so the popup can be silenced for
    /// one adapter without silencing the next one.
    pub fn identity(&self) -> Option<String> {
        match self {
            Self::Software(adapter) => Some(format!("software:{}", adapter.name)),
            Self::NoRenderer => Some("no-renderer".to_string()),
            Self::Unknown | Self::Hardware(_) => None,
        }
    }
}

/// The adapter of the most recently created device.
static GPU_ADAPTER: std::sync::Mutex<Option<GpuAdapter>> = std::sync::Mutex::new(None);

/// The drawing device's adapter name and driver, for Options › Graphics
/// where no start-up probe named them (Android runs none).
static GPU_DEVICE_TEXT: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

pub fn gpu_device_text() -> Option<(String, String)> {
    GPU_DEVICE_TEXT.lock().ok().and_then(|slot| slot.clone())
}

/// Check without constructing the drawing pipeline on an empty Start tab.
pub fn viewport_pipeline_initialized() -> bool {
    GPU_ADAPTER.lock().is_ok_and(|slot| slot.is_some())
}

/// How many times the viewport has asked the scene for a primitive. Counted
/// in `ViewportPane::draw`, which every renderer calls; only wgpu goes on to
/// `prepare` and build a device. Draws without a device are therefore the
/// evidence that the scene is being dropped.
static SCENE_DRAWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Draws the viewport may request before a still-missing device counts as
/// `NoRenderer`. Under wgpu the device exists before the first draw's frame
/// ends, so one would do; the margin covers a frame that was drawn but never
/// presented (an outdated surface, an occluded window).
const SCENE_DRAWS_BEFORE_NO_RENDERER: u32 = 3;

/// How long after the first draw a still-missing device may count as
/// `NoRenderer`. A drawing opened from the command line (`--new`,
/// `--script`) is drawn while the window is still coming up, and on macOS
/// those draws can outnumber the margin above before a frame is presented.
const NO_RENDERER_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// When the viewport was first drawn.
static FIRST_SCENE_DRAW: std::sync::OnceLock<iced::time::Instant> = std::sync::OnceLock::new();

/// Set once enough draws over enough time went by without a device.
static NO_RENDERER_DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bumped whenever the verdict of [`gpu_status`] can have changed: a device
/// was created, or the draw count reached its threshold. The app compares it
/// against what it last saw, so the per-message check is one atomic load.
static GPU_STATUS_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Called by the viewport's `shader::Program::draw`, whichever renderer runs it.
pub fn note_scene_draw() {
    use std::sync::atomic::Ordering;
    let draws = SCENE_DRAWS.fetch_add(1, Ordering::Relaxed) + 1;
    let first = *FIRST_SCENE_DRAW.get_or_init(iced::time::Instant::now);
    if draws >= SCENE_DRAWS_BEFORE_NO_RENDERER
        && first.elapsed() >= NO_RENDERER_GRACE
        && !NO_RENDERER_DUE.swap(true, Ordering::Relaxed)
    {
        GPU_STATUS_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// One line for whoever reads logs: stderr natively, the browser console on
/// the web, where wasm has no stderr to write to.
pub fn report_gpu_line(line: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(line));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{line}");
}

pub(super) fn record_gpu_adapter(device: &wgpu::Device) {
    let info = device.adapter_info();
    report_gpu_line(&format!(
        "[gpu] adapter: {} ({:?}, {:?}, driver: {} {})",
        info.name, info.backend, info.device_type, info.driver, info.driver_info
    ));
    if let Ok(mut slot) = GPU_DEVICE_TEXT.lock() {
        *slot = Some((info.name.clone(), format!("{} {}", info.driver, info.driver_info)));
    }
    let adapter = GpuAdapter {
        name: info.name,
        backend: info.backend,
        device_type: info.device_type,
    };
    if let Ok(mut slot) = GPU_ADAPTER.lock() {
        *slot = Some(adapter);
    }
    GPU_STATUS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The verdict from what has been recorded so far. Pure, so it can be tested
/// without a device: `adapter` is the last device's adapter,
/// `no_renderer_due` whether the viewport went undrawn for long enough.
pub(super) fn gpu_status_from(adapter: Option<GpuAdapter>, no_renderer_due: bool) -> GpuStatus {
    match adapter {
        Some(adapter) if adapter.is_software() => GpuStatus::Software(adapter),
        Some(adapter) => GpuStatus::Hardware(adapter),
        None if no_renderer_due => GpuStatus::NoRenderer,
        None => GpuStatus::Unknown,
    }
}

/// The current verdict.
pub fn gpu_status() -> GpuStatus {
    let adapter = GPU_ADAPTER.lock().ok().and_then(|slot| slot.clone());
    gpu_status_from(
        adapter,
        NO_RENDERER_DUE.load(std::sync::atomic::Ordering::Relaxed),
    )
}

/// The verdict, but only when it may have moved since `seen` — the app calls
/// this after every message, and almost every call is one atomic load.
pub fn gpu_status_if_changed(seen: &mut u64) -> Option<GpuStatus> {
    let generation = GPU_STATUS_GENERATION.load(std::sync::atomic::Ordering::Relaxed);
    if generation == *seen {
        return None;
    }
    *seen = generation;
    Some(gpu_status())
}
