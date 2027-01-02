//! How the application handles its windows and platform: the OS windows and title bar, modals, About, updates, background work, the web build, gestures, the SpaceMouse and the Start page.

use super::*;
use crate::ui::messages::WindowMsg;
use crate::ui::messages::OsWindowMsg;
use crate::ui::messages::ChromeMsg;
use crate::ui::title_bar::{DoubleClick, TitleBarMsg};
use crate::ui::messages::ToolWindowFrameMsg;
use crate::ui::messages::ModalMsg;
use crate::ui::window::about::AboutMsg;
use crate::ui::messages::UpdateMsg;
use crate::ui::messages::PerfMsg;
use crate::ui::messages::FramePulseMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::ControlMsg;
use crate::ui::messages::WebMsg;
use crate::ui::messages::PlatformMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::DocumentFileMsg;
use crate::ui::messages::BackgroundMsg;
use crate::ui::messages::GestureMsg;
use crate::ui::messages::SpaceMouseMsg;
use crate::ui::messages::StartPageMsg;

// ── window ──
// How the application handles `WindowMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_window(&mut self, msg: WindowMsg) -> Task<Message> {
        match msg {
            WindowMsg::RetryWindowView(window_id) => {
                self.lifecycle.failed_views
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retain(|failed| *failed != window_id);
                Task::none()
            }
            WindowMsg::CloseRequested(id) => {
                if self.windows.main_window == Some(id) {
                    // A plain quit after a cancelled Restart quits only.
                    #[cfg(not(target_arch = "wasm32"))]
                    super::super::RESTART_AFTER_EXIT.store(false, std::sync::atomic::Ordering::Relaxed);
                    return self.request_quit_with_block_edits();
                }
                #[cfg(not(target_arch = "wasm32"))]
                return self.os_window_close_requested(id);
                #[cfg(target_arch = "wasm32")]
                Task::none()
            }
            // The ribbon knows the window's width from the start, not only
            // after the first resize.
            WindowMsg::Opened(id, w, h) => {
                if Some(id) == self.windows.main_window {
                    let resized = self.update(Message::Window(WindowMsg::Resized(w, h)));
                    // No size the drawing surface cannot take (a resize by a
                    // program the system scales for its DPI came out 65535
                    // pixels high, and configuring that surface panicked).
                    #[cfg(target_os = "windows")]
                    let resized = {
                        use iced::window::raw_window_handle::RawWindowHandle;
                        let guard = iced::window::run(id, |window| {
                            if let Ok(handle) = window.window_handle() {
                                if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                                    if !crate::ui::title_bar::windows::guard_size(handle.hwnd.get()) {
                                        log::warn!("window: limiting the main window's size failed");
                                    }
                                }
                            }
                        })
                        .discard();
                        Task::batch([resized, guard])
                    };
                    // The drawn maximize button answers as the system's own,
                    // for the Snap Layouts flyout.
                    #[cfg(target_os = "windows")]
                    if self.draws_title_bar() {
                        use iced::window::raw_window_handle::RawWindowHandle;
                        let snap = iced::window::run(id, |window| {
                            if let Ok(handle) = window.window_handle() {
                                if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                                    // Without it the app draws the edges
                                    // and the button stays its own.
                                    if !crate::ui::title_bar::windows::install(handle.hwnd.get()) {
                                        log::warn!("title bar: subclassing the main window failed");
                                    }
                                }
                            }
                        })
                        .discard();
                        return Task::batch([resized, snap]);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if crate::sys::winit_uses_wayland() {
                        let probe = iced::window::toplevel_drag_supported()
                            .map(|supported| {
                                Message::Window(WindowMsg::WaylandToplevelDragSupported(supported))
                            });
                        return Task::batch([resized, probe]);
                    }
                    return resized;
                }
                Task::none()
            }
            // Minimized, the window reports a size no real one has (0 x 0,
            // or 160 x 28 for the frameless window on Windows); fitting the
            // floating ribbon panels into it moved them all to the top-left.
            // A phone screen or a browser tab is that narrow for real.
            WindowMsg::Resized(w, h)
                if (w < crate::app::MAIN_WINDOW_MIN.0 || h < crate::app::MAIN_WINDOW_MIN.1)
                    && !cfg!(any(target_arch = "wasm32", target_os = "android"))
                    || w < 1.0
                    || h < 1.0 =>
            {
                Task::none()
            }
            WindowMsg::Resized(w, h) => {
                self.vp_size = ((w - 440.0).max(200.0), h);
                self.win_size = (w, h);
                self.ribbon.set_window_size((w, h));
                crate::ui::set_window_width(w);
                // A resize may have maximized or restored the window (a
                // double click, a snap, the system menu): the title bar's
                // maximize button follows.
                match self.windows.main_window {
                    #[cfg(not(target_arch = "wasm32"))]
                    Some(id) => ask_maximized(id),
                    _ => Task::none(),
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowMsg::WaylandToplevelDragSupported(supported) => {
                self.windows.wayland_toplevel_drag = supported;
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowMsg::DragEntered {
                window,
                mime_types,
                position,
            } => self.on_window_drag_entered(window, &mime_types, position),
            #[cfg(not(target_arch = "wasm32"))]
            WindowMsg::DragMoved { window, position } => {
                self.on_window_drag_moved(window, position);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            WindowMsg::DragLeft(window) => self.on_window_drag_left(window),
            #[cfg(not(target_arch = "wasm32"))]
            WindowMsg::DragDropped {
                window,
                mime,
                data,
                position,
            } => self.on_window_drag_dropped(window, &mime, &data, position),
            #[cfg(not(target_arch = "wasm32"))]
            WindowMsg::DragFinished(outcome) => self.on_window_drag_finished(outcome),
        }
    }
}

// ── os_window ──
// How the application handles `OsWindowMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_os_window(&mut self, msg: OsWindowMsg) -> Task<Message> {
        match msg {
            OsWindowMsg::Closed(id) => {
                // Closing the main window exits; a window of its own (a tool
                // dialog or pallet) only goes away.
                if self.windows.main_window == Some(id) {
                    return self.exit_app();
                }
                #[cfg(not(target_arch = "wasm32"))]
                return self.os_window_closed(id);
                #[cfg(target_arch = "wasm32")]
                Task::none()
            }

            // ── Layer panel messages ───────────────────────────────────────
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Return(id) => self.return_os_window(id),
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Key(id, key) => self.os_window_key(id, key),
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Resized(id, w, h) => {
                self.os_window_resized(id, w, h);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Moved(id, at) => {
                self.os_window_moved(id, at);
                match self.windows.main_window {
                    // Minimizing parks the window off screen.
                    Some(main) if main == id && at.x > -10000.0 && at.y > -10000.0 => ask_maximized(id),
                    _ => Task::none(),
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Scale(id, scale) => self.os_window_scale(id, scale),
            #[cfg(target_arch = "wasm32")]
            OsWindowMsg::Return(_)
            | OsWindowMsg::Key(..)
            | OsWindowMsg::Resized(..)
            | OsWindowMsg::Moved(..)
            | OsWindowMsg::Scale(..) => Task::none(),
        }
    }
}

// ── chrome ──
// How the application handles `ChromeMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_chrome(&mut self, msg: ChromeMsg) -> Task<Message> {
        match msg {
            ChromeMsg::ScrollLayoutTabs(dx) => iced::widget::operation::scroll_by(
                iced::advanced::widget::Id::new(crate::ui::statusbar::LAYOUT_TABS_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset { x: dx, y: 0.0 },
            ),
            ChromeMsg::DocTabsAboveDocks(on) => {
                self.doc_tabs_ui.doc_tab_menu = false;
                self.doc_tabs_ui.file_tabs_above_docks = on;
                self.doc_tabs_ui.file_tabs_above_ribbon = false;
                self.save_config();
                Task::none()
            }
            ChromeMsg::QuickPropertiesUnfold => {
                self.tabs[self.active_tab].properties.quick.unfolded = true;
                Task::none()
            }
            ChromeMsg::CustomizeProperties => {
                self.open_customize_at(crate::ui::window::cui_editor::Node::ObjectProps)
            }
            ChromeMsg::QuickPropertiesClose => {
                self.quick_properties_for = None;
                self.tabs[self.active_tab].properties.close_popups();
                self.tabs[self.active_tab].properties.quick.closed = true;
                Task::none()
            }
            ChromeMsg::QuickPropertiesGrab => {
                if !self.prefs.quick_properties_float {
                    // Lift the panel from the cursor where it was drawn.
                    self.prefs.quick_properties_float = true;
                    self.quick_properties_pos =
                        self.quick_properties_seen.get().unwrap_or(self.quick_properties_anchor);
                }
                self.dock_ui.dock_drag = Some(crate::ui::dock::DockDrag::QuickProperties);
                self.dock_ui.dock_drag_last = None;
                Task::none()
            }
            ChromeMsg::SetTheme(theme) => {
                if self.theme.ui_theme.name == "Custom" {
                    self.theme.saved_custom_palette = Some(self.theme.ui_theme.palette);
                }
                self.theme.ui_theme.name = theme.to_string();
                self.theme.ui_theme.palette = crate::app::config::UiThemePalette::from_iced(theme.seed());
                self.theme.theme_color_inputs = self.theme.ui_theme.palette.hex_values();
                self.theme.active_theme = theme;
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }
            ChromeMsg::StatusMenuTooltipHidden(hidden) => {
                self.status_ui.status_menu_tooltip_hidden = hidden;
                if hidden {
                    self.status_ui.polar_custom_input.clear();
                    self.status_ui.viewport_scale_input.clear();
                }
                Task::none()
            }
        }
    }
}

/// Whether the main window is maximized, for the title bar's button and for
/// the size it opens with. Full screen counts too: its size is not one to
/// come back to.
#[cfg(not(target_arch = "wasm32"))]
fn ask_maximized(id: iced::window::Id) -> Task<Message> {
    let tell = |max| Message::TitleBar(TitleBarMsg::Maximized(max));
    iced::window::is_maximized(id).then(move |max| {
        if max {
            Task::done(tell(true))
        } else {
            iced::window::mode(id).map(move |mode| tell(mode == iced::window::Mode::Fullscreen))
        }
    })
}

/// Sends `toggle`, which maximizes or restores window `id`. On macOS a window
/// in full screen ignores the double click, as in other apps: winit would keep
/// the change and apply it when the window leaves full screen.
fn maximize_on_double_click(id: iced::window::Id, toggle: Message) -> Task<Message> {
    if !cfg!(target_os = "macos") {
        return Task::done(toggle);
    }
    iced::window::mode(id).then(move |mode| {
        if mode == iced::window::Mode::Fullscreen {
            Task::none()
        } else {
            Task::done(toggle.clone())
        }
    })
}

// ── title_bar ──
// The app's own title bar over the ribbon: moving, maximizing, minimizing and closing the main window, and resizing it from its edges.

impl OpenCADStudio {
    pub(in crate::app) fn on_title_bar(&mut self, msg: TitleBarMsg) -> Task<Message> {
        let Some(id) = self.windows.main_window else {
            return Task::none();
        };
        match msg {
            TitleBarMsg::Press => {
                self.windows.title_bar_pressed = true;
                Task::none()
            }
            // The first move of a press hands the drag to the system, which
            // also snaps the window to the screen's edges.
            TitleBarMsg::Move if self.windows.title_bar_pressed => {
                self.windows.title_bar_pressed = false;
                iced::window::drag(id)
            }
            TitleBarMsg::Move => Task::none(),
            TitleBarMsg::Release => {
                self.windows.title_bar_pressed = false;
                Task::none()
            }
            TitleBarMsg::DoubleClick => {
                self.windows.title_bar_pressed = false;
                match crate::ui::title_bar::double_click() {
                    DoubleClick::Maximize => {
                        maximize_on_double_click(id, Message::TitleBar(TitleBarMsg::ToggleMaximize))
                    }
                    DoubleClick::Minimize => iced::window::minimize(id, true),
                    DoubleClick::Nothing => Task::none(),
                }
            }
            TitleBarMsg::ToggleMaximize => {
                self.windows.title_bar_pressed = false;
                self.windows.main_maximized = !self.windows.main_maximized;
                iced::window::toggle_maximize(id)
            }
            TitleBarMsg::Minimize => iced::window::minimize(id, true),
            // As the system's ✕: unsaved drawings are asked about first.
            TitleBarMsg::Close => self.update(Message::Window(WindowMsg::CloseRequested(id))),
            TitleBarMsg::Resize(direction) => iced::window::drag_resize(id, direction),
            TitleBarMsg::Maximized(maximized) => {
                self.windows.main_maximized = maximized;
                if !maximized {
                    // The place in physical pixels, as the tool windows keep it.
                    let scale = crate::ui::icons::scale_factor();
                    #[cfg(not(target_arch = "wasm32"))]
                    let at = self.windows.main_window_at;
                    #[cfg(target_arch = "wasm32")]
                    let at: Option<iced::Point> = None;
                    let (w, h) = self.win_size;
                    // Not every system tells the place: then the last one stays.
                    let known = self.windows.main_free.map_or((f32::NAN, f32::NAN), |free| (free.x, free.y));
                    let (x, y) = at.map_or(known, |at| (at.x * scale, at.y * scale));
                    self.windows.main_free = Some(crate::ui::dock::WindowPlacement {
                        x,
                        y,
                        w,
                        h,
                    });
                }
                Task::none()
            }
        }
    }

    /// Title-bar actions for a detached drawing window (`Detached::Document(tab_id)`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn on_doc_window_title_bar(
        &mut self,
        tab_id: u64,
        msg: TitleBarMsg,
    ) -> Task<Message> {
        let Some(id) = self.doc_window_id(tab_id) else {
            return Task::none();
        };
        match msg {
            TitleBarMsg::Press => {
                if let Some(w) = self.windows.os_windows.iter_mut().find(|w| w.id == id) {
                    w.title_bar_pressed = true;
                }
                Task::none()
            }
            TitleBarMsg::Move => {
                let pressed = self
                    .windows
                    .os_windows
                    .iter_mut()
                    .find(|w| w.id == id)
                    .is_some_and(|w| {
                        let was = w.title_bar_pressed;
                        w.title_bar_pressed = false;
                        was
                    });
                if !pressed {
                    return Task::none();
                }
                // On Wayland with xdg-toplevel-drag-v1, dragging the single
                // title bar moves/snaps the window AND lets dropping onto the
                // main tab bar re-dock it in one unified gesture.
                if self.windows.wayland_toplevel_drag {
                    return self.start_wayland_doc_window_drag(tab_id);
                }
                iced::window::drag(id)
            }
            TitleBarMsg::Release => {
                if let Some(w) = self.windows.os_windows.iter_mut().find(|w| w.id == id) {
                    w.title_bar_pressed = false;
                }
                Task::none()
            }
            TitleBarMsg::DoubleClick => {
                if let Some(w) = self.windows.os_windows.iter_mut().find(|w| w.id == id) {
                    w.title_bar_pressed = false;
                }
                match crate::ui::title_bar::double_click() {
                    DoubleClick::Maximize => maximize_on_double_click(
                        id,
                        Message::DocWindowTitleBar(tab_id, TitleBarMsg::ToggleMaximize),
                    ),
                    DoubleClick::Minimize => iced::window::minimize(id, true),
                    DoubleClick::Nothing => Task::none(),
                }
            }
            TitleBarMsg::ToggleMaximize => {
                if let Some(w) = self.windows.os_windows.iter_mut().find(|w| w.id == id) {
                    w.title_bar_pressed = false;
                    w.maximized = !w.maximized;
                }
                iced::window::toggle_maximize(id)
            }
            TitleBarMsg::Minimize => iced::window::minimize(id, true),
            TitleBarMsg::Close => {
                self.update(Message::Tab(crate::ui::messages::TabMsg::Close(tab_id)))
            }
            TitleBarMsg::Resize(direction) => iced::window::drag_resize(id, direction),
            TitleBarMsg::Maximized(maximized) => {
                if let Some(w) = self.windows.os_windows.iter_mut().find(|w| w.id == id) {
                    w.maximized = maximized;
                }
                Task::none()
            }
        }
    }
}

// ── tool_window_frame ──
// How the application handles `ToolWindowFrameMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_tool_window_frame(&mut self, msg: ToolWindowFrameMsg) -> Task<Message> {
        match msg {
            ToolWindowFrameMsg::Grab(kind) => {
                self.windows.keyboard_tool = Some(kind);
                self.on_tool_grab(kind, None)
            }
            ToolWindowFrameMsg::ResizeGrab(kind, side) => self.on_tool_grab(kind, Some(side)),
            ToolWindowFrameMsg::DragMove(point) => self.on_tool_drag_move(point),
            ToolWindowFrameMsg::DragRelease => self.on_tool_drag_release(),
            ToolWindowFrameMsg::Raise(kind) => {
                self.windows.keyboard_tool = Some(kind);
                self.raise_tool(kind)
            }
            ToolWindowFrameMsg::Fitted(kind, size) => self.on_tool_window_fitted(kind, size),
        }
    }
}

// ── modal ──
// How the application handles `ModalMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_modal(&mut self, msg: ModalMsg) -> Task<Message> {
        match msg {
            ModalMsg::Grab => {
                // Start a drag; the first ModalDragMove seeds the reference.
                self.modal_frame.modal_dragging = true;
                self.modal_frame.modal_drag_last = None;
                Task::none()
            }
            ModalMsg::ResizeGrab => {
                // Start a resize; the first ModalDragMove seeds the reference.
                self.modal_frame.modal_resizing = true;
                self.modal_frame.modal_drag_last = None;
                Task::none()
            }
            ModalMsg::ContentResized(size) => {
                if !size.width.is_finite()
                    || !size.height.is_finite()
                    || size.width <= 0.0
                    || size.height <= 0.0
                {
                    return Task::none();
                }
                let first_measurement = self.modal_frame.modal_content_size.replace(size).is_none();
                self.mark_startup_modal_shown();
                #[cfg(not(target_arch = "wasm32"))]
                if self.active_modal == Some(crate::app::ModalKind::SaveDialog) {
                    return self.resize_save_dialog(size);
                }
                if first_measurement {
                    let initial_width = self.mtext_editor.as_ref().and_then(|editor| {
                        (editor.editing.is_none() && !editor.keep_width).then(|| {
                            (size.width - 2.0 * super::super::view::overlay::MTEXT_PREVIEW_PAD).max(80.0)
                                / editor.preview_scale()
                        })
                    });
                    if let (Some(editor), Some(width)) = (self.mtext_editor.as_mut(), initial_width)
                    {
                        editor.rect_width = f64::from(width.max(1e-6));
                        self.rebuild_mtext_preview();
                    }
                }
                Task::none()
            }
            ModalMsg::DragMove(p) => {
                if let Some(last) = self.modal_frame.modal_drag_last {
                    let (dx, dy) = (p.x - last.x, p.y - last.y);
                    if self.modal_frame.modal_resizing {
                        // The grip sits bottom-right, so dragging out grows the
                        // box. The delta is added to each dialog's natural size,
                        // so clamp it at zero — dragging in past the natural size
                        // does nothing (the natural size is the floor).
                        let nx = (self.modal_frame.modal_resize.x + dx).max(0.0);
                        let ny = (self.modal_frame.modal_resize.y + dy).max(0.0);
                        let (rx, ry) = (nx - self.modal_frame.modal_resize.x, ny - self.modal_frame.modal_resize.y);
                        self.modal_frame.modal_resize.x = nx;
                        self.modal_frame.modal_resize.y = ny;
                        // The box is centred, so shift the centre by half the
                        // growth to pin the top-left corner — the grip then
                        // tracks the cursor instead of drifting at half speed.
                        self.modal_frame.modal_offset.x += rx * 0.5;
                        self.modal_frame.modal_offset.y += ry * 0.5;
                    } else if self.modal_frame.modal_dragging {
                        self.modal_frame.modal_offset.x += dx;
                        self.modal_frame.modal_offset.y += dy;
                        // Clamp so the dialog stops at the window edge instead
                        // of being squeezed (the off-centre padding shrinks the
                        // dialog once it overlaps a border).
                        if let Some((cw, ch)) = self.modal_outer_size() {
                            let (ww, wh) = if self.mtext_editor.is_some() {
                                self.vp_size
                            } else {
                                self.win_size
                            };
                            let max_x = ((ww - cw) * 0.5).max(0.0);
                            let max_y = ((wh - ch) * 0.5).max(0.0);
                            self.modal_frame.modal_offset.x = self.modal_frame.modal_offset.x.clamp(-max_x, max_x);
                            self.modal_frame.modal_offset.y = self.modal_frame.modal_offset.y.clamp(-max_y, max_y);
                        }
                    }
                }
                if self.modal_frame.modal_dragging || self.modal_frame.modal_resizing {
                    self.modal_frame.modal_drag_last = Some(p);
                }
                Task::none()
            }
            ModalMsg::DragRelease => {
                self.modal_frame.modal_dragging = false;
                self.modal_frame.modal_resizing = false;
                self.modal_frame.modal_drag_last = None;
                Task::none()
            }
        }
    }
}

// ── about ──
// How the application handles `AboutMsg`, the messages of `crate::ui::window::about`.

impl OpenCADStudio {
    pub(super) fn update_about(&mut self, msg: AboutMsg) -> Task<Message> {
        match msg {
            AboutMsg::Open => {
                self.active_modal = Some(super::super::ModalKind::About);
                Task::none()
            }
            AboutMsg::GpuWarningOpen => {
                self.active_modal = Some(super::super::ModalKind::GpuWarning);
                Task::none()
            }
            AboutMsg::GpuWarningSilence => {
                self.prefs.gpu_warning_silenced = self.gpu.gpu_status.identity().unwrap_or_default();
                self.close_active_modal();
                Task::none()
            }
            AboutMsg::CopyInfo => {
                let info = crate::ui::window::about::report(&crate::BUILD_INFO);
                crate::sys::clipboard_write(info)
            }
            AboutMsg::DonationPromptDonate => {
                self.close_active_modal();
                self.dispatch_families("DONATE", self.active_tab)
                    .unwrap_or_else(Task::none)
            }
        }
    }
}

// ── app_update ──
// How the application handles `UpdateMsg`, the messages of `crate::ui::messages`.

/// The newer release, if there is one, with what it means for the add-ons
/// installed here (#3898, #5337).
pub(in crate::app) async fn check_for_update(
    disabled: rustc_hash::FxHashSet<String>,
) -> Option<crate::io::update_check::UpdateInfo> {
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut info = crate::io::update_check::check_for_update().await?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(schema) = info.plugin_wire_schema.clone() {
        info.addons = super::file::on_worker_thread(move || {
            crate::plugin::marketplace::addons_left_behind(&schema, &disabled)
        })
        .await
        .unwrap_or_default();
    }
    #[cfg(target_arch = "wasm32")]
    let _ = disabled;
    Some(info)
}

/// The release notes, led by the add-ons installed here that the new version
/// will not load as they are.
fn update_notice_body(info: &crate::io::update_check::UpdateInfo) -> String {
    use crate::io::update_check::AddonRelease;
    let names = |release: AddonRelease| {
        let names: Vec<&str> = info
            .addons
            .iter()
            .filter(|addon| addon.release == release)
            .map(|addon| addon.name.as_str())
            .collect();
        (!names.is_empty()).then(|| names.join(", "))
    };
    let version = info.version.as_str();
    let mut body = String::new();
    if let Some(names) = names(AddonRelease::NotYet) {
        let line = crate::tr!("view", "update-plugins-not-yet", version = version, names = names);
        body += &format!("**{line}**\n\n");
    }
    if let Some(names) = names(AddonRelease::Unknown) {
        let line = crate::tr!("view", "update-plugins-need-update", version = version, names = names);
        body += &format!("**{line}**\n\n");
    }
    if let Some(names) = names(AddonRelease::Ready) {
        let line = crate::tr!("view", "update-plugins-along", version = version, names = names);
        body += &format!("**{line}**\n\n");
    }
    body + &info.body
}

impl OpenCADStudio {
    /// The add-ons turned off, which no update waits for.
    pub(in crate::app) fn disabled_addons(&self) -> rustc_hash::FxHashSet<String> {
        self.plugin_ui.disabled_plugins.clone()
    }

    fn set_update_notice(&mut self, info: crate::io::update_check::UpdateInfo) {
        self.lifecycle.update_notice_body = Some(update_notice_body(&info));
        self.lifecycle.update_notice_wait = info
            .addons
            .iter()
            .any(|addon| addon.release != crate::io::update_check::AddonRelease::Ready);
        self.lifecycle.update_notice_version = Some(info.version);
        self.lifecycle.update_notice_asset = info.asset;
    }

    pub(super) fn update_app_update(&mut self, msg: UpdateMsg) -> Task<Message> {
        match msg {
            // ── Page Setup ────────────────────────────────────────────────
            UpdateMsg::CheckResult(latest) => {
                let Some(info) = latest else {
                    return Task::none();
                };
                self.set_update_notice(info);
                // Opted in, and nothing to wait for: put it in place now; it
                // starts with the next launch (#5582).
                if self.prefs.install_updates_automatically
                    && !self.lifecycle.update_notice_wait
                    && self.lifecycle.update_notice_asset.is_some()
                    && crate::io::update_check::installs_in_place()
                {
                    return self.update_app_update(UpdateMsg::NoticeInstall);
                }
                self.pending.pending_startup_modals
                    .push_back(super::super::ModalKind::UpdateNotice);
                Task::none()
            }
            UpdateMsg::CheckManual(latest) => {
                let Some(info) = latest else {
                    self.command_line.push_output(&crate::tr!(
                        "view",
                        "no-newer-release",
                        version = env!("OCS_APP_VERSION")
                    ));
                    // Asked for, so answered in the notice too (#5240).
                    self.lifecycle.update_notice_version = None;
                    self.lifecycle.update_notice_body = None;
                    self.lifecycle.update_notice_asset = None;
                    self.active_modal = Some(super::super::ModalKind::UpdateNotice);
                    self.reset_modal_geometry();
                    return Task::none();
                };
                self.set_update_notice(info);
                self.active_modal = Some(super::super::ModalKind::UpdateNotice);
                self.reset_modal_geometry();
                Task::none()
            }
            UpdateMsg::NoticeClose => {
                self.close_active_modal();
                Task::none()
            }
            UpdateMsg::NoticeOpenRelease => {
                let open =
                    crate::sys::open_url(crate::io::update_check::DOWNLOAD_PAGE, self.windows.main_window);
                self.close_active_modal();
                open
            }
            UpdateMsg::NoticeInstall => {
                if self.lifecycle.update_progress.is_some() {
                    return Task::none();
                }
                let Some(asset) = self.lifecycle.update_notice_asset.clone() else {
                    return Task::none();
                };
                let version = self.lifecycle.update_notice_version.clone().unwrap_or_default();
                let line = crate::tr!("view", "downloading-update", version = version);
                self.command_line.push_info(&line);
                // The notice stays up with the progress; closed with Later,
                // the status bar goes on showing it.
                let progress = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0));
                let job = crate::app::background_jobs::register(line.clone(), Some(progress.clone()));
                self.lifecycle.update_status = Some(line);
                self.lifecycle.update_progress = Some(progress.clone());
                self.refit_tool_window(super::super::ModalKind::UpdateNotice);
                Task::perform(
                    async move {
                        let result = crate::io::update_check::install_update(asset, progress).await;
                        drop(job);
                        result
                    },
                    |r| Message::Update(UpdateMsg::Installed(r)),
                )
            }
            UpdateMsg::Installed(result) => {
                let version = self.lifecycle.update_notice_version.clone().unwrap_or_default();
                self.lifecycle.update_progress = None;
                let line = match result {
                    Ok(true) => {
                        let line = crate::tr!("view", "update-installer-started", version = version);
                        self.command_line.push_output(&line);
                        line
                    }
                    Ok(false) => {
                        // In place already: nothing left to install.
                        self.lifecycle.update_notice_asset = None;
                        let line = crate::tr!("view", "update-installed", version = version);
                        self.command_line.push_output(&line);
                        line
                    }
                    Err(error) => {
                        let line = crate::tr!("view", "update-failed", error = error);
                        self.command_line.push_warning(&line);
                        line
                    }
                };
                self.lifecycle.update_status = Some(line);
                self.refit_tool_window(super::super::ModalKind::UpdateNotice);
                Task::none()
            }
        }
    }
}

// ── perf ──
// How the application handles `PerfMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_perf(&mut self, msg: PerfMsg) -> Task<Message> {
        match msg {
            PerfMsg::Copy => {
                let text = crate::perf::snapshot_text();
                if text.is_empty() {
                    Task::none()
                } else {
                    crate::sys::clipboard_write(text)
                }
            }
            PerfMsg::Clear => {
                crate::perf::clear();
                Task::none()
            }
        }
    }
}

// ── frame_pulse ──
// How the application handles `FramePulseMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_frame_pulse(&mut self, msg: FramePulseMsg) -> Task<Message> {
        match msg {
            FramePulseMsg::HoverDwellTick => self.on_hover_dwell_tick(),
            FramePulseMsg::MoveCoalesceTick => self.on_move_coalesce_tick(),
            FramePulseMsg::BoxPreviewTick => self.on_box_preview_tick(),
            FramePulseMsg::PropertiesRefreshTick => self.on_properties_refresh_tick(),
            FramePulseMsg::QSelectInputTick => self.on_qselect_input_tick(),
        }
    }
}

// ── platform ──
// How the application handles `PlatformMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_platform(&mut self, msg: PlatformMsg) -> Task<Message> {
        match msg {
            #[cfg(target_arch = "wasm32")]
            PlatformMsg::PollWebControl => self.on_platform_poll_web_control(),
            #[cfg(not(target_arch = "wasm32"))]
            PlatformMsg::PollWebControl => Task::none(),
            // Drain plugin-to-host requests that arrived outside of a host call.
            // This runs on a periodic timer so long-lived plugin sessions such
            // as the Python REPL can mutate the document without requiring a
            // user-generated message. Desktop only.
            #[cfg(not(target_arch = "wasm32"))]
            PlatformMsg::DrainPluginRequests => self.on_platform_drain_plugin_requests(),
            // Web: fetch every script queued by startup language selection or
            // drawing text discovery. Each script has one shared store entry.
            PlatformMsg::PollWebFonts => self.on_platform_poll_web_fonts(),
            PlatformMsg::ApplyWebFont(script) => {
                let Some(bytes) = crate::scene::text::web_font::loaded(script) else {
                    return Task::none();
                };
                iced::font::load((*bytes).clone()).map(move |result| {
                    Message::Web(WebMsg::UiFontLoaded(script, result.map_err(|error| format!("{error:?}"))))
                })
            }
            #[cfg(not(target_arch = "wasm32"))]
            PlatformMsg::UiFontSettingsChanged => Task::perform(
                async { crate::sys::ui_font::detect() },
                |v0| Message::Platform(PlatformMsg::UiFontDetected(v0)),
            ),
            #[cfg(target_arch = "wasm32")]
            PlatformMsg::UiFontSettingsChanged => Task::none(),
            // Re-setting the defaults recreates the renderers and lays out
            // every window again with the remapped sans-serif family.
            #[cfg(not(target_arch = "wasm32"))]
            PlatformMsg::UiFontDetected(system) => {
                if crate::sys::ui_font::apply(system.as_ref()) {
                    iced::font::set_defaults(iced::Font::DEFAULT, 16.0)
                } else {
                    Task::none()
                }
            }
            #[cfg(target_arch = "wasm32")]
            PlatformMsg::UiFontDetected(_) => Task::none(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn on_platform_poll_web_control(&mut self) -> Task<Message> {
        let control = if let Some(request) = super::super::control::web_request() {
            self.update(Message::Control(ControlMsg::Request(request)))
        } else {
            Task::none()
        };
        // Dragged-in drawings ride the same poll (#344): start one
        // only while the open slot is free — the same guard as a
        // desktop drop — and leave the rest queued, so a multi-file
        // drop opens sequentially without its own subscription.
        let dropped =
            if self.file_jobs.opening.is_none() && !self.dialog_open(super::super::ModalKind::Recovery) {
                crate::io::web_drop::take_dropped()
                    .map(|file| {
                        self.update(Message::Web(WebMsg::FileDropped(
                            file.name,
                            file.bytes,
                            file.restore_key,
                            file.cache_recent,
                        )))
                    })
                    .unwrap_or_else(Task::none)
            } else {
                Task::none()
            };
        // Dropped raster images register their bytes (name-keyed) and
        // re-resolve any RasterImage the open drawings reference but
        // couldn't load — the web stand-in for the drawing folder the
        // images live beside natively.
        let mut registered: Vec<String> = Vec::new();
        while let Some((name, bytes)) = crate::io::web_drop::take_dropped_image() {
            crate::scene::model::image_model::register_source(
                &name,
                std::sync::Arc::new(bytes),
            );
            registered.push(name);
        }
        // Remote http(s) raster refs the background fetch settled:
        // successes already registered their bytes under the URL (the
        // fetch task does it), failures surface on the command line —
        // a network/CORS block, an HTTP status, the size cap, or the
        // deadline reads differently to the user.
        use crate::scene::model::image_model::{RemoteFetchError, RemoteFetchOutcome};
        let mut fetched: Vec<String> = Vec::new();
        while let Some(outcome) =
            crate::scene::model::image_model::take_remote_fetch_outcome()
        {
            match outcome {
                RemoteFetchOutcome::Loaded(url) => fetched.push(url),
                RemoteFetchOutcome::Failed(url, reason) => {
                    let note = match reason {
                        RemoteFetchError::Network => crate::tf!(
                            "Remote image \"{url}\" could not be fetched: the network request failed (offline, DNS, or CORS)."
                        )
                        .into_owned(),
                        RemoteFetchError::Status(status) => crate::tf!(
                            "Remote image \"{url}\" could not be fetched: the server returned HTTP {status}."
                        )
                        .into_owned(),
                        RemoteFetchError::TooLarge => crate::tf!(
                            "Remote image \"{url}\" was not loaded: it exceeds the 64 MB remote-image limit."
                        )
                        .into_owned(),
                        RemoteFetchError::Timeout => crate::tf!(
                            "Remote image \"{url}\" could not be fetched: the request timed out."
                        )
                        .into_owned(),
                    };
                    self.command_line.push_error(&note);
                }
            }
        }
        registered.extend(fetched);
        if crate::scene::model::image_model::take_overflowed() {
            // A settled fetch's rebuild trigger was dropped at the
            // outcome cap; do one unconditional catch-up pass over
            // every registered name.
            registered.extend(crate::scene::model::image_model::registered_image_names());
        }
        if !registered.is_empty() {
            for tab in self.tabs.iter_mut() {
                tab.scene.resolve_registered_image_names(&registered);
            }
        }
        // Over-budget decode refusals from this poll's re-resolves
        // reach the command line; the affected images keep their
        // broken-reference placeholders.
        for note in crate::scene::model::image_model::take_decode_refusals() {
            self.command_line.push_error(&note);
        }
        let embed_task = self.poll_embed_bridge();
        Task::batch([control, dropped, embed_task])
    }

    /// Periodic drain of plugin-to-host requests that arrived outside a host
    /// call (e.g. mutations from the Python REPL).
    #[cfg(not(target_arch = "wasm32"))]
    fn on_platform_drain_plugin_requests(&mut self) -> Task<Message> {
        let turn = std::time::Instant::now();
        // The active tab first: a request without a tab id is served
        // by the first session, and it means the drawing in front
        // (the one `DrawingOpen` just moved to, #4106).
        let active = self.active_tab.min(self.tabs.len().saturating_sub(1));
        let order = std::iter::once(active)
            .chain((0..self.tabs.len()).filter(|&tab| tab != active))
            .take(self.tabs.len())
            .collect::<Vec<_>>();
        for tab in order {
            let mut started = Vec::new();
            let mut host = crate::app::plugin_host::HostSession::new(self, tab);
            crate::plugin::external::with_manager(|mgr| {
                mgr.drain_requests(&mut host, &mut |process, id| {
                    started.push((std::sync::Arc::clone(process), id));
                });
            });
            for (process, id) in started {
                self.start_requested_command(tab, &process, id);
            }
        }
        crate::plugin::external::with_manager(|mgr| {
            mgr.refuse_closed_tabs(&|id| self.tabs.iter().any(|tab| tab.id == id));
        });
        // API v13: process queued ChannelReady attach acks on the
        // main thread — the manager lock is free here (the reader
        // thread only enqueues), boot-window broadcasts flush.
        crate::plugin::v4_support::drain_channel_ready_acks();
        // Custom grips live exactly as long as their declaring
        // plugin: reap the sets of dead/unloaded plugins (and cancel
        // a drag or hover the dying plugin owned).
        self.reap_plugin_grips();
        crate::plugin::external::with_manager(|mgr| {
            for line in mgr.drain_io() {
                let prefixed =
                    format!("[{} {}] {}", line.plugin_id, line.source, line.text);
                // Every line reaches the host's stderr (the gui.log),
                // which a headless or automation session can read;
                // the runner's own trace stays off the command line.
                eprintln!("{prefixed}");
                if line.text.starts_with("[runner]")
                    || line.text.starts_with("[plugin] ")
                    || line.text.starts_with("[python-repl]")
                {
                    continue;
                }
                // A plugin's stderr is its ordinary trace, not an
                // error; real failures come through push_error.
                self.command_line.push_output(&prefixed);
            }
        });
        // A language change waits here for open plugin commands and
        // dialogs to finish.
        self.restart_plugins_when_idle();
        crate::app::plugin_work::turn_ended(turn.elapsed());
        Task::none()
    }

    /// Web: periodic check for per-script fonts a drawing needs but hasn't
    /// fetched yet (#141). Native: never emitted.
    fn on_platform_poll_web_fonts(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        let autosave =
            if !crate::io::host_bridge::is_embed_mode() && web_autosave_due(self.prefs.savetime_min) {
                self.on_autosave()
            } else {
                Task::none()
            };
        #[cfg(not(target_arch = "wasm32"))]
        let autosave = Task::none();
        let pending = crate::scene::text::web_font::take_pending();
        if pending.is_empty() {
            return autosave;
        }
        Task::batch(
            std::iter::once(autosave).chain(pending.into_iter().map(|script| {
                Task::perform(crate::scene::text::web_font::fetch(script), move |res| {
                    Message::Web(WebMsg::FontLoaded(script, res))
                })
            })),
        )
    }
}

// ── web ──
// How the application handles `WebMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_web(&mut self, msg: WebMsg) -> Task<Message> {
        match msg {
            // Web: a per-script font arrived. The same bytes feed drawing text,
            // the UI renderer, and the navigation-cube label atlas.
            WebMsg::FontLoaded(script, res) => self.on_web_font_loaded(script, res),
            WebMsg::UiFontLoaded(script, result) => self.on_web_ui_font_loaded(script, result),
            WebMsg::FieldPaste => self.on_web_field_paste(),
            WebMsg::FieldPasteText(text) => Self::on_web_field_paste_text(text),
            WebMsg::FieldCopy => self.on_web_field_copy(),
            WebMsg::FieldCopyText(text) => Self::on_web_field_copy_text(text),
            #[cfg(target_arch = "wasm32")]
            WebMsg::FileDropped(name, bytes, restore_key, cache_recent) => self.on_web_file_dropped(name, bytes, restore_key, cache_recent),
            #[cfg(target_arch = "wasm32")]
            WebMsg::FileOpened(open_id, mut outcome) => self.on_web_file_opened(open_id, outcome),
            #[cfg(target_arch = "wasm32")]
            WebMsg::FileCached(open_id, outcome, cache_result) => self.on_web_file_cached(open_id, outcome, cache_result),
            #[cfg(target_arch = "wasm32")]
            WebMsg::RecentStored(result) => self.on_web_recent_stored(result),
            // The `?file=` boot deep link settled. Queued bytes are drained by
            // the control poll's drop queue like any drop — nothing to say
            // until that open starts (or its parse error surfaces there).
            #[cfg(target_arch = "wasm32")]
            WebMsg::LinkSettled(outcome) => self.on_web_link_settled(outcome),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosavesScanned(result) => self.on_web_autosaves_scanned(result),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveRestore => self.on_web_autosave_restore(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveRestoreAll => self.on_web_autosave_restore_all(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveDiscard => self.on_web_autosave_discard(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveDefer => self.on_web_autosave_defer(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveBytes(name, key, result) => {
                self.on_web_autosave_bytes(name, key, result)
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveSnapshotFinished(result) => self.on_web_autosave_finished(result),
            // Web WBLOCK completion: the download is the only artifact of
            // the save — fire it even if the source tab was closed while
            // serialization ran — then reuse the WblockWriteFinished
            // bookkeeping for the command-line report.
            #[cfg(target_arch = "wasm32")]
            WebMsg::WblockSerialized {
                block_name,
                path,
                filename,
                result,
            } => self.on_web_wblock_serialized(block_name, path, filename, result),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveScreenshot {
                tab_id,
                filename,
                ext,
                version,
                bounds,
                screenshot,
            } => self.on_web_save_screenshot(tab_id, filename, ext, version, bounds, screenshot),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveSerialized {
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
            } => self.on_web_save_serialized(
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
            ),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveHandlePicked {
                tab_id,
                filename,
                ext,
                version,
                picked,
            } => self.on_web_save_handle_picked(tab_id, filename, ext, version, picked),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveWritten {
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
                bytes,
            } => self.on_web_save_written(
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
                bytes,
            ),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveallSerialized { skipped, results } => {
                self.on_web_saveall_serialized(skipped, results)
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::ArchiveSerialized {
                cmd,
                zip_name,
                filename,
                deps,
                skipped,
                warnings,
                result,
            } => self.on_web_archive_serialized(
                cmd, zip_name, filename, deps, skipped, warnings, result,
            ),
        }
    }

    /// Web only: clipboard text arrived for a focused field — replay it as
    /// synthetic keystrokes on the canvas.
    fn on_web_field_paste_text(text: Option<String>) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        if let Some(t) = &text {
            crate::sys::synthesize_typing(t);
        }
        let _ = text;
        Task::none()
    }

    /// Web only: the focused field's text — write it to the clipboard.
    fn on_web_field_copy_text(text: Option<String>) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        if let Some(t) = &text {
            if !t.is_empty() {
                crate::sys::write_clipboard_text(t);
            }
        }
        let _ = text;
        Task::none()
    }

    /// Web: an asynchronous OPFS copy written after Save is ready for recents.
    #[cfg(target_arch = "wasm32")]
    fn on_web_recent_stored(
        &mut self,
        result: Result<std::path::PathBuf, String>,
    ) -> Task<Message> {
        match result {
            Ok(path) => self.push_recent(path),
            Err(error) => {
                self.command_line.push_error(
                    crate::tf!("Saved download, but recent copy could not be stored: {error}")
                        .as_ref(),
                );
                Task::none()
            }
        }
    }

    /// Web: the `?file=` boot deep link settled — its bytes entered the
    /// guarded open queue, or a notice/error text for the command line
    /// (recent copy missing, refused or failed fetch).
    #[cfg(target_arch = "wasm32")]
    fn on_web_link_settled(&mut self, outcome: crate::io::web_link::LinkOutcome) -> Task<Message> {
        use crate::io::web_link::LinkOutcome;
        match outcome {
            LinkOutcome::Queued => {}
            LinkOutcome::Info(text) => self.command_line.push_info(&text),
            LinkOutcome::Error(text) => self.command_line.push_error(&text),
        }
        Task::none()
    }

    /// Web: a per-script font finished fetching — `Ok(bytes)` or `Err(reason)`.
    fn on_web_font_loaded(
        &mut self,
        script: crate::scene::text::web_font::Script,
        res: Result<Vec<u8>, String>,
    ) -> Task<Message> {
        match res {
            Ok(bytes) => {
                crate::scene::text::web_font::insert(script, Some(bytes));
                crate::scene::text::ttf_glyph::clear_fallback_cache();
                for tab in self.tabs.iter_mut() {
                    tab.scene.invalidate_text_geometry_dependencies();
                }
                return Task::done(Message::Platform(PlatformMsg::ApplyWebFont(script)));
            }
            Err(e) => {
                crate::scene::text::web_font::insert(script, None);
                self.command_line
                    .push_error(crate::tf!("Font load failed ({script:?}): {e}").as_ref());
            }
        }
        Task::none()
    }

    /// Completion of the UI renderer's runtime font registration.
    fn on_web_ui_font_loaded(
        &mut self,
        script: crate::scene::text::web_font::Script,
        result: Result<(), String>,
    ) -> Task<Message> {
        if let Err(error) = result {
            self.command_line
                .push_error(crate::tf!("Font load failed ({script:?}): {error}").as_ref());
            return Task::none();
        }
        if script == crate::scene::text::web_font::primary_script() {
            let family = iced::font::Family::name(script.family());
            return iced::font::set_defaults(iced::Font::with_family(family), 16.0);
        }
        Task::none()
    }

    /// Web only: Ctrl+V captured by a focused text field, whose iced-internal
    /// paste is inert there — read the async clipboard instead (#346).
    fn on_web_field_paste(&mut self) -> Task<Message> {
        // The MText / inline-TEXT editors have their own web paste
        // paths — don't double-feed them.
        if self.mtext_editor.is_some() || self.text_inline.is_some() {
            return self.on_paste_shortcut();
        }
        #[cfg(target_arch = "wasm32")]
        return Task::perform(
            crate::sys::read_clipboard_text(),
            |v0| Message::Web(WebMsg::FieldPasteText(v0)),
        );
        #[cfg(not(target_arch = "wasm32"))]
        Task::none()
    }

    /// Web only: Ctrl+C captured by a focused text field — collect the
    /// focused input's text via a widget operation.
    fn on_web_field_copy(&mut self) -> Task<Message> {
        // Walk the widget tree for the focused text input's visible
        // text. iced calls `text_input` then `focusable` back-to-back
        // on the same widget, so remembering the last text seen pairs
        // it with the focus check. A disabled input has no
        // `focusable` call, so the bounds say whether the call is
        // the same widget's. (An empty field reports its
        // placeholder — that's iced's "visible text" contract.)
        use iced::advanced::widget::operation::{Focusable, Outcome, TextInput};
        use iced::advanced::widget::{Id, Operation};
        #[derive(Default)]
        struct FocusedText {
            last_text: Option<(String, iced::Rectangle)>,
            found: Option<String>,
        }
        impl Operation<Option<String>> for FocusedText {
            fn text_input(
                &mut self,
                _id: Option<&Id>,
                bounds: iced::Rectangle,
                state: &mut dyn TextInput,
            ) {
                self.last_text = Some((state.text().to_owned(), bounds));
            }
            fn focusable(
                &mut self,
                _id: Option<&Id>,
                bounds: iced::Rectangle,
                state: &mut dyn Focusable,
            ) {
                let text = self
                    .last_text
                    .take()
                    .filter(|(_, at)| *at == bounds)
                    .map(|(text, _)| text);
                if state.is_focused() && self.found.is_none() {
                    self.found = text;
                }
            }
            fn traverse(
                &mut self,
                operate: &mut dyn FnMut(&mut dyn Operation<Option<String>>),
            ) {
                operate(self);
            }
            fn finish(&self) -> Outcome<Option<String>> {
                Outcome::Some(self.found.clone())
            }
        }
        iced::advanced::widget::operate(FocusedText::default())
            .map(|v0| Message::Web(WebMsg::FieldCopyText(v0)))
    }

    /// Web only: a drawing dragged onto the page — the DOM drop listener has
    /// already read the bytes; this opens through the web-picker flow (#344).
    /// The third field tags an autosave-restore file with its snapshot key so
    /// the snapshot is deleted only when this exact open succeeds.
    #[cfg(target_arch = "wasm32")]
    fn on_web_file_dropped(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        restore_key: Option<String>,
        cache_recent: bool,
    ) -> Task<Message> {
        // A dropped IFC supplies or replaces a reference source.
        // It is not an editable CAD drawing to open in another tab.
        if crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&name)) {
            crate::io::xref::register_source(&name, std::sync::Arc::new(bytes));
            self.command_line.push_info(&crate::tr!(
                "ifc2plan",
                "web-source-registered",
                name = name
            ));
            return Task::none();
        }
        // Bytes are already in hand (no picker round-trip), so this is
        // `on_open_file`'s web branch with the real name and size on
        // the overlay from the start. An open already in flight must
        // not be clobbered (its bytes are gone once dequeued), so the
        // entry goes back to the queue for the next poll tick.
        if self.file_jobs.opening.is_some() {
            // A full queue rejects the bytes here; io-side console
            // warning only (the drop path has no user-facing
            // surface for rejections by design — see QUEUE_CAP).
            let _ = match restore_key {
                Some(key) => crate::io::web_drop::enqueue_restore(name, bytes, key),
                None if cache_recent => crate::io::web_drop::enqueue_open(name, bytes),
                None => crate::io::web_drop::enqueue_open_uncached(name, bytes),
            };
            return Task::none();
        }
        let state = std::sync::Arc::new(crate::io::OpenProgressState::new(
            crate::app::OPEN_PHASE_READING,
        ));
        let open_id = self.next_open_id();
        // Identity, not display name: only this exact open may delete
        // the snapshot the restore came from.
        if let Some(key) = restore_key {
            self.web.web_autosave_consumed = Some((key, open_id));
        }
        self.file_jobs.opening = Some(crate::app::OpenProgress {
            id: open_id,
            name: name.clone(),
            source_path: Some(std::path::PathBuf::from(&name)),
            size_bytes: bytes.len() as u64,
            state: state.clone(),
            started: Instant::now(),
            recovery_error: None,
            recovery_read_stats: None,
            recovery_bytes: None,
        });
        Task::perform(
            crate::loader::open_dropped(name, bytes, state, cache_recent),
            move |outcome| Message::Web(WebMsg::FileOpened(open_id, outcome)),
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn on_web_file_opened(
        &mut self,
        open_id: u64,
        mut outcome: crate::loader::WebOpenOutcome,
    ) -> Task<Message> {
        if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
            return Task::none();
        }
        // A crash-recovery open settling here: success deletes its
        // OPFS snapshot (the only copy, kept until now); a parse
        // failure keeps it for the next boot. Either way the next
        // queued snapshot can be offered again.
        if self
            .web.web_autosave_consumed
            .as_ref()
            .is_some_and(|(_, recorded)| *recorded == open_id)
        {
            if outcome.result.is_ok() {
                self.web_autosave_opened(&outcome.name);
            } else {
                self.web.web_autosave_consumed = None;
                self.queue_next_web_autosave_prompt();
            }
        }
        // A browser tab has a few GB of memory at most; a very large
        // drawing that fails here usually opens in the desktop app.
        const WEB_LARGE_DRAWING: u64 = 150 * 1024 * 1024;
        if outcome.result.is_err() && outcome.size_bytes > WEB_LARGE_DRAWING {
            self.command_line.push_info(
                crate::tf!(
                    "This drawing is {} MB, more than the browser version handles reliably. Open it in the desktop app.",
                    outcome.size_bytes / (1024 * 1024)
                )
                .as_ref(),
            );
        }
        if let Some(opening) = self.file_jobs.opening.as_mut() {
            opening.name = outcome.name.clone();
            opening.source_path = Some(std::path::PathBuf::from(&outcome.name));
            if outcome.size_bytes > 0 || opening.size_bytes == 0 {
                opening.size_bytes = outcome.size_bytes;
            }
            opening.recovery_bytes = outcome.recovery_bytes.take();
        }
        if let Some(bytes) = outcome
            .cache_bytes
            .take()
            .filter(|_| !crate::io::host_bridge::is_embed_mode())
        {
            let name = outcome.name.clone();
            return Task::perform(
                async move {
                    let result =
                        crate::io::web_recent::store_open(&name, bytes, open_id).await;
                    (outcome, result)
                },
                move |(outcome, result)| Message::Web(WebMsg::FileCached(open_id, outcome, result)),
            );
        }
        let recent_task = if outcome.record_recent && outcome.result.is_ok() {
            self.push_recent(std::path::PathBuf::from(&outcome.name))
        } else {
            Task::none()
        };
        let opened_task = self.update(Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, outcome.result)));
        Task::batch([recent_task, opened_task])
    }

    #[cfg(target_arch = "wasm32")]
    fn on_web_file_cached(
        &mut self,
        open_id: u64,
        outcome: crate::loader::WebOpenOutcome,
        cache_result: Result<(), String>,
    ) -> Task<Message> {
        if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
            return Task::none();
        }
        let recent_task = match cache_result {
            Ok(()) => self.push_recent(std::path::PathBuf::from(&outcome.name)),
            Err(error) => {
                self.command_line.push_error(
                    crate::tf!(
                        "Opened drawing, but recent copy could not be stored: {error}"
                    )
                    .as_ref(),
                );
                Task::none()
            }
        };
        let opened_task = self.update(Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, outcome.result)));
        Task::batch([recent_task, opened_task])
    }

    /// Web WBLOCK: the serializer worker (or the inline fallback) produced
    /// the block document bytes; download them under `filename`, then run
    /// the same command-line bookkeeping as `WblockWriteFinished`.
    #[cfg(target_arch = "wasm32")]
    fn on_web_wblock_serialized(
        &mut self,
        block_name: String,
        path: std::path::PathBuf,
        filename: String,
        result: Result<Vec<u8>, String>,
    ) -> Task<Message> {
        if let Ok(bytes) = &result {
            crate::sys::download_bytes(&filename, bytes);
        }
        self.update(Message::Wblock(
            crate::ui::window::wblock::WblockMsg::WriteFinished(
                block_name,
                path,
                result.map(|_| ()),
            ),
        ))
    }
}

// ── background ──
// How the application handles `BackgroundMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_background(&mut self, msg: BackgroundMsg) -> Task<Message> {
        match msg {
            BackgroundMsg::GraphFileRead(read) => {
                self.finish_graph_file_read(*read);
                Task::none()
            }
            BackgroundMsg::GraphLoadRead(tab_id, generation, read) => {
                self.finish_control_graph_load(tab_id, generation, read)
            }
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::OleEditPoll => self.poll_ole_edits(),
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::XrefNotifyPoll => {
                self.poll_xref_changes();
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::OleEditRendered(tab, handle, result) => {
                self.on_ole_edit_rendered(tab, handle, result)
            }
            #[cfg(target_arch = "wasm32")]
            BackgroundMsg::OleEditPoll
            | BackgroundMsg::OleEditRendered(..)
            | BackgroundMsg::XrefNotifyPoll => Task::none(),
            BackgroundMsg::InteractionIndexReady {
                request,
                document_generation,
                model_space,
                tab_id,
                epoch,
                source,
                wires,
                index,
                build_ms,
            } => {
                if self.interaction_index.active_interaction_index
                    == Some((tab_id, request.0, request.1))
                {
                    self.interaction_index.active_interaction_index = None;
                    self.interaction_index.layer_pick = None;
                    // A layer switch can invalidate the result. Resume the
                    // pending pick even then so it asks for the new geometry.
                    self.interaction_index.waiting_hover_since = None;
                }
                let installed = self
                    .tabs
                    .iter()
                    .position(|tab| {
                        tab.id == tab_id && tab.document_generation == document_generation
                    })
                    .is_some_and(|i| {
                        self.tabs[i]
                            .scene
                            .install_prepared_interaction_index_for_space(
                                epoch, source, wires, index, model_space,
                            )
                    });
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] interaction-index-bg {:>7.1}ms installed={installed}",
                        build_ms,
                    );
                }
                while let Some((
                    queued_tab,
                    queued_epoch,
                    queued_source,
                    queued_wires,
                    screen_height,
                )) = self.interaction_index.queued_interaction_indices.pop_front()
                {
                    let Some(i) = self.tabs.iter().position(|tab| tab.id == queued_tab) else {
                        continue;
                    };
                    if self.tabs[i].scene.epochs.geometry_epoch != queued_epoch
                        || queued_wires.as_ptr() as usize != queued_source
                    {
                        continue;
                    }
                    let Some(wires) = queued_wires.upgrade() else {
                        continue;
                    };
                    if let Some(task) = self.prepare_interaction_index_task(i, wires, screen_height)
                    {
                        return task;
                    }
                }
                Task::none()
            }
            BackgroundMsg::BackgroundIoFinished(result, reopen_plot) => {
                // Same reporting as a foreground plot, so a background preview
                // opens its Plot Preview window too.
                self.report_plot_result(result, reopen_plot);
                Task::none()
            }
            BackgroundMsg::JobsPulse => {
                #[cfg(not(target_arch = "wasm32"))]
                self.pump_deferred_meshes();
                self.pump_drawing_views()
            }
            BackgroundMsg::LiveMapLook => Task::none(),
            BackgroundMsg::BackgroundTaskFailed { context, detail } => {
                self.command_line
                    .push_error(crate::tf!("{context} failed: {detail}").as_ref());
                if context == crate::app::commands::GEOMETRY_CLEANUP_SCAN_TASK {
                    self.geometry_cleanup_stop_scan();
                } else if context == crate::app::commands::export_layouts::EXPORT_LAYOUTS_TASK {
                    return self.layout_export_broke_off(detail);
                } else if context == crate::app::update::documents::IMAGE_ATTACH_TASK
                    || context == crate::app::update::documents::IMAGE_EMBED_TASK
                    || context == crate::app::commands::IMAGE_BIND_TASK
                {
                    self.file_jobs.pending_image_reads =
                        self.file_jobs.pending_image_reads.saturating_sub(1);
                }
                Task::none()
            }
            BackgroundMsg::UnderlayRastersDrawn(tab_id, generation, done) => {
                self.finish_underlay_reseed(tab_id, generation, *done);
                Task::none()
            }
            BackgroundMsg::PointCloudRead(done) => {
                self.finish_point_cloud_display_read(&done);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::EmbedImageRead(tab_id, generation, read) => {
                self.finish_control_embed_image(tab_id, generation, *read);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::PluginEmbedPictureRead(read) => {
                self.finish_plugin_embed_picture(*read);
                Task::none()
            }

            // ── Print to system printer ───────────────────────────────────────
        }
    }
}

// ── gesture ──
// How the application handles `GestureMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_gesture(&mut self, msg: GestureMsg) -> Task<Message> {
        match msg {
            GestureMsg::TrackpadPinch(magnification) => self.on_pinch_zoom(magnification),
            GestureMsg::Touch(event) => self.on_touch(event),
        }
    }
}

// ── space_mouse ──
// How the application handles `SpaceMouseMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_space_mouse(&mut self, msg: SpaceMouseMsg) -> Task<Message> {
        match msg {
            SpaceMouseMsg::Wake => self.on_spacemouse_wake(),
            SpaceMouseMsg::Frame(time) => {
                self.space_mouse.spacemouse
                    .frame(time.saturating_duration_since(self.lifecycle.start).as_secs_f64() * 1000.);
                Task::none()
            }
            SpaceMouseMsg::Focus(id, focused) => {
                if focused {
                    self.windows.opening_tool = None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                let mut extra_tasks = Vec::new();
                #[cfg(not(target_arch = "wasm32"))]
                let float = {
                    if focused {
                        self.windows.focused_window = Some(id);
                    } else if self.windows.focused_window == Some(id) {
                        self.windows.focused_window = None;
                    }
                    // Moving between the app's own windows sends Unfocused then
                    // Focused, so they end up floating again.
                    crate::app::tool_windows::float_os_windows(
                        &self.windows.os_windows,
                        focused,
                        self.windows.focused_window,
                    )
                };
                #[cfg(target_arch = "wasm32")]
                let float = Task::none();
                #[cfg(not(target_arch = "wasm32"))]
                let is_doc_win = self.doc_window_tab_id(id);
                #[cfg(target_arch = "wasm32")]
                let is_doc_win: Option<u64> = None;
                if Some(id) == self.windows.main_window || is_doc_win.is_some() {
                    self.space_mouse.spacemouse_focused = focused;
                    if !focused {
                        self.release_pointer_navigation();
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if focused {
                    if let Some(tab_id) = is_doc_win {
                        if let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) {
                            extra_tasks.push(self.activate_tab_focus(idx));
                        }
                    }
                }
                // Key tips close when the window loses focus, and an Alt
                // held while it left or arrived (Alt+Tab, window activation)
                // no longer counts as a lone tap.
                crate::ui::ribbon::keytip_note_focus_changed();
                if !focused && self.ribbon.keytips_active() {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        extra_tasks.push(float);
                        extra_tasks.push(self.hide_keytips());
                        return Task::batch(extra_tasks);
                    }
                    #[cfg(target_arch = "wasm32")]
                    return Task::batch([float, self.hide_keytips()]);
                }
                #[cfg(not(target_arch = "wasm32"))]
                if !extra_tasks.is_empty() {
                    extra_tasks.push(float);
                    return Task::batch(extra_tasks);
                }
                float
            }
            SpaceMouseMsg::Enabled(enabled) => {
                self.prefs.spacemouse.enabled = enabled;
                Task::none()
            }
            SpaceMouseMsg::Mode(mode) => {
                self.prefs.spacemouse.mode = mode;
                // The user asks for rotation, which the 2D lock would stop.
                let i = self.active_tab;
                if mode == crate::input::spacemouse::NavigationMode::ThreeD
                    && self.plan_lock_on(i)
                    && self.tabs[i].scene.session.current_layout == "Model"
                {
                    self.set_plan_lock(false);
                    self.command_line
                        .push_info(&crate::t!("2D lock turned off."));
                }
                Task::none()
            }
            SpaceMouseMsg::Zoom(zoom) => {
                self.prefs.spacemouse.zoom = zoom;
                Task::none()
            }
            SpaceMouseMsg::PanSpeed(speed) => {
                self.prefs.spacemouse.pan_speed = speed.clamp(10, 300);
                Task::none()
            }
            SpaceMouseMsg::PanReversed(reversed) => {
                self.prefs.spacemouse.pan_reversed = reversed;
                Task::none()
            }
            SpaceMouseMsg::Pause => {
                self.space_mouse.spacemouse_paused = !self.space_mouse.spacemouse_paused;
                Task::none()
            }
            SpaceMouseMsg::Preferences => {
                self.open_spacemouse_preferences();
                Task::none()
            }
            SpaceMouseMsg::DriverSettings => self.open_spacemouse_driver_settings(),
            SpaceMouseMsg::Details => {
                self.space_mouse.spacemouse_details = !self.space_mouse.spacemouse_details;
                Task::none()
            }
        }
    }
}

// ── start_page ──
// How the application handles `StartPageMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_start_page(&mut self, msg: StartPageMsg) -> Task<Message> {
        match msg {
            StartPageMsg::StartSectionSelect(section) => {
                self.start_page.start_section = section;
                self.save_config();
                Task::none()
            }
            StartPageMsg::Limit(limit) => {
                self.set_recent_limit(limit);
                // Resync the input box to the clamped, applied value.
                self.recent.recent_limit_input = self.recent.recent_limit.to_string();
                Task::none()
            }
            StartPageMsg::View(view) => {
                self.recent.recent_view = view;
                self.save_config();
                Task::none()
            }
            StartPageMsg::StartTemplates(open) => {
                self.start_page.start_templates = open.then(|| self.template_folder_files());
                if self.start_page.start_templates.as_ref().is_some_and(Vec::is_empty) {
                    // No folder of templates: ask for one the usual way.
                    self.start_page.start_templates = None;
                    return self.dispatch_command("NEW");
                }
                Task::none()
            }
            StartPageMsg::PatronsFetched(Ok(names)) => {
                // Merge the hand-maintained supporters and rank everyone by
                // amount (also sorts the web list, which arrives unsorted).
                self.start_feeds.patrons = crate::patreon::merge_manual(names);
                Task::none()
            }
            // No token / offline: still show any hand-maintained supporters
            // (Start page shows a "Support on Patreon" prompt when empty).
            StartPageMsg::PatronsFetched(Err(error)) => {
                log::warn!("Start page supporters: {error}");
                self.start_feeds.patrons = crate::patreon::merge_manual(Vec::new());
                Task::none()
            }
            StartPageMsg::VideosFetched(Ok(videos)) => {
                self.start_feeds.videos_loading = false;
                self.set_videos(videos);
                Task::none()
            }
            // Offline / markup change: keep whatever the on-disk cache seeded.
            StartPageMsg::VideosFetched(Err(error)) => {
                log::warn!("Start page videos: {error}");
                self.start_feeds.videos_loading = false;
                Task::none()
            }
            StartPageMsg::DiscussionsFetched(Ok(discussions)) => {
                self.start_feeds.discussions_loading = false;
                self.start_feeds.discussions = discussions;
                Task::none()
            }
            // Offline: keep the native cache (web leaves the panel empty).
            StartPageMsg::DiscussionsFetched(Err(error)) => {
                log::warn!("Start page discussions: {error}");
                self.start_feeds.discussions_loading = false;
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod title_bar_tests {
    use crate::ui::window::options::OptionsMsg;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::title_bar::TitleBarMsg;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        // As in the app, where the ribbon reads it from `title_bar::drawn`.
        app.ribbon.set_in_title_bar(app.draws_title_bar());
        app
    }

    #[test]
    fn the_window_frame_builds_under_a_dialog_and_maximized() {
        let mut app = app();
        for maximized in [true, false] {
            app.windows.main_maximized = maximized;
            std::hint::black_box(app.view_main());
            let _ = app.update_root(Message::Options(OptionsMsg::Open));
            std::hint::black_box(app.view_main());
            let _ = app.update_root(Message::Options(OptionsMsg::Close));
        }
        // The toolbar below the ribbon and the menus in the title bar.
        app.prefs.show_menu_bar = true;
        app.prefs.menu_bar_position = crate::app::settings::MenuBarPosition::TitleBar;
        let mut layout = app.ribbon.layout().clone();
        layout.qat_position = crate::ui::ribbon::QatPosition::BelowRibbon;
        app.ribbon.set_layout(layout);
        std::hint::black_box(app.view_main());
        // A clean screen with the menu bar keeps the title bar on top.
        app.clean_screen_saved.clean_screen = true;
        app.prefs.show_menu_bar = true;
        std::hint::black_box(app.view_main());
    }

    #[test]
    fn a_press_moves_the_window_on_its_first_move_only() {
        let mut app = app();
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Press));
        assert!(app.windows.title_bar_pressed);
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Move));
        assert!(!app.windows.title_bar_pressed, "the drag went to the system");
        // A press that ends, or leaves the bar, moves nothing later.
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Press));
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Release));
        assert!(!app.windows.title_bar_pressed);
    }

    #[test]
    fn the_maximize_button_follows_the_window() {
        let mut app = app();
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Maximized(false)));
        assert!(!app.windows.main_maximized);
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::ToggleMaximize));
        assert!(app.windows.main_maximized);
    }

    /// #6469: only the size while it was not maximized comes back, and only
    /// with the setting on.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_window_opens_as_it_was_left() {
        use crate::ui::messages::WindowMsg as W;
        use crate::ui::title_bar::TitleBarMsg as T;
        let mut app = app();
        assert!(app.current_config().main_window.is_none());
        let _ = app.update_root(Message::Options(OptionsMsg::RememberWindowChanged(true)));
        let _ = app.update_root(Message::Window(W::Resized(1100.0, 700.0)));
        let _ = app.update_root(Message::TitleBar(T::Maximized(false)));
        let _ = app.update_root(Message::Window(W::Resized(3000.0, 1200.0)));
        let _ = app.update_root(Message::TitleBar(T::Maximized(true)));
        let json = serde_json::to_string(&app.current_config()).unwrap();
        let open = |json: &str| {
            let mut next = OpenCADStudio::new_for_test();
            next.apply_config(serde_json::from_str(json).unwrap());
            (next.windows.main_maximized, next.windows.main_free.map(|free| (free.w, free.h)))
        };
        assert_eq!(open(&json), (true, Some((1100.0, 700.0))));
        let _ = app.update_root(Message::TitleBar(T::Maximized(false)));
        app.windows.main_free = app.windows.main_free.map(|free| crate::ui::dock::WindowPlacement { x: 20.0, y: 30.0, ..free });
        let _ = app.update_root(Message::Window(W::Resized(900.0, 600.0)));
        let _ = app.update_root(Message::TitleBar(T::Maximized(false)));
        assert_eq!(app.windows.main_free.map(|free| (free.x, free.y)), Some((20.0, 30.0)), "the place stays");
        let json = serde_json::to_string(&app.current_config()).unwrap();
        assert_eq!(open(&json), (false, Some((900.0, 600.0))));
        let _ = app.update_root(Message::Options(OptionsMsg::RememberWindowChanged(false)));
        assert_eq!(open(&serde_json::to_string(&app.current_config()).unwrap()), (true, None));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn detached_document_custom_title_bar_moves_maximizes_and_renders() {
        use crate::ui::messages::TabMsg;
        let mut app = app();
        let _ = app.update_root(Message::Tab(TabMsg::New));
        let _ = app.update_root(Message::Tab(TabMsg::New));
        let tab_id = app.tabs[app.active_tab].id;
        let _ = app.update_root(Message::Tab(TabMsg::Detach(tab_id)));
        let doc_win = app.doc_window_id(tab_id).expect("detached doc window");

        assert!(app.os_window_view(doc_win).is_some());
        let _ = app.update_root(Message::DocWindowTitleBar(
            tab_id,
            TitleBarMsg::ToggleMaximize,
        ));
        assert!(app
            .windows
            .os_windows
            .iter()
            .find(|w| w.id == doc_win)
            .is_some_and(|w| w.maximized));
        assert!(app.os_window_view(doc_win).is_some());

        let _ = app.update_root(Message::DocWindowTitleBar(tab_id, TitleBarMsg::Press));
        assert!(app
            .windows
            .os_windows
            .iter()
            .find(|w| w.id == doc_win)
            .is_some_and(|w| w.title_bar_pressed));
        let _ = app.update_root(Message::DocWindowTitleBar(tab_id, TitleBarMsg::Move));
        assert!(app
            .windows
            .os_windows
            .iter()
            .find(|w| w.id == doc_win)
            .is_some_and(|w| !w.title_bar_pressed));
        crate::app::tool_windows::unregister_document_window(doc_win);
    }
}
