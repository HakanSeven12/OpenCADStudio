//! Cross-platform GPU-backend selection with automatic fallback for older GPUs.
//!
//! Background: older GPUs without usable DirectX 12 Feature Level 12_0 or
//! working Vulkan support (e.g. legacy Intel iGPUs and other old discrete or
//! integrated parts), and old GLES drivers, can crash the app at startup or
//! on the first drawing viewport:
//!   - DX12 path: iced's wgpu `StagingBelt` hits an invalid staging buffer
//!     and panics in `Buffer::get_mapped_range` (`panic = "abort"` in
//!     release, so the process dies silently).
//!   - GLES path: shader compilation failure (e.g. `no default precision`
//!     inside iced's own gradient pipeline) on old Mesa.
//!
//! Selecting a working backend via `WGPU_BACKEND` before iced boots avoids
//! both classes.
//!
//! How it works:
//!   - an explicit `--backend` / `--safe-mode` / pre-set `WGPU_BACKEND` always wins;
//!   - otherwise each candidate backend (Windows: dx12, vulkan, gl; Linux:
//!     vulkan, gl) is exercised in a short-lived `--gpu-probe <backend>`
//!     child process: device request, staging-style mapped upload, render
//!     pipeline creation (catches shader-compile failures), offscreen render
//!     and readback. The first fully-passing backend wins;
//!   - backends implicated in the previous run's crash (crash sentinel) are
//!     skipped, but only when that run died young: one that drew for
//!     `SENTINEL_PROOF_DELAY` marks the sentinel survived, so a later kill
//!     (Task Manager, OOM, power cut) costs the user nothing;
//!   - if no hardware backend passes, one software-adapter probe (`--gpu-probe
//!     sw`, e.g. WARP / llvmpipe / SwiftShader) is tried: slow but alive. On
//!     Linux it is tried again with Mesa told to draw on the CPU, which is
//!     the only way to llvmpipe while a GPU is there but too old (#6558);
//!   - the winning probe also reports adapter limits, so the packed
//!     compatibility renderer is enabled automatically on GPUs without
//!     shader storage buffers.
//!
//! Probes run out-of-process because the failure modes are `panic = "abort"`
//! or driver hangs: an in-process probe would die or stall with the app
//! instead of reporting failure.

use std::path::PathBuf;
use std::time::Duration;

/// Hidden child-process flag: `--gpu-probe <dx12|vulkan|gl|sw|swgl>`.
pub const PROBE_ARG: &str = "--gpu-probe";
/// Per-backend probe timeout: broken drivers can hang enumeration, so never
/// block boot long on a single backend.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// Test hook: every probe reports failure without spawning a child.
pub const FORCE_FAIL_ENV: &str = "OCS_GPU_PROBE_FORCE_FAIL";
/// Test hook: the first candidate probe reports success without spawning.
pub const FORCE_OK_ENV: &str = "OCS_GPU_PROBE_FORCE_OK";
/// Test hook: `max_storage_buffers_per_shader_stage` of the synthetic success
/// (drives compat-renderer auto-enable in tests).
pub const FORCE_CAPS_ENV: &str = "OCS_GPU_PROBE_FORCE_CAPS";
/// Test hook: point the sentinel at a temp dir instead of the user config dir.
pub const SENTINEL_DIR_ENV: &str = "OCS_GPU_SENTINEL_DIR";

/// Wire shader path needs one storage buffer; batched hatch needs four (see
/// `DeviceCapabilities`). Below one storage buffer the packed compatibility
/// renderer is required, so the probe enables it automatically.
pub const WIRE_STORAGE_NEEDED: u32 = 1;

/// Candidate backends in preference order. Windows keeps DX12/Vulkan first so
/// the AMD OpenGL ICD is never touched unless both fail; Linux prefers Vulkan
/// because old Mesa GLES is a known crash source. macOS stays on its Metal
/// default (guard inactive there).
pub fn candidate_backends() -> Vec<String> {
    if cfg!(target_os = "windows") {
        vec!["dx12".to_string(), "vulkan".to_string(), "gl".to_string()]
    } else if cfg!(target_os = "linux") {
        vec!["vulkan".to_string(), "gl".to_string()]
    } else {
        Vec::new()
    }
}

/// Whether the resolver is active on this OS (Windows + Linux; macOS keeps
/// iced's Metal default, wasm has no native GPU choice to make).
pub fn gpu_guard_active() -> bool {
    !candidate_backends().is_empty()
}

/// Test hook: make the synthetic probe report a legacy (below-baseline) GPU.
pub const FORCE_LEGACY_ENV: &str = "OCS_GPU_PROBE_FORCE_LEGACY";

/// The backend the user pinned in Options > Graphics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendChoice {
    /// Probe and pick the best backend (the default).
    #[default]
    Auto,
    Dx12,
    Vulkan,
    Gl,
    /// Mesa on the CPU, for a GPU that is too old or draws wrongly.
    Software,
}

impl BackendChoice {
    /// Choices offered on this OS.
    pub fn available() -> Vec<BackendChoice> {
        let mut v = vec![BackendChoice::Auto];
        if cfg!(target_os = "windows") {
            v.push(BackendChoice::Dx12);
            v.push(BackendChoice::Vulkan);
            v.push(BackendChoice::Gl);
        } else if cfg!(any(target_os = "linux", target_os = "android")) {
            v.push(BackendChoice::Vulkan);
            v.push(BackendChoice::Gl);
        }
        if cfg!(target_os = "linux") {
            v.push(BackendChoice::Software);
        }
        v
    }

    /// The name in the settings file, or `None` for automatic. Also the
    /// `WGPU_BACKEND` value, but for `Software`, which is no backend.
    pub fn as_str(self) -> Option<&'static str> {
        match self {
            BackendChoice::Auto => None,
            BackendChoice::Dx12 => Some("dx12"),
            BackendChoice::Vulkan => Some("vulkan"),
            BackendChoice::Gl => Some("gl"),
            BackendChoice::Software => Some("software"),
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "dx12" => BackendChoice::Dx12,
            "vulkan" => BackendChoice::Vulkan,
            "gl" => BackendChoice::Gl,
            // Settings carried over from Linux: no such choice elsewhere.
            "software" if cfg!(target_os = "linux") => BackendChoice::Software,
            _ => BackendChoice::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BackendChoice::Auto => {
                if cfg!(target_os = "macos") {
                    "Automatic (Metal)"
                } else {
                    "Automatic (recommended)"
                }
            }
            BackendChoice::Dx12 => "DirectX 12",
            BackendChoice::Vulkan => "Vulkan",
            BackendChoice::Gl => "OpenGL",
            BackendChoice::Software => "Software (CPU)",
        }
    }
}

/// Graphics settings that apply at the next launch. They live in their own
/// file because the backend is chosen before the application (and its
/// settings) exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsPrefs {
    pub backend: BackendChoice,
    /// Force the packed renderer that avoids shader storage buffers.
    pub compat_renderer: bool,
    /// On Windows, prefer OpenGL when the GPU is below the WebGPU baseline.
    pub legacy_gl: bool,
}

impl Default for GraphicsPrefs {
    fn default() -> Self {
        Self {
            backend: BackendChoice::Auto,
            compat_renderer: false,
            legacy_gl: true,
        }
    }
}

fn prefs_path() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var(SENTINEL_DIR_ENV) {
        return Some(PathBuf::from(dir).join("graphics.json"));
    }
    crate::config::config_dir().map(|d| d.join("graphics.json"))
}

/// Saved graphics preferences; defaults when absent or unreadable.
pub fn load_prefs() -> GraphicsPrefs {
    let Some(text) = prefs_path().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return GraphicsPrefs::default();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return GraphicsPrefs::default();
    };
    let d = GraphicsPrefs::default();
    GraphicsPrefs {
        backend: v
            .get("backend")
            .and_then(|x| x.as_str())
            .map_or(d.backend, BackendChoice::parse),
        compat_renderer: v
            .get("compat_renderer")
            .and_then(|x| x.as_bool())
            .unwrap_or(d.compat_renderer),
        legacy_gl: v
            .get("legacy_gl")
            .and_then(|x| x.as_bool())
            .unwrap_or(d.legacy_gl),
    }
}

/// Persist graphics preferences (best effort).
pub fn save_prefs(prefs: GraphicsPrefs) {
    let Some(p) = prefs_path() else {
        return;
    };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::json!({
        "backend": prefs.backend.as_str().unwrap_or("auto"),
        "compat_renderer": prefs.compat_renderer,
        "legacy_gl": prefs.legacy_gl,
    });
    let _ = std::fs::write(p, serde_json::to_string_pretty(&json).unwrap_or_default());
}

/// What this run ended up using, and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveGpu {
    /// `WGPU_BACKEND` value in effect (`None` = left to iced's default).
    pub backend: Option<String>,
    /// Adapter name when a probe identified it.
    pub adapter: Option<String>,
    /// Driver name / version when a probe reported it.
    pub driver: String,
    /// How the backend was chosen (`automatic`, `--backend`, ...).
    pub origin: String,
    /// The adapter is below the WebGPU baseline.
    pub legacy: bool,
}

static ACTIVE: std::sync::OnceLock<ActiveGpu> = std::sync::OnceLock::new();

fn record_active(active: ActiveGpu) {
    let _ = ACTIVE.set(active);
}

/// Android runs no probe children: the backend pinned in Options › Graphics
/// is used as is, Vulkan when none is pinned. Returns the `WGPU_BACKEND` value.
// ponytail: no crash sentinel here; a pinned backend that cannot start needs
// the app's data cleared. Add the sentinel if that turns up in reports.
pub fn resolve_android() -> String {
    let backend = std::env::var("WGPU_BACKEND").ok().unwrap_or_else(|| {
        load_prefs().backend.as_str().unwrap_or("vulkan").to_string()
    });
    record_active(ActiveGpu {
        backend: Some(backend.clone()),
        origin: "Graphics options".to_string(),
        ..ActiveGpu::default()
    });
    backend
}

/// The backend decision for this run (default-empty before `resolve_gpu`).
pub fn active_gpu() -> ActiveGpu {
    let mut active = ACTIVE.get().cloned().unwrap_or_default();
    if active.adapter.is_none() {
        if let Some((name, driver)) = crate::scene::pipeline::gpu_device_text() {
            active.adapter = Some(name);
            if active.driver.is_empty() {
                active.driver = driver.trim().to_string();
            }
        }
    }
    active
}

/// Short `Adapter (backend), driver` text for the About dialog.
pub fn active_gpu_summary() -> String {
    let a = active_gpu();
    let backend = match a.backend.as_deref() {
        Some("dx12") => "DirectX 12",
        Some("vulkan") => "Vulkan",
        Some("gl") => "OpenGL",
        Some("metal") => "Metal",
        Some(other) => other,
        None => {
            if cfg!(target_os = "macos") {
                "Metal"
            } else {
                "default"
            }
        }
    };
    let gpu = match a.adapter {
        Some(name) => format!("{name} ({backend})"),
        None => backend.to_string(),
    };
    // The driver version (Mesa's, on Linux) says most about a slow GPU.
    if a.driver.is_empty() {
        gpu
    } else {
        format!("{gpu}, {}", a.driver)
    }
}

/// Capabilities reported by a passing probe child (one JSON line on stdout).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeCaps {
    /// Backend that passed (`dx12`, `vulkan` or `gl`).
    pub backend: String,
    /// Human-readable adapter name for logs and notices.
    pub adapter: String,
    /// `max_storage_buffers_per_shader_stage` of the adapter.
    pub max_storage: u32,
    /// True when this is a software rasterizer (WARP / llvmpipe / SwiftShader).
    pub software: bool,
    /// True when the adapter falls below the WebGPU baseline (missing
    /// downlevel flags or shader model < 5): an older GPU that DX12/Vulkan
    /// accept but run poorly or unreliably.
    pub legacy: bool,
    /// Driver name and version as the adapter reports them (may be empty).
    pub driver: String,
    /// True when the adapter is an integrated GPU. The probe ranks discrete
    /// GPUs first, so an integrated winner on a machine with two GPUs means
    /// the discrete one was passed over, and the window has to ask for the
    /// low-power adapter to get the same GPU (#5658).
    pub integrated: bool,
}

impl ProbeCaps {
    fn synthetic(backend: &str) -> Self {
        let max_storage = std::env::var(FORCE_CAPS_ENV)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8);
        Self {
            backend: backend.to_string(),
            adapter: "synthetic-test-adapter".to_string(),
            max_storage,
            software: false,
            legacy: std::env::var_os(FORCE_LEGACY_ENV).is_some_and(|_| backend != "gl"),
            driver: String::new(),
            integrated: false,
        }
    }

    /// Parse the JSON line a probe child prints on success.
    fn from_json_line(line: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        Some(Self {
            backend: v.get("backend")?.as_str()?.to_string(),
            adapter: v.get("adapter")?.as_str().unwrap_or("unknown").to_string(),
            max_storage: v.get("max_storage")?.as_u64()? as u32,
            software: v.get("software")?.as_bool()?,
            legacy: v.get("legacy").and_then(|x| x.as_bool()).unwrap_or(false),
            driver: v
                .get("driver")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            integrated: v
                .get("integrated")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
        })
    }

    fn to_json_line(&self) -> String {
        serde_json::json!({
            "backend": self.backend,
            "adapter": self.adapter,
            "max_storage": self.max_storage,
            "software": self.software,
            "legacy": self.legacy,
            "driver": self.driver,
            "integrated": self.integrated,
        })
        .to_string()
    }
}

/// Whether the packed compatibility renderer is needed for these caps.
/// Software rasterizers always take it: the packed path works everywhere and
/// these GPUs are slow enough already.
pub fn needs_compat_renderer(caps: &ProbeCaps) -> bool {
    caps.software || caps.max_storage < WIRE_STORAGE_NEEDED
}

/// What the resolver decided, and why (for the startup notice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendDecision {
    /// Value to set `WGPU_BACKEND` to, or `None` to leave the env alone.
    pub backend_value: Option<String>,
    /// Human-readable reason when this is not the silent fast path.
    pub reason: Option<String>,
    /// Probe says the packed compatibility renderer is needed.
    pub compat_renderer: bool,
    /// Adapter name of the winning probe, for logs.
    pub adapter_name: Option<String>,
}

/// Pure decision function — all IO (env reads, probes, sentinel) happens in
/// the caller so this is unit-testable.
/// * `candidates`: platform-ordered backends to consider.
/// * `excluded`: backends implicated in the previous run's crash.
/// * `results`: probe outcome per tried backend, in any order.
/// * `software`: software-adapter probe outcome.
#[allow(clippy::too_many_arguments)]
pub fn decide_backend(
    explicit_cli: Option<&str>,
    env_backend: Option<&str>,
    safe_mode: bool,
    candidates: &[String],
    excluded: &[String],
    results: &[(String, Option<ProbeCaps>)],
    software: Option<ProbeCaps>,
    guard_active: bool,
) -> BackendDecision {
    if let Some(b) = explicit_cli {
        return BackendDecision {
            backend_value: Some(b.to_string()),
            reason: None,
            compat_renderer: false,
            adapter_name: None,
        };
    }
    if let Some(b) = env_backend {
        return BackendDecision {
            backend_value: Some(b.to_string()),
            reason: None,
            compat_renderer: false,
            adapter_name: None,
        };
    }
    if safe_mode {
        return BackendDecision {
            backend_value: Some("gl".to_string()),
            reason: Some("safe mode requested (--safe-mode)".to_string()),
            compat_renderer: false,
            adapter_name: None,
        };
    }
    if !guard_active {
        return BackendDecision {
            backend_value: None,
            reason: None,
            compat_renderer: false,
            adapter_name: None,
        };
    }
    let failed: Vec<&String> = results
        .iter()
        .filter(|(_, r)| r.is_none())
        .map(|(b, _)| b)
        .collect();
    // First passing backend in preference order, skipping backends that died
    // with the previous run.
    for backend in candidates {
        if excluded.iter().any(|e| e == backend) {
            continue;
        }
        if let Some((_, Some(caps))) = results.iter().find(|(b, _)| b == backend) {
            let fell_back = backend != &candidates[0] || !excluded.is_empty();
            let reason = if fell_back {
                Some(failover_reason(&failed, excluded, backend))
            } else {
                None
            };
            return BackendDecision {
                backend_value: Some(backend.clone()),
                reason,
                compat_renderer: needs_compat_renderer(caps),
                adapter_name: Some(caps.adapter.clone()),
            };
        }
    }
    if let Some(caps) = software {
        return BackendDecision {
            backend_value: Some(caps.backend.clone()),
            reason: Some(
                "no hardware-accelerated backend survived probing, \
                 so this launch uses software rendering (slow, but stable)"
                    .to_string(),
            ),
            compat_renderer: true,
            adapter_name: Some(caps.adapter.clone()),
        };
    }
    // Best effort: GL is the most widely available backend on old hardware.
    BackendDecision {
        backend_value: Some("gl".to_string()),
        reason: Some(
            "every graphics probe failed, so this launch tries the GL \
             compatibility backend as a last resort"
                .to_string(),
        ),
        compat_renderer: true,
        adapter_name: None,
    }
}

fn failover_reason(failed: &[&String], excluded: &[String], chosen: &str) -> String {
    let list = |mut names: Vec<String>| {
        names.sort();
        names.dedup();
        names.join(", ")
    };
    let failed: Vec<String> = failed
        .iter()
        .map(|b| b.to_string())
        .filter(|b| !excluded.contains(b))
        .collect();
    // A backend skipped for the previous run's crash is not one that fails
    // here: say which of the two happened.
    let mut causes = Vec::new();
    if !failed.is_empty() {
        causes.push(format!("{} is not usable on this GPU", list(failed)));
    }
    if !excluded.is_empty() {
        causes.push(format!(
            "the previous session on {} ended unexpectedly",
            list(excluded.to_vec())
        ));
    }
    let what_failed = if causes.is_empty() {
        "the preferred backend was skipped".to_string()
    } else {
        causes.join(" and ")
    };
    let chosen_text = match chosen {
        "gl" => "the GL compatibility backend",
        "vulkan" => "Vulkan",
        "dx12" => "DirectX 12",
        other => other,
    };
    format!("{what_failed}, so this launch uses {chosen_text}")
}

/// Notice text shown in the command line when the backend was switched.
pub fn fallback_notice(reason: &str) -> String {
    format!(
        "Graphics compatibility mode: {reason}. \
         If drawings render slowly, update the GPU driver, \
         or choose another backend in Options > Graphics."
    )
}

/// Notice text when the packed compatibility renderer was auto-enabled.
pub fn compat_notice() -> String {
    "Older GPU detected: using the packed compatibility renderer \
     (no shader storage buffers). Change it in Options > Graphics."
        .to_string()
}

/// Sentinel file: armed before `app::run`, disarmed on clean exit. A stale
/// file at startup means the last run died while the GPU was active; its
/// content names the attempted backend(s) so they are skipped next launch.
pub fn sentinel_path() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var(SENTINEL_DIR_ENV) {
        return Some(PathBuf::from(dir).join("gpu_crash_sentinel"));
    }
    crate::config::config_dir().map(|d| d.join("gpu_crash_sentinel"))
}

pub fn previous_run_crashed() -> bool {
    sentinel_path().is_some_and(|p| p.exists())
}

/// How long a backend has to keep the app alive before it stops being a
/// suspect. The crashes this guard exists for kill the process at GPU init
/// or on the first drawing viewport, well inside this window; a process that
/// lived longer has already proved the backend works, so whatever ended it
/// later was something else.
pub const SENTINEL_PROOF_DELAY: Duration = Duration::from_secs(30);

/// Marker line added to the sentinel once the backend has proved itself.
const SURVIVED_MARKER: &str = "survived=1";

/// Backends implicated in the previous run's crash, from the stale sentinel.
///
/// A sentinel left behind by a run that had already been drawing for
/// [`SENTINEL_PROOF_DELAY`] names no suspect. Disarming only happens on a
/// clean return from the event loop, so without this every abnormal end —
/// the user killing the app from Task Manager, an OOM kill, a power cut, a
/// panic with nothing to do with the GPU — used to blacklist whichever
/// backend happened to be in use. Backends were then given up one by one
/// until the app was left on a software rasterizer, telling the user to
/// update a driver that was never at fault.
pub fn crashed_backends() -> Vec<String> {
    let Some(p) = sentinel_path() else {
        return Vec::new();
    };
    let text = std::fs::read_to_string(p).unwrap_or_default();
    let named = || -> Vec<String> {
        text.lines()
            .find_map(|l| l.strip_prefix("backend="))
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    if text.lines().any(|l| l.trim() == SURVIVED_MARKER) {
        // Surviving the proof delay is good evidence, not proof. A backend
        // can carry the interface for minutes and still be unable to hold a
        // large drawing: D3D12 on an integrated GPU runs out of room only
        // once the whole scene uploads, well past the mark, and a run killed
        // then used to be excused. The crash report says what actually
        // happened, so ask it before excusing anything.
        return match crash_report_blames_the_device(&text) {
            true => named(),
            false => Vec::new(),
        };
    }
    named()
}

/// Whether the run this sentinel belongs to died inside the graphics device.
///
/// The sentinel records the process id it armed for, and crash reports are
/// named for the process that wrote them, so the two join exactly: this asks
/// about that run and not whichever report happens to be newest.
fn crash_report_blames_the_device(sentinel: &str) -> bool {
    let Some(pid) = sentinel
        .lines()
        .find_map(|line| line.strip_prefix("pid="))
        .and_then(|value| value.trim().parse::<u32>().ok())
    else {
        return false;
    };
    let armed = sentinel
        .lines()
        .find_map(|line| line.strip_prefix("t="))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(0);
    crate::sys::crash_log::report_for_pid(pid, armed)
        .is_some_and(|report| crate::sys::crash_log::is_device_failure(&report))
}

/// Record that the armed backend has kept the app alive long enough to be
/// trusted. Appends to the sentinel rather than removing it, so a crash is
/// still visible to anyone reading the file.
pub fn mark_sentinel_survived() {
    let Some(p) = sentinel_path() else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&p) else {
        return;
    };
    if text.lines().any(|l| l.trim() == SURVIVED_MARKER) {
        return;
    }
    let _ = std::fs::write(&p, format!("{text}{SURVIVED_MARKER}\n"));
}

pub fn arm_sentinel(backend: &str) {
    if let Some(p) = sentinel_path() {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            &p,
            format!(
                "backend={backend}\npid={}\nt={}\n",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            ),
        );
    }
}

pub fn disarm_sentinel() {
    if let Some(p) = sentinel_path() {
        let _ = std::fs::remove_file(&p);
    }
}

/// Outcome of the whole resolution: what to set, what to tell the user, and
/// whether the packed renderer was auto-enabled.
pub struct GpuResolution {
    /// Value written to `WGPU_BACKEND` (`None` = env untouched).
    pub backend_value: Option<String>,
    /// Fallback reason for the startup notice, if any.
    pub reason: Option<String>,
    /// Probe says the packed compatibility renderer is needed.
    pub compat_renderer: bool,
}

/// Spawn one `--gpu-probe <arg>` child and return its reported capabilities
/// on success. `None` = crashed / failed / timed out.
fn run_probe_for(arg: &str) -> Option<ProbeCaps> {
    if std::env::var_os(FORCE_FAIL_ENV).is_some() {
        return None;
    }
    if std::env::var_os(FORCE_OK_ENV).is_some() {
        return Some(ProbeCaps::synthetic(arg));
    }
    let exe = std::env::current_exe().ok()?;
    let mut child = std::process::Command::new(exe)
        .arg(PROBE_ARG)
        .arg(arg)
        .env("RUST_LOG", "error")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let out = child.wait_with_output().ok()?;
                let line = String::from_utf8_lossy(&out.stdout);
                return line.lines().rev().find_map(ProbeCaps::from_json_line);
            }
            Ok(None) => {
                if start.elapsed() > PROBE_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    eprintln!("[gpu] {arg} probe timed out; trying the next backend");
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    }
}

/// Resolve and apply `WGPU_BACKEND` for this launch.
///
/// Precedence: `--backend` > existing `WGPU_BACKEND` > `--safe-mode` > saved
/// Graphics option (skipped when that backend died with the previous run) >
/// per-backend probes (minus crash-implicated backends) > software adapter >
/// last-resort `gl`. Inactive on macOS/wasm (env untouched).
pub fn resolve_gpu(cli_backend: Option<&str>, safe_mode: bool) -> GpuResolution {
    let prefs = load_prefs();
    let env_backend = std::env::var("WGPU_BACKEND").ok();
    let mut excluded = if previous_run_crashed() {
        crashed_backends()
    } else {
        Vec::new()
    };
    // A saved backend choice acts like `--backend`, except when it is the
    // backend that took down the previous run: the user must never be locked
    // into a setting that cannot start.
    // The software renderer runs on one of the backends, so any of them counts.
    let says_backend = cli_backend.is_some() || env_backend.is_some() || safe_mode;
    if prefs.backend == BackendChoice::Software && excluded.is_empty() && !says_backend {
        if let Some(caps) = probe_mesa_on_cpu() {
            return use_software(caps);
        }
    }
    let saved = prefs
        .backend
        .as_str()
        .filter(|b| prefs.backend != BackendChoice::Software && !excluded.iter().any(|e| e == b));
    let origin = if cli_backend.is_some() {
        "--backend"
    } else if env_backend.is_some() {
        "WGPU_BACKEND"
    } else if safe_mode {
        "safe mode"
    } else if saved.is_some() {
        "Graphics options"
    } else {
        "automatic"
    };
    let cli_backend = cli_backend.or(if env_backend.is_none() && !safe_mode {
        saved
    } else {
        None
    });
    if cli_backend.is_some() || env_backend.is_some() || safe_mode || !gpu_guard_active() {
        return resolve_unprobed(cli_backend, env_backend.as_deref(), safe_mode, origin);
    }
    let mut candidates = candidate_backends();
    let mut origin = origin.to_string();
    let mut results = probe_candidates(&candidates, &excluded);
    // Older GPUs that DX12/Vulkan accept but run poorly: when the winning
    // probe says the adapter is below the WebGPU baseline, try GL first. GL
    // only wins if its own probe passes, so this never trades a working
    // backend for a broken one.
    if cfg!(target_os = "windows")
        && prefs.legacy_gl
        && !excluded.iter().any(|e| e == "gl")
        && results
            .iter()
            .find_map(|(_, c)| c.as_ref())
            .is_some_and(|c| c.legacy && !c.software && c.backend != "gl")
    {
        let gl = run_probe_for("gl");
        eprintln!(
            "[gpu] older GPU detected; probe gl: {}",
            gl.as_ref().map(|c| c.adapter.as_str()).unwrap_or("FAILED")
        );
        if gl.is_some() {
            candidates = prefer_gl(&candidates);
            origin = "automatic (older GPU, OpenGL preferred)".to_string();
        }
        results.push(("gl".to_string(), gl));
    }
    let sw = if results.iter().all(|(_, c)| c.is_none()) {
        probe_software()
    } else {
        None
    };
    // A run killed before the proof delay leaves a sentinel naming a backend
    // that may never have failed. When nothing else can draw, the last resort
    // is a GL that has just failed its own probe, so probe the suspect too
    // (out of process, like every probe) unless the previous run's crash
    // report says the graphics device itself failed.
    if sw.is_none()
        && results.iter().all(|(_, c)| c.is_none())
        && !excluded.is_empty()
        && !sentinel_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|text| crash_report_blames_the_device(&text))
    {
        retry_suspects(std::mem::take(&mut excluded), &mut results);
    }
    let d = decide_backend(
        None,
        None,
        false,
        &candidates,
        &excluded,
        &results,
        sw,
        true,
    );
    let chosen = results
        .iter()
        .filter(|(b, _)| Some(b) == d.backend_value.as_ref())
        .find_map(|(_, c)| c.clone());
    if let Some(chosen) = &chosen {
        export_window_settings(chosen);
    }
    if let Some(v) = &d.backend_value {
        std::env::set_var("WGPU_BACKEND", v);
        if let Some(adapter) = &d.adapter_name {
            eprintln!("[gpu] backend: {v} ({adapter})");
        }
        if let Some(reason) = &d.reason {
            eprintln!("[gpu] {}", fallback_notice(reason));
        }
        if d.compat_renderer {
            eprintln!("[gpu] {}", compat_notice());
        }
    }
    record_active(ActiveGpu {
        backend: d.backend_value.clone(),
        adapter: d.adapter_name.clone(),
        driver: chosen
            .as_ref()
            .map(|c| c.driver.clone())
            .unwrap_or_default(),
        origin: if d.reason.is_some() && origin == "automatic" {
            "automatic (fallback)".to_string()
        } else {
            origin
        },
        legacy: chosen.is_some_and(|c| c.legacy),
    });
    GpuResolution {
        backend_value: d.backend_value,
        reason: d.reason,
        compat_renderer: d.compat_renderer,
    }
}

/// The software-adapter probe of the automatic choice.
fn probe_software() -> Option<ProbeCaps> {
    run_probe_for("sw").or_else(probe_mesa_on_cpu)
}

/// The probe of Mesa's llvmpipe on OpenGL. With a GPU there, EGL names only
/// that one, so Mesa is told to draw on the CPU, and glvnd to take Mesa and
/// not the library of the NVIDIA driver. When the probe passes, this process
/// keeps both settings, so that the window opens on the same adapter.
fn probe_mesa_on_cpu() -> Option<ProbeCaps> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    const MESA_EGL: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
    let mut settings = vec![("LIBGL_ALWAYS_SOFTWARE", "1")];
    if std::path::Path::new(MESA_EGL).exists() {
        settings.push(("__EGL_VENDOR_LIBRARY_FILENAMES", MESA_EGL));
    }
    // What the user set stays as it is.
    settings.retain(|(name, _)| std::env::var_os(name).is_none());
    for (name, value) in &settings {
        std::env::set_var(name, value);
    }
    let caps = run_probe_for("swgl");
    if caps.is_none() {
        for (name, _) in &settings {
            std::env::remove_var(name);
        }
    }
    caps
}

/// The resolution of a run with the software renderer chosen in the options.
fn use_software(caps: ProbeCaps) -> GpuResolution {
    std::env::set_var("WGPU_BACKEND", &caps.backend);
    eprintln!("[gpu] backend: {} ({}), chosen in the options", caps.backend, caps.adapter);
    record_active(ActiveGpu {
        backend: Some(caps.backend.clone()),
        adapter: Some(caps.adapter),
        driver: caps.driver,
        origin: "Graphics options".to_string(),
        legacy: caps.legacy,
    });
    GpuResolution {
        backend_value: Some(caps.backend),
        reason: None,
        compat_renderer: true,
    }
}

/// Puts a backend pinned in the options back to automatic when it found
/// nothing to draw with: the program runs on without a drawing area then, so
/// no crash tells the next launch to choose another one.
pub fn unpin_backend_without_renderer(prefs: &mut GraphicsPrefs) {
    if active_gpu().origin == "Graphics options" && prefs.backend != BackendChoice::Auto {
        eprintln!("[gpu] the backend pinned in the options cannot draw here; the next launch chooses by itself");
        prefs.backend = BackendChoice::Auto;
        save_prefs(*prefs);
    }
}

/// The resolution of a run that says its backend, or that has no probes: no
/// probe child is started.
fn resolve_unprobed(
    cli_backend: Option<&str>,
    env_backend: Option<&str>,
    safe_mode: bool,
    origin: &str,
) -> GpuResolution {
    let d = decide_backend(
        cli_backend,
        env_backend,
        safe_mode,
        &[],
        &[],
        &[],
        None,
        gpu_guard_active(),
    );
    if let Some(v) = &d.backend_value {
        std::env::set_var("WGPU_BACKEND", v);
    }
    record_active(ActiveGpu {
        backend: d.backend_value.clone(),
        adapter: None,
        driver: String::new(),
        origin: origin.to_string(),
        legacy: false,
    });
    GpuResolution {
        backend_value: d.backend_value,
        reason: d.reason,
        compat_renderer: false,
    }
}

/// Probe the candidates that are not excluded, in order, up to the first that
/// passes.
fn probe_candidates(candidates: &[String], excluded: &[String]) -> Vec<(String, Option<ProbeCaps>)> {
    let mut results: Vec<(String, Option<ProbeCaps>)> = Vec::new();
    for backend in candidates {
        if excluded.iter().any(|e| e == backend) {
            continue;
        }
        let caps = run_probe_for(backend);
        eprintln!(
            "[gpu] probe {backend}: {}",
            caps.as_ref()
                .map(|c| c.adapter.as_str())
                .unwrap_or("FAILED")
        );
        results.push((backend.clone(), caps));
        if results.iter().any(|(_, c)| c.is_some()) {
            break;
        }
    }
    results
}

/// Probe the backends the previous run's crash implicated, up to the first
/// that passes.
fn retry_suspects(suspects: Vec<String>, results: &mut Vec<(String, Option<ProbeCaps>)>) {
    for backend in suspects {
        let caps = run_probe_for(&backend);
        eprintln!(
            "[gpu] nothing else passed; retry {backend} from the previous run: {}",
            caps.as_ref()
                .map(|c| c.adapter.as_str())
                .unwrap_or("FAILED")
        );
        let passed = caps.is_some();
        results.push((backend, caps));
        if passed {
            break;
        }
    }
}

/// What the window reads from the environment when it opens on the adapter
/// that was `chosen`.
fn export_window_settings(chosen: &ProbeCaps) {
    // The window asks for the high-performance adapter; when the probe
    // settled on the integrated GPU, ask for that one instead, or the window
    // would open on the discrete GPU the probe passed over.
    if chosen.integrated && std::env::var_os("WGPU_POWER_PREF").is_none() {
        std::env::set_var("WGPU_POWER_PREF", "low");
    }
    // Read by iced when it sets up the window's surface; a value the user set wins.
    if std::env::var_os("ICED_PRESENT_MODE").is_none()
        && vsync_can_freeze(&chosen.backend, &chosen.driver, wayland_session())
    {
        std::env::set_var("ICED_PRESENT_MODE", "no_vsync");
        eprintln!("[gpu] NVIDIA on Wayland: presenting without vsync, so that the window cannot freeze");
    }
}

/// Whether a present that waits for vsync can leave the window frozen. NVIDIA's Vulkan
/// driver on Wayland can stamp a frame for minutes in the future after the display was off
/// or the window out of sight. Until then the compositor keeps the frame and its callback,
/// and winit asks for no redraw: the program runs on behind a still picture (#6185,
/// iced-rs/iced#3496).
fn vsync_can_freeze(backend: &str, driver: &str, wayland: bool) -> bool {
    wayland && backend == "vulkan" && driver.starts_with("NVIDIA")
}

/// Whether the window opens on Wayland, as winit decides it.
fn wayland_session() -> bool {
    cfg!(target_os = "linux")
        && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

/// `candidates` with `gl` moved to the front.
pub fn prefer_gl(candidates: &[String]) -> Vec<String> {
    let mut out = vec!["gl".to_string()];
    out.extend(candidates.iter().filter(|b| *b != "gl").cloned());
    out
}

/// Child-process entry point for `--gpu-probe <backend|sw|swgl>`: exercise one
/// backend the way the canvas does (device + staging-style mapped upload +
/// render pipeline creation + offscreen render + readback). Prints one JSON
/// line on success and exits 0; any failure (including a driver abort panics)
/// exits non-zero with no output.
pub fn run_probe_child(which: &str) -> ! {
    let code = match which {
        "dx12" | "vulkan" | "gl" => probe_single_backend(which).map_or(1, |caps| {
            println!("{}", caps.to_json_line());
            0
        }),
        "sw" | "swgl" => probe_software_adapters(which == "swgl").map_or(1, |caps| {
            println!("{}", caps.to_json_line());
            0
        }),
        _ => {
            eprintln!("[gpu-probe] unknown backend '{which}' (want dx12|vulkan|gl|sw|swgl)");
            2
        }
    };
    std::process::exit(code);
}

fn wgpu_backends_for(name: &str) -> iced::wgpu::Backends {
    use iced::wgpu::Backends;
    match name {
        "dx12" => Backends::DX12,
        "vulkan" => Backends::VULKAN,
        "gl" => Backends::GL,
        _ => Backends::empty(),
    }
}

fn backend_name(backend: iced::wgpu::Backend) -> &'static str {
    use iced::wgpu::Backend;
    match backend {
        Backend::Dx12 => "dx12",
        Backend::Vulkan => "vulkan",
        Backend::Gl => "gl",
        Backend::Metal => "metal",
        _ => "other",
    }
}

/// Adapter names that mean "no GPU" (same family as the app's software
/// detection): these never count as a passing *hardware* probe.
const SOFTWARE_RASTERIZER_NAMES: [&str; 6] = [
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swiftshader",
    "warp",
    "microsoft basic render",
];

fn is_software_adapter(info: &iced::wgpu::AdapterInfo) -> bool {
    if info.device_type == iced::wgpu::DeviceType::Cpu {
        return true;
    }
    let name = info.name.to_ascii_lowercase();
    SOFTWARE_RASTERIZER_NAMES
        .iter()
        .any(|marker| name.contains(marker))
}

/// Chips of Mesa's r600 GL driver (Radeon HD 2000 to 6000 and the APUs of
/// that time), as their GL renderer names them: on these the ribbon and the
/// panels fill with garbled pixels after a repaint while the drawing stays
/// right (#5231). Automatic selection passes them over, so the launch falls
/// back to software rendering, which draws them correctly; choosing GL in
/// Options still uses the chip.
const UNRELIABLE_GL_CHIPS: [&str; 26] = [
    "ARUBA", "BARTS", "CAICOS", "CAYMAN", "CEDAR", "CYPRESS", "HEMLOCK", "JUNIPER", "PALM",
    "REDWOOD", "SUMO", "SUMO2", "TURKS", "R600", "RV610", "RV620", "RV630", "RV635", "RV670",
    "RV710", "RV730", "RV740", "RV770", "RV790", "RS780", "RS880",
];

/// Whether `renderer` (a GL renderer string such as `AMD ARUBA (DRM 2.51.0 /
/// …)`) names one of [`UNRELIABLE_GL_CHIPS`].
fn is_unreliable_gl_renderer(renderer: &str) -> bool {
    let upper = renderer.to_ascii_uppercase();
    let words: Vec<&str> = upper.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    words.contains(&"AMD") && words.iter().any(|w| UNRELIABLE_GL_CHIPS.contains(w))
}

/// Whether `info` is Mesa's NVK (nouveau) Vulkan driver. On a laptop with a
/// second GPU the kernel suspends the NVIDIA card while the window sits in
/// the background, and on resume the glyph and icon textures come back
/// garbled (#5658), so automatic selection tries the integrated GPU first.
fn is_nvk(info: &iced::wgpu::AdapterInfo) -> bool {
    info.driver.to_ascii_uppercase().contains("NVK") || info.name.contains("(NVK")
}

/// Whether `info` is a Kepler card (GeForce 600 and 700, chips `GK…`) on NVK:
/// every letter of the interface is drawn there as a filled box from the first
/// frame on (#5946). Automatic selection passes it over, so the launch goes on
/// to GL; choosing Vulkan in Options still uses it.
fn is_unreliable_vulkan(info: &iced::wgpu::AdapterInfo) -> bool {
    info.backend == iced::wgpu::Backend::Vulkan && is_nvk(info) && names_kepler_chip(&info.name)
}

/// Whether an adapter name such as `NVK GK208B` or `GeForce GT 710 (NVK
/// GK208B)` has a Kepler chip in it.
fn names_kepler_chip(name: &str) -> bool {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word.strip_prefix("GK").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
}

fn probe_single_backend(name: &str) -> Option<ProbeCaps> {
    use iced::wgpu;
    let backends = wgpu_backends_for(name);
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    let instance = wgpu::Instance::new(desc);
    let adapters: Vec<wgpu::Adapter> = pollster::block_on(instance.enumerate_adapters(backends));
    // Hardware only: a software rasterizer proving "usable" would hide a
    // broken hardware path (software gets its own dedicated `sw` probe).
    let mut candidates: Vec<_> = adapters
        .into_iter()
        .filter(|a| !is_software_adapter(&a.get_info()))
        .filter(|a| {
            let info = a.get_info();
            let unreliable = is_unreliable_vulkan(&info)
                || info.backend == wgpu::Backend::Gl && is_unreliable_gl_renderer(&info.name);
            if unreliable {
                eprintln!("[gpu-probe] {name}: {} garbles the interface on this backend; skipped", info.name);
            }
            !unreliable
        })
        .collect();
    if candidates.is_empty() {
        eprintln!("[gpu-probe] {name}: no hardware adapters enumerated");
        return None;
    }
    candidates.sort_by_key(|a| {
        let info = a.get_info();
        match info.device_type {
            wgpu::DeviceType::DiscreteGpu if is_nvk(&info) => 2,
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::Other => 3,
            _ => 4,
        }
    });
    for adapter in &candidates {
        if let Some(caps) = exercise_adapter(adapter) {
            return Some(caps);
        }
    }
    eprintln!("[gpu-probe] {name}: no adapter survived the exercise");
    None
}

fn probe_software_adapters(only_gl: bool) -> Option<ProbeCaps> {
    use iced::wgpu;
    let backends = if only_gl {
        wgpu::Backends::GL
    } else {
        wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::GL
    };
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    let instance = wgpu::Instance::new(desc);
    let adapters: Vec<wgpu::Adapter> = pollster::block_on(instance.enumerate_adapters(backends));
    let mut software: Vec<_> = adapters
        .into_iter()
        .filter(|a| is_software_adapter(&a.get_info()))
        .collect();
    if software.is_empty() {
        // No software adapter enumerated: ask wgpu for its fallback adapter.
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            force_fallback_adapter: true,
            compatible_surface: None,
        }))
        .ok()?;
        software.push(adapter);
    }
    for adapter in &software {
        if let Some(caps) = exercise_adapter(adapter) {
            return Some(caps);
        }
    }
    eprintln!("[gpu-probe] sw: no software adapter survived the exercise");
    None
}

/// Full exercise for one adapter: device request (iced-style limits), staging
/// upload, render pipeline creation, offscreen render, readback. Any driver
/// abort or validation failure fails the probe.
fn exercise_adapter(adapter: &iced::wgpu::Adapter) -> Option<ProbeCaps> {
    use iced::wgpu;
    let info = adapter.get_info();
    eprintln!(
        "[gpu-probe] trying {} ({:?}, {:?})",
        info.name, info.backend, info.device_type
    );
    // Mirror iced's compositor: full limits first, then the downlevel set.
    let limits = [
        wgpu::Limits::default().using_resolution(adapter.limits()),
        wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
    ];
    for required_limits in limits {
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("ocs-gpu-probe"),
                required_features: wgpu::Features::empty(),
                required_limits: required_limits.clone(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            }))
        else {
            continue;
        };
        let errors = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = errors.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
            eprintln!("[gpu-probe] uncaptured error: {e}");
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }));
        if !staging_upload(&device)
            || !pipeline_render_readback(&device, &queue)
            || errors.load(std::sync::atomic::Ordering::SeqCst)
        {
            continue;
        }
        eprintln!("[gpu-probe] OK via {}", info.name);
        return Some(ProbeCaps {
            backend: backend_name(info.backend).to_string(),
            adapter: info.name.clone(),
            max_storage: adapter.limits().max_storage_buffers_per_shader_stage,
            software: is_software_adapter(&info),
            legacy: !adapter.get_downlevel_capabilities().is_webgpu_compliant(),
            driver: format!("{} {}", info.driver, info.driver_info)
                .trim()
                .to_string(),
            integrated: info.device_type == wgpu::DeviceType::IntegratedGpu,
        });
    }
    None
}

/// Mapped-memory upload through the queue (never `mapped_at_creation`): the
/// same host-mapping path `StagingBelt` and glyph uploads take.
fn staging_upload(device: &iced::wgpu::Device) -> bool {
    use iced::wgpu;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ocs-gpu-probe-staging"),
        size: 4096,
        usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let slice = staging.slice(..);
    let mapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = mapped.clone();
    slice.map_async(wgpu::MapMode::Write, move |r| {
        flag.store(r.is_ok(), std::sync::atomic::Ordering::SeqCst);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).ok();
    if !mapped.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    {
        let mut view = slice.get_mapped_range_mut();
        view.slice(0..1).copy_from_slice(&[0xABu8]);
    }
    staging.unmap();
    true
}

/// Render pipeline creation + offscreen render + readback.
///
/// The fragment shader deliberately reads a `private array<vec4<f32>, 8>`,
/// the same pattern iced's gradient pipeline compiles: old GLES drivers
/// (Mesa on legacy Intel iGPUs) reject naga's `vec4[8]` GLSL with `no
/// default precision`, so pipeline creation fails there — exactly what this
/// probe must catch before the editor boots.
fn pipeline_render_readback(device: &iced::wgpu::Device, queue: &iced::wgpu::Queue) -> bool {
    use iced::wgpu;
    const SHADER: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) colour: vec4<f32>,
};
var<private> palette: array<vec4<f32>, 8>;
@vertex
fn vs(@builtin(vertex_index) idx: u32) -> VsOut {
    var out: VsOut;
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    out.pos = vec4<f32>(corners[idx], 0.0, 1.0);
    out.colour = palette[idx % 8u];
    return out;
}
@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    return in.colour + palette[0];
}
"#;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ocs-gpu-probe-shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(SHADER)),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ocs-gpu-probe-pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Bgra8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
    // 64px offscreen render. 64*4 = 256 bytes per row satisfies
    // COPY_BYTES_PER_ROW_ALIGNMENT.
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ocs-gpu-probe-target"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("ocs-gpu-probe-encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ocs-gpu-probe-pass"),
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
        pass.set_pipeline(&pipeline);
        pass.draw(0..3, 0..1);
    }
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ocs-gpu-probe-readback"),
        size: 256 * 64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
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
                bytes_per_row: Some(64 * 4),
                rows_per_image: Some(64),
            },
        },
        wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let ok = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ok.clone();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        flag.store(r.is_ok(), std::sync::atomic::Ordering::SeqCst);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).ok();
    if !ok.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let _ = slice.get_mapped_range();
    true
}

#[cfg(test)]
mod tests {

    /// A frozen window with NVIDIA's own Vulkan driver on Wayland (#6185).
    #[test]
    fn vsync_is_dropped_only_for_nvidia_vulkan_on_wayland() {
        assert!(vsync_can_freeze("vulkan", "NVIDIA 620.73.04", true));
        assert!(!vsync_can_freeze("vulkan", "NVIDIA 620.73.04", false));
        assert!(!vsync_can_freeze("gl", "NVIDIA 620.73.04", true));
        assert!(!vsync_can_freeze("vulkan", "NVK Mesa 26.0.0", true));
        assert!(!vsync_can_freeze("vulkan", "Intel open-source Mesa driver", true));
        assert!(!vsync_can_freeze("vulkan", "", true));
    }

    /// Mesa's r600 chips are passed over on GL (#5231); other AMD and Intel
    /// renderers are not.
    #[test]
    fn r600_gl_renderers_are_passed_over() {
        assert!(is_unreliable_gl_renderer("AMD ARUBA (DRM 2.51.0 / 7.3.9-300.fc45.x86_64)"));
        assert!(is_unreliable_gl_renderer("Gallium 0.4 on AMD TURKS"));
        assert!(!is_unreliable_gl_renderer("AMD Radeon RX 580 Series (radeonsi, polaris10)"));
        assert!(!is_unreliable_gl_renderer("Mesa Intel(R) UHD Graphics 620 (KBL GT2)"));
    }
    use super::*;

    #[test]
    fn kepler_chips_are_told_from_later_ones() {
        for name in ["NVK GK208B", "NVIDIA GeForce GT 710 (NVK GK208B)", "NVK GK104"] {
            assert!(names_kepler_chip(name), "{name}");
        }
        for name in ["Quadro K2200M (NVK GM107)", "NVK GP104", "NVIDIA GeForce GTX 1060"] {
            assert!(!names_kepler_chip(name), "{name}");
        }
    }

    fn cands(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn ok_caps(backend: &str, storage: u32) -> ProbeCaps {
        ProbeCaps {
            backend: backend.to_string(),
            adapter: format!("test {backend}"),
            max_storage: storage,
            software: false,
            legacy: false,
            driver: String::new(),
            integrated: false,
        }
    }

    #[test]
    fn explicit_backend_and_env_beat_everything() {
        let d = decide_backend(
            Some("vulkan"),
            None,
            true,
            &cands(&["dx12", "vulkan", "gl"]),
            &cands(&["dx12"]),
            &[],
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("vulkan"));
        assert!(d.reason.is_none());
        let d = decide_backend(None, Some("gl"), true, &[], &[], &[], None, true);
        assert_eq!(d.backend_value.as_deref(), Some("gl"));
        assert!(d.reason.is_none());
    }

    #[test]
    fn safe_mode_forces_gl() {
        let d = decide_backend(
            None,
            None,
            true,
            &cands(&["vulkan", "gl"]),
            &[],
            &[],
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("gl"));
        assert!(d.reason.is_some());
    }

    #[test]
    fn first_passing_backend_wins_silently() {
        let results = vec![("vulkan".to_string(), Some(ok_caps("vulkan", 8)))];
        let d = decide_backend(
            None,
            None,
            false,
            &cands(&["vulkan", "gl"]),
            &[],
            &results,
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("vulkan"));
        assert!(d.reason.is_none());
        assert!(!d.compat_renderer);
        assert_eq!(d.adapter_name.as_deref(), Some("test vulkan"));
    }

    #[test]
    fn failover_picks_next_backend_with_reason() {
        let results = vec![
            ("dx12".to_string(), None),
            ("vulkan".to_string(), Some(ok_caps("vulkan", 8))),
        ];
        let d = decide_backend(
            None,
            None,
            false,
            &cands(&["dx12", "vulkan", "gl"]),
            &[],
            &results,
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("vulkan"));
        let reason = d.reason.unwrap();
        assert!(reason.contains("dx12"), "{reason}");
        let notice = fallback_notice(&reason);
        assert!(notice.contains("Options > Graphics"), "{notice}");
    }

    #[test]
    fn crash_implicated_backends_are_skipped() {
        // dx12 died last run: even a passing dx12 probe must not win.
        let results = vec![
            ("dx12".to_string(), Some(ok_caps("dx12", 8))),
            ("gl".to_string(), Some(ok_caps("gl", 0))),
        ];
        let d = decide_backend(
            None,
            None,
            false,
            &cands(&["dx12", "vulkan", "gl"]),
            &cands(&["dx12"]),
            &results,
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("gl"));
        assert!(d.reason.is_some());
        // No storage buffers on the GL probe: packed renderer auto-enabled.
        assert!(d.compat_renderer);
    }

    #[test]
    fn software_adapter_is_last_resort_before_gl() {
        let results = vec![("vulkan".to_string(), None), ("gl".to_string(), None)];
        let sw = ProbeCaps {
            backend: "vulkan".to_string(),
            adapter: "llvmpipe".to_string(),
            max_storage: 8,
            software: true,
            legacy: false,
            driver: String::new(),
            integrated: false,
        };
        let d = decide_backend(
            None,
            None,
            false,
            &cands(&["vulkan", "gl"]),
            &[],
            &results,
            Some(sw),
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("vulkan"));
        assert!(d.compat_renderer);
        assert!(d.reason.unwrap().contains("software"),);
    }

    #[test]
    fn total_failure_falls_back_to_gl_with_compat() {
        let d = decide_backend(
            None,
            None,
            false,
            &cands(&["vulkan", "gl"]),
            &[],
            &[("vulkan".to_string(), None), ("gl".to_string(), None)],
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("gl"));
        assert!(d.compat_renderer);
        assert!(d.reason.is_some());
    }

    #[test]
    fn inactive_guard_leaves_the_env_alone() {
        let results = vec![("vulkan".to_string(), None)];
        let d = decide_backend(None, None, false, &[], &[], &results, None, false);
        assert!(d.backend_value.is_none());
    }

    #[test]
    fn probe_caps_json_round_trip() {
        let caps = ProbeCaps {
            backend: "vulkan".to_string(),
            adapter: "Intel HD 405 (Braswell)".to_string(),
            max_storage: 8,
            software: false,
            legacy: false,
            driver: String::new(),
            integrated: false,
        };
        let line = caps.to_json_line();
        assert_eq!(ProbeCaps::from_json_line(&line), Some(caps));
        assert!(ProbeCaps::from_json_line("not json").is_none());
        assert!(ProbeCaps::from_json_line("{\"backend\":\"gl\"}").is_none());
    }

    /// `SENTINEL_DIR_ENV` is process-global, so the sentinel tests cannot
    /// run beside each other.
    static SENTINEL_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn sentinel_round_trip_records_backends() {
        let _guard = SENTINEL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("a temporary sentinel directory");
        // SAFETY: single-threaded test mutating a process-local test hook.
        unsafe { std::env::set_var(SENTINEL_DIR_ENV, dir.path()) };
        assert!(!previous_run_crashed());
        arm_sentinel("dx12");
        assert!(previous_run_crashed());
        assert_eq!(crashed_backends(), vec!["dx12".to_string()]);
        disarm_sentinel();
        assert!(!previous_run_crashed());
        assert!(crashed_backends().is_empty());
        // SAFETY: serialized by SENTINEL_TESTS; process-local test directory hook.
        unsafe { std::env::remove_var(SENTINEL_DIR_ENV) };
    }

    /// A run that drew long enough to prove the backend leaves a sentinel
    /// behind when it is killed, but that sentinel must accuse nobody —
    /// otherwise closing the app from Task Manager once costs the user a
    /// working backend for good.
    #[test]
    fn a_backend_that_survived_is_not_blamed_for_a_later_kill() {
        let _guard = SENTINEL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("a temporary sentinel directory");
        // SAFETY: single-threaded test mutating a process-local test hook.
        unsafe { std::env::set_var(SENTINEL_DIR_ENV, dir.path()) };

        arm_sentinel("dx12");
        assert_eq!(
            crashed_backends(),
            vec!["dx12".to_string()],
            "a young run blames its backend"
        );

        mark_sentinel_survived();
        assert!(
            previous_run_crashed(),
            "the sentinel still records that the run ended badly"
        );
        assert!(
            crashed_backends().is_empty(),
            "a backend that kept the app alive must not be skipped at the next launch"
        );

        // Marking twice must not corrupt the file or resurrect the accusation.
        mark_sentinel_survived();
        assert!(crashed_backends().is_empty());

        disarm_sentinel();
        // SAFETY: serialized by SENTINEL_TESTS; process-local test directory hook.
        unsafe { std::env::remove_var(SENTINEL_DIR_ENV) };
    }

    /// Surviving the proof delay excuses a kill, but not a crash the
    /// graphics device itself caused. D3D12 on an integrated GPU carries the
    /// interface for minutes and only fails once a large drawing uploads, so
    /// a run that died then has to keep costing the backend.
    #[test]
    fn a_device_crash_still_blames_the_backend_however_late_it_came() {
        let _guard = SENTINEL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("a temporary sentinel directory");
        // SAFETY: single-threaded test mutating a process-local test hook.
        unsafe { std::env::set_var(SENTINEL_DIR_ENV, dir.path()) };

        let reports = crate::sys::crash_log::directory().expect("a config directory");
        let _ = std::fs::create_dir_all(&reports);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // A report older than the run, left by another process that once
        // had this id, blames nobody.
        let stale = reports.join(format!("crash-1-{}.log", std::process::id()));
        let report = reports.join(format!("crash-{}-{}.log", now + 1, std::process::id()));

        arm_sentinel("dx12");
        mark_sentinel_survived();
        let _ = std::fs::remove_file(&report);
        assert!(
            crashed_backends().is_empty(),
            "with no crash report, a survived run blames nobody"
        );
        std::fs::write(
            &stale,
            crate::sys::crash_log::report_from("Out of Memory", "wgpu-29.0.4/src/lib.rs:1:1", 1),
        )
        .unwrap();
        assert!(
            crashed_backends().is_empty(),
            "a report from before the run belongs to another process"
        );
        let _ = std::fs::remove_file(&stale);

        // The run left a report, and it is the device's own failure.
        std::fs::write(
            &report,
            crate::sys::crash_log::report_from(
                "Error in Buffer::get_mapped_range: Validation Error",
                "wgpu-29.0.4/src/backend/wgpu_core.rs:2253:18",
                1,
            ),
        )
        .unwrap();
        assert_eq!(
            crashed_backends(),
            vec!["dx12".to_string()],
            "a device failure must cost the backend even past the proof delay"
        );

        // A crash that has nothing to do with graphics still costs nothing.
        std::fs::write(
            &report,
            crate::sys::crash_log::report_from(
                "index out of bounds: the len is 3 but the index is 7",
                "src/app/commands/draw.rs:120:5",
                1,
            ),
        )
        .unwrap();
        assert!(
            crashed_backends().is_empty(),
            "an unrelated panic must not cost the user a working backend"
        );

        let _ = std::fs::remove_file(&report);
        disarm_sentinel();
        // SAFETY: serialized by SENTINEL_TESTS; process-local test directory hook.
        unsafe { std::env::remove_var(SENTINEL_DIR_ENV) };
    }

    #[test]
    fn force_hooks_drive_probes_without_spawning() {
        struct ClearForceHooks;
        impl Drop for ClearForceHooks {
            fn drop(&mut self) {
                // SAFETY: serialized by SENTINEL_TESTS; process-local test hook cleanup.
                unsafe {
                    std::env::remove_var(FORCE_FAIL_ENV);
                    std::env::remove_var(FORCE_OK_ENV);
                    std::env::remove_var(FORCE_CAPS_ENV);
                }
            }
        }
        let _guard = SENTINEL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let _cleanup = ClearForceHooks;
        // SAFETY: serialized by SENTINEL_TESTS; process-local test hooks.
        unsafe { std::env::set_var(FORCE_FAIL_ENV, "1") };
        assert!(run_probe_for("vulkan").is_none());
        // SAFETY: serialized by SENTINEL_TESTS.
        unsafe { std::env::remove_var(FORCE_FAIL_ENV) };
        // SAFETY: serialized by SENTINEL_TESTS.
        unsafe { std::env::set_var(FORCE_OK_ENV, "1") };
        let caps = run_probe_for("vulkan").expect("forced success");
        assert_eq!(caps.backend, "vulkan");
        assert!(!needs_compat_renderer(&caps));
        // SAFETY: serialized by SENTINEL_TESTS.
        unsafe { std::env::set_var(FORCE_CAPS_ENV, "0") };
        let bare = run_probe_for("gl").expect("forced success");
        assert!(needs_compat_renderer(&bare));
    }

    #[test]
    fn legacy_gpu_routes_to_gl_first_but_gl_must_still_pass() {
        let order = prefer_gl(&cands(&["dx12", "vulkan", "gl"]));
        assert_eq!(order, cands(&["gl", "dx12", "vulkan"]));
        // GL probe passed: it wins silently.
        let results = vec![
            (
                "dx12".to_string(),
                Some(ProbeCaps {
                    legacy: true,
                    ..ok_caps("dx12", 8)
                }),
            ),
            ("gl".to_string(), Some(ok_caps("gl", 8))),
        ];
        let d = decide_backend(None, None, false, &order, &[], &results, None, true);
        assert_eq!(d.backend_value.as_deref(), Some("gl"));
        assert!(d.reason.is_none());
        // GL probe failed: the working DX12 stays.
        let results = vec![
            (
                "dx12".to_string(),
                Some(ProbeCaps {
                    legacy: true,
                    ..ok_caps("dx12", 8)
                }),
            ),
            ("gl".to_string(), None),
        ];
        let d = decide_backend(
            None,
            None,
            false,
            &cands(&["dx12", "vulkan", "gl"]),
            &[],
            &results,
            None,
            true,
        );
        assert_eq!(d.backend_value.as_deref(), Some("dx12"));
    }

    #[test]
    fn probe_json_without_new_fields_still_parses() {
        let line = r#"{"backend":"dx12","adapter":"x","max_storage":8,"software":false}"#;
        let caps = ProbeCaps::from_json_line(line).expect("old probe output parses");
        assert!(!caps.legacy);
        assert!(caps.driver.is_empty());
    }

    #[test]
    fn every_offered_backend_is_read_back_from_its_name() {
        for choice in BackendChoice::available() {
            assert_eq!(BackendChoice::parse(choice.as_str().unwrap_or("auto")), choice);
        }
    }

    #[test]
    fn graphics_prefs_persist_and_default_when_missing() {
        let _guard = SENTINEL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("a temporary sentinel directory");
        // SAFETY: serialized by SENTINEL_TESTS; process-local test hook.
        unsafe { std::env::set_var(SENTINEL_DIR_ENV, dir.path()) };
        assert_eq!(load_prefs(), GraphicsPrefs::default());
        let p = GraphicsPrefs {
            backend: BackendChoice::Vulkan,
            compat_renderer: true,
            legacy_gl: false,
        };
        save_prefs(p);
        assert_eq!(load_prefs(), p);
        // SAFETY: serialized by SENTINEL_TESTS; process-local test directory hook.
        unsafe { std::env::remove_var(SENTINEL_DIR_ENV) };
    }
}
