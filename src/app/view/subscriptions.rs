//! What the application listens to while it runs.

use super::events::{hatch_pattern_key_event, shortcut_capture_key_event, window_event};
use super::*;

/// `iced::time::every`, except on the web, where each period rides its own
/// `setInterval`: iced's wasm `every` shares wasmtimer's one driver, which
/// stops for good once enough of its armed timeouts were replaced, and with
/// it the control poll that carries the embed bridge, web automation and
/// drop-open — a few seconds after load (#1775, #3882).
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn every(period: std::time::Duration) -> Subscription<iced::time::Instant> {
    iced::time::every(period)
}

#[cfg(target_arch = "wasm32")]
pub(in crate::app) fn every(period: std::time::Duration) -> Subscription<()> {
    Subscription::run_with(period, |period| {
        use iced::futures::StreamExt;
        use wasm_bindgen::{closure::Closure, JsCast};

        struct Interval {
            id: Option<i32>,
            _tick: Closure<dyn FnMut()>,
        }
        impl Drop for Interval {
            fn drop(&mut self) {
                if let (Some(id), Some(window)) = (self.id, web_sys::window()) {
                    window.clear_interval_with_handle(id);
                }
            }
        }

        let (sender, ticks) = iced::futures::channel::mpsc::unbounded();
        let tick = Closure::<dyn FnMut()>::new(move || {
            let _ = sender.unbounded_send(());
        });
        let millis = i32::try_from(period.as_millis()).unwrap_or(i32::MAX);
        let id = web_sys::window().and_then(|window| {
            window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    tick.as_ref().unchecked_ref(),
                    millis,
                )
                .ok()
        });
        // The interval lives as long as the stream iced holds.
        let interval = Interval { id, _tick: tick };
        ticks.map(move |()| {
            let _ = &interval;
        })
    })
}

/// Desktop UI-font changes while running. Linux listens for the Settings
/// portal's `SettingChanged` (no portal: restart to apply). Windows exposes no
/// change notification through iced, but the metrics read is a cheap system
/// call, so it is polled. macOS has no user-adjustable UI font, and the web
/// build follows the font it loads for the UI language.
fn ui_font_changes() -> Subscription<Message> {
    #[cfg(target_os = "linux")]
    return Subscription::run(crate::sys::ui_font::change_signals)
        .map(|()| Message::Platform(PlatformMsg::UiFontSettingsChanged));
    #[cfg(target_os = "windows")]
    return every(std::time::Duration::from_secs(2))
        .map(|_| Message::Platform(PlatformMsg::UiFontSettingsChanged));
    #[allow(unreachable_code)]
    Subscription::none()
}

fn terminate_requests() -> Subscription<Message> {
    #[cfg(unix)]
    return Subscription::run(crate::sys::terminate_requests).map(|()| Message::Terminate);
    #[allow(unreachable_code)]
    Subscription::none()
}

#[cfg(target_os = "android")]
fn android_open_worker() -> impl iced::futures::Stream<Item = std::path::PathBuf> {
    iced::stream::channel(
        32,
        |mut sender: iced::futures::channel::mpsc::Sender<std::path::PathBuf>| async move {
            std::thread::spawn(move || loop {
                while let Some(path) = rfd_android::take_pending_open() {
                    if sender.try_send(path).is_err_and(|e| e.is_disconnected()) {
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            });
            iced::futures::future::pending::<()>().await;
        },
    )
}

impl OpenCADStudio {
    pub fn subscription(&self) -> Subscription<Message> {
        use iced::event;
        // While a column divider is dragged, a release anywhere ends it: the
        // capture layers only hear a release over their own window, and one
        // past the edge of a pallet's window of its own left the column
        // following the pointer until the next click.
        let column_drag_release = if matches!(
            self.dock_ui.dock_drag,
            Some(
                crate::ui::dock::DockDrag::LayerColumn(_)
                    | crate::ui::dock::DockDrag::WalkColumn(_)
            )
        ) {
            event::listen_with(|event, _, _| {
                use iced::mouse::{Button, Event as Mouse};
                match event {
                    iced::Event::Mouse(Mouse::ButtonReleased(Button::Left)) => {
                        Some(Message::Dock(crate::ui::dock::DockMsg::DragRelease))
                    }
                    _ => None,
                }
            })
        } else {
            Subscription::none()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let control = iced::Subscription::batch([
            crate::app::control::subscribe().map(|v0| Message::Control(ControlMsg::Request(v0))),
            // Loopback REST channel when launched with files + --http.
            crate::app::control::http_bridge::subscribe().map(|v0| Message::Control(ControlMsg::Request(v0))),
        ]);
        #[cfg(target_arch = "wasm32")]
        let control = every(std::time::Duration::from_millis(50))
            .map(|_| Message::Platform(PlatformMsg::PollWebControl));
        // The ends of the point cloud reads that the drawing starts (the
        // web build reads in place).
        #[cfg(not(target_arch = "wasm32"))]
        let point_cloud_reads = Subscription::run(crate::scene::model::point_cloud::read_results)
            .map(|v0| Message::Background(BackgroundMsg::PointCloudRead(v0)));
        #[cfg(target_arch = "wasm32")]
        let point_cloud_reads = Subscription::none();
        crate::input::activation::watch_presses();
        Subscription::batch([
            self.device_events(),
            control,
            column_drag_release,
            point_cloud_reads,
            self.pointer_ticks(),
            self.plugin_ticks(),
            self.drawing_ticks(),
            self.panel_ticks(),
            self.background_polls(),
            self.key_events(),
            ui_font_changes(),
            terminate_requests(),
        ])
    }

    /// The space mouse, the trackpad and touch.
    fn device_events(&self) -> Subscription<Message> {
        use iced::event;
        Subscription::batch([
            if self.space_mouse.spacemouse.moving() && self.space_mouse.spacemouse_focused && !self.space_mouse.spacemouse_paused {
                crate::app::tool_windows::main_window_frames().map(|v0| Message::SpaceMouse(SpaceMouseMsg::Frame(v0)))
            } else {
                Subscription::none()
            },
            self.space_mouse.spacemouse
                .subscription()
                .map(|_| Message::SpaceMouse(SpaceMouseMsg::Wake)),
            crate::input::trackpad::subscription().map(|v0| Message::Gesture(GestureMsg::TrackpadPinch(v0))),
            event::listen_with(|event, _, id| match event {
                iced::Event::Touch(touch) => Some(Message::Gesture(GestureMsg::Touch(touch))),
                iced::Event::Window(window::Event::Focused) => {
                    Some(Message::SpaceMouse(SpaceMouseMsg::Focus(id, true)))
                }
                iced::Event::Window(window::Event::Unfocused) => {
                    Some(Message::SpaceMouse(SpaceMouseMsg::Focus(id, false)))
                }
                _ => None,
            }),
        ])
    }

    /// Ticks that follow the pointer and the command line.
    fn pointer_ticks(&self) -> Subscription<Message> {
        // Only request per-frame ticks while something on screen is animating
        // (currently just the open-progress indicator). Without this gate the
        // app burned 2-3% CPU continuously redrawing an unchanged view.
        // See #18.
        #[cfg(not(target_arch = "wasm32"))]
        let saving = self.tabs.iter().any(|tab| self.manual_save_running(tab.id));
        #[cfg(target_arch = "wasm32")]
        let saving = false;
        let needs_frames = saving
            || self
                .file_jobs
                .opening
                .as_ref()
                .is_some_and(|progress| progress.recovery_error.is_none());
        let frames = if needs_frames {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else {
            Subscription::none()
        };
        // A history line above the command line shows whole until its fade
        // time is up and then goes: one wake just after that moment redraws
        // it. Asking for every frame of the wait kept a core busy for
        // COMMANDLINEFADETIME after each command, a layout switch or an open.
        // The wait is rounded up to whole 100 ms, so the timer is not made
        // anew on every message (the web's is an interval of its own). The
        // suggestions still follow a pause in the typing frame by frame.
        let history_tick = if self.input_search_pending() {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else if let Some(left) = self.command_line.next_history_expiry() {
            let steps = u64::try_from(left.as_millis() / 100).unwrap_or(u64::MAX - 1) + 1;
            every(std::time::Duration::from_millis(steps.saturating_mul(100)))
                .map(|_| Message::Tick(iced::time::Instant::now()))
        } else {
            Subscription::none()
        };
        // Resume scene construction after the notice redraw.
        let layout_settle = if self.layout_ui.layout_settling {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Layout(LayoutMsg::Settled))
        } else {
            Subscription::none()
        };
        // While the cursor sits over a grip, request animation frames
        // so the multi-functional popup opens even when the user keeps
        // the mouse perfectly still — `ViewportMove` alone would never
        // fire again. Auto-stops once the hover clears or the popup is
        // already open.
        let grip_dwell = if self.grip_edit.grip_hover.is_some() && self.grip_edit.grip_popup.is_none() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Grip(GripMsg::DwellTick))
        } else {
            Subscription::none()
        };
        // While a rollover pick is queued, drive ticks so it fires the
        // moment the cursor has been still for the dwell window — without
        // this `ViewportMove` alone never re-fires once the user stops.
        let hover_dwell = if self.hover_dwell_needs_frame() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::HoverDwellTick))
        } else {
            Subscription::none()
        };
        let snap_dwell = if self.grip_otrack_deadline().is_some() {
            every(std::time::Duration::from_millis(50)).map(|_| Message::Snap(SnapMsg::DwellTick))
        } else if self
            .snap_ui.snap_dwell
            .as_ref()
            .is_some_and(|dwell| !dwell.snap_resolved || dwell.preview_dirty)
        {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Snap(SnapMsg::DwellTick))
        } else {
            Subscription::none()
        };
        // A withheld move may be the last one: the pointer can stop, and then
        // no further move arrives to answer it. Drive frames until it is.
        let move_coalesce = if self.pointer_pulses.move_owed.is_some() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::MoveCoalesceTick))
        } else {
            Subscription::none()
        };
        let box_preview = if self.pointer_pulses.box_preview_pending.is_some() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::BoxPreviewTick))
        } else {
            Subscription::none()
        };
        Subscription::batch([
            frames,
            history_tick,
            layout_settle,
            grip_dwell,
            hover_dwell,
            snap_dwell,
            move_coalesce,
            box_preview,
        ])
    }

    /// Ticks a running plugin command waits for.
    fn plugin_ticks(&self) -> Subscription<Message> {
        // A plugin command waits for one frame that names it (#3650); a
        // window that draws none must not hold it. After such a window the
        // first frame it draws again makes the next command wait again.
        let plugin_frame_drawn = if self.plugins.plugin_frame.is_some() || self.plugins.plugin_frame_stalled {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Plugin(PluginMsg::FrameDrawn))
        } else {
            Subscription::none()
        };
        // The same for the plugins that were asked for their title blocks.
        #[cfg(not(target_arch = "wasm32"))]
        let sheet_setups = if self.sheet_setups_asked() {
            every(crate::app::plugin_run::CHECK_EVERY)
                .map(|_| Message::Plugin(PluginMsg::SheetSetupsWake))
        } else {
            Subscription::none()
        };
        #[cfg(target_arch = "wasm32")]
        let sheet_setups = Subscription::none();
        let plugin_frame = if self.plugins.plugin_frame.is_some() {
            every(crate::app::plugin_frame::FRAME_TIMEOUT)
                .map(|_| Message::Plugin(PluginMsg::FrameTimeout))
        } else if self.plugin_running() {
            // A command beside the window wakes it whenever its plugin sends
            // something; the interval checks its deadline when it is silent.
            every(crate::app::plugin_run::CHECK_EVERY).map(|_| Message::Plugin(PluginMsg::RunWake))
        } else {
            Subscription::none()
        };
        Subscription::batch([
            plugin_frame_drawn,
            sheet_setups,
            plugin_frame,
        ])
    }

    /// Ticks that finish what the drawing still has to show.
    fn drawing_ticks(&self) -> Subscription<Message> {
        // Background jobs show a status-bar pill once they have run a while;
        // nothing else redraws a quiet window, so wake it until they end.
        let jobs_pulse = if crate::app::background_jobs::global().any_running() {
            every(crate::app::background_jobs::PULSE_EVERY)
                .map(|_| Message::Background(BackgroundMsg::JobsPulse))
        } else {
            Subscription::none()
        };
        let live_map_look = self.live_map_look();
        // A deferred Properties rebuild (huge selection commit) runs on the
        // next frame instead of blocking the click that committed it.
        let properties_refresh = if self.pointer_pulses.properties_refresh_pending.is_some() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::PropertiesRefreshTick))
        } else {
            Subscription::none()
        };
        let qselect_input = if self.dialogs.qselect_input_pending {
            crate::app::tool_windows::main_window_frames()
                .map(|_| Message::FramePulse(FramePulseMsg::QSelectInputTick))
        } else {
            Subscription::none()
        };
        // Interaction LOD: while the view is (or just was) navigating, keep
        // requesting frames a little past the settle point. Panning itself is
        // driven by input events, but once the cursor stops no event would fire
        // the one full-quality frame that re-renders hatches — this tick does,
        // then the scene-render cache holds it and the subscription auto-stops.
        // Underlay rasters follow the zoom once it settles; tick until then.
        let nav_settle = if self.tabs[self.active_tab].scene.underlay_resolution_stale()
            || self.tabs[self.active_tab].scene.reseed_waits()
        {
            // A still view requests no frames; a timer lets the rasters catch up.
            every(std::time::Duration::from_millis(50))
                .map(|_| Message::Tick(iced::time::Instant::now()))
        } else if self.tabs[self.active_tab].scene.is_settling() {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else if crate::scene::pipeline::wire_lod::levels_pending()
            || crate::scene::pipeline::silhouettes_pending()
            || self.tabs[self.active_tab].scene.walks_pending()
            || self.tabs[self.active_tab].scene.geometry_settling()
        {
            // A level of detail built off the render path lands while the
            // view is still: a frame draws it.
            every(std::time::Duration::from_millis(50))
                .map(|_| Message::Tick(iced::time::Instant::now()))
        } else {
            Subscription::none()
        };
        // Graphics verdict: a device appears inside the first frame and a
        // dropped scene shows up as draws without one, but neither arrives
        // as a message. Tick until the verdict is in — one frame on a
        // working GPU, two seconds of them on none — then stop. The Start page draws no
        // viewport, so there is nothing to learn there.
        let gpu_probe = if matches!(self.gpu.gpu_status, crate::scene::pipeline::GpuStatus::Unknown)
            && !self.tabs[self.active_tab].is_start
        {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else {
            Subscription::none()
        };
        // A compositor that delivers no frame (an occluded or throttled
        // window) must not hold the save: a timer goes ahead without it.
        let thumbnail_capture = if self.thumbnail_capture_clean {
            Subscription::batch([
                crate::app::tool_windows::main_window_frames()
                    .map(|_| Message::ThumbnailCapture(ThumbnailCaptureMsg::Frame)),
                every(std::time::Duration::from_millis(300))
                    .map(|_| Message::ThumbnailCapture(ThumbnailCaptureMsg::Frame)),
            ])
        } else {
            Subscription::none()
        };
        // C11: park a `capture` request until the window draws another frame;
        // a timer fallback prevents a request from hanging when no redraw is
        // pending.
        let capture_frame = if self.control.capture_frame_pending {
            Subscription::batch([
                crate::app::tool_windows::main_window_frames()
                    .map(|_| Message::Control(ControlMsg::CaptureFrame { redrew: true })),
                every(std::time::Duration::from_millis(50))
                    .map(|_| Message::Control(ControlMsg::CaptureFrame { redrew: false })),
            ])
        } else {
            Subscription::none()
        };
        Subscription::batch([
            jobs_pulse,
            live_map_look,
            properties_refresh,
            qselect_input,
            nav_settle,
            gpu_probe,
            thumbnail_capture,
            capture_frame,
        ])
    }

    /// Ticks of the ribbon, the pallets and the periodic checks.
    fn panel_ticks(&self) -> Subscription<Message> {
        // Blink the MText preview caret while the editor is open.
        let caret_blink = if self.mtext_editor.is_some() {
            every(std::time::Duration::from_millis(530))
                .map(|_| Message::MText(MTextMsg::CaretBlink))
        } else {
            Subscription::none()
        };
        // Expire the QuickCalc status message ("Copied 870").
        let quick_calc_flash = if self.palettes.quick_calc.flash.is_some() {
            every(crate::ui::window::quick_calc::QuickCalcPalette::flash_interval())
                .map(|_| {
                    Message::QuickCalc(crate::ui::window::quick_calc::QuickCalcMsg::FlashExpired)
                })
        } else {
            Subscription::none()
        };
        // Drain the Assistant's connection while it is open or working.
        let assistant_poll = match self.palettes.assistant.poll_interval() {
            Some(period) => every(period).map(|_| {
                Message::Assistant(crate::ui::window::assistant::AssistantMsg::Poll)
            }),
            None => Subscription::none(),
        };
        // Open or close a ribbon popup or slide-out after its delay.
        let ribbon_minimize = if self.ribbon.wants_tick() {
            every(std::time::Duration::from_millis(50)).map(|_| Message::Ribbon(RibbonMsg::Tick))
        } else {
            Subscription::none()
        };
        // A held flyout button opens its list after a moment.
        let flyout_hold = if self.toolbars_ui.hold.is_some() {
            every(std::time::Duration::from_millis(50))
                .map(|_| Message::Toolbars(crate::ui::toolbars::Msg::FlyoutTick))
        } else {
            Subscription::none()
        };
        // Turns the Plugin Manager's spinners while a download or a release
        // check runs.
        let plugin_spinner = if self.plugins.plugin_installing.is_empty()
            && self.plugins.plugin_releases_loading.is_empty()
        {
            Subscription::none()
        } else {
            every(std::time::Duration::from_millis(50)).map(|_| Message::Noop)
        };
        // Embedded documents open in their own program are looked at for a save.
        let ole_edits = if self.ole_edits.is_empty() {
            Subscription::none()
        } else {
            every(std::time::Duration::from_secs(1)).map(|_| Message::Background(BackgroundMsg::OleEditPoll))
        };
        // Attached references changed on disk are reported (XREFNOTIFY).
        let xref_notify = if self.prefs.xref_notify > 0
            && self.tabs.iter().any(|tab| !tab.xref_stat_cache.0.is_empty())
        {
            every(std::time::Duration::from_secs(
                u64::from(self.prefs.xref_notify_minutes.max(1)) * 60,
            ))
            .map(|_| Message::Background(BackgroundMsg::XrefNotifyPoll))
        } else {
            Subscription::none()
        };
        // Web: poll for per-script fonts that a drawing's text needs but hasn't
        // fetched yet. Cheap — `PollWebFonts` is a no-op when nothing is
        // pending. Native has system fonts, so no polling. (#141)
        #[cfg(target_arch = "wasm32")]
        let web_fonts =
            every(std::time::Duration::from_millis(300)).map(|_| Message::Platform(PlatformMsg::PollWebFonts));
        #[cfg(not(target_arch = "wasm32"))]
        let web_fonts = Subscription::none();
        // Periodic autosave (SAVETIME): a `.sv$` recovery copy beside the file
        // on native, an OPFS snapshot on web. SAVETIME is the interval in
        // minutes; 0 disables it. The web build checks the deadline from the
        // `PollWebFonts` tick instead: a long `time::every` there stalls every
        // other timer for its whole period (#1775).
        let autosave = if self.prefs.savetime_min > 0 && cfg!(not(target_arch = "wasm32")) {
            every(std::time::Duration::from_secs(
                self.prefs.savetime_min as u64 * 60,
            ))
            .map(|_| Message::AutoSave)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            caret_blink,
            quick_calc_flash,
            assistant_poll,
            ribbon_minimize,
            flyout_hold,
            plugin_spinner,
            ole_edits,
            xref_notify,
            web_fonts,
            autosave,
        ])
    }

    /// Work handed over from outside the window: plugins, sheet sets, a second launch.
    fn background_polls(&self) -> Subscription<Message> {
        // An iced message redraws the window even if the queue was empty, so
        // idle V4 runners only send a drain message when their reader or
        // output pump signals.
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_drain = if crate::plugin::external::with_manager(|mgr| !mgr.ids().is_empty()) {
            if self.plugins.plugin_restart_pending
                || crate::plugin::external::with_manager(|mgr| mgr.has_legacy_runners())
            {
                // Wait for dialogs/commands to finish before a language
                // restart, and keep checking liveness for legacy runners.
                let interval = if self.plugins.plugin_dialog_state.is_some() {
                    std::time::Duration::from_millis(25)
                } else {
                    std::time::Duration::from_millis(100)
                };
                every(interval).map(|_| Message::Platform(PlatformMsg::DrainPluginRequests))
            } else {
                Subscription::run(crate::app::plugin_work::turns)
                    .map(|()| Message::Platform(PlatformMsg::DrainPluginRequests))
            }
        } else {
            Subscription::none()
        };
        #[cfg(target_arch = "wasm32")]
        let plugin_drain = Subscription::none();
        // While a sheet set is open: it reloads when its .dst changes on disk.
        #[cfg(not(target_arch = "wasm32"))]
        let sheet_set_poll = if self.sheet_sets.sheet_set.sets.is_empty() {
            Subscription::none()
        } else {
            every(std::time::Duration::from_secs(1))
                .map(|_| Message::SheetSet(crate::ui::window::sheet_set::SheetSetMsg::Poll))
        };
        #[cfg(target_arch = "wasm32")]
        let sheet_set_poll = Subscription::none();
        // Drawings handed over by a second launch (single instance) on desktop,
        // or by Android ACTION_VIEW / ACTION_SEND intents on Android.
        #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
        let single_instance = crate::io::single_instance::subscribe().map(|v0| Message::FileOpen(FileOpenMsg::OpenExternal(v0)));
        #[cfg(target_os = "android")]
        let single_instance = Subscription::run(android_open_worker).map(|v0| Message::FileOpen(FileOpenMsg::OpenExternal(v0)));
        #[cfg(target_arch = "wasm32")]
        let single_instance = Subscription::none();
        Subscription::batch([
            plugin_drain,
            sheet_set_poll,
            single_instance,
        ])
    }

    /// Keys and the pointer, as the open editors want them.
    fn key_events(&self) -> Subscription<Message> {
        use iced::event;
        let hatch_pattern_keys = if self.tabs[self.active_tab]
            .properties
            .hatch_pattern_picker_open
            || self.palettes.graphic_attributes.hatch_editor.is_some()
        {
            event::listen_with(hatch_pattern_key_event)
        } else if self.rollover_picks_pattern() {
            event::listen_with(|event, status, window| match hatch_pattern_key_event(event, status, window)? {
                Message::Prop(msg) => Some(Message::Rollover(crate::ui::properties::RolloverMsg::Row(msg))),
                other => Some(other),
            })
        } else {
            Subscription::none()
        };
        // While a shortcut-editor Key cell is armed for capture, a dedicated
        // listener records the pressed combination and swallows every other
        // key so captured shortcuts do not run in the drawing.
        let keyboard_events = if self.shortcut_editor.shortcut_capture_row.is_some() {
            event::listen_with(shortcut_capture_key_event)
        } else {
            event::listen_with(window_event)
        };
        Subscription::batch([
            hatch_pattern_keys,
            keyboard_events,
        ])
    }
}
