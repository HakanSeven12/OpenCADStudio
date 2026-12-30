pub mod color_select;
pub mod command_table;
pub mod command_line;
pub mod cui;
pub mod dock;
pub mod drop_down_fit;
pub mod dropdown_list;
pub mod font_picker;
pub mod formula_input;
pub mod grid_lines;
pub mod hover_zone;
pub mod icons;
pub mod ime_zone;
pub mod interface_settings;
pub mod kit;
pub mod list_keys;
pub mod live_result;
pub mod log_file;
pub mod menu_bar;
pub mod message;
pub mod messages;
pub mod modal;
pub mod node_graph;
pub mod overlay;
pub mod panel_events;
pub mod panel_focus;
pub mod points_menu;
pub mod traverse_editor;
pub mod prefs;
pub mod popup;
pub mod properties;
pub mod read_only;
pub mod redraw_through;
pub mod menu_keys;
pub mod ribbon;
pub mod runnable;
#[cfg(not(target_arch = "wasm32"))]
pub mod screen_scale;
pub mod side_toolbar;
pub mod snap;
pub mod statusbar;
pub mod style;
pub mod text_util;
pub mod title_bar;
pub mod tool_pallet;
pub mod toolbars;
pub mod user_commands;
pub mod user_icons;
mod virtual_rows;
pub mod wide_menu;
pub mod window;
pub mod show_in_strip;
pub mod wrap_bar;
pub mod zoom_image;

pub use command_line::CommandLine;
pub use properties::PropertiesPanel;
pub use ribbon::Ribbon;
pub use statusbar::StatusBar;
pub use window::layers::LayerPanel;

#[cfg(test)]
mod theme_accessibility_tests;

/// Tests that build a headless iced renderer take this first: two made in
/// parallel crash the process, wherever in the build they run.
#[cfg(any(test, feature = "test-hooks"))]
pub fn headless_ui_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs a test that lays out or renders a large view (the whole ribbon,
/// say): one at a time under `headless_ui_lock`, on a thread with the stack
/// such a view needs.
#[cfg(any(test, feature = "test-hooks"))]
pub fn with_headless_ui(test: impl FnOnce() + Send + 'static) {
    let _guard = headless_ui_lock();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(test)
        .expect("spawn UI test")
        .join()
        .unwrap_or_else(|error| std::panic::resume_unwind(error));
}

static NARROW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Narrower than this, the window has no room for side-by-side layouts: a
/// phone held upright.
pub const NARROW_WINDOW_W: f32 = 600.0;

/// Whether the window is narrower than [`NARROW_WINDOW_W`]: docked pallets
/// auto-hide and dialogs stack what stands side by side.
pub fn narrow() -> bool {
    NARROW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Record the window's width for [`narrow`].
pub fn set_window_width(width: f32) {
    NARROW.store(width < NARROW_WINDOW_W, std::sync::atomic::Ordering::Relaxed);
}
