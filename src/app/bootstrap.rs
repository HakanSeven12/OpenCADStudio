use super::*;


#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> iced::Result {
    // UI text follows the desktop's interface font: generic sans-serif, iced's
    // default font, is remapped to it before the first window opens.
    crate::sys::startup_times::mark("run: entry");
    crate::sys::ui_font::apply(crate::sys::ui_font::detect().as_ref());
    crate::sys::startup_times::mark("run: ui_font applied");
    #[cfg(not(target_os = "android"))]
    let view = OpenCADStudio::view;
    #[cfg(target_os = "android")]
    let view = view_below_status_bar;
    let daemon = iced::daemon(OpenCADStudio::boot, OpenCADStudio::update_root, view);
    let daemon = daemon.executor::<GuiExecutor>();
    daemon.settings(iced::Settings {
        power_preference: iced::backend::PowerPreference::HighPerformance,
        ..iced::Settings::default()
    })
    .subscription(OpenCADStudio::subscription)
    .scale_factor(|state: &OpenCADStudio, _| {
        let scale = f32::from(state.prefs.ui_scale_percent) / 100.0;
        // Icons fit their art to the physical pixels iced draws at: the
        // window's scale times this one. Noted where iced reads it, so the
        // two never disagree.
        crate::ui::icons::set_ui_scale(scale);
        #[cfg(target_os = "windows")]
        crate::ui::title_bar::windows::set_ui_scale(scale);
        scale
    })
    .title(|state: &OpenCADStudio, window_id: window::Id| {
        // A tool dialog or pallet in a window of its own carries its name.
        if let Some(title) = state.os_window_title(window_id) {
            return title;
        }
        if let Some(tab) = state.tabs.get(state.active_tab) {
            let dot = if tab.dirty { "● " } else { "" };
            let name = tab.tab_display_name();
            format!(
                "{}Open CAD Studio {} - {}",
                dot,
                env!("OCS_APP_VERSION"),
                name
            )
        } else {
            concat!("Open CAD Studio ", env!("OCS_APP_VERSION")).to_string()
        }
    })
    .theme(|state: &OpenCADStudio, _| {
        crate::ui::style::readable::set_exact_icon_accents(state.theme.ui_theme.exact_icon_colors);
        crate::ui::style::panel_look::follow_theme(&state.theme.active_theme);
        state.theme.active_theme.clone()
    })
    .font(iced_aw::ICED_AW_FONT_BYTES)
    .run()
    .inspect(|()| {
        // Started once this process has let go of its window and its
        // single-instance port, so the new one boots as the only editor.
        if RESTART_AFTER_EXIT.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
    })
}

/// The 2 MB default stack of a smol worker can overflow while polling nested
/// iced action streams during a file open: seen on Windows, and on Linux in
/// an unoptimized build, which needs between 2 and 3 MB. Give only the GUI
/// executor a larger stack, without changing the environment or the
/// parser/geometry pools.
#[cfg(not(target_arch = "wasm32"))]
struct GuiExecutor {
    executor: std::sync::Arc<smol::Executor<'static>>,
    _shutdown: smol::channel::Sender<()>,
}

#[cfg(not(target_arch = "wasm32"))]
impl iced::Executor for GuiExecutor {
    fn new() -> std::io::Result<Self> {
        let executor = std::sync::Arc::new(smol::Executor::new());
        let (shutdown, shutdown_signal) = smol::channel::bounded(1);
        let workers = std::env::var("SMOL_THREADS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(1);
        for index in 0..workers {
            let executor = executor.clone();
            let shutdown_signal = shutdown_signal.clone();
            std::thread::Builder::new()
                .name(format!("ocs-ui-executor-{}", index + 1))
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    while std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        smol::block_on(executor.run(shutdown_signal.recv()))
                    }))
                    .is_err()
                    {}
                })?;
        }
        executor.spawn(smol::process::driver()).detach();
        Ok(Self {
            executor,
            _shutdown: shutdown,
        })
    }

    fn spawn(&self, future: impl std::future::Future<Output = ()> + Send + 'static) {
        self.executor.spawn(future).detach();
    }

    fn block_on<T>(&self, future: impl std::future::Future<Output = T>) -> T {
        smol::block_on(future)
    }
}

/// The window spans the status bar; the view starts below it.
#[cfg(target_os = "android")]
fn view_below_status_bar(state: &OpenCADStudio, window: window::Id) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::Space::new().height(iced::android::top_inset()),
        state.view(window),
    ]
    .into()
}

/// Set when the user quits through Restart (the Plugin Manager after an
/// install); `run` starts the app again once its loop ends.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) static RESTART_AFTER_EXIT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl Drop for OpenCADStudio {
    fn drop(&mut self) {
        #[cfg(target_arch = "wasm32")]
        crate::io::host_bridge::report_unsaved_changes(false);
        // Kill plugin runner processes as soon as the application state is
        // dropped, instead of waiting for the thread-local manager destructor.
        // This makes host shutdown deterministic and fast on every exit path.
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::external::shutdown_plugins();
        #[cfg(not(target_arch = "wasm32"))]
        config::finish_saving();
    }
}

/// Single-window entry for the web (wasm) build. Uses `iced::application`
/// instead of `iced::daemon`: the browser canvas is the only window, so the
/// main-window view is rendered directly and the manager/dialog windows are
/// unavailable for now (see issue #45). Native keeps the multi-window `run`.
#[cfg(target_arch = "wasm32")]
pub fn run_web() -> iced::Result {
    super::commands::retain_web_registrations();
    // winit never emits DroppedFile on the web, so the document drag & drop
    // listeners are installed here and feed the control poll (#344).
    crate::io::web_drop::install();
    // A tab opened by another web app with `?handoff=1` takes one drawing
    // from it (#3896).
    crate::io::web_drop::install_handoff();
    // Best-effort, fire-and-forget: ask the browser not to evict the origin's
    // storage under pressure — settings (localStorage) and the OPFS recent
    // copies / autosave snapshots live there. A denial changes nothing.
    if !crate::io::host_bridge::is_embed_mode() {
        wasm_bindgen_futures::spawn_local(async {
            if let Some(window) = web_sys::window() {
                if let Ok(promise) = window.navigator().storage().persist() {
                    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                }
            }
        });
    }
    iced::application(
        OpenCADStudio::boot_web,
        OpenCADStudio::update_root,
        OpenCADStudio::view_main,
    )
    .subscription(OpenCADStudio::subscription)
    .title(|_state: &OpenCADStudio| {
        concat!("Open CAD Studio ", env!("OCS_APP_VERSION")).to_string()
    })
    .theme(|state: &OpenCADStudio| {
        crate::ui::style::readable::set_exact_icon_accents(state.theme.ui_theme.exact_icon_colors);
        crate::ui::style::panel_look::follow_theme(&state.theme.active_theme);
        state.theme.active_theme.clone()
    })
    .backend(iced::Backend::Hardware(iced::backend::Api::OpenGL))
    // No MSAA for canvas geometry: WebGL resolves the multisampled target with
    // the last draw's scissor still on, so only that rectangle came through.
    // Pattern previews stayed blank, stale crosshairs and grips lingered over
    // other panels (#2248, #2249, #2250).
    .antialiasing(false)
    .font(iced_aw::ICED_AW_FONT_BYTES)
    .run()
}
