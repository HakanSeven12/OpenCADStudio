#![allow(non_snake_case)]
// On Windows release builds, hide the console window the OS would
// otherwise spawn alongside the GUI. Debug builds keep stdout/stderr
// attached so eprintln! / panics stay visible while developing.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// The system heap is slow for the millions of small allocations a large
// drawing makes (wire models, index entries), above all when freeing.
#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use OpenCADStudio::app;
#[cfg(target_arch = "wasm32")]
use OpenCADStudio::sys;
#[cfg(not(target_arch = "wasm32"))]
use OpenCADStudio::{cli, io, mcp, mcp_http};

fn main() -> iced::Result {
    #[cfg(not(target_arch = "wasm32"))]
    tune_allocator();
    // Idle rayon workers keep what they freed in their own heaps; after a
    // drawing is read or a sheet built, each gives it back once.
    #[cfg(not(target_arch = "wasm32"))]
    ocs_base::memory_trim::set_collector(collect_thread_heap);
    #[cfg(windows)]
    OpenCADStudio::ifc_plan::worker::init_desktop();
    #[cfg(not(target_arch = "wasm32"))]
    OpenCADStudio::sys::startup_times::mark("main entry");
    // Before any picker, drop or drawing load asks `image` about a .jp2.
    OpenCADStudio::media::image_source::register_jpeg2000();
    // Gradings of the Create Gradings pallet the drawing's own grading
    // records can hold are written as such, and made gradings of the tools
    // again when the drawing is read.
    #[cfg(not(target_arch = "wasm32"))]
    OpenCADStudio::io::set_record_hooks(OpenCADStudio::scene::grading::adopt_real_gradings, OpenCADStudio::scene::grading::write_real_gradings);
    // Web (wasm) uses the single-window entry; native uses the multi-window
    // daemon. Trunk calls `main` from its generated JS bootstrap. The web build
    // takes no CLI args, so it skips parsing entirely.
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        // After the console hook so the chained panic mirror keeps it; also
        // installs the log-facade listener that surfaces wgpu/naga errors as
        // a copyable on-page banner (#414 — an empty canvas otherwise gives
        // reporters nothing to paste).
        sys::web_diag::init();
        return app::run_web();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use clap::Parser;
        // `/b script.scr`, the startup switch shortcuts carry, is `--script`.
        let args = cli::Cli::parse_from(std::env::args_os().map(|arg| {
            if arg == "/b" || arg == "/B" {
                "--script".into()
            } else {
                arg
            }
        }));

        if run_child_mode(&args) {
            return Ok(());
        }

        // Crash log. A release build hides the console, so before this a
        // panic ended the process with nothing on screen and nothing on disk
        // (#635, #845). Installed after the child-process handoffs above: a
        // GPU probe aborting is how an unusable backend is detected, not a
        // crash worth filing.
        OpenCADStudio::sys::crash_log::install();

        // Opt-in logging. `--log LEVEL` seeds RUST_LOG; the subscriber then
        // surfaces wgpu / iced / winit diagnostics that are otherwise silent.
        if let Some(level) = &args.log {
            std::env::set_var("RUST_LOG", level);
        }
        let shown = std::env::var_os("RUST_LOG").map(|_| {
            let log = env_logger::Builder::from_default_env().build();
            let level = log.filter();
            (Box::new(log) as Box<dyn log::Log>, level)
        });
        OpenCADStudio::sys::dialog_watch::install(shown);

        // A headless control bridge for `--mcp --headless`: no window, no GPU.
        if args.headless_session {
            app::serve_headless_session(args.read_only);
            return Ok(());
        }

        // Unattended script runs need no window, so no GPU either.
        if let Some(script) = args.batch.as_ref().or(args.each.as_ref()) {
            let files = if args.each.is_some() {
                &args.files[..]
            } else {
                &[]
            };
            std::process::exit(app::run_batch(script, files, args.read_only));
        }

        // GPU backend selection. Explicit `--backend` wins; `--safe-mode`
        // forces GL for flaky drivers. On Windows the preference order starts
        // with DX12/Vulkan so the AMD OpenGL ICD (atio6axx.dll) is never
        // touched at startup — it access-violates on some hybrid-GPU laptops
        // before any window appears (#55). An already-set WGPU_BACKEND always
        // wins.
        //
        // Older GPUs without usable DirectX 12 Feature Level 12_0 or working
        // Vulkan (e.g. legacy Intel iGPUs), and old GLES drivers whose shader
        // compiler rejects iced's own shaders, crash at startup or on the
        // first drawing viewport instead. `resolve_gpu` probes each candidate
        // backend in an isolated child process and selects the first one that
        // survives a real offscreen render; a crash sentinel skips backends
        // that died with the previous run.
        let gpu = OpenCADStudio::gpu_backend::resolve_gpu(args.backend.as_deref(), args.safe_mode);
        #[cfg(not(target_arch = "wasm32"))]
        OpenCADStudio::sys::startup_times::mark("gpu resolved");

        if run_service_mode(&args) {
            return Ok(());
        }

        if handed_to_open_editor(&args) {
            return Ok(());
        }

        run_window(args, gpu)
    }
}

/// The hidden modes this binary is started in by itself, a file manager or an
/// MCP client. True when one ran and the process is done.
#[cfg(not(target_arch = "wasm32"))]
fn run_child_mode(args: &cli::Cli) -> bool {
    // GPU probe child: exercise one backend offscreen, print one JSON
    // line on success and exit 0/1. This must run before any logging/GUI
    // setup; the parent interprets any non-zero exit (including a driver
    // abort) as "this backend is unusable".
    #[cfg(not(target_arch = "wasm32"))]
    OpenCADStudio::sys::startup_times::mark("cli parsed");
    if let Some(which) = &args.gpu_probe {
        OpenCADStudio::gpu_backend::run_probe_child(which);
    }

    // Plugin runner mode: the host spawns itself with this hidden flag to
    // load a plugin cdylib in an isolated process. Hand off immediately so
    // the child never touches GUI state.
    if let Some(runner_args) = &args.ocs_plugin_runner {
        if runner_args.len() != 2 {
            eprintln!("--ocs-plugin-runner expects <socket> <cdylib>");
            std::process::exit(1);
        }
        let socket = &runner_args[0];
        let cdylib = std::path::Path::new(&runner_args[1]);
        if let Err(e) = ocs_plugin_api::runner::run(socket, cdylib) {
            eprintln!("[runner] fatal: {e}");
            std::process::exit(1);
        }
        return true;
    }

    // Thumbnail mode: the OS file-manager thumbnailer invokes us as
    // `--dwg-thumbnail <in> <out> <size>`. Extract the DWG's embedded
    // preview to a PNG and exit — never touch the GUI.
    if let Some(a) = &args.dwg_thumbnail {
        if a.len() < 2 {
            eprintln!("--dwg-thumbnail expects <in> <out> [size]");
            std::process::exit(1);
        }
        let size = a
            .get(2)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(256)
            .clamp(1, dwg_thumbnailer::MAX_THUMBNAIL_DIM);
        let ok = io::thumbnail::extract_to_png(
            std::path::Path::new(&a[0]),
            std::path::Path::new(&a[1]),
            size,
        );
        std::process::exit(if ok { 0 } else { 1 });
    }

    if args.sync_mcp_schemas {
        let synced = mcp::sync_agent_tool_schemas();
        if synced {
            println!("Successfully synchronized OpenCADStudio MCP schemas to ~/.gemini/antigravity/mcp/opencadstudio/");
        } else {
            eprintln!(
                "Antigravity MCP directory ~/.gemini/antigravity/mcp/ not found; skipped sync."
            );
        }
        return true;
    }

    // MCP is a client-neutral local entry point. It uses only stdin,
    // stdout and the authenticated GUI bridge, so it must run before any
    // logging or graphics setup can write to the protocol stream.
    if args.mcp {
        if args.headless {
            mcp::set_headless();
        }
        if args.read_only {
            mcp::set_headless_read_only();
        }
        match &args.http {
            Some(addr) => std::process::exit(mcp_http::run(addr.host.as_deref(), addr.port)),
            None => mcp::run(),
        }
        return true;
    }
    false
}

/// `--http`, `--serve` and `--export`. True when one ran without a window and
/// the process is done.
#[cfg(not(target_arch = "wasm32"))]
fn run_service_mode(args: &cli::Cli) -> bool {
    // Headless modes exit without ever creating a window.
    if let Some(addr) = &args.http {
        if addr.host.is_some() {
            eprintln!(
                "--http HOST:PORT is for --mcp; the REST API listens on 127.0.0.1, so give only the port"
            );
            std::process::exit(2);
        }
        let port = addr.port;
        if args.files.is_empty() {
            app::rest_host::serve_rest(port, args.read_only);
            return true;
        }
        // Files + --http: boot the GUI and host the loopback REST channel
        // on this very process, so a client can open a drawing, let the
        // person pick sample entities, and read them back with
        // get_selection (see app::control::http_bridge).
        app::rest_host::set_gui_http_port(port);
    }
    if args.serve {
        // `app::serve` reads --port itself from the raw args.
        app::serve(args.read_only);
        return true;
    }
    if let Some(io) = &args.export {
        // clap enforces exactly two values for --export.
        let code = app::export_headless(
            &io[0],
            &io[1],
            args.target_version.as_deref(),
            args.allow_lossy,
        );
        std::process::exit(code);
    }
    false
}

/// True when an editor that is already open took the drawings over.
#[cfg(not(target_arch = "wasm32"))]
fn handed_to_open_editor(args: &cli::Cli) -> bool {
    // Single instance: a double-clicked drawing belongs as a tab in the
    // editor that is already open, not in a second copy of the app.
    //
    // The gate is POSITIONAL, and that is the point: every headless mode
    // has already returned above — the plugin runner, which is this same
    // binary re-spawning itself, most of all. A flag list here would rot
    // the first time a mode is added; a position cannot.
    if !args.new_instance {
        if let io::single_instance::Claim::Existing(stream) = io::single_instance::claim() {
            // Only bare files forward. `--read-only` / `--script` / `--new`
            // configure the whole editor rather than a tab, so they always
            // get a process of their own.
            let plain_open = !args.read_only
                && args.script.is_none()
                && !args.new
                && !args.files.is_empty()
                // --http hosts its REST channel in this very process, so
                // the drawing must open here too, never in the existing
                // editor.
                && args.http.is_none();
            if plain_open && io::single_instance::handoff(stream, &args.files) {
                return true;
            }
            // Nothing to forward, or the far end never acknowledged: fall
            // through and boot our own window. We hold no listener, so the
            // editor that owns the port keeps serving.
        }
    }
    false
}

/// Open the editor window on the chosen GPU backend.
#[cfg(not(target_arch = "wasm32"))]
fn run_window(args: cli::Cli, gpu: OpenCADStudio::gpu_backend::GpuResolution) -> iced::Result {
    // GUI: stash the startup config for `app::boot` to pick up.
    let script_lines = args
        .script
        .as_ref()
        .map(|p| match std::fs::read_to_string(p) {
            Ok(text) => text
                .lines()
                .map(str::trim)
                // Blank script rows are significant: they submit Enter to
                // the active command (for example, accepting a preview).
                .filter(|l| !l.starts_with('#') && !l.starts_with(';'))
                .map(str::to_string)
                .collect(),
            Err(e) => {
                eprintln!("--script: cannot read {}: {e}", p.display());
                Vec::new()
            }
        })
        .unwrap_or_default();
    let gpu_fallback_notice = gpu
        .reason
        .map(|reason| OpenCADStudio::gpu_backend::fallback_notice(&reason));
    // The probe enables the packed renderer automatically on GPUs without
    // shader storage buffers; an explicit `--compat-renderer` does the
    // same without the notice.
    let saved_compat = OpenCADStudio::gpu_backend::load_prefs().compat_renderer;
    let compat_renderer = args.compat_renderer || saved_compat || gpu.compat_renderer;
    let gpu_compat_auto = !args.compat_renderer && !saved_compat && gpu.compat_renderer;
    let _ = cli::GUI_CONFIG.set(cli::GuiConfig {
        files: if args.new { Vec::new() } else { args.files },
        new: args.new,
        read_only: args.read_only,
        low_memory: args.low_memory,
        compat_renderer,
        script_lines,
        gpu_fallback_notice,
        gpu_compat_auto,
    });

    // Register (or refresh) the freedesktop DWG thumbnailer so file managers
    // show OCS-embedded previews. Idempotent, best-effort, no consent step —
    // it only points a `.thumbnailer` at this same binary's `--dwg-thumbnail`
    // mode. Silently ignored on failure or non-Linux.
    io::file_association::install_thumbnailer();

    // Crash sentinel: armed while the GPU is live, naming the attempted
    // backend. A stale file at the next launch means this run aborted, so
    // the resolver skips those backends instead of crashing again.
    // Inactive on macOS/wasm, where the resolver leaves the env alone.
    #[cfg(not(target_arch = "wasm32"))]
    OpenCADStudio::sys::startup_times::mark("entering app::run");
    if OpenCADStudio::gpu_backend::gpu_guard_active() {
        OpenCADStudio::gpu_backend::arm_sentinel(
            gpu.backend_value.as_deref().unwrap_or("auto"),
        );
        // The backend is only a suspect while it is young: a run that
        // keeps drawing past this mark has proved it works, so a later
        // end — Task Manager, an OOM kill, a power cut — must not cost
        // the user that backend at the next launch.
        std::thread::spawn(|| {
            std::thread::sleep(OpenCADStudio::gpu_backend::SENTINEL_PROOF_DELAY);
            OpenCADStudio::gpu_backend::mark_sentinel_survived();
        });
        let result = app::run();
        OpenCADStudio::gpu_backend::disarm_sentinel();
        result
    } else {
        app::run()
    }
}

/// mimalloc hands the calling thread's freed memory back to the system.
#[cfg(not(target_arch = "wasm32"))]
fn collect_thread_heap() {
    // The `mimalloc` crate links the C library but wraps no collect.
    unsafe extern "C" {
        fn mi_collect(force: bool);
    }
    // SAFETY: mimalloc's thread-safe collection entry point; it only touches
    // the calling thread's heap and the shared arenas.
    unsafe { mi_collect(true) };
}

/// mimalloc 3 commits the whole of a page, up to several MiB for the larger
/// size classes, when it hands the page to a thread. A drawing is built by
/// every worker thread at once, each with partly used pages of its own, so
/// a sheet's commit ran ~0.5 GiB above what it used while it was built.
/// Pages are committed as they fill instead, and memory freed back to them
/// is decommitted after 0.1 s rather than 1 s, which keeps a sheet's peak
/// close to what it holds without costing time.
#[cfg(not(target_arch = "wasm32"))]
fn tune_allocator() {
    use std::ffi::{c_int, c_long};
    unsafe extern "C" {
        fn mi_version() -> c_int;
        fn mi_option_set(option: c_int, value: c_long);
    }
    // `mi_option_e` in mimalloc 3's mimalloc.h: `mi_option_purge_delay` and
    // `mi_option_page_commit_on_demand`. Other major versions number them
    // differently, so they are left alone.
    const PURGE_DELAY: c_int = 15;
    const PAGE_COMMIT_ON_DEMAND: c_int = 40;
    // SAFETY: mimalloc's own option setters, called before any other thread
    // starts (they are not thread safe).
    unsafe {
        if (30_000..40_000).contains(&mi_version()) {
            mi_option_set(PAGE_COMMIT_ON_DEMAND, 1);
            mi_option_set(PURGE_DELAY, 100);
        }
    }
}
