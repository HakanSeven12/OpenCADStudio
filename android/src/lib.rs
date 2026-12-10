//! Android entry: NativeActivity hands its app to iced, then OCS runs as on desktop.
#![cfg(target_os = "android")]
#![allow(non_snake_case)]

#[no_mangle]
fn android_main(app: iced::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("OCS"),
    );
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}\n{}", std::backtrace::Backtrace::force_capture())
    }));
    // Settings and caches go under the app's private storage.
    if let Some(dir) = app.internal_data_path() {
        // SAFETY: set before any other thread starts.
        unsafe { std::env::set_var("HOME", &dir) };
    }
    // One backend only: a GL surface and a Vulkan surface cannot share the
    // window. Options › Graphics picks it; the compatibility renderer switch
    // there applies too.
    let backend = OpenCADStudio::gpu_backend::resolve_android();
    // SAFETY: as above.
    unsafe { std::env::set_var("WGPU_BACKEND", backend) };
    let _ = OpenCADStudio::config::GUI_CONFIG.set(OpenCADStudio::config::GuiConfig {
        compat_renderer: OpenCADStudio::gpu_backend::load_prefs().compat_renderer,
        ..Default::default()
    });
    // fontdb finds no fonts on Android, and cosmic-text names desktop
    // families; give iced's text the fonts and families Android ships.
    {
        let mut fonts = iced::advanced::graphics::text::font_system()
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let db = fonts.raw().db_mut();
        db.load_fonts_dir("/system/fonts");
        db.set_sans_serif_family("Roboto");
        db.set_serif_family("Noto Serif");
        db.set_monospace_family("Droid Sans Mono");
    }
    // The file picker and links call into the activity.
    rfd_android::set_activity(app.vm_as_ptr(), app.activity_as_ptr());
    iced::android::set_app(app);
    if let Err(error) = OpenCADStudio::app::run() {
        log::error!("OCS stopped: {error}");
    }
}
