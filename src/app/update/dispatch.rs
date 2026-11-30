use super::*;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::window::attribute_editor::AttrMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::window::layer_translator::LayerTranslatorMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::block_definition::BlockDefMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::style::textstyle::TextStyleMsg;
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use crate::ui::window::annotation_data::DataLinkMsg;
use crate::ui::window::auto_constrain_settings::AutoConstrainMsg;
use crate::ui::style::anno_object_scale::AnnoObjectMsg;
use crate::ui::window::missing_fonts::MissingFontsMsg;
use crate::ui::window::named_parameters::NamedParametersMsg;
use crate::ui::style::style_manager::StyleImportMsg;

impl OpenCADStudio {
    pub(in crate::app) fn update_inner(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::SpaceMouseWake => self.on_spacemouse_wake(),
            Message::TrackpadPinch(magnification) => self.on_pinch_zoom(magnification),
            Message::Touch(event) => self.on_touch(event),
            Message::SpaceMouseFrame(time) => {
                self.spacemouse
                    .frame(time.saturating_duration_since(self.start).as_secs_f64() * 1000.);
                Task::none()
            }
            Message::SpaceMouseFocus(id, focused) => {
                #[cfg(not(target_arch = "wasm32"))]
                let float = {
                    if focused {
                        self.focused_window = Some(id);
                    } else if self.focused_window == Some(id) {
                        self.focused_window = None;
                    }
                    // Moving between the app's own windows sends Unfocused then
                    // Focused, so they end up floating again.
                    crate::app::tool_windows::float_os_windows(
                        &self.os_windows,
                        focused,
                        self.focused_window,
                    )
                };
                #[cfg(target_arch = "wasm32")]
                let float = Task::none();
                if Some(id) == self.main_window {
                    self.spacemouse_focused = focused;
                    if !focused {
                        self.release_pointer_navigation();
                    }
                }
                // Key tips close when the window loses focus, and an Alt
                // held while it left or arrived (Alt+Tab, window activation)
                // no longer counts as a lone tap.
                crate::ui::ribbon::keytip_note_focus_changed();
                if !focused && self.ribbon.keytips_active() {
                    return Task::batch([float, self.hide_keytips()]);
                }
                float
            }
            Message::SpaceMouseEnabled(enabled) => {
                self.spacemouse_preferences.enabled = enabled;
                Task::none()
            }
            Message::SpaceMouseMode(mode) => {
                self.spacemouse_preferences.mode = mode;
                Task::none()
            }
            Message::SpaceMousePanSpeed(speed) => {
                self.spacemouse_preferences.pan_speed = speed.clamp(10, 300);
                Task::none()
            }
            Message::SpaceMousePanReversed(reversed) => {
                self.spacemouse_preferences.pan_reversed = reversed;
                Task::none()
            }
            Message::SpaceMousePause => {
                self.spacemouse_paused = !self.spacemouse_paused;
                Task::none()
            }
            Message::SpaceMousePreferences => {
                self.open_spacemouse_preferences();
                Task::none()
            }
            Message::SpaceMouseDriverSettings => self.open_spacemouse_driver_settings(),
            Message::SpaceMouseDetails => {
                self.spacemouse_details = !self.spacemouse_details;
                Task::none()
            }
            Message::ControlRequest(envelope) => {
                // Mirror the automation trail into the message list so the
                // person at the screen can review what clients asked and
                // where it failed — the JSON reply alone reaches only the
                // caller. High-frequency polls are traffic, not activity.
                let op = envelope.request["op"].as_str().unwrap_or("").to_owned();
                let (response, task) = self.control_request(envelope.request);
                if !matches!(
                    op.as_str(),
                    "" | "state" | "hello" | "operation" | "events" | "capabilities"
                ) {
                    if response["ok"] == false {
                        let code = response["code"].as_str().unwrap_or("failed");
                        let detail = response["error"].as_str().unwrap_or("");
                        self.command_line
                            .push_error(&format!("automation {op}: {code} — {detail}"));
                    } else if matches!(
                        response["status"].as_str(),
                        Some("completed" | "cancelled" | "waiting_input")
                    ) && !matches!(
                        op.as_str(),
                        // These already narrate themselves in richer lines.
                        "user_select" | "getpoint" | "cancel"
                    ) {
                        self.command_line.push_info(&format!(
                            "automation {op}: {}",
                            response["status"].as_str().unwrap_or("")
                        ));
                    }
                }
                envelope.reply.send(response);
                task
            }
            #[cfg(target_arch = "wasm32")]
            Message::PollWebControl => {
                let control = if let Some(request) = super::super::control::web_request() {
                    self.update(Message::ControlRequest(request))
                } else {
                    Task::none()
                };
                // Dragged-in drawings ride the same poll (#344): start one
                // only while the open slot is free — the same guard as a
                // desktop drop — and leave the rest queued, so a multi-file
                // drop opens sequentially without its own subscription.
                let dropped =
                    if self.opening.is_none() && !self.dialog_open(super::super::ModalKind::Recovery) {
                        crate::io::web_drop::take_dropped()
                            .map(|file| {
                                self.update(Message::WebFileDropped(
                                    file.name,
                                    file.bytes,
                                    file.restore_key,
                                    file.cache_recent,
                                ))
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
            #[cfg(not(target_arch = "wasm32"))]
            Message::PollWebControl => Task::none(),
            Message::ControlStep(id, message) => self.control_step(id, *message),
            Message::ControlTaskDone(id) => {
                self.control_task_done(&id);
                Task::none()
            }
            Message::ControlScreenshot(path, screenshot) => {
                self.control_screenshot(path, screenshot);
                Task::none()
            }
            Message::ControlOffscreenCaptureDone(result) => {
                self.control_offscreen_capture_done(result);
                Task::none()
            }
            Message::ControlCaptureFrame { redrew } => self.on_control_capture_frame(redrew),
            Message::Graph(message) => self.on_graph(message),
            Message::GraphFileRead(read) => self.finish_graph_file_read(*read),
            Message::GraphLoadRead(tab_id, generation, read) => {
                self.finish_control_graph_load(tab_id, generation, read)
            }

            Message::ControlToggle => {
                self.control.enabled = !self.control.enabled;
                self.control.start_enabled = self.control.enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::ControlCopySetup => {
                let (config, add_line) = mcp_client_setup();
                self.command_line
                    .push_info(crate::t!("MCP client setup copied to the clipboard").as_ref());
                for line in add_line.lines().chain(config.lines()) {
                    self.command_line.push_info(line);
                }
                crate::sys::clipboard_write(config)
            }
            // Drain plugin-to-host requests that arrived outside of a host call.
            // This runs on a periodic timer so long-lived plugin sessions such
            // as the Python REPL can mutate the document without requiring a
            // user-generated message. Desktop only.
            #[cfg(not(target_arch = "wasm32"))]
            Message::DrainPluginRequests => {
                for tab in 0..self.tabs.len() {
                    let mut host = crate::app::plugin_host::HostSession::new(self, tab);
                    crate::plugin::external::with_manager(|mgr| {
                        mgr.drain_requests(&mut host, &mut |_| {});
                    });
                }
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
                Task::none()
            }

            // Web: fetch every script queued by startup language selection or
            // drawing text discovery. Each script has one shared store entry.
            Message::PollWebFonts => {
                #[cfg(target_arch = "wasm32")]
                let autosave =
                    if !crate::io::host_bridge::is_embed_mode() && web_autosave_due(self.savetime_min) {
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
                            Message::WebFontLoaded(script, res)
                        })
                    })),
                )
            }

            // Web: a per-script font arrived. The same bytes feed drawing text,
            // the UI renderer, and the navigation-cube label atlas.
            Message::WebFontLoaded(script, res) => {
                match res {
                    Ok(bytes) => {
                        crate::scene::text::web_font::insert(script, Some(bytes));
                        crate::scene::text::ttf_glyph::clear_fallback_cache();
                        for tab in self.tabs.iter_mut() {
                            tab.scene.invalidate_text_geometry_dependencies();
                        }
                        return Task::done(Message::ApplyWebFont(script));
                    }
                    Err(e) => {
                        crate::scene::text::web_font::insert(script, None);
                        self.command_line
                            .push_error(crate::tf!("Font load failed ({script:?}): {e}").as_ref());
                    }
                }
                Task::none()
            }

            Message::ApplyWebFont(script) => {
                let Some(bytes) = crate::scene::text::web_font::loaded(script) else {
                    return Task::none();
                };
                iced::font::load((*bytes).clone()).map(move |result| {
                    Message::WebUiFontLoaded(script, result.map_err(|error| format!("{error:?}")))
                })
            }

            Message::WebUiFontLoaded(script, result) => {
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

            #[cfg(not(target_arch = "wasm32"))]
            Message::UiFontSettingsChanged => Task::perform(
                async { crate::sys::ui_font::detect() },
                Message::UiFontDetected,
            ),
            #[cfg(target_arch = "wasm32")]
            Message::UiFontSettingsChanged => Task::none(),

            // Re-setting the defaults recreates the renderers and lays out
            // every window again with the remapped sans-serif family.
            #[cfg(not(target_arch = "wasm32"))]
            Message::UiFontDetected(system) => {
                if crate::sys::ui_font::apply(system.as_ref()) {
                    iced::font::set_defaults(iced::Font::DEFAULT, 16.0)
                } else {
                    Task::none()
                }
            }
            #[cfg(target_arch = "wasm32")]
            Message::UiFontDetected(_) => Task::none(),

            Message::Tick(t) => self.on_tick(t),

            Message::OpenFile => self.on_open_file(),

            Message::OpenPathPicked(None) => Task::none(),

            Message::OpenUrl(url) => crate::sys::open_url(&url, self.main_window),

            Message::StartSectionSelect(section) => {
                self.start_section = section;
                self.save_config();
                Task::none()
            }

            Message::ScrollLayoutTabs(dx) => iced::widget::operation::scroll_by(
                iced::advanced::widget::Id::new(crate::ui::statusbar::LAYOUT_TABS_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset { x: dx, y: 0.0 },
            ),

            Message::OpenRecent(path) => {
                // Opened from the application menu, which closes.
                self.ribbon.close_app_menu();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // Recents are read from disk every save → the path may be
                    // stale. Skip silently if the file no longer exists; the
                    // entry stays in the list so the user can clean it up.
                    match std::fs::metadata(&path) {
                        Ok(m) => self.update(Message::OpenPathPicked(Some((path, m.len())))),
                        Err(_) => {
                            self.command_line.push_error(
                                crate::tf!("Recent file no longer exists: {}", path.display())
                                    .as_ref(),
                            );
                            Task::none()
                        }
                    }
                }

                #[cfg(target_arch = "wasm32")]
                {
                    if let Some(idx) = self.tab_showing(&path) {
                        return self.update(Message::TabSwitch(idx));
                    }
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    // The start page stays clickable under the open overlay,
                    // so a recent can race an in-flight open and clobber it
                    // (its WebFileOpened then fails the id check and the
                    // bytes are lost) — refuse like on_open_file does.
                    if self.opening.is_some() {
                        self.command_line
                            .push_info(crate::t!("An open is already in progress.").as_ref());
                        return Task::none();
                    }
                    let state = std::sync::Arc::new(crate::io::OpenProgressState::new(
                        crate::app::OPEN_PHASE_READING,
                    ));
                    let open_id = self.next_open_id();
                    self.opening = Some(crate::app::OpenProgress {
                        id: open_id,
                        name,
                        source_path: Some(path.clone()),
                        size_bytes: 0,
                        state: state.clone(),
                        started: Instant::now(),
                        recovery_error: None,
                        recovery_read_stats: None,
                        recovery_bytes: None,
                    });
                    Task::perform(crate::loader::open_recent_web(path, state), move |outcome| {
                        Message::WebFileOpened(open_id, outcome)
                    })
                }
            }

            Message::OpenExternal(path) => {
                // A second launch forwarded this drawing. Route it through
                // `OpenRecent` so the redirect and a cold start share one path:
                // it stats the file and reports a missing one visibly, instead
                // of a boot that appears to do nothing.
                //
                // Raising is best-effort and cannot be made reliable from here.
                // `gain_focus` reaches winit's `focus_window`, which on Wayland
                // has an empty body — it is `request_user_attention` that walks
                // the xdg-activation path, and it mints its token without a seat
                // serial, which a compositor may refuse to honour. So expect an
                // attention mark rather than a raise on Wayland; X11 does raise.
                // A real raise needs the activation token from the launching
                // process, and neither iced 0.14 nor winit 0.30 can apply one to
                // an existing window.
                let raise = match self.main_window {
                    Some(id) => Task::batch([
                        iced::window::gain_focus(id),
                        iced::window::request_user_attention(
                            id,
                            Some(iced::window::UserAttention::Critical),
                        ),
                    ]),
                    None => Task::none(),
                };
                if self.opening.is_some() || self.dialog_open(super::super::ModalKind::Recovery) {
                    self.pending_opens.push_back(path);
                    raise
                } else if let Some(idx) = self.tab_showing(&path) {
                    Task::batch([raise, self.update(Message::TabSwitch(idx))])
                } else {
                    Task::batch([raise, self.update(Message::OpenRecent(path))])
                }
            }

            Message::WebFieldPaste => {
                // The MText / inline-TEXT editors have their own web paste
                // paths — don't double-feed them.
                if self.mtext_editor.is_some() || self.text_inline.is_some() {
                    return self.on_paste_shortcut();
                }
                #[cfg(target_arch = "wasm32")]
                return Task::perform(
                    crate::sys::read_clipboard_text(),
                    Message::WebFieldPasteText,
                );
                #[cfg(not(target_arch = "wasm32"))]
                Task::none()
            }

            Message::WebFieldPasteText(text) => {
                #[cfg(target_arch = "wasm32")]
                if let Some(t) = &text {
                    crate::sys::synthesize_typing(t);
                }
                let _ = text;
                Task::none()
            }

            Message::WebFieldCopy => {
                // Walk the widget tree for the focused text input's visible
                // text. iced calls `text_input` then `focusable` back-to-back
                // on the same widget, so remembering the last text seen pairs
                // it with the focus check. (An empty field reports its
                // placeholder — that's iced's "visible text" contract.)
                use iced::advanced::widget::operation::{Focusable, Outcome, TextInput};
                use iced::advanced::widget::{Id, Operation};
                #[derive(Default)]
                struct FocusedText {
                    last_text: Option<String>,
                    found: Option<String>,
                }
                impl Operation<Option<String>> for FocusedText {
                    fn text_input(
                        &mut self,
                        _id: Option<&Id>,
                        _bounds: iced::Rectangle,
                        state: &mut dyn TextInput,
                    ) {
                        self.last_text = Some(state.text().to_owned());
                    }
                    fn focusable(
                        &mut self,
                        _id: Option<&Id>,
                        _bounds: iced::Rectangle,
                        state: &mut dyn Focusable,
                    ) {
                        let text = self.last_text.take();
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
                    .map(Message::WebFieldCopyText)
            }

            Message::WebFieldCopyText(text) => {
                #[cfg(target_arch = "wasm32")]
                if let Some(t) = &text {
                    if !t.is_empty() {
                        crate::sys::write_clipboard_text(t);
                    }
                }
                let _ = text;
                Task::none()
            }

            Message::SnapOverridePick(t) => {
                self.apply_snap_override(crate::snap::SnapOverrideKind::Mode(t));
                Task::none()
            }

            Message::SnapOverrideNone => {
                self.apply_snap_override(crate::snap::SnapOverrideKind::None);
                Task::none()
            }

            Message::SnapOverrideMtp | Message::SnapOverrideFrom => {
                let from = matches!(msg, Message::SnapOverrideFrom);
                self.snap_override_popup = None;
                self.tabs[self.active_tab]
                    .scene
                    .selection
                    .borrow_mut()
                    .menu
                    .close();
                // Same guard as typed MTP/M2P: point step, not entity pick.
                let i = self.active_tab;
                let allowed = self.tabs[i].active_cmd.as_ref().is_some_and(|c| {
                    (!c.input_kind().wants_text() || c.point_step_accepts_keywords())
                        && !c.needs_entity_pick()
                }) || (!from && self.grip_point_prompt(i));
                if allowed {
                    if from {
                        self.start_from_modifier(i);
                    } else {
                        self.start_mtp_modifier(i);
                    }
                } else {
                    self.command_line.push_info(
                        crate::t!(if from {
                            "FROM needs an active point prompt."
                        } else {
                            "MTP needs an active point prompt."
                        })
                        .as_ref(),
                    );
                }
                Task::none()
            }

            Message::SnapOverrideClose => {
                self.snap_override_popup = None;
                Task::none()
            }

            Message::FileDropped(path) => {
                // Desktop drag & drop (#344): accept the formats the Open
                // dialog accepts — a drop has no picker filter, so anything
                // else reports instead of failing silently in the parser.
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if ext == "scr" {
                    return self.dispatch_command(&format!("SCRIPT \"{}\"", path.display()));
                }
                if matches!(ext.as_str(), "svg" | "svgz") {
                    return self.dispatch_command(&format!("_SVGINFILE {}", path.display()));
                }
                // A picture is attached as IMAGEATTACH attaches it.
                if matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "webp" | "gif"
                ) {
                    return self.update(Message::ImagePickResult(crate::io::image_file_size(path)));
                }
                if !matches!(ext.as_str(), "dwg" | "dxf" | "bak" | "sv$")
                    && ocs_save::external_format(&ext).is_none()
                {
                    self.command_line.push_error(
                        crate::tf!("Unsupported file type: {}", path.display()).as_ref(),
                    );
                    return Task::none();
                }
                // A load or recovery report owns the open slot; queue another
                // drop until that state is acknowledged.
                if self.opening.is_some() || self.dialog_open(super::super::ModalKind::Recovery) {
                    self.pending_opens.push_back(path);
                    Task::none()
                } else if let Some(idx) = self.tab_showing(&path) {
                    self.update(Message::TabSwitch(idx))
                } else {
                    self.update(Message::OpenRecent(path))
                }
            }

            Message::RecentRemove(path) => {
                self.remove_recent(&path);
                Task::none()
            }

            Message::RecentTogglePin(path) => {
                self.toggle_recent_pin(&path);
                Task::none()
            }

            Message::SetRecentLimit(limit) => {
                self.set_recent_limit(limit);
                // Resync the input box to the clamped, applied value.
                self.recent_limit_input = self.recent_limit.to_string();
                Task::none()
            }

            Message::SetRecentView(view) => {
                self.recent_view = view;
                self.save_config();
                Task::none()
            }

            Message::RecentLimitInput(s) => {
                // Keep only digits while typing; applied on Enter (SetRecentLimit).
                self.recent_limit_input = s.chars().filter(|c| c.is_ascii_digit()).collect();
                Task::none()
            }

            Message::OpenPathPicked(Some((path, size_bytes))) => {
                // SDI 1: one drawing at a time, so the current one closes first.
                let i = self.active_tab;
                let sdi_close = if self.sdi && !self.tabs[i].is_start {
                    if self.tabs[i].dirty {
                        self.command_line.push_error(
                            crate::tf!(
                                "SDI: save or close \"{}\" before opening another drawing.",
                                self.tabs[i].tab_title
                            )
                            .as_ref(),
                        );
                        return Task::none();
                    }
                    self.on_tab_close(i)
                } else {
                    Task::none()
                };
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "unknown".into());
                let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    super::super::OPEN_PHASE_READING,
                ));
                let open_id = self.next_open_id();
                self.opening = Some(super::super::OpenProgress {
                    id: open_id,
                    name: name.clone(),
                    source_path: Some(path.clone()),
                    size_bytes,
                    state: progress.clone(),
                    started: Instant::now(),
                    recovery_error: None,
                    recovery_read_stats: None,
                    #[cfg(target_arch = "wasm32")]
                    recovery_bytes: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    fingerprint: crate::io::edit_lock::FileFingerprint::capture(&path).ok(),
                });
                let size_label = format_size(size_bytes);
                self.command_line
                    .push_info(crate::tf!("Opening \"{name}\" ({size_label})…").as_ref());
                let model_bg = self
                    .default_bg_color
                    .unwrap_or_else(|| self.model_space.resolve_model_bg(&self.active_theme));
                Task::batch([
                    sdi_close,
                    Task::perform(
                        crate::loader::open_path_with_phase(path, progress, model_bg),
                        move |result| Message::FileOpened(open_id, result),
                    ),
                ])
            }

            Message::OpenCancel => {
                #[cfg(target_arch = "wasm32")]
                crate::io::cancel_active_parse_workers();
                #[cfg(target_arch = "wasm32")]
                let cancelled_id = self.opening.as_ref().map(|opening| opening.id);
                if let Some(p) = self.opening.take() {
                    self.command_line
                        .push_info(crate::tf!("Open cancelled: \"{}\"", p.name).as_ref());
                }
                // A cancelled recovered open keeps its snapshot (re-offered
                // next boot — it is the only copy); the remaining queued
                // snapshots can still be offered this session. Match on the
                // open's id so cancelling an unrelated open leaves a pending
                // restore marker alone.
                #[cfg(target_arch = "wasm32")]
                if cancelled_id.is_some_and(|id| {
                    self.web_autosave_consumed
                        .as_ref()
                        .is_some_and(|(_, recorded)| *recorded == id)
                }) && self.web_autosave_consumed.take().is_some()
                {
                    self.queue_next_web_autosave_prompt();
                }
                self.drain_pending_open()
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebFileDropped(name, bytes, restore_key, cache_recent) => {
                // Bytes are already in hand (no picker round-trip), so this is
                // `on_open_file`'s web branch with the real name and size on
                // the overlay from the start. An open already in flight must
                // not be clobbered (its bytes are gone once dequeued), so the
                // entry goes back to the queue for the next poll tick.
                if self.opening.is_some() {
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
                    self.web_autosave_consumed = Some((key, open_id));
                }
                self.opening = Some(crate::app::OpenProgress {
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
                    move |outcome| Message::WebFileOpened(open_id, outcome),
                )
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebFileOpened(open_id, mut outcome) => {
                if self.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                // A crash-recovery open settling here: success deletes its
                // OPFS snapshot (the only copy, kept until now); a parse
                // failure keeps it for the next boot. Either way the next
                // queued snapshot can be offered again.
                if self
                    .web_autosave_consumed
                    .as_ref()
                    .is_some_and(|(_, recorded)| *recorded == open_id)
                {
                    if outcome.result.is_ok() {
                        self.web_autosave_opened(&outcome.name);
                    } else {
                        self.web_autosave_consumed = None;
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
                if let Some(opening) = self.opening.as_mut() {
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
                        move |(outcome, result)| Message::WebFileCached(open_id, outcome, result),
                    );
                }
                let recent_task = if outcome.record_recent && outcome.result.is_ok() {
                    self.push_recent(std::path::PathBuf::from(&outcome.name))
                } else {
                    Task::none()
                };
                let opened_task = self.update(Message::FileOpened(open_id, outcome.result));
                Task::batch([recent_task, opened_task])
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebFileCached(open_id, outcome, cache_result) => {
                if self.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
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
                let opened_task = self.update(Message::FileOpened(open_id, outcome.result));
                Task::batch([recent_task, opened_task])
            }

            Message::FileOpened(open_id, Ok((name, path, doc, caches, ifccad_session))) => {
                if self.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                #[cfg(target_arch = "wasm32")]
                let loaded_name = name.clone();
                let task = self.on_file_opened(name, path, doc, caches, ifccad_session);
                #[cfg(target_arch = "wasm32")]
                if crate::io::host_bridge::is_embed_mode() {
                    crate::io::host_bridge::emit_loaded(&loaded_name);
                    let dirty = self.tabs.get(self.active_tab).is_some_and(|tab| tab.dirty);
                    crate::io::host_bridge::emit_dirty(dirty);
                }
                // DXEVAL: an open compares the drawing's extraction tables.
                let task = match self.evaluate_extraction_tables(
                    self.active_tab,
                    crate::app::commands::extraction_eval::EVENT_OPEN,
                    None,
                ) {
                    Some(prompt) => Task::batch([task, prompt]),
                    None => task,
                };
                // Web: raster files dropped while this open was in flight
                // registered after its caches were built — re-resolve any
                // image the (possibly new) drawing references by name.
                #[cfg(target_arch = "wasm32")]
                {
                    let names = crate::scene::model::image_model::registered_image_names();
                    if !names.is_empty() {
                        for tab in self.tabs.iter_mut() {
                            tab.scene.resolve_registered_image_names(&names);
                        }
                    }
                }
                // Images in (or dropped alongside) the opened drawing that
                // exceeded the decode budget refused with a note; surface
                // them now that the open has settled — the entities
                // themselves show the broken-reference placeholder.
                for note in crate::scene::model::image_model::take_decode_refusals() {
                    self.command_line.push_error(&note);
                }
                task
            }

            Message::FileOpened(open_id, Err(e)) => {
                if self.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                #[cfg(target_arch = "wasm32")]
                if crate::io::host_bridge::is_embed_mode() {
                    crate::io::host_bridge::emit_error("open_failed", &e.message);
                }
                // An automation open has nobody to answer the recovery
                // prompt, so it takes the recovery read straight away, as a
                // headless read does.
                let controlled = crate::app::control::controlled_open_pending(self);
                if e.recovery_available {
                    if let Some(opening) = self.opening.as_mut() {
                        opening.recovery_error = Some(e.message);
                        opening.recovery_read_stats = e.read_stats;
                        if controlled {
                            return self.update(Message::RecoveryAttempt);
                        }
                        self.active_modal = Some(super::super::ModalKind::RecoveryPrompt);
                        return Task::none();
                    }
                }
                // If the user cancelled, the overlay was already cleared and
                // we suppress the noise.
                let opening = self.opening.take();
                if let Some(opening) = opening.filter(|_| e.message != "Cancelled") {
                    self.command_line
                        .push_error(crate::tf!("Open failed: {e}").as_ref());
                    let total_ms = opening.started.elapsed().as_millis() as u32;
                    let failure_phase = crate::io::open_phase_name(
                        opening
                            .state
                            .phase
                            .load(std::sync::atomic::Ordering::Acquire),
                    )
                    .to_string();
                    let mut report = crate::io::recovery::RecoveryReport::failed(
                        opening.source_path,
                        opening.name,
                        opening.size_bytes,
                        e.source_sha256,
                        e.read_stats,
                        failure_phase,
                        e.message,
                        total_ms,
                    );
                    report.persist(&crate::BUILD_INFO);
                    self.recovery_report = Some(report);
                    // The report modal holds the open queue; an automation
                    // client already has the error and must be able to open
                    // the next drawing.
                    if !controlled {
                        self.active_modal = Some(super::super::ModalKind::Recovery);
                        return Task::none();
                    }
                }
                // A drawing that fails to parse must not strand the ones queued
                // behind it.
                self.drain_pending_open()
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebRecentStored(result) => match result {
                Ok(path) => self.push_recent(path),
                Err(error) => {
                    self.command_line.push_error(
                        crate::tf!("Saved download, but recent copy could not be stored: {error}")
                            .as_ref(),
                    );
                    Task::none()
                }
            },

            // The `?file=` boot deep link settled. Queued bytes are drained by
            // the control poll's drop queue like any drop — nothing to say
            // until that open starts (or its parse error surfaces there).
            #[cfg(target_arch = "wasm32")]
            Message::WebLinkSettled(outcome) => {
                use crate::io::web_link::LinkOutcome;
                match outcome {
                    LinkOutcome::Queued => {}
                    LinkOutcome::Info(text) => self.command_line.push_info(&text),
                    LinkOutcome::Error(text) => self.command_line.push_error(&text),
                }
                Task::none()
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebAutosavesScanned(result) => self.on_web_autosaves_scanned(result),
            #[cfg(target_arch = "wasm32")]
            Message::WebAutosaveRestore => self.on_web_autosave_restore(),
            #[cfg(target_arch = "wasm32")]
            Message::WebAutosaveRestoreAll => self.on_web_autosave_restore_all(),
            #[cfg(target_arch = "wasm32")]
            Message::WebAutosaveDiscard => self.on_web_autosave_discard(),
            #[cfg(target_arch = "wasm32")]
            Message::WebAutosaveDefer => self.on_web_autosave_defer(),
            #[cfg(target_arch = "wasm32")]
            Message::WebAutosaveBytes(name, key, result) => {
                self.on_web_autosave_bytes(name, key, result)
            }
            #[cfg(target_arch = "wasm32")]
            Message::WebAutosaveSnapshotFinished(result) => self.on_web_autosave_finished(result),

            Message::ImagePick => {
                Task::perform(crate::io::pick_image_file(), Message::ImagePickResult)
            }

            Message::ImagePickResult(Ok((path, pw, ph))) => {
                use crate::command::CadCommand;
                use crate::modules::draw::draw::raster_image::ImageCommand;
                let path_str = path.to_string_lossy().into_owned();
                let short = std::path::Path::new(&path_str)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&path_str)
                    .to_string();
                self.command_line
                    .push_output(crate::tf!("IMAGE  \"{short}\": {pw}×{ph} px").as_ref());
                let cmd = ImageCommand::new(path_str, pw, ph);
                let i = self.active_tab;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                Task::none()
            }

            Message::ImagePickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGE: {e}").as_ref());
                }
                Task::none()
            }

            Message::ImageEmbedPick => Task::perform(
                crate::io::pick_embedded_image_file(),
                Message::ImageEmbedPickResult,
            ),

            Message::ImageEmbedPickResult(Ok(image)) => {
                use crate::command::CadCommand;
                use crate::modules::draw::draw::raster_image::ImageCommand;
                self.command_line.push_output(
                    crate::tf!(
                        "IMAGEEMBED  \"{name}\": {w}×{h} px (embedded)",
                        name = image.name.as_str(),
                        w = image.pixel_width,
                        h = image.pixel_height,
                    )
                    .as_ref(),
                );
                let cmd = ImageCommand::new_embedded(image);
                let i = self.active_tab;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                Task::none()
            }

            Message::InsertObjectResult(Ok(image)) => {
                use crate::command::CadCommand;
                let cmd =
                    crate::modules::draw::draw::raster_image::ImageCommand::new_embedded(image);
                let i = self.active_tab;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::OleEditPoll => self.poll_ole_edits(),
            #[cfg(not(target_arch = "wasm32"))]
            Message::OleEditRendered(tab, handle, result) => {
                self.on_ole_edit_rendered(tab, handle, result)
            }
            #[cfg(target_arch = "wasm32")]
            Message::OleEditPoll | Message::OleEditRendered(..) => Task::none(),
            Message::InsertObjectResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line.push_error(&format!("INSERTOBJ: {e}"));
                }
                Task::none()
            }
            Message::ImageEmbedPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGEEMBED: {e}").as_ref());
                }
                Task::none()
            }

            Message::MissingFonts(MissingFontsMsg::SourceChanged(url)) => {
                self.font_source_input = url;
                Task::none()
            }
            Message::MissingFonts(MissingFontsMsg::Download) => {
                if self.missing_fonts_downloading {
                    return Task::none();
                }
                // Remember the source across sessions — and across drawings.
                let source = self.font_source_input.trim().to_string();
                if self.font_source_url != source {
                    self.font_source_url = source.clone();
                    self.save_config();
                }
                let fonts = self.missing_fonts.clone().unwrap_or_default();
                if fonts.is_empty() {
                    return Task::none();
                }
                self.missing_fonts_downloading = true;
                Task::perform(
                    async move {
                        let source = crate::io::font_repo::FontSource::from_url(&source);
                        crate::io::font_repo::download_fonts(&fonts, &source)
                    },
                    |v0| Message::MissingFonts(MissingFontsMsg::Result(v0)),
                )
            }
            Message::MissingFonts(MissingFontsMsg::Dismiss) => {
                if self.missing_fonts_downloading {
                    return Task::none();
                }
                for name in self.missing_fonts.take().unwrap_or_default() {
                    self.suppressed_missing_fonts
                        .insert(crate::io::font_repo::font_key(&name));
                }
                self.missing_fonts_path = None;
                self.close_active_modal();
                // Later drawings list their missing fonts on the command line.
                if std::mem::take(&mut self.missing_fonts_silence) {
                    self.check_missing_fonts = false;
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            Message::MissingFonts(MissingFontsMsg::Silence(on)) => {
                self.missing_fonts_silence = on;
                Task::none()
            }
            Message::MissingFonts(MissingFontsMsg::Result(result)) => {
                self.missing_fonts_downloading = false;
                match result {
                    Ok(pairs) if pairs.is_empty() => {
                        let unavailable = self.missing_fonts.take().unwrap_or_default();
                        for name in &unavailable {
                            self.suppressed_missing_fonts
                                .insert(crate::io::font_repo::font_key(name));
                        }
                        self.missing_fonts_path = None;
                        self.close_active_modal();
                        self.command_line.push_warning(crate::t!(
                            "None of the requested fonts are available from the selected source. Substitute fonts remain active; this notice will not repeat during this session."
                        ).as_ref());
                    }
                    Ok(pairs) => {
                        let requested = self.missing_fonts.take().unwrap_or_default();
                        let downloaded: rustc_hash::FxHashSet<String> = pairs
                            .iter()
                            .map(|(name, _)| crate::io::font_repo::font_key(name))
                            .collect();
                        let unavailable: Vec<String> = requested
                            .into_iter()
                            .filter(|name| {
                                !downloaded.contains(&crate::io::font_repo::font_key(name))
                            })
                            .collect();
                        for name in &unavailable {
                            self.suppressed_missing_fonts
                                .insert(crate::io::font_repo::font_key(name));
                        }
                        for (name, path) in &pairs {
                            self.command_line.push_output(
                                crate::tf!(
                                    "FONT  Downloaded {name} → {path}",
                                    path = path.display()
                                )
                                .as_ref(),
                            );
                        }
                        if !unavailable.is_empty() {
                            self.command_line.push_info(crate::tf!(
                                "FONT  Not available from the selected source: {fonts}. Substitute fonts remain active.",
                                fonts = unavailable.join(", ")
                            ).as_ref());
                        }
                        // The downloaded files change glyph resolution for the
                        // whole drawing — reload it through the standard open
                        // pipeline so every wire is rebuilt with the real fonts.
                        let path = self.missing_fonts_path.take();
                        self.close_active_modal();
                        if let Some(path) = path {
                            return Task::done(Message::OpenExternal(path));
                        }
                        self.command_line.push_info(
                            crate::t!("Save and reopen the drawing to apply the new fonts.")
                                .as_ref(),
                        );
                    }
                    Err(e) => {
                        // Keep the prompt open: the user can correct a custom
                        // source or retry a transient network failure.
                        self.command_line
                            .push_error(crate::tf!("Font download failed: {e}").as_ref());
                    }
                }
                Task::none()
            }
            Message::PdfAttachPick => Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select PDF Underlay").as_ref())
                        .add_filter(crate::t!("PDF Files").as_ref(), &["pdf", "PDF"])
                        .pick_file()
                        .await;

                    match handle {
                        Some(h) => {
                            let path = crate::sys::handle_path(&h);
                            let bytes = std::sync::Arc::new(h.read().await);
                            Ok((path, bytes))
                        }
                        None => Err("Cancelled".to_string()),
                    }
                },
                Message::PdfAttachPickResult,
            ),

            Message::PdfAttachPickResult(Ok((path, bytes))) => {
                let path_str = path.to_string_lossy().into_owned();
                crate::scene::model::pdf_raster::register_source(&path_str, bytes);
                // Pages, placement and path type are chosen in the Attach
                // dialog; the definition is created with the underlay.
                self.open_pdf_attach_dialog(&path_str)
            }

            Message::PdfImportPick => Task::perform(
                async {
                    // A file named by automation comes back without the picker.
                    if let Some(path) = crate::sys::take_pdf_import_pick() {
                        return std::fs::read(&path)
                            .map(|bytes| (path, std::sync::Arc::new(bytes)))
                            .map_err(|e| e.to_string());
                    }
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select PDF File").as_ref())
                        .add_filter(crate::t!("PDF Files").as_ref(), &["pdf", "PDF"])
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => {
                            let path = crate::sys::handle_path(&h);
                            let bytes = std::sync::Arc::new(h.read().await);
                            Ok((path, bytes))
                        }
                        None => Err("Cancelled".to_string()),
                    }
                },
                Message::PdfImportPickResult,
            ),
            Message::PdfImportPickResult(Ok((path, bytes))) => {
                let path_str = path.to_string_lossy().into_owned();
                crate::scene::model::pdf_raster::register_source(&path_str, bytes);
                self.open_pdf_import_file(&path_str)
            }
            Message::PdfImportPickResult(Err(_)) => Task::none(),
            Message::PdfAttachPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("PDFATTACH: {e}").as_ref());
                }

                Task::none()
            }
            Message::XAttachPick => {
                // Web: the browser hands back bytes, not a path — read them,
                // register them name-keyed (so reloads and re-opens of the
                // host drawing re-resolve the xref in-session) and pre-parse
                // on the worker in one step. The returned name-only PathBuf
                // is what the native branch's `handle_path` yields there.
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::io::pick_and_register_xref_web(),
                        Message::XAttachPickResult,
                    )
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            let handle = crate::sys::file_dialog()
                                .set_title(crate::t!("Select External Reference File").as_ref())
                                .add_filter(
                                    crate::tr!("ifc2plan", "reference-files"),
                                    &["dwg", "dxf", "bak", "ifc", "DWG", "DXF", "BAK", "IFC"],
                                )
                                .add_filter(crate::t!("DWG Files").as_ref(), &["dwg", "DWG"])
                                .add_filter(crate::t!("DXF Files").as_ref(), &["dxf", "DXF"])
                                .add_filter("IFC (*.ifc)", &["ifc", "IFC"])
                                .add_filter(crate::t!("Backup Files").as_ref(), &["bak", "BAK"])
                                .pick_file()
                                .await;
                            match handle {
                                Some(h) => Ok(crate::sys::handle_path(&h)),
                                None => Err("Cancelled".to_string()),
                            }
                        },
                        Message::XAttachPickResult,
                    )
                }
            }

            Message::XAttachPickResult(Ok(path)) => self.open_xref_attach_dialog(path),
            message @ (Message::AttachPick
            | Message::UnderlayAttachPick(_)
            | Message::PointCloudAttachPick
            | Message::AttachPickResult(_)
            | Message::Xref(XrefMsg::Attach(_))
            | Message::Xref(XrefMsg::AttachBrowseResult(_))) => self.update_xref_attach(message),

            Message::XAttachPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("XATTACH: {e}").as_ref());
                }
                Task::none()
            }
            Message::Wblock(msg) => self.update_wblock(msg),

            // -WBLOCK with FILEDIA 1: the file came from the dialog, the
            // command line asks for the rest.

            // Web WBLOCK completion: the download is the only artifact of
            // the save — fire it even if the source tab was closed while
            // serialization ran — then reuse the WblockWriteFinished
            // bookkeeping for the command-line report.
            #[cfg(target_arch = "wasm32")]
            Message::WebWblockSerialized {
                block_name,
                path,
                filename,
                result,
            } => {
                if let Ok(bytes) = &result {
                    crate::sys::download_bytes(&filename, bytes);
                }
                self.update(Message::Wblock(WblockMsg::WriteFinished(
                    block_name,
                    path,
                    result.map(|_| ()),
                )))
            }

            Message::TableInsertStyle(value) => self.on_table_insert_style(value),
            Message::TableInsertManageStyles => {
                let task = self.update(Message::TableStyle(TableStyleMsg::DialogOpen));
                self.tablestyle_parent_table = true;
                task
            }
            Message::TableInsertField(field) => self.on_table_insert_field(field),
            Message::TableInsertApply => self.on_table_insert_apply(),
            Message::DataLink(DataLinkMsg::ManagerOpen) => {
                let from_table = self.active_modal == Some(super::super::ModalKind::InsertTable);
                self.open_data_link_manager(from_table);
                Task::none()
            }
            Message::DataLink(DataLinkMsg::New) => self.on_data_link_new(),
            Message::DataLink(DataLinkMsg::Select(handle)) => self.on_data_link_select(handle),
            Message::DataLink(DataLinkMsg::Edit) => self.on_data_link_edit(),
            Message::DataLink(DataLinkMsg::EditCancel) => {
                self.data_link_manager.editing = false;
                self.data_link_manager.editing_handle = None;
                self.data_link_manager.status.clear();
                Task::none()
            }
            Message::DataLink(DataLinkMsg::Field(field)) => self.on_data_link_field(field),
            Message::DataLink(DataLinkMsg::Browse) => self.on_data_link_browse(),
            Message::DataLink(DataLinkMsg::BrowseResult(path)) => self.on_data_link_browse_result(path),
            Message::DataLink(DataLinkMsg::Save) => self.on_data_link_save(),
            Message::DataLink(DataLinkMsg::Delete) => self.on_data_link_delete(),
            Message::DataLink(DataLinkMsg::Insert) => self.on_data_link_insert(),
            Message::DataLink(DataLinkMsg::Close) => self.on_data_link_close(),
            Message::DataExtraction(msg) => self.update_data_extraction(msg),

            Message::AttOutSave(text, Some(path)) => {
                self.on_attout_save(text, path);
                Task::none()
            }
            Message::AlignmentPointFilePicked(None) => Task::none(),
            Message::AlignmentPointFilePicked(Some(text)) => {
                use crate::command::CadCommand;
                let i = self.active_tab;
                let c = crate::modules::civil::point_alignment::AlignmentPointCommand::import(text);
                if let Some(menu) = c.intro() {
                    self.command_line.push_output(&menu);
                }
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
                Task::none()
            }
            Message::AttOutSave(_, None) | Message::AttInPicked(None) => Task::none(),
            Message::TableCellsPaste(text) => {
                if let Some(text) = text {
                    self.paste_into_table_cells(&text);
                }
                Task::none()
            }
            Message::AttInPicked(Some(text)) => {
                self.on_attin_text(text);
                Task::none()
            }

            Message::StlExport => {
                let i = self.active_tab;
                if self.tabs[i].scene.meshes.is_empty() {
                    self.command_line
                        .push_error(crate::t!("STLOUT: no 3D mesh data in this drawing.").as_ref());
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Export STL").as_ref())
                                .set_file_name("export.stl")
                                .add_filter(crate::t!("STL Files").as_ref(), &["stl"])
                                .add_filter(crate::t!("All Files").as_ref(), &["*"])
                                .save_file()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        Message::StlExportPath,
                    )
                }
                // Web: rfd's save dialog shows no UI, so skip straight to a
                // virtual path — the browser download supplies the file name.
                #[cfg(target_arch = "wasm32")]
                {
                    let stem = self.tabs[i]
                        .current_path
                        .as_deref()
                        .and_then(|p: &std::path::Path| p.file_stem())
                        .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "drawing".into());
                    Task::perform(
                        crate::io::stl::pick_stl_path_owned(stem),
                        Message::StlExportPath,
                    )
                }
            }

            Message::StlExportPath(Some(path)) => self.on_stl_export_path_some(path),

            Message::StlExportPath(None) => Task::none(),

            Message::StlExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("STLOUT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("STLOUT: {error}").as_ref()),
                }
                Task::none()
            }

            // ── STEP AP214 export ─────────────────────────────────────────
            Message::StepExport => {
                let i = self.active_tab;
                if self.tabs[i].scene.meshes.is_empty() {
                    self.command_line.push_error(
                        crate::t!("STEPOUT: no 3D mesh data in this drawing.").as_ref(),
                    );
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Export STEP AP214").as_ref())
                                .set_file_name("export.step")
                                .add_filter(crate::t!("STEP Files").as_ref(), &["step", "stp"])
                                .add_filter(crate::t!("All Files").as_ref(), &["*"])
                                .save_file()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        Message::StepExportPath,
                    )
                }
                // Web: rfd's save dialog shows no UI, so skip straight to a
                // virtual path — the browser download supplies the file name.
                #[cfg(target_arch = "wasm32")]
                {
                    let stem = self.tabs[i]
                        .current_path
                        .as_deref()
                        .and_then(|p: &std::path::Path| p.file_stem())
                        .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "drawing".into());
                    Task::perform(
                        crate::io::step::pick_step_path_owned(stem),
                        Message::StepExportPath,
                    )
                }
            }

            // ── FBX export ────────────────────────────────────────────────
            Message::FbxExport => {
                let i = self.active_tab;
                if self.tabs[i].scene.meshes.is_empty() {
                    self.command_line.push_error(
                        crate::t!("FBXEXPORT: no 3D mesh data in this drawing.").as_ref(),
                    );
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Export FBX").as_ref())
                                .set_file_name("export.fbx")
                                .add_filter(crate::t!("FBX Files").as_ref(), &["fbx"])
                                .add_filter(crate::t!("All Files").as_ref(), &["*"])
                                .save_file()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        Message::FbxExportPath,
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let stem = self.tabs[i]
                        .current_path
                        .as_deref()
                        .and_then(|p: &std::path::Path| p.file_stem())
                        .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "drawing".into());
                    Task::perform(
                        crate::io::fbx::pick_fbx_path_owned(stem),
                        Message::FbxExportPath,
                    )
                }
            }

            Message::FbxExportPath(Some(path)) => self.on_fbx_export_path_some(path),

            Message::FbxExportPath(None) => Task::none(),

            Message::FbxExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("FBXEXPORT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("FBXEXPORT: {error}").as_ref()),
                }
                Task::none()
            }

            Message::StepExportPath(Some(path)) => self.on_step_export_path_some(path),

            Message::StepExportPath(None) => Task::none(),

            Message::StepExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("STEPOUT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("STEPOUT: {error}").as_ref()),
                }
                Task::none()
            }

            // ── OBJ import ────────────────────────────────────────────────
            #[cfg(not(target_arch = "wasm32"))]
            Message::ObjImport => Task::perform(
                async {
                    crate::sys::file_dialog()
                        .set_title(crate::t!("Import OBJ Mesh").as_ref())
                        .add_filter(crate::t!("Wavefront OBJ").as_ref(), &["obj", "OBJ"])
                        .add_filter("glTF", &["gltf", "glb", "GLTF", "GLB"])
                        .add_filter(crate::t!("All Files").as_ref(), &["*"])
                        .pick_file()
                        .await
                        .map(|h| crate::sys::handle_path(&h))
                },
                Message::ObjImportPath,
            ),

            // Web: the browser picker hands back a handle whose bytes must be
            // read directly — the name-only `PathBuf` it maps to cannot be
            // opened — so pick, read, and parse in one step and feed the
            // shared finished handler. A cancelled picker stays silent.
            #[cfg(target_arch = "wasm32")]
            Message::ObjImport => {
                let tab_id = self.tabs[self.active_tab].id;
                Task::perform(
                    async move {
                        let handle = crate::sys::file_dialog()
                            .set_title(crate::t!("Import OBJ Mesh").as_ref())
                            .add_filter(crate::t!("Wavefront OBJ").as_ref(), &["obj", "OBJ"])
                        .add_filter("glTF", &["gltf", "glb", "GLTF", "GLB"])
                            .add_filter(crate::t!("All Files").as_ref(), &["*"])
                            .pick_file()
                            .await?;
                        let path = crate::sys::handle_path(&handle);
                        let bytes = handle.read().await;
                        let result = crate::io::obj::parse_mesh_file(&path, &bytes, None, None)
                            .ok_or_else(|| "no usable geometry in file".to_string());
                        Some((tab_id, path, result))
                    },
                    |picked| match picked {
                        Some((tab_id, path, result)) => {
                            Message::ObjImportFinished(tab_id, path, result)
                        }
                        None => Message::Noop,
                    },
                )
            }

            Message::ObjImportPath(Some(path)) => self.on_obj_import_path_some(path),

            Message::ObjImportPath(None) => Task::none(),

            Message::ObjImportFinished(tab_id, path, result) => {
                match result {
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("IMPORTOBJ: {error}").as_ref()),
                    Ok(meshes) => {
                        let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                            self.command_line.push_info(
                                crate::t!("IMPORTOBJ: target drawing was closed.").as_ref(),
                            );
                            return Task::none();
                        };
                        let file_stem = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "obj_mesh".into());
                        self.push_undo_snapshot(i, "IMPORTOBJ");
                        let count = meshes
                            .into_iter()
                            .map(|mesh| {
                                self.tabs[i].scene.add_entity(document::EntityType::Mesh(mesh))
                            })
                            .filter(|handle| !handle.is_null())
                            .count();
                        if count > 0 {
                            self.tabs[i].dirty = true;
                            self.command_line.push_output(
                                crate::tf!("IMPORTOBJ: imported \"{file_stem}\" as mesh.").as_ref(),
                            );
                        }
                    }
                }
                Task::none()
            }

            Message::ModelImportFinished(tab_id, generation, path, format, result) => {
                self.finish_model_import(tab_id, generation, &path, format, result)
            }

            Message::LandXmlImportFinished(tab_id, generation, path, result) => {
                self.finish_landxml_import(tab_id, generation, &path, result);
                Task::none()
            }

            Message::PictureImportFinished(tab_id, generation, path, format, prompt, read) => self
                .finish_picture_import(tab_id, generation, path.as_deref(), format, prompt, read),

            Message::SaveFile => self.on_save_file(),
            Message::ExtractionOutdated(choice) => self.on_extraction_outdated(choice),

            Message::SaveAs => {
                if self.read_only {
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let i = self.active_tab;
                self.save_dialog_for_unsaved = false;
                self.open_save_dialog_window(i)
            }

            Message::SaveDialogFormatChanged(fmt) => {
                let (ext, _) = crate::io::parse_save_format(&fmt);
                let stem = std::path::Path::new(&self.save_dialog_filename)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "drawing".to_string());
                self.save_dialog_filename = format!("{stem}.{ext}");
                self.save_dialog_format = fmt;
                Task::none()
            }

            Message::SaveDialogFilenameChanged(name) => {
                self.save_dialog_filename = name;
                Task::none()
            }

            Message::SaveDialogConfirm => self.on_save_dialog_confirm(),

            Message::SaveDialogCancel => self.close_save_dialog_window(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::SaveDialogPathPicked(picked) => self.on_save_dialog_path_picked(picked),

            #[cfg(target_arch = "wasm32")]
            Message::SaveDialogPathPicked(_) => Task::none(),

            Message::ClearScene => {
                let i = self.active_tab;
                if self.tabs[i]
                    .ifccad_session
                    .as_ref()
                    .is_some_and(ocs_save::IfccadSession::has_native_context)
                {
                    self.command_line.push_info(
                        crate::t!("This drawing has retained IFCCAD content. Create a new drawing instead.").as_ref(),
                    );
                    return Task::none();
                }
                self.push_undo_snapshot(i, "CLEAR");
                self.tabs[i].scene.reset_to_new_drawing();
                self.tabs[i].note_drawing_cleared();
                self.tabs[i].properties = PropertiesPanel::empty();
                let doc_layers = self.tabs[i].scene.document.layers.clone();
                let vp_info = self.tabs[i].scene.viewport_list();
                self.tabs[i]
                    .layers
                    .sync_with_viewports(&doc_layers, vp_info);
                self.command_line
                    .push_output(crate::t!("Scene cleared. Standard linetypes loaded.").as_ref());
                self.tabs[i].current_path = None;
                self.tabs[i].dirty = true;
                self.sync_ribbon_layers();
                Task::none()
            }

            Message::SetRenderMode(mode) => {
                self.render_mode_menu_open = false;
                self.render_mode_preview = None;
                self.on_set_render_mode(mode)
            }

            Message::ToggleRenderModeMenu(mode) => {
                self.render_mode_menu_open = !self.render_mode_menu_open;
                self.render_mode_preview = self.render_mode_menu_open.then_some(mode);
                Task::none()
            }

            Message::DismissRenderModeMenu => {
                self.render_mode_menu_open = false;
                self.render_mode_preview = None;
                Task::none()
            }

            Message::PreviewRenderMode(mode) => {
                if self.render_mode_menu_open {
                    self.render_mode_preview = Some(mode);
                }
                Task::none()
            }

            Message::SetProjection(ortho) => {
                use crate::scene::Projection;
                let proj = if ortho {
                    Projection::Orthographic
                } else {
                    Projection::Perspective
                };
                let i = self.active_tab;
                self.tabs[i].scene.set_projection_preserving_frame(proj);
                self.ribbon.set_ortho(ortho);
                self.command_line.push_output(
                    crate::t!(if ortho {
                        "Projection: Orthographic"
                    } else {
                        "Projection: Perspective"
                    })
                    .as_ref(),
                );
                Task::none()
            }

            Message::PdfDialog(message) => self.update_pdf_dialog(message),
            Message::HatchDialog(message) => self.update_hatch_dialog(message),
            Message::ImportDialog(message) => self.update_import_dialog(message),
            Message::AttdefDialog(message) => self.on_attdef_dialog(message),
            Message::InsertAttrDialog(message) => self.on_insert_attr_dialog(message),
            Message::AttMan(message) => self.on_attman(message),
            Message::FieldDialog(message) => self.on_field_dialog(message),
            Message::RefEditDialog(message) => self.update_refedit_dialog(message),
            Message::PdfPassword(message) => self.update_pdf_password(message),
            Message::DimInspect(message) => self.update_dim_inspect(message),
            Message::TableCellDialog(message) => self.update_table_cell_dialog(message),
            Message::AnnoScalePrompt(message) => self.on_anno_scale_prompt(message),
            Message::SurfaceList(message) => self.on_surface_list(message),
            Message::PointGroup(message) => self.on_point_group(message),
            Message::PointTool(message) => self.on_point_tool(message),
            Message::MTextDialog(message) => self.on_mtext_dialog(message),
            Message::HyperlinkDialog(message) => self.update_hyperlink_dialog(message),
            Message::Spell(message) => self.update_spell(message),
            Message::PdfShxDialog(message) => self.update_pdf_shx_dialog(message),
            Message::PcManager(message) => self.update_pc_manager(message),
            Message::Count(message) => self.on_count(message),
            Message::GeometryCleanup(message) => self.on_geometry_cleanup(message),
            Message::BricscadVisibility(message) => self.on_bricscad_visibility(message),
            Message::FilesPalette(message) => self.on_files_palette(message),
            Message::Laywalk(message) => self.on_layer_walk(message),
            Message::QuickCalc(message) => self.on_quick_calc(message),
            Message::Assistant(message) => self.on_assistant(message),
            Message::SheetSet(message) => self.on_sheet_set(message),
            Message::KeyTip(input) => self.on_keytip(input),
            Message::Ribbon(msg) => self.update_ribbon(msg),
            Message::RibbonMinimize(msg) => {
                if self.ribbon.on_minimize(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonQat(msg) => {
                let out = self.ribbon.on_qat(msg);
                if out.save {
                    self.save_config();
                }
                let focus = if out.focus {
                    iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::ribbon::QAT_PICKER_INPUT,
                    ))
                } else {
                    Task::none()
                };
                let run = out.run.map_or_else(Task::none, |run| self.update(run));
                Task::batch([focus, run])
            }
            Message::RibbonSlideOut(msg) => {
                if self.ribbon.on_slide_out(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonSearch(msg) => {
                let out = self.ribbon.on_search(msg, iced::time::Instant::now());
                if out.save {
                    self.save_config();
                }
                let mut tasks = Vec::new();
                if out.focus {
                    tasks.push(iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::ribbon::SEARCH_INPUT_ID,
                    )));
                }
                if let Some(y) = out.scroll_to {
                    tasks.push(iced::widget::operation::scroll_to(
                        crate::ui::ribbon::results_scroll_id(),
                        iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
                    ));
                }
                if let Some(run) = out.run {
                    tasks.push(self.update(run));
                }
                Task::batch(tasks)
            }
            Message::MenuCommand(line) => {
                let sweep = self.sync_active_field_if_any();
                self.ribbon.close_dropdown();
                // As a typed command does: the application menu, the
                // drawing's context menu and the Isolate menu close.
                self.ribbon.close_app_menu();
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                self.isolate_popup_open = false;
                // A single word dispatches as a ribbon button does; a line
                // with answers runs its command and feeds them to its
                // prompts, leaving the command at its next one.
                let run = if line.split_whitespace().nth(1).is_some() {
                    self.run_command_line_streaming(&line, false)
                } else {
                    self.dispatch_ribbon_command(&line)
                };
                Task::batch([sweep, run])
            }
            Message::RibbonFloat(msg) => {
                self.ribbon.closed = self.ribbon_closed;
                if self.ribbon.on_float(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonMenu(msg) => {
                use crate::ui::ribbon::RibbonMenuMsg;
                let follow = match &msg {
                    RibbonMenuMsg::ShowMenuBar(shown) => Some(Message::MenuBarChanged(*shown)),
                    RibbonMenuMsg::ShowRibbon(shown) => Some(Message::Ribbon(RibbonMsg::VisibleChanged(*shown))),
                    _ => None,
                };
                if self.ribbon.on_menu(msg) {
                    self.save_config();
                }
                follow.map_or_else(Task::none, Task::done)
            }

            Message::PointsMenu(msg) => {
                self.points_menu.update(msg);
                Task::none()
            }
            Message::PluginFileDialogResult { command, path } => {
                if let Some(path) = path {
                    // Dispatch "<command> <path>" with original case intact —
                    // the command line would upper-case the whole string and
                    // mangle case-sensitive paths on Linux/macOS.
                    let line = format!("{} {}", command, path.to_string_lossy());
                    if let Some(task) = self.defer_plugin_line(&line, || {
                        crate::app::plugin_frame::Resume::Direct(line.clone())
                    }) {
                        return task;
                    }
                    return self.dispatch_plugin_answer(&line, false);
                }
                Task::none()
            }

            Message::PanelSurfacePointer {
                owner,
                panel,
                pointer,
                element,
                pos,
            } => {
                // The router owns the semantics (click vs drag, coalescing,
                // settle/cancel). Delivery is owner-targeted and
                // best-effort — the same law as every v4 notification.
                // Desktop-only: the web runtime has no plugin host, so its
                // routed events simply die here (honest no-op — the paired
                // stub convention; no scene surface can exist on web).
                let routed =
                    self.panel_event_router
                        .on_pointer(&panel, pointer, element, pos);
                #[cfg(not(target_arch = "wasm32"))]
                for ev in routed {
                    crate::plugin::v4_support::publish_surface_event_to_plugin(
                        &owner, ev.panel_id, ev.sequence, ev.event,
                    );
                }
                #[cfg(target_arch = "wasm32")]
                let _ = (owner, routed);
                Task::none()
            }

            Message::PanelWidgetNodeActivated {
                owner,
                panel,
                node,
            } => {
                // Activation is the one widget gesture the plugin needs:
                // best-effort, owner-targeted, sequence-identified.
                let routed = self.panel_event_router.on_node_activated(&panel, node);
                #[cfg(not(target_arch = "wasm32"))]
                crate::plugin::v4_support::publish_surface_event_to_plugin(
                    &owner, routed.panel_id, routed.sequence, routed.event,
                );
                #[cfg(target_arch = "wasm32")]
                let _ = (owner, routed);
                Task::none()
            }
            Message::PanelWidgetExpandToggled {
                owner,
                panel,
                node,
            } => {
                // Host-local toggle; ONLY expanding an `Unloaded` row
                // notifies the plugin — it is the data source for those
                // children (lazy expansion, finding F4).
                let children = self
                    .panel_surfaces
                    .widget(&owner, &panel)
                    .and_then(|surface| surface.rows.get(&node))
                    .map(|row| row.children.clone());
                let ui = self.panel_widget_ui.entry(panel.clone()).or_default();
                let notify = match children.as_ref() {
                    Some(children) => ui.toggle_expanded(node, children),
                    None => false,
                };
                if notify {
                    let routed = self.panel_event_router.on_node_expanded(&panel, node);
                    #[cfg(not(target_arch = "wasm32"))]
                    crate::plugin::v4_support::publish_surface_event_to_plugin(
                        &owner, routed.panel_id, routed.sequence, routed.event,
                    );
                    #[cfg(target_arch = "wasm32")]
                    let _ = routed;
                }
                Task::none()
            }

            Message::PanelTableCellDraft {
                owner,
                panel,
                row,
                column,
                text,
            } => {
                // Host-local draft state; the stored table is untouched.
                self.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .set_draft(row, column, text);
                let _ = owner;
                Task::none()
            }
            Message::PanelTableCellSelected { owner, panel, row, column } => {
                self.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .select((row, column));
                let _ = owner;
                Task::none()
            }
            Message::PanelTableCellCommitted {
                owner,
                panel,
                row,
                column,
            } => {
                // Typed-commit rule: the edited value takes the existing
                // cell's type; a failed parse keeps the draft. A commit
                // notifies the plugin (best-effort, owner-targeted) — the
                // plugin stays the data authority and canonicalizes with
                // its own table patch.
                let stored = self
                    .panel_surfaces
                    .table(&owner, &panel)
                    .and_then(|surface| {
                        let index = surface.columns.iter().position(|c| c.id == column)?;
                        surface
                            .rows
                            .get(&row)
                            .and_then(|cells| cells.get(index))
                            .cloned()
                    });
                let value = self
                    .panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .commit_draft(row, column, stored.as_ref());
                if let Ok(value) = value {
                    let routed = self
                        .panel_event_router
                        .on_cell_edited(&panel, row, column, value);
                    #[cfg(not(target_arch = "wasm32"))]
                    crate::plugin::v4_support::publish_surface_event_to_plugin(
                        &owner, routed.panel_id, routed.sequence, routed.event,
                    );
                    #[cfg(target_arch = "wasm32")]
                    let _ = routed;
                }
                Task::none()
            }
            Message::PluginDialog(msg) => self.update_plugin_dialog(msg),
            Message::PluginPanel(msg) => self.update_plugin_panel(msg),

            // ── Document tabs ─────────────────────────────────────────────
            Message::TabNew => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.close_table_cell_editor();
                // Preserve the outgoing drawing's Ortho / running OSNAP.
                self.stamp_header_sysvars(self.active_tab);
                // The quad does not survive the switch to the fresh
                // drawing either (same TabSwitch rule): its window state
                // is per-tab while the panels are app-global.
                self.close_quad();
                self.tab_counter += 1;
                let new_tab = super::super::tab_document::DocumentTab::new_drawing(self.tab_counter);
                self.tabs.push(new_tab);
                self.active_tab = self.tabs.len() - 1;
                let idx = self.active_tab;
                // A fresh drawing inherits the app's current Ortho / OSNAP so
                // creating one doesn't silently reset them (its header default is
                // 0 = no snaps); saving then persists them into the file.
                self.stamp_header_sysvars(idx);
                self.apply_display_defaults(idx);
                self.sync_ribbon_layers();
                self.sync_ribbon_styles();
                // #21: reset ribbon Color / Linetype / Lineweight to the
                // fresh tab's defaults (ByLayer) instead of inheriting the
                // previous tab's last selection.
                self.sync_ribbon_from_selection();
                // A fresh drawing starts with grid/snap off (its tile defaults).
                self.adopt_view_display(self.active_tab);
                // QNEW: start from the default template when one is set (#1113).
                let template = self.qnew_template.trim().to_string();
                if !template.is_empty() {
                    match self.apply_template(&template) {
                        Ok(_) => {
                            self.tabs[idx].dirty = false;
                            self.refresh_layer_panel();
                            self.sync_ribbon_styles();
                        }
                        Err(error) => self
                            .command_line
                            .push_error(error["error"].as_str().unwrap_or("template")),
                    }
                }
                Task::none()
            }

            Message::TabSwitch(idx) => {
                self.doc_tab_layouts = None;
                if idx != self.active_tab {
                    self.close_table_cell_editor();
                    self.release_pointer_navigation();
                }
                if self.dialog_open(super::super::ModalKind::Recovery) {
                    return Task::none();
                }
                if idx < self.tabs.len() && idx != self.active_tab && self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.layout_list_open = false;
                self.layout_rename_state = None;
                for tab in &mut self.tabs {
                    tab.properties.open_block_picker = None;
                    tab.properties.open_choice = None;
                }
                self.block_picker_dismissed = false;
                if idx < self.tabs.len() {
                    if idx != self.active_tab {
                        // The attribute editor is tab-scoped; leaving its tab
                        // drops it (its handle is that document's, not this one's).
                        self.cancel_attr_editor();
                        // Tool dialogs working on the outgoing drawing close
                        // with it; program-wide ones (Options, …) stay.
                        self.close_document_tools(None);
                        // The quad is cursor UI: like the legacy menu on the
                        // disrupted transitions, it does not ride a tab
                        // switch (its per-tab window state rides
                        // app-global panels, so leaving it open would let a
                        // pick re-target the outgoing drawing's handles).
                        self.close_quad();
                        // The Block Properties Table list is tab-scoped for the
                        // same reason: it names an insert of the outgoing drawing.
                        self.table_popup = None;
                        // Persist the outgoing drawing's Ortho / running OSNAP
                        // before leaving it, so switching back restores them.
                        let prev = self.active_tab;
                        self.stamp_header_sysvars(prev);
                    }
                    self.active_tab = idx;
                    if self.tabs[idx].is_start {
                        self.ribbon.close_dropdown();
                    }
                    if self.tabs[idx].is_start
                        && matches!(
                            self.active_modal,
                            Some(
                                super::super::ModalKind::LayoutManager
                                    | super::super::ModalKind::LayerStateManager
                                    | super::super::ModalKind::LayerStateEditor
                            )
                        )
                    {
                        self.close_active_modal();
                    } else if self.active_modal == Some(super::super::ModalKind::LayerStateEditor) {
                        self.close_active_modal();
                    } else if self.active_modal == Some(super::super::ModalKind::LayerStateManager) {
                        let mut names: Vec<String> = self.tabs[idx]
                            .scene
                            .document
                            .layer_states()
                            .into_iter()
                            .map(|state| state.name)
                            .collect();
                        names.sort_by_key(|name| name.to_lowercase());
                        self.load_layer_state_editor(names.into_iter().next());
                    }
                    self.sync_ribbon_layers();
                    self.sync_ribbon_styles();
                    // #21: also re-seed ribbon Color / Linetype / Lineweight
                    // from the newly active tab so they reflect that doc's
                    // CECOLOR / CELTYPE / CELWEIGHT (or its current selection
                    // if there is one), not the prior tab's choice.
                    self.sync_ribbon_from_selection();
                    // Grid/snap follow the newly active drawing's viewport.
                    self.adopt_view_display(idx);
                    // Ortho / running OSNAP follow the newly active drawing.
                    self.adopt_header_sysvars(idx);
                    // Shared CJK ideographs follow the newly active drawing's
                    // language; re-tessellate if it differs from the last. (#141)
                    if crate::scene::text::web_font::set_cjk_lang_from_codepage(
                        &self.tabs[idx].scene.document.header.code_page,
                    ) {
                        crate::scene::text::ttf_glyph::clear_fallback_cache();
                        self.tabs[idx].scene.invalidate_text_geometry_dependencies();
                    }
                }
                Task::none()
            }

            Message::DocTabHover(index) => {
                let index = index.filter(|&idx| idx < self.tabs.len());
                if index == self.hovered_doc_tab {
                    return Task::none();
                }
                self.hovered_doc_tab = index;
                self.doc_tab_hover_gen = self.doc_tab_hover_gen.wrapping_add(1);
                // Another tab's rest closes the open list; leaving for the
                // list itself keeps it.
                if index.is_some() && index != self.doc_tab_layouts {
                    self.doc_tab_layouts = None;
                }
                match index {
                    // Not while a menu is open.
                    Some(idx) if !self.doc_tab_menu => {
                        let gen = self.doc_tab_hover_gen;
                        let delay = std::time::Duration::from_millis(
                            crate::ui::style::kit_metrics::TAB_HOVER_MS,
                        );
                        Task::perform(rest(delay), move |_| {
                            Message::DocTabLayoutsSettled(idx, gen)
                        })
                    }
                    _ => Task::none(),
                }
            }

            Message::DocTabLayoutsSettled(idx, gen) => {
                if gen == self.doc_tab_hover_gen
                    && self.hovered_doc_tab == Some(idx)
                    && !self.doc_tab_menu
                {
                    self.doc_tab_layouts = Some(idx);
                }
                Task::none()
            }

            Message::DocTabLayoutsClose => {
                self.doc_tab_layouts = None;
                Task::none()
            }

            Message::DocTabLayout(idx, layout) => {
                self.doc_tab_layouts = None;
                if idx >= self.tabs.len() {
                    return Task::none();
                }
                let switch = if idx == self.active_tab {
                    Task::none()
                } else {
                    self.update(Message::TabSwitch(idx))
                };
                // The switch can be refused (a recovery prompt is open); the
                // layout belongs to that tab, not to the one still active.
                if self.active_tab != idx {
                    return switch;
                }
                let layout = if self.tabs[self.active_tab].scene.current_layout == layout {
                    Task::none()
                } else {
                    self.update(Message::LayoutSwitch(layout))
                };
                Task::batch([switch, layout])
            }

            Message::DocTabsAboveDocks(on) => {
                self.doc_tab_menu = false;
                self.file_tabs_above_docks = on;
                self.save_config();
                Task::none()
            }

            Message::DocTabMenu(open, pick) => {
                self.doc_tab_menu = open;
                self.doc_tab_layouts = None;
                match pick {
                    Some(idx) if idx < self.tabs.len() && idx != self.active_tab => {
                        self.update(Message::TabSwitch(idx))
                    }
                    _ => Task::none(),
                }
            }

            Message::TabReorder { from, to, after } => {
                // The layouts list belongs to a tab index the move shifts.
                self.doc_tab_layouts = None;
                let Some(insertion) = reorder_insertion_index(from, to, after, self.tabs.len())
                else {
                    return Task::none();
                };
                if self.tabs.get(from).is_some_and(|tab| tab.is_start)
                    || self.tabs.get(to).is_some_and(|tab| tab.is_start)
                {
                    return Task::none();
                }

                let active_id = self.tabs[self.active_tab].id;
                let moved = self.tabs.remove(from);
                self.tabs.insert(insertion, moved);
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == active_id) {
                    self.active_tab = index;
                }
                self.hovered_doc_tab = None;
                Task::none()
            }

            // API v11: keep the active custom-grip drag's coalesced move
            // channel flowing without ever blocking the app loop on plugin
            // latency.
            #[cfg(not(target_arch = "wasm32"))]
            Message::PluginGripPump => self.pump_plugin_grips(),

            Message::TabClose(tab_id) => {
                if self
                    .table_cell_editor
                    .as_ref()
                    .is_some_and(|cell| cell.tab_id == tab_id)
                {
                    self.close_table_cell_editor();
                }
                self.hovered_doc_tab = None;
                self.doc_tab_layouts = None;
                self.release_pointer_navigation();
                // Resolve the stable id when the message is handled, not when
                // it was built: an earlier close in the same batch may have
                // shifted or removed the tab a captured index referred to.
                match self.tabs.iter().position(|tab| tab.id == tab_id) {
                    Some(idx) => self.on_tab_close(idx),
                    // Already closed by an earlier message — nothing to do.
                    None => Task::none(),
                }
            }

            Message::DocTabSaveAll => self.dispatch_command("SAVEALL"),
            Message::RetryWindowView(window_id) => {
                self.failed_views
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retain(|failed| *failed != window_id);
                Task::none()
            }

            // Both close-* variants resolve ids against the live tab list at
            // handling time (like `TabClose` above), so a batch that closed
            // tabs earlier cannot leave them stale.
            Message::DocTabCloseAll => {
                let ids = self
                    .tabs
                    .iter()
                    .filter(|tab| !tab.is_start)
                    .map(|tab| tab.id)
                    .collect();
                self.begin_tab_close_queue(ids)
            }

            Message::DocTabCloseOthers(idx) => {
                let Some(keep_id) = self.tabs.get(idx).filter(|tab| !tab.is_start).map(|t| t.id)
                else {
                    return Task::none();
                };
                let switch = self.update(Message::TabSwitch(idx));
                let ids = self
                    .tabs
                    .iter()
                    .filter(|tab| !tab.is_start && tab.id != keep_id)
                    .map(|tab| tab.id)
                    .collect();
                Task::batch([switch, self.begin_tab_close_queue(ids)])
            }

            Message::DocTabCopyFullPath(idx) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let Some(path) = self.tabs.get(idx).and_then(|tab| tab.current_path.clone())
                    else {
                        self.command_line.push_error(
                            crate::t!("Save the drawing before copying its file path.").as_ref(),
                        );
                        return Task::none();
                    };
                    let full_path = path.canonicalize().unwrap_or_else(|_| {
                        if path.is_absolute() {
                            path
                        } else {
                            std::env::current_dir()
                                .map(|dir| dir.join(&path))
                                .unwrap_or(path)
                        }
                    });
                    self.command_line
                        .push_output(crate::tf!("Copied path: {}", full_path.display()).as_ref());
                    iced::clipboard::write(full_path.to_string_lossy().into_owned()).discard()
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = idx;
                    self.command_line.push_error(
                        crate::t!("Full file paths are unavailable in the web application.")
                            .as_ref(),
                    );
                    Task::none()
                }
            }

            Message::DocTabOpenFileLocation(idx) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let Some(path) = self.tabs.get(idx).and_then(|tab| tab.current_path.clone())
                    else {
                        self.command_line.push_error(
                            crate::t!("Save the drawing before opening its file location.")
                                .as_ref(),
                        );
                        return Task::none();
                    };
                    match crate::sys::reveal_in_file_manager(&path) {
                        Ok(()) => self.command_line.push_output(
                            crate::tf!("Opened file location: {}", path.display()).as_ref(),
                        ),
                        Err(error) => self.command_line.push_error(
                            crate::tf!("Could not open file location: {error}").as_ref(),
                        ),
                    }
                    Task::none()
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = idx;
                    self.command_line.push_error(
                        crate::t!("File locations are unavailable in the web application.")
                            .as_ref(),
                    );
                    Task::none()
                }
            }

            Message::CommandInput(s) => {
                // Space submits (acts like Enter) so a command advances
                // token-by-token, matching CAD convention. A leading `>` switches
                // to literal-space mode so an argument containing spaces (a text
                // string, a path, `UCS Z 90` as one line) can be typed; the `>`
                // is stripped on submit. (Unfocused Space repeats the last
                // command via CommandSpace.)
                // Preserve command-entry input exactly. Active single-token
                // prompt keywords keep their established uppercase behavior;
                // `CommandLine::submit` uppercases only the command verb.
                let text_with_spaces = self.is_free_text_active();
                // Pasted rows (a column of points copied from a spreadsheet)
                // are entries one after another, and a tab separates X from
                // Y: the same as spaces and commas typed here.
                let s = if text_with_spaces || !s.contains(['\r', '\n', '\t']) {
                    s
                } else {
                    s.replace("\r\n", " ")
                        .replace(['\r', '\n'], " ")
                        .replace('\t', ",")
                };
                let active_prompt = self.tabs[self.active_tab].active_cmd.is_some();
                let literal = self.command_line.literal_spaces || s.starts_with('>');
                let s = if active_prompt && !text_with_spaces && !literal {
                    s.to_uppercase()
                } else {
                    s
                };
                // A space submits (acts like Enter). The whole value is handed to
                // the submit path, which tokenises multi-token lines — so a typed
                // token, a pasted `LINE 0,0 10,10`, or API-fed text all run their
                // spaces as step separators. A leading `>` keeps spaces literal,
                // as does an active free-form text prompt.
                let sweep = self.sync_active_field_if_any();
                if !text_with_spaces
                    && !self.command_line.literal_spaces
                    && !s.starts_with('>')
                    && s.contains(' ')
                {
                    self.command_line.input = s;
                    return Task::batch(vec![sweep, self.on_command_submit()]);
                }
                let live_input = s.clone();
                self.command_line.input = live_input.clone();
                let i = self.active_tab;
                if self.dyn_input
                    && self.tabs[i]
                        .active_grip
                        .as_ref()
                        .is_some_and(|grip| grip.mode.uses_scalar_dynamic_input())
                    && !self.tabs[i].dyn_fields.is_empty()
                {
                    let a = self.tabs[i]
                        .dyn_active
                        .min(self.tabs[i].dyn_fields.len() - 1);
                    self.tabs[i].dyn_fields[a].buffer =
                        (!live_input.is_empty()).then_some(live_input.clone());
                }
                self.command_line.autocomplete_cursor = None;
                self.command_line.cancel_history_navigation();
                // Live incremental search for INSERT/MINSERT: update picker on each keystroke
                // without requiring Enter. Performance-first: uses upper/lower caches
                // and partial sort (O(k)) so per-keystroke is <0.2ms even for 10k blocks.
                // Suggestion count is in direct relation to CLIPROMPTLINES (picker limit).
                {
                    let i = self.active_tab;
                    // Capture prompt/options while holding cmd borrow, then release before
                    // borrowing command_line to satisfy borrow checker.
                    let (should_update, opts, prompt, suggestions) =
                        if let Some(cmd) = self.tabs[i].active_cmd.as_mut() {
                            let changed = cmd.on_live_input(&live_input);
                            let suggestions = cmd.text_suggestions(&live_input);
                            if changed {
                                (true, cmd.options(), cmd.prompt(), suggestions)
                            } else {
                                (false, Vec::new(), String::new(), suggestions)
                            }
                        } else {
                            (false, Vec::new(), String::new(), Vec::new())
                        };

                    self.command_line.set_contextual_suggestions(suggestions);
                    self.refresh_content_suggestions();

                    if should_update {
                        self.command_line.set_step_options(opts);
                        // Update pinned prompt text live without pushing new history entry
                        // (avoids flooding history with one entry per keystroke).
                        if let Some(last) = self.command_line.history.last_mut() {
                            if last.pinned {
                                last.text = prompt;
                            }
                        }
                    }
                }
                Task::batch(vec![sweep, Task::none()])
            }

            Message::CommandAppendChar(s) => self.on_command_append_char(s),
            Message::HeldOverrideRelease => {
                self.release_held_override();
                Task::none()
            }

            Message::CommandBackspace => self.on_command_backspace(),

            Message::DynTabNext if self.grip_popup.is_some() => {
                if let Some(popup) = self.grip_popup.as_mut() {
                    if !popup.items.is_empty() {
                        popup.selected = (popup.selected + 1) % popup.items.len();
                    }
                }
                Task::none()
            }

            Message::DynTabNext => {
                if self.table_cell_editor.is_some() {
                    return self.table_editor_step(0, 1, true);
                }
                if let Some(task) = self.table_cell_tab(true) {
                    return task;
                }
                if self.command_line.has_contextual_suggestions()
                    && self.command_line.autocomplete_next()
                {
                    return Task::none();
                }
                let (cycled, moved) = self.cycle_object_snap();
                if cycled {
                    return Task::batch([moved, self.focus_cmd_input()]);
                }

                let i = self.active_tab;
                let n = self.tabs[i].dyn_fields.len();
                if n > 0 {
                    self.tabs[i].dyn_active = (self.tabs[i].dyn_active + 1) % n;
                    // TAB locks the value just typed — reshape the rubber-band
                    // to the constrained point now (#356).
                    self.refresh_active_cmd_preview(i);
                }
                Task::batch([moved, self.focus_cmd_input()])
            }

            Message::DynTabPrev => {
                if self.table_cell_editor.is_some() {
                    return self.table_editor_step(0, -1, true);
                }
                if let Some(task) = self.table_cell_tab(false) {
                    return task;
                }
                if self.command_line.has_contextual_suggestions() {
                    self.command_line.autocomplete_prev();
                    return self.focus_cmd_input();
                }
                let moved = self.cycle_object_snap_back();
                Task::batch([moved, self.focus_cmd_input()])
            }

            Message::SplitModelViewport(horizontal) => {
                let i = self.active_tab;
                self.tabs[i].scene.split_active_pane(horizontal);
                self.tabs[i].scene.camera_generation += 1;
                Task::none()
            }

            Message::CloseModelViewport => {
                let i = self.active_tab;
                self.tabs[i].scene.close_active_pane();
                self.tabs[i].scene.camera_generation += 1;
                self.sync_render_mode_to_active_tile(i);
                self.adopt_view_display(i);
                Task::none()
            }

            Message::CommandHistoryPrev => {
                if self.tabs[self.active_tab]
                    .properties
                    .hatch_pattern_picker_open
                    || self.graphic_attributes.hatch_editor.is_some()
                {
                    return self.update(Message::Prop(PropMsg::HatchPatternNavigate(-2)));
                }
                // Grip popup wins first — arrow keys walk its items.
                if let Some(popup) = self.grip_popup.as_mut() {
                    if !popup.items.is_empty() {
                        popup.selected = if popup.selected == 0 {
                            popup.items.len() - 1
                        } else {
                            popup.selected - 1
                        };
                    }
                    return Task::none();
                }
                let i = self.active_tab;
                if !self.command_line.history_navigation_active()
                    && !self.box_corner_prompt_pending()
                    && (self.tabs[i].active_cmd.is_none()
                        || self.command_line.has_contextual_suggestions())
                    && self.command_line.autocomplete_prev()
                {
                    return Task::none();
                }
                self.command_line.history_prev();
                iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                    crate::ui::command_line::CMD_INPUT_ID,
                ))
            }

            Message::CommandHistoryNext => {
                if self.tabs[self.active_tab]
                    .properties
                    .hatch_pattern_picker_open
                    || self.graphic_attributes.hatch_editor.is_some()
                {
                    return self.update(Message::Prop(PropMsg::HatchPatternNavigate(2)));
                }
                if let Some(popup) = self.grip_popup.as_mut() {
                    if !popup.items.is_empty() {
                        popup.selected = (popup.selected + 1) % popup.items.len();
                    }
                    return Task::none();
                }
                let i = self.active_tab;
                if !self.command_line.history_navigation_active()
                    && !self.box_corner_prompt_pending()
                    && (self.tabs[i].active_cmd.is_none()
                        || self.command_line.has_contextual_suggestions())
                    && self.command_line.autocomplete_next()
                {
                    return Task::none();
                }
                self.command_line.history_next();
                iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                    crate::ui::command_line::CMD_INPUT_ID,
                ))
            }

            Message::CommandLineSpaceProbe => iced::widget::operation::is_focused(
                iced::widget::Id::new(crate::ui::command_line::CMD_INPUT_ID),
            )
            .map(|focused| {
                if focused {
                    Message::CommandLineSpaceResolved
                } else {
                    Message::Noop
                }
            }),

            Message::CommandLineSpaceResolved => {
                if self.command_line.input.ends_with(' ') {
                    self.command_line.input.pop();
                }
                self.update(Message::Shortcut(ShortcutMsg::Pressed("SPACE".to_string())))
            }

            Message::CommandLineArrowProbe {
                direction,
                extend_selection,
            } => iced::widget::operation::is_focused(iced::widget::Id::new(
                crate::ui::command_line::CMD_INPUT_ID,
            ))
            .map(move |focused| Message::CommandLineArrowResolved {
                direction,
                focused,
                extend_selection,
            }),

            Message::CommandLineArrowResolved {
                direction,
                focused,
                extend_selection,
            } => {
                if !focused {
                    // Not the command line: the walk list keeps the arrows while
                    // a row has the selection, so ↑/↓ step through layers.
                    if self.layer_walk_owns_arrows() {
                        match direction {
                            ArrowKey::Up => {
                                return self.on_layer_walk(
                                    crate::ui::window::layer_walk::LayerWalkMsg::KeyNav {
                                        up: true,
                                    },
                                )
                            }
                            ArrowKey::Down => {
                                return self.on_layer_walk(
                                    crate::ui::window::layer_walk::LayerWalkMsg::KeyNav {
                                        up: false,
                                    },
                                )
                            }
                            ArrowKey::Left | ArrowKey::Right => {}
                        }
                    }
                    // …or maybe the QuickCalc input, whose ↑/↓ step through
                    // its history.
                    let up = matches!(direction, ArrowKey::Up);
                    if !self.quick_calc.show || !matches!(direction, ArrowKey::Up | ArrowKey::Down)
                    {
                        return Task::none();
                    }
                    return iced::widget::operation::is_focused(iced::widget::Id::new(
                        crate::ui::window::quick_calc::INPUT_ID,
                    ))
                    .then(move |focused| {
                        if focused {
                            Task::done(Message::QuickCalc(
                                crate::ui::window::quick_calc::QuickCalcMsg::HistoryStep(up),
                            ))
                        } else {
                            Task::none()
                        }
                    });
                }
                // The editor inherits arrows captured by the focused command line.
                if self.mtext_editor.is_some() {
                    match direction {
                        ArrowKey::Up => self.mtext_caret_move_vertical(1, extend_selection),
                        ArrowKey::Down => self.mtext_caret_move_vertical(-1, extend_selection),
                        ArrowKey::Left | ArrowKey::Right => {}
                    }
                    return Task::none();
                }
                match direction {
                    ArrowKey::Up => self.update(Message::CommandHistoryPrev),
                    ArrowKey::Down => self.update(Message::CommandHistoryNext),
                    ArrowKey::Left | ArrowKey::Right => Task::none(),
                }
            }

            Message::ArrowKeyPressed {
                direction,
                shortcut,
                extend_selection,
            } => {
                // ↑/↓ step through the command search's results.
                if self.ribbon.search_results_open()
                    && matches!(direction, ArrowKey::Up | ArrowKey::Down)
                {
                    let down = matches!(direction, ArrowKey::Down);
                    let step = crate::ui::ribbon::SearchMsg::Move(down);
                    return self.update(Message::RibbonSearch(step));
                }
                if self.table_cell_editor.is_some() && !extend_selection {
                    let ed = self.mtext_editor.as_ref().unwrap();
                    match direction {
                        ArrowKey::Up => return self.table_editor_step(-1, 0, false),
                        ArrowKey::Down => return self.table_editor_step(1, 0, false),
                        ArrowKey::Left if ed.caret == 0 => {
                            return self.table_editor_step(0, -1, false)
                        }
                        ArrowKey::Right if ed.caret == self.mtext_vis_count() => {
                            return self.table_editor_step(0, 1, false)
                        }
                        _ => {}
                    }
                }
                if self.mtext_editor.is_some() {
                    match direction {
                        ArrowKey::Left => self.mtext_caret_move(-1, extend_selection),
                        ArrowKey::Right => self.mtext_caret_move(1, extend_selection),
                        ArrowKey::Up => self.mtext_caret_move_vertical(1, extend_selection),
                        ArrowKey::Down => self.mtext_caret_move_vertical(-1, extend_selection),
                    }
                    Task::none()
                } else {
                    match direction {
                        ArrowKey::Up => self.update(Message::CommandHistoryPrev),
                        ArrowKey::Down => self.update(Message::CommandHistoryNext),
                        ArrowKey::Left | ArrowKey::Right => self.run_shortcut(&shortcut),
                    }
                }
            }

            Message::CommandLiteralToggle => {
                self.command_line.literal_spaces = !self.command_line.literal_spaces;
                self.save_config();
                self.focus_cmd_input()
            }

            Message::CommandHistoryHover(hovered) => {
                self.command_line.set_history_hover(hovered);
                Task::none()
            }

            Message::CommandHistoryToggle => {
                self.command_line.toggle_history();
                if !self.command_line.history_open {
                    self.command_history_resizing = false;
                    self.command_history_drag_last = None;
                }
                self.sync_open_command_history();
                Task::none()
            }

            Message::CommandLineMoveGrab => {
                self.command_line_moving = true;
                self.command_history_drag_last = None;
                Task::none()
            }

            Message::CommandLineMoveMove(point) => {
                if self.command_line_moving {
                    if let Some(last) = self.command_history_drag_last {
                        self.command_line.float_offset =
                            self.command_line.float_offset + (point - last);
                    }
                    self.command_history_drag_last = Some(point);
                }
                Task::none()
            }

            Message::CommandLineMoveRelease => {
                self.command_line_moving = false;
                self.command_history_drag_last = None;
                Task::none()
            }

            Message::CommandLineDock => {
                self.command_line_moving = false;
                self.command_line.float_offset = iced::Vector::ZERO;
                Task::none()
            }

            Message::CommandHistoryResizeGrab => {
                if self.command_line.history_open {
                    self.command_history_resizing = true;
                    self.command_history_drag_last = None;
                }
                Task::none()
            }

            Message::CommandHistoryResizeMove(point) => {
                if self.command_history_resizing {
                    if let Some(last) = self.command_history_drag_last {
                        let dy = point.y - last.y;
                        let max_height =
                            crate::ui::command_line::history_max_height(self.win_size.1);
                        self.command_line.history_height = (self.command_line.history_height - dy)
                            .clamp(crate::ui::command_line::HISTORY_HEIGHT_MIN, max_height);
                    }
                    self.command_history_drag_last = Some(point);
                }
                Task::none()
            }

            Message::CommandHistoryResizeRelease => {
                let changed = self.command_history_resizing;
                self.command_history_resizing = false;
                self.command_history_drag_last = None;
                if changed {
                    self.save_config();
                }
                Task::none()
            }

            Message::CommandHistoryHeightReset => {
                self.command_line.history_height = crate::ui::command_line::HISTORY_HEIGHT_DEFAULT;
                self.save_config();
                Task::none()
            }

            Message::CommandHistoryCopy => {
                let text = self.command_line.history_plain_text();
                if text.is_empty() {
                    return Task::none();
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let promise = crate::sys::copy_history_text(
                        &text,
                        crate::t!("Clipboard access is unavailable. Press Ctrl+C or Command+C to copy the selected history.").as_ref(),
                        crate::t!("Close").as_ref(),
                    );
                    Task::perform(
                        async move {
                            wasm_bindgen_futures::JsFuture::from(promise)
                                .await
                                .ok()
                                .and_then(|value| value.as_bool())
                                .unwrap_or(false)
                        },
                        Message::CommandHistoryCopied,
                    )
                }
                #[cfg(not(target_arch = "wasm32"))]
                iced::clipboard::write(text).discard()
            }

            #[cfg(target_arch = "wasm32")]
            Message::CommandHistoryCopied(copied) => {
                if copied {
                    self.command_line.push_info(crate::t!("Copied").as_ref());
                } else {
                    self.command_line.push_error(crate::t!("Clipboard access is unavailable. Press Ctrl+C or Command+C to copy the selected history.").as_ref());
                }
                Task::none()
            }

            Message::CommandHistoryClear => {
                self.command_line.clear_history();
                self.history_content = iced::widget::text_editor::Content::new();
                Task::none()
            }

            Message::PerfCopy => {
                let text = crate::perf::snapshot_text();
                if text.is_empty() {
                    Task::none()
                } else {
                    crate::sys::clipboard_write(text)
                }
            }

            Message::PerfClear => {
                crate::perf::clear();
                Task::none()
            }

            Message::CommandHistoryEdit(action) => {
                // Read-only: drop edits, keep selection/cursor actions, and
                // route wheel input to the outer scrollbar. The text editor
                // remains one selectable buffer while the scrollbar stays
                // visible and draggable.
                if let iced::widget::text_editor::Action::Scroll { lines } = action {
                    iced::widget::operation::scroll_by(
                        iced::widget::Id::new(crate::ui::command_line::HISTORY_SCROLL_ID),
                        iced::widget::scrollable::AbsoluteOffset {
                            x: 0.0,
                            y: lines as f32 * 14.0,
                        },
                    )
                } else {
                    if !action.is_edit() {
                        self.history_content.perform(action);
                    }
                    Task::none()
                }
            }

            Message::CommandSuggestionPick(value) => {
                self.command_line.close_history();

                if self.tabs[self.active_tab].active_cmd.is_some()
                    && self.command_line.has_contextual_suggestions()
                {
                    self.command_line.input = value;
                    self.command_line.autocomplete_cursor = None;
                    return self.on_command_submit();
                }

                self.command_line.input.clear();
                self.command_line.autocomplete_cursor = None;
                self.dispatch_command(&value)
            }

            Message::ContentSuggestionPick(item) => {
                self.command_line.close_history();
                self.run_content_suggestion(item)
            }

            Message::CommandOptionPick(kw) => {
                // Clicking an option button feeds its keyword to the active
                // command through the same path as typed text; an empty keyword
                // finishes the step like Enter. (#304)
                self.command_line.input.clear();
                self.command_line.close_history();
                if self.awaiting_fill_close_answer() {
                    return self.on_graphic_fill_close_input(&kw);
                }
                if kw.is_empty() {
                    return self.feed_command(crate::command::StepInput::Enter);
                }
                // A path picked at a clicked box starts from the clicked
                // point, as the typed word does.
                if self.box_corner_prompt_pending() {
                    self.command_line.input = kw.clone();
                    if let Some(task) = self.try_box_path_keyword() {
                        return task;
                    }
                    self.command_line.input.clear();
                }
                self.feed_active_cmd(&kw)
            }

            Message::CommandSubmit => self.on_command_submit(),

            Message::CommandSpace => {
                // What Space means is decided in one place: the MText preview
                // and free-form text prompts take it as a literal character,
                // everything else finalises the active command like Enter.
                match self.text_entry_mode() {
                    TextEntryMode::MTextPreview => {
                        self.mtext_type(" ");
                        Task::none()
                    }
                    // A free-form text prompt (table cell content, TEXT /
                    // MTEXT bodies) keeps Space in the buffer as a literal
                    // character.
                    TextEntryMode::FreeText => {
                        self.command_line.input.push(' ');
                        Task::none()
                    }
                    TextEntryMode::Command => {
                        // A leading `>` (or the persistent `>` toggle) puts
                        // the command line in "literal space" mode so the user
                        // can type arguments that contain spaces. The typed
                        // `>` is stripped on submit.
                        if self.command_line.literal_spaces
                            || self.command_line.input.starts_with('>')
                        {
                            self.command_line.input.push(' ');
                            return Task::none();
                        }
                        self.update(Message::CommandFinalize)
                    }
                }
            }
            Message::CommandFinalize => self.on_command_finalize(),

            Message::CommandEscape => {
                let panel = &mut self.tabs[self.active_tab].properties;
                if panel.hatch_pattern_picker_open {
                    panel.hatch_pattern_picker_open = false;
                    panel.hatch_pattern_search.clear();
                    panel.hatch_pattern_focus = 0;
                    Task::none()
                } else {
                    self.on_command_escape()
                }
            }

            Message::Command(cmd) => {
                // A command picked from the application menu closes it.
                self.ribbon.close_app_menu();
                // Close viewport context menu if open.
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                // Any command also dismisses the Isolate action menu.
                self.isolate_popup_open = false;
                // "Pick window" (PLOTWINDOW) from Page Setup needs the backdrop
                // gone so the viewport pick lands; every other command leaves an
                // open modal (and its staged edits) untouched.
                if cmd.trim().eq_ignore_ascii_case("PLOTWINDOW")
                    || cmd.trim().eq_ignore_ascii_case("PW")
                {
                    self.close_active_modal();
                }
                self.dispatch_command(&cmd)
            }

            Message::ScriptLine(line) => self.feed_script_line(&line),
            Message::ScriptPump => self.pump_script(),

            // Web SCRIPT: the picked .scr file arrived — run it through the
            // same runner the native path feeds.
            #[cfg(target_arch = "wasm32")]
            Message::ScriptFilePicked(Some((name, text))) => self.run_script(&name, &text),
            #[cfg(target_arch = "wasm32")]
            Message::ScriptFilePicked(None) => Task::none(),

            // Web DATALINK: the picked .csv's bytes arrived — register them
            // as the link's in-session source, then run the same table-insert
            // path the native typed-path command feeds.
            #[cfg(target_arch = "wasm32")]
            Message::DataLink(DataLinkMsg::CsvPicked(picked)) => self.on_datalink_csv_picked(picked),
            Message::DataLink(DataLinkMsg::CsvRead(read, result)) => self.finish_data_link_csv_read(&read, result),

            // Web CENTERLTYPEFILE: the picked .lin/.dnl file's text arrived —
            // load its linetypes, then record the setting under the file's
            // name (the native command reads the typed path inside
            // `set_centerline_setting` instead).
            #[cfg(target_arch = "wasm32")]
            Message::CenterlineLinetypeFilePicked(Some((name, source))) => {
                let i = self.active_tab;
                crate::io::linetypes::populate_document_from_source(
                    &mut self.tabs[i].scene.document,
                    &source,
                    None,
                );
                self.tabs[i]
                    .scene
                    .set_centerline_setting("CENTERLTYPEFILE", &name);
                self.tabs[i].dirty = true;
                Task::none()
            }
            #[cfg(target_arch = "wasm32")]
            Message::CenterlineLinetypeFilePicked(None) => Task::none(),

            Message::ToggleLayers => {
                if self.show_layers {
                    // In a window of its own it may be behind the main one,
                    // the only place this can be pressed from: bring it up.
                    if let Some(raise) = self.raise_pallet_window(crate::ui::dock::PanelId::Layers)
                    {
                        return raise;
                    }
                    return self.on_dock(crate::ui::dock::DockMsg::Close(
                        crate::ui::dock::PanelId::Layers,
                    ));
                }
                self.open_layers_pallet();
                Task::none()
            }

            Message::ToggleXrefManager => {
                if !self.show_external_references {
                    self.float_on_first_open(crate::ui::dock::PanelId::ExternalReferences);
                }
                self.show_external_references ^= true;
                if self.show_external_references {
                    self.dock_open_at_default(crate::ui::dock::PanelId::ExternalReferences);
                    self.refresh_xref_manager();
                }
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerRefresh) => {
                self.refresh_xref_manager();
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerSelect(id)) => {
                use crate::ui::window::xref_manager::SelectExtend;
                // Normal GUI list behavior off the globally tracked
                // modifiers (same source as the layer list): plain click
                // selects one row, Ctrl/Cmd toggles, Shift extends a range.
                let extend = if self.ctrl_down {
                    SelectExtend::Toggle
                } else if self.shift_down {
                    SelectExtend::Range
                } else {
                    SelectExtend::Single
                };
                self.xref_manager.click_select(&id, extend);
                self.xref_manager.keys_active = true;
                Task::none()
            }
            Message::Xref(XrefMsg::RowRightClick(id)) => {
                self.xref_manager.row_change_path_open = false;
                self.xref_manager.right_click_select(&id);
                self.xref_manager.keys_active = true;
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerToggleTree) => {
                self.xref_manager.toggle_tree();
                Task::none()
            }
            Message::Xref(XrefMsg::ColGrab(i)) => {
                // Start a table-column divider drag; moves arrive via the
                // header's mouse_area (XrefColMove), like the Layers
                // Name-column divider rides ModalDragMove.
                self.xref_col_drag = Some(i);
                self.xref_col_last = None;
                Task::none()
            }
            Message::Xref(XrefMsg::ColMove(p)) => {
                if let Some(i) = self.xref_col_drag {
                    if let Some(last) = self.xref_col_last {
                        self.xref_manager.drag_col_by(i, p.x - last.x);
                    }
                    self.xref_col_last = Some(p);
                }
                Task::none()
            }
            Message::Xref(XrefMsg::ColRelease) => {
                self.xref_col_drag = None;
                self.xref_col_last = None;
                Task::none()
            }
            Message::Xref(XrefMsg::SplitGrab) => {
                self.xref_split_drag = true;
                self.xref_col_last = None;
                Task::none()
            }
            Message::Xref(XrefMsg::SplitMove(p)) => {
                if self.xref_split_drag {
                    if let Some(last) = self.xref_col_last {
                        self.xref_manager.drag_table_by(p.y - last.y);
                    }
                    self.xref_col_last = Some(p);
                }
                Task::none()
            }
            Message::Xref(XrefMsg::SplitRelease) => {
                self.xref_split_drag = false;
                self.xref_col_last = None;
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerTogglePreview) => {
                self.xref_manager.show_preview ^= true;
                Task::none()
            }
            Message::Xref(XrefMsg::PreviewRead(generation, key, preview)) => {
                self.xref_manager.preview_read(generation, key, preview);
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerAttachMenu) => {
                self.xref_manager.attach_open ^= true;
                self.xref_manager.refresh_open = false;
                self.xref_manager.path_open = false;
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerRefreshMenu) => {
                self.xref_manager.refresh_open ^= true;
                self.xref_manager.attach_open = false;
                self.xref_manager.path_open = false;
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerPathMenu) => {
                self.xref_manager.path_open ^= true;
                self.xref_manager.attach_open = false;
                self.xref_manager.refresh_open = false;
                Task::none()
            }
            Message::Xref(XrefMsg::HelpOpen) => {
                self.active_modal = Some(super::super::ModalKind::XrefHelp);
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerDismissMenus) => {
                self.xref_manager.attach_open = false;
                self.xref_manager.refresh_open = false;
                self.xref_manager.path_open = false;
                self.xref_manager.row_change_path_open = false;
                Task::none()
            }
            Message::Xref(XrefMsg::PathPick) => Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select New Path").as_ref())
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => Ok(crate::sys::handle_path(&h)),
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::Xref(XrefMsg::PathPickResult(v0)),
            ),
            Message::Xref(XrefMsg::PathPickResult(Ok(path))) => {
                // Select New Path applies the picked file to the single
                // direct anchor entry (menu gates the rest).
                let i = self.active_tab;
                let anchor = self.xref_manager.anchor.and_then(|a| {
                    self.xref_manager
                        .entries
                        .get(a)
                        .filter(|_| !self.xref_manager.nested.contains(&a))
                        .map(|e| (e.key, e.name.clone()))
                });
                let Some((key, _)) = anchor else {
                    return Task::none();
                };
                let new_raw = path.to_string_lossy().into_owned();
                self.push_undo_snapshot(i, "XREF-PATH");
                match crate::io::xref::set_ref_path(&mut self.tabs[i].scene.document, key, &new_raw)
                {
                    Ok(name) => {
                        self.command_line.push_output(
                            crate::tf!("XREF: Path set for \"{}\" — Reload to apply.", name)
                                .as_ref(),
                        );
                        self.post_ref_op(i);
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
                self.refresh_xref_manager();
                Task::none()
            }
            Message::Xref(XrefMsg::PathPickResult(Err(e))) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("XREF: {e}").as_ref());
                }
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerReloadAll) => {
                self.xref_manager_reload_all();
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerToggleExpand(key)) => {
                self.xref_manager.toggle_expand(key);
                Task::none()
            }
            Message::Xref(XrefMsg::ManagerOp(op)) => {
                self.xref_manager_op(op);
                Task::none()
            }
            Message::Xref(XrefMsg::RowOp(id, op)) => {
                // Open is not a palette op — it navigates to the file.
                if op == crate::ui::window::xref_manager::XrefPaletteOp::Open {
                    self.xref_manager.right_click_select(&id);
                    self.xref_manager.row_change_path_open = false;
                    if let Some(index) = self.xref_manager.row_index(&id) {
                        if let Some(entry) = self.xref_manager.entries.get(index) {
                            if let Some(found) = entry.found_at.clone() {
                                let is_dwg = found.to_ascii_lowercase().ends_with(".dwg")
                                    || found.to_ascii_lowercase().ends_with(".dxf");
                                self.command_line.push_output(
                                    crate::tf!("XOPEN: opening \"{}\".", found).as_ref(),
                                );
                                if is_dwg {
                                    return self.update(Message::OpenRecent(
                                        std::path::PathBuf::from(found),
                                    ));
                                } else {
                                    #[cfg(not(target_arch = "wasm32"))]
                                    let _ = open::that_detached(&found);
                                }
                            } else {
                                self.command_line.push_error(
                                    crate::t!("File not found — check the saved path.").as_ref(),
                                );
                            }
                        }
                    }
                    return Task::none();
                }
                // Attach prompts the file dialog to pick a drawing to attach.
                if matches!(op, crate::ui::window::xref_manager::XrefPaletteOp::Attach) {
                    self.xref_manager.right_click_select(&id);
                    self.xref_manager.row_change_path_open = false;
                    self.command_line.push_output(crate::t!("XATTACH").as_ref());
                    return self.update(Message::XAttachPick);
                }
                // Row-scoped op: select the row first, then run the op.
                self.xref_manager.right_click_select(&id);
                self.xref_manager.row_change_path_open = false;
                self.xref_manager_op(op);
                Task::none()
            }
            Message::Xref(XrefMsg::RowPathPick(id)) => {
                self.xref_manager.right_click_select(&id);
                self.xref_manager.row_change_path_open = false;
                self.update(Message::Xref(XrefMsg::PathPick))
            }
            Message::Xref(XrefMsg::RowFindReplacePrompt(id)) => {
                self.xref_manager.right_click_select(&id);
                self.xref_manager.row_change_path_open = false;
                let prefill = if let Some(index) = self.xref_manager.row_index(&id) {
                    self.xref_manager.entries.get(index).map_or_else(
                        || "XREF Path Find ".to_string(),
                        |entry| {
                            let saved = &entry.saved_path;
                            if let Some(parent) = std::path::Path::new(saved)
                                .parent()
                                .and_then(|p| p.to_str())
                            {
                                if !parent.is_empty() {
                                    format!("XREF Path Find \"{}\" ", parent)
                                } else {
                                    "XREF Path Find ".to_string()
                                }
                            } else {
                                "XREF Path Find ".to_string()
                            }
                        },
                    )
                } else {
                    "XREF Path Find ".to_string()
                };
                self.command_line.input = prefill;
                self.command_line.autocomplete_cursor = None;
                self.command_line.cancel_history_navigation();
                self.command_line.push_info(
                    crate::t!("Specify replacement path: XREF Path Find <old> <new>").as_ref(),
                );
                self.focus_cmd_input()
            }
            Message::Xref(XrefMsg::RowChangePathEnter) => {
                self.xref_manager.row_change_path_open = true;
                Task::none()
            }
            Message::Xref(XrefMsg::RowChangePathLeave) => {
                self.xref_manager.row_change_path_open = false;
                Task::none()
            }
            Message::Xref(XrefMsg::FindReplacePrompt) => {
                // No fields in the panel: prefill the command line so the
                // existing `XREF Path Find <old> <new>` parsing runs it.
                self.command_line.input = "XREF Path Find ".to_string();
                self.command_line.autocomplete_cursor = None;
                self.command_line.cancel_history_navigation();
                self.focus_cmd_input()
            }
            Message::LayerState(msg) => self.update_layer_state(msg),
            // ── Layer Translator (#624) ──────────────────────────────────
            Message::LayerTranslator(LayerTranslatorMsg::Load) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(crate::io::pick_layer_standard_path(), |path| match path {
                        Some(path) => Message::LayerTranslator(LayerTranslatorMsg::Loaded(path)),
                        None => Message::Noop,
                    })
                }
                // Web: read the picked file's bytes and parse them on the
                // worker right away — a name-only path has nothing behind it
                // for `load_targets` to read later.
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        async {
                            crate::io::pick_and_parse_web(
                                crate::t!("Load layer standard").as_ref(),
                                crate::t!("Drawings and standards").as_ref(),
                                &["dwg", "dws", "dwt", "dxf", "DWG", "DWS", "DWT", "DXF"],
                            )
                            .await
                            .and_then(|picked| {
                                picked.map_or(Ok(None), |(name, document)| {
                                    crate::modules::draw::layers::laytrans::targets_from_document(
                                        &document,
                                    )
                                    .map(|targets| Some((name, targets)))
                                })
                            })
                        },
                        |loaded| Message::LayerTranslator(LayerTranslatorMsg::LoadedWeb(loaded)),
                    )
                }
            }
            #[cfg(target_arch = "wasm32")]
            Message::LayerTranslator(LayerTranslatorMsg::LoadedWeb(loaded)) => {
                match loaded {
                    Ok(Some((source_file, targets))) => {
                        let state = self.layer_translator.get_or_insert_with(Default::default);
                        state.source_file = source_file;
                        state.targets = targets;
                        // A target set that no longer contains a mapped name
                        // would translate onto nothing.
                        let names: Vec<String> =
                            state.targets.iter().map(|t| t.name.clone()).collect();
                        state
                            .mappings
                            .retain(|m| names.iter().any(|n| n.eq_ignore_ascii_case(&m.to)));
                        state.selected_to = None;
                    }
                    Err(why) => self
                        .command_line
                        .push_error(crate::tf!("LAYTRANS: {why}.").as_ref()),
                    Ok(None) => {}
                }
                Task::none()
            }
            Message::ShortcutsFileRead(path, rows) => {
                self.finish_shortcuts_import(&path, rows);
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::Loaded(path)) => {
                use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
                let files = LayerFiles {
                    standards: Some(path),
                    ..LayerFiles::default()
                };
                self.read_layer_files(self.active_tab, LayerFileJob::WindowStandards, files)
            }
            Message::LayerTranslator(LayerTranslatorMsg::SelectFrom(name)) => {
                if let Some(state) = self.layer_translator.as_mut() {
                    state.selected_from = Some(name);
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::SelectTo(name)) => {
                if let Some(state) = self.layer_translator.as_mut() {
                    state.selected_to = Some(name);
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::Map) => {
                use crate::modules::draw::layers::laytrans::Mapping;
                if let Some(state) = self.layer_translator.as_mut() {
                    if let (Some(from), Some(to)) =
                        (state.selected_from.take(), state.selected_to.clone())
                    {
                        state
                            .mappings
                            .retain(|m| !m.from.eq_ignore_ascii_case(&from));
                        state.mappings.push(Mapping { from, to });
                    }
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::MapSame) => {
                use crate::modules::draw::layers::laytrans;
                let i = self.active_tab;
                let current = self.tabs[i].active_layer.clone();
                let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
                if let Some(state) = self.layer_translator.as_mut() {
                    for mapping in laytrans::map_same(&sources, &state.targets) {
                        if !state
                            .mappings
                            .iter()
                            .any(|m| m.from.eq_ignore_ascii_case(&mapping.from))
                        {
                            state.mappings.push(mapping);
                        }
                    }
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::Unmap(from)) => {
                if let Some(state) = self.layer_translator.as_mut() {
                    state.mappings.retain(|m| m.from != from);
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::ForceByLayer(value)) => {
                if let Some(state) = self.layer_translator.as_mut() {
                    state.force_bylayer = value;
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::WriteLog(value)) => {
                if let Some(state) = self.layer_translator.as_mut() {
                    state.write_log = value;
                }
                Task::none()
            }
            Message::LayerTranslator(LayerTranslatorMsg::SaveMappings) => Task::perform(
                crate::io::pick_layer_mapping_path(true),
                |path| match path {
                    Some(path) => Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, true)),
                    None => Message::Noop,
                },
            ),
            Message::LayerTranslator(LayerTranslatorMsg::LoadMappings) => Task::perform(
                crate::io::pick_layer_mapping_path(false),
                |path| match path {
                    Some(path) => Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, false)),
                    None => Message::Noop,
                },
            ),
            Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, save)) => {
                self.layer_translator_mappings_file(&path, save)
            }
            Message::Layer(msg) => self.update_layer(msg),
            Message::LayerTranslator(LayerTranslatorMsg::Translate) => {
                use crate::modules::draw::layers::laytrans;
                let Some(state) = self.layer_translator.take() else {
                    return Task::none();
                };
                self.active_modal = None;
                let i = self.active_tab;
                let current = self.tabs[i].active_layer.clone();
                self.push_undo_snapshot(i, "LAYTRANS");
                let report = laytrans::translate(
                    &mut self.tabs[i].scene,
                    &state.mappings,
                    &state.targets,
                    &current,
                    laytrans::Options {
                        force_bylayer: state.force_bylayer,
                    },
                );
                let write_log = state.write_log;
                let task = self.finish_layer_translation(i, report);
                if write_log {
                    self.write_layer_translation_log(i);
                }
                task
            }

            Message::WindowCloseRequested(id) => {
                if self.main_window == Some(id) {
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

            Message::OsWindowClosed(id) => {
                // Closing the main window exits; a window of its own (a tool
                // dialog or pallet) only goes away.
                if self.main_window == Some(id) {
                    return self.exit_app();
                }
                #[cfg(not(target_arch = "wasm32"))]
                self.os_window_closed(id);
                Task::none()
            }

            // ── Layer panel messages ───────────────────────────────────────

            Message::LayerImport(msg) => self.on_layer_import(msg),

            // A click moved focus off the name field: keep what was typed, as
            // Enter would. An untouched name stays open (the field may not have
            // taken focus yet on the click that opened it).

            // A click moved focus off the transparency field: apply what was
            // typed, as Enter would.

            // ── Cursor / viewport messages ─────────────────────────────────
            Message::CursorMoved(p, viewport) => self.on_cursor_moved(p, viewport),

            // A multi-finger gesture owns the pointer while it runs.
            Message::ViewportMove(_)
            | Message::ViewportLeftPressAt(_)
            | Message::ViewportLeftPress
            | Message::ViewportLeftRelease
            | Message::PaneMove(..)
            | Message::PanePress(_)
            | Message::PanePressAt(..)
            | Message::PaneRelease(_)
                if self.touch.active() =>
            {
                Task::none()
            }

            // The navigation style may take a left or right press (and its
            // release) for a view drag; otherwise it runs its normal path.
            message @ (Message::ViewportLeftPressAt(_)
            | Message::ViewportLeftPress
            | Message::PanePress(_)
            | Message::PanePressAt(..))
                if !self.nav_replay =>
            {
                match self.nav_press(true, &message) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(message),
                }
            }
            message @ (Message::ViewportLeftRelease | Message::PaneRelease(_))
                if !self.nav_replay =>
            {
                match self.nav_release(true) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(message),
                }
            }
            Message::ViewportRightPress if !self.nav_replay => {
                match self.nav_press(false, &Message::ViewportRightPress) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(Message::ViewportRightPress),
                }
            }
            Message::ViewportRightRelease if !self.nav_replay => match self.nav_release(false) {
                Some(task) => task,
                None => self.update_navigation_passthrough(Message::ViewportRightRelease),
            },

            Message::ViewportMove(p) => self.on_pointer_move_coalesced(p),

            Message::ViewportExit => self.on_viewport_exit(),

            // ── Per-pane Model viewport ───────────────────────────────────
            Message::PaneResized(ev) => self.on_pane_resized(ev),
            Message::PaneClicked(pane) => self.on_pane_clicked(pane),
            Message::PaneDragged(ev) => self.on_pane_dragged(ev),
            Message::PaneMove(idx, local) => {
                if self.color_picker.is_some() {
                    return Task::none();
                }
                let p = self.pane_canvas_point(idx, local);
                // While dragging a pane, just track the cursor (no focus swap or
                // snap) so the drop target reads cleanly.
                if self.pane_move_from.is_some() {
                    let mut sel = self.tabs[self.active_tab].scene.selection.borrow_mut();
                    sel.input.last_move_pos = Some(p);
                    sel.input.pointer_away = false;
                    return Task::none();
                }
                self.focus_model_pane(idx);
                self.on_pointer_move_coalesced(p)
            }
            Message::ViewportHighlightToggle => {
                let on = !self.model_space.viewport_hover_highlight;
                self.model_space.viewport_hover_highlight = on;
                self.command_line
                    .push_info(&format!("VPHIGHLIGHT = {}", on as u8));
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::ViewportHighlightOpacity(op) => {
                let op = op.min(100);
                if op != self.model_space.viewport_hover_opacity {
                    self.model_space.viewport_hover_opacity = op;
                    // No echo: a wheel spin is many steps, and the chip's
                    // tooltip and the outline itself show the value.
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            Message::ViewportOutlineSwitchHover(on) => {
                self.outline_switch_hover = on;
                Task::none()
            }
            Message::PaneMoveStart => {
                let i = self.active_tab;
                self.pane_move_from = Some(self.tabs[i].scene.active_model_tile.get());
                Task::none()
            }
            Message::PanePressAt(idx, local) => {
                self.pane_move_from = None;
                self.focus_model_pane(idx);
                let position = self.pane_canvas_point(idx, local);
                self.update(Message::ViewportLeftPressAt(position))
            }
            Message::PanePress(idx) => {
                // A click-away into the drawing area re-syncs the active-row
                // highlight against real focus before the pick runs.
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = self.commit_active_prop_field();
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                // A fresh press ends any stale (un-dropped) pane move.
                self.pane_move_from = None;
                self.focus_model_pane(idx);
                Task::batch(vec![sweep, self.on_viewport_left_press()])
            }
            Message::PaneRelease(idx) => {
                // Finishing a pane-move drag: swap the source pane with the one
                // released over, instead of the normal release handling.
                if let Some(from) = self.pane_move_from.take() {
                    let i = self.active_tab;
                    self.tabs[i].scene.swap_model_panes(from, idx);
                    self.tabs[i].scene.camera_generation += 1;
                    return Task::none();
                }
                self.focus_model_pane(idx);
                self.on_viewport_left_release()
            }
            Message::PaneRightPress(idx) => {
                self.focus_model_pane(idx);
                self.update(Message::ViewportRightPress)
            }
            Message::PaneRightRelease(idx) => {
                self.focus_model_pane(idx);
                self.update(Message::ViewportRightRelease)
            }
            Message::PaneMiddlePress(idx) => {
                self.focus_model_pane(idx);
                self.update(Message::ViewportMiddlePress)
            }
            Message::PaneMiddleRelease(idx) => {
                self.focus_model_pane(idx);
                self.update(Message::ViewportMiddleRelease)
            }
            Message::PaneScroll(idx, d) => {
                self.focus_model_pane(idx);
                self.update(Message::ViewportScroll(d))
            }

            Message::ViewportLeftPressAt(position) => {
                // Use the pointer location captured by the actual button
                // event. The last hover can lag behind fast cursor motion,
                // particularly while expensive OSNAP/OTRACK previews run.
                self.snap_dwell = None;
                // Clicking the drawing ends the walk list's claim on the arrow
                // keys; the pallet stays open and keeps its selection.
                self.layer_walk_lost_focus();
                let tab = &self.tabs[self.active_tab];
                // Ordinary selection does not consume a snapped point. Running
                // ViewportMove here repeated the full snap/hover query at click
                // time, even though the selection handlers pick from the exact
                // screen position themselves. Keep command picks on the full
                // path unless they use the existing lightweight point-pick path.
                let plain_selection_press = tab.active_cmd.is_none()
                    && tab.active_grip.is_none()
                    && !tab.orbit_mode
                    && !tab.pan_mode
                    && !tab.zoom_dynamic_mode;
                // A point command resolves snapping and Dynamic UCS from this
                // exact press in on_viewport_left_release. Running a full move
                // pass first would repeat the dense-scene snap before the click.
                let press_move_started = crate::perf::enabled().then(Instant::now);
                let (moved, cursor_path) = if plain_selection_press {
                    self.set_cursor_for_press(position);
                    (Task::none(), "selection-projection")
                } else if self.command_picks_on_press()
                    && tab.active_cmd.as_ref().is_some_and(|command| {
                        !command.needs_entity_pick() && !command.needs_structure_point_pick()
                    })
                    && tab.active_grip.is_none()
                    && !tab.orbit_mode
                    && !tab.pan_mode
                    && !tab.zoom_dynamic_mode
                {
                    self.set_cursor_for_press(position);
                    (Task::none(), "point-projection")
                } else {
                    (self.on_viewport_move(position), "full-move")
                };
                let press_move_ms = crate::perf::elapsed_ms(press_move_started);
                if press_move_ms >= 1.0 {
                    crate::perf_record!(
                        "[perf] pointer-press-cursor path={cursor_path} total={press_move_ms:.1}ms"
                    );
                }
                self.graphic_attributes.open_menu = None;
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = self.commit_active_prop_field();
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                Task::batch(vec![moved, sweep, self.on_viewport_left_press()])
            }

            Message::ViewportLeftPress => {
                self.graphic_attributes.open_menu = None;
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = self.commit_active_prop_field();
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                Task::batch(vec![sweep, self.on_viewport_left_press()])
            }

            Message::ViewportLeftRelease => self.on_viewport_left_release(),
            Message::ViewportLeftReleaseCaptured => {
                // The press that closed a popup reached the viewport, its
                // release did not: without this the held press turns every
                // later move into a lasso that no click can end.
                let i = self.active_tab;
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                if sel.input.left_down {
                    sel.clear_left_selection_gesture();
                    drop(sel);
                    self.drag_move = None;
                }
                Task::none()
            }

            Message::ViewportRightPress => {
                self.graphic_attributes.open_menu = None;
                let i = self.active_tab;
                self.tabs[i].measurement.dismiss_result();
                self.ribbon.close_dropdown();
                // Shift+RMB: the one-shot snap override menu at the cursor —
                // pick a snap for just the next point, then it expires (#337).
                if self.shift_down {
                    let pos = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                    if let Some(p) = pos {
                        self.snap_override_popup = Some(p);
                    }
                    return Task::none();
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                let Some(p) = sel.input.last_move_pos else {
                    return Task::none();
                };
                sel.menu.close();
                sel.input.right_down = true;
                sel.input.right_press_pos = Some(p);
                sel.input.right_press_time = Some(iced::time::Instant::now());
                sel.input.right_last_pos = Some(p);
                sel.input.right_dragging = false;
                Task::none()
            }

            Message::ViewportRightRelease => {
                let i = self.active_tab;
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                let Some(click_pos) = sel.input.last_move_pos else {
                    return Task::none();
                };
                if !sel.input.right_down {
                    return Task::none();
                }
                let was_click = !sel.input.right_dragging;
                // How long the button was held, for the time-sensitive mode.
                let held_ms = sel
                    .input
                    .right_press_time
                    .map_or(0, |t| t.elapsed().as_millis() as i32);
                sel.input.right_down = false;
                sel.input.right_press_pos = None;
                sel.input.right_press_time = None;
                sel.input.right_last_pos = None;
                sel.input.right_dragging = false;
                sel.orbit.pivot = None;
                if !was_click {
                    return Task::none();
                }
                // A command name (or option keyword / value) typed into the
                // command line but not yet entered runs on right-click, exactly
                // as pressing Enter would. Route through CommandFinalize — the
                // canonical Enter action — so the same MText / grip-popup guards
                // apply and a non-empty line is forwarded to the submit path.
                // Without this the typed text would be swallowed by the context
                // menu (when idle) or the Enter cycle. Every other right-click
                // behaviour below is unchanged and only applies when the command
                // line is empty. Pending text always runs and resets the Enter
                // cycle so the next right-click acts as Enter again.
                if !self.command_line.input.trim().is_empty() {
                    sel.input.right_click_entered = false;
                    drop(sel);
                    return self.update(Message::CommandFinalize);
                }
                // The Quad cursor menu, when it exists, owns the right-click
                // like commercial solutions do (docs/quad-menu.md §3.4): the
                // hovered default command launches, the Selection quad
                // replaces the legacy menu on a selection, the No Selection
                // quad appears in the void — and the legacy path below
                // answers everything else (a command running keeps it
                // entirely).
                drop(sel);
                if self.quad && self.tabs[i].active_cmd.is_none() {
                    // The takeover needs the press duration the time-sensitive
                    // modes use below: a quick click launches, a hold opens
                    // the No Selection quad (docs/quad-menu.md §3.4).
                    if let Some(task) = self.quad_right_click_takeover(click_pos, held_ms) {
                        return task;
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                // A right-click. What it does is the user's choice (Options →
                // User Preferences, SHORTCUTMENU in commercial solutions):
                //  • Shortcut menu — always open the context menu, whose
                //    default row (Enter / Repeat) sits under the pointer.
                //  • Time-sensitive — a quick click is Enter while a command
                //    runs (repeat the last command when idle); a held click
                //    opens the menu.
                //  • Enter first — while a command is active the first
                //    right-click acts as Enter and a second consecutive one
                //    opens the menu; idle always opens the menu. Any other
                //    interaction — a left-click pick or a new command — resets
                //    that cycle so the next right-click is Enter again.
                let has_cmd = self.tabs[i].active_cmd.is_some();
                let open_menu = match self.right_click_mode {
                    super::super::settings::RightClickMode::ShortcutMenu => true,
                    super::super::settings::RightClickMode::TimeSensitive => {
                        held_ms >= self.right_click_hold_ms
                    }
                    super::super::settings::RightClickMode::EnterFirst => {
                        !(has_cmd && !sel.input.right_click_entered)
                    }
                };
                if !open_menu {
                    sel.input.right_click_entered = true;
                    drop(sel);
                    // CommandFinalize is Enter during a command and "repeat
                    // the last command" when idle — exactly the quick
                    // right-click.
                    return self.update(Message::CommandFinalize);
                }
                sel.input.right_click_entered = false;
                self.menu_bar_popup = None;
                // A menu closed by a click elsewhere left its editor behind:
                // a new right-click opens the menu itself (#2619).
                self.context_menu_editing = None;
                sel.menu.open(click_pos);
                drop(sel);
                // Take the keyboard away from the command-line field so keys
                // reach the menu through the global subscription; the field
                // is re-focused when the menu closes.
                self.unfocus_widgets()
            }

            Message::ViewportMiddlePress => {
                self.graphic_attributes.open_menu = None;
                let i = self.active_tab;
                self.nav_resync_held();
                self.nav_held.middle = true;
                self.nav_drag_by_button = false;
                self.nav_middle_press = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                self.on_viewport_middle_press()
            }

            Message::ViewportMiddleRelease => {
                self.nav_held.middle = false;
                self.nav_zoom_latched = false;
                let i = self.active_tab;
                // FreeCAD CAD: once the right button is down the orbit goes
                // on without the middle one.
                if self.nav_claimed.right
                    && self
                        .navigation_style
                        .action(
                            self.nav_held,
                            self.shift_down,
                            self.ctrl_down,
                            self.alt_down,
                            true,
                        )
                        .is_some()
                {
                    self.nav_drag_by_button = true;
                    return Task::none();
                }
                let at = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                let click = matches!(
                    (self.nav_middle_press.take(), at),
                    (Some(from), Some(at)) if (at.x - from.x).hypot(at.y - from.y) < 3.0
                );
                if click && self.navigation_style.middle_click_recenters() {
                    if let Some(at) = at {
                        self.nav_recenter_at(i, at);
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                sel.input.middle_down = false;
                sel.input.middle_last_pos = None;
                // End of a Shift+MMB orbit — drop the captured pivot so the next
                // gesture recomputes it against the current selection. (#229)
                sel.orbit.pivot = None;
                drop(sel);
                self.arm_hover_after_navigation(i);
                self.refresh_pointer_after_navigation(i)
            }

            Message::ViewportScroll(delta) => self.on_viewport_scroll(delta),

            Message::ViewportClick(viewport) => self.on_viewport_click(viewport),

            // The ribbon knows the window's width from the start, not only
            // after the first resize.
            Message::WindowOpened(id, w, h) => {
                if Some(id) == self.main_window {
                    let resized = self.update(Message::WindowResized(w, h));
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
                    return resized;
                }
                Task::none()
            }
            Message::WindowResized(w, h) => {
                self.vp_size = ((w - 440.0).max(200.0), h);
                self.win_size = (w, h);
                self.ribbon.set_window_size((w, h));
                // A resize may have maximized or restored the window (a
                // double click, a snap, the system menu): the title bar's
                // maximize button follows.
                match self.main_window {
                    Some(id) if self.draws_title_bar() => {
                        iced::window::is_maximized(id).map(|max| {
                            Message::TitleBar(crate::ui::title_bar::TitleBarMsg::Maximized(max))
                        })
                    }
                    _ => Task::none(),
                }
            }

            Message::ViewCubeSnap(region) => self.on_view_cube_snap(region),
            Message::ViewCubeSnapWorld(region) => self.on_view_cube_snap_world(region),

            Message::ViewCubeHome => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                let r_ucs = self.tabs[i].scene.viewcube_ucs_mat();
                if self.tabs[i].scene.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.home_view(r_ucs));
                } else {
                    self.tabs[i].scene.camera.borrow_mut().home_view(r_ucs);
                }
                self.tabs[i].scene.camera_generation += 1;
                self.command_line
                    .push_output(crate::t!("View: Home").as_ref());
                Task::none()
            }

            Message::ViewCubeRoll(cw) => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                let ang = if cw {
                    std::f32::consts::FRAC_PI_2
                } else {
                    -std::f32::consts::FRAC_PI_2
                };
                if self.tabs[i].scene.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.roll_by(ang));
                } else {
                    self.tabs[i].scene.camera.borrow_mut().roll_by(ang);
                }
                self.tabs[i].scene.camera_generation += 1;
                Task::none()
            }

            Message::ViewCubeNudge(dir) => {
                use crate::scene::NudgeDir;
                let (horizontal, positive) = match dir {
                    NudgeDir::Up => (false, false),
                    NudgeDir::Down => (false, true),
                    NudgeDir::Left => (true, false),
                    NudgeDir::Right => (true, true),
                };
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                if self.tabs[i].scene.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.nudge_90(horizontal, positive));
                } else {
                    self.tabs[i]
                        .scene
                        .camera
                        .borrow_mut()
                        .nudge_90(horizontal, positive);
                }
                self.tabs[i].scene.camera_generation += 1;
                Task::none()
            }

            Message::SetViewcubeUcs(name) => {
                let i = self.active_tab;
                let mut changed = false;
                if name.is_empty() || name == "WCS" {
                    self.tabs[i].active_ucs = None;
                    self.command_line
                        .push_output(crate::t!("UCS: World").as_ref());
                    changed = true;
                } else if let Some(named) = self.tabs[i].scene.document.ucss.get(&name).cloned() {
                    self.tabs[i].active_ucs = Some(named);
                    self.command_line
                        .push_output(crate::tf!("UCS: {}", name).as_ref());
                    changed = true;
                }
                if changed {
                    self.commit_active_ucs_change(i, "UCS");
                    self.tabs[i].scene.camera_generation += 1;
                }
                Task::none()
            }

            Message::PluginFrameDrawn => {
                self.on_plugin_frame_drawn();
                Task::none()
            }
            Message::PluginFrameResume => self.resume_plugin_frame(),
            Message::PluginRunWake => self.on_plugin_run_wake(),
            Message::PluginRunCancel => {
                self.cancel_plugin_run();
                Task::none()
            }
            Message::LayoutSettled => {
                // Restore the scene after the notice redraw.
                self.layout_settling = false;
                Task::none()
            }
            Message::GripDwellTick => {
                let i = self.active_tab;
                // Reuse the move-time logic — `p` is the last cursor
                // position the viewport saw, which is also what the
                // hover state was last set with.
                let p = self.tabs[i]
                    .scene
                    .selection
                    .borrow()
                    .input
                    .last_move_pos
                    .unwrap_or(self.cursor_pos);
                self.update_grip_hover(i, p);
                Task::none()
            }

            Message::HoverDwellTick => self.on_hover_dwell_tick(),
            Message::MoveCoalesceTick => self.on_move_coalesce_tick(),
            Message::BoxPreviewTick => self.on_box_preview_tick(),
            Message::PropertiesRefreshTick => self.on_properties_refresh_tick(),

            Message::SnapDwellTick => self.on_snap_dwell_tick(),

            Message::InteractionIndexReady {
                tab_id,
                epoch,
                source,
                wires,
                index,
                build_ms,
            } => {
                if self.active_interaction_index == Some((tab_id, epoch, source)) {
                    self.active_interaction_index = None;
                }
                let installed = self
                    .tabs
                    .iter()
                    .position(|tab| tab.id == tab_id)
                    .is_some_and(|i| {
                        self.tabs[i]
                            .scene
                            .install_prepared_interaction_index(epoch, source, wires, index)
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
                )) = self.queued_interaction_indices.pop_front()
                {
                    let Some(i) = self.tabs.iter().position(|tab| tab.id == queued_tab) else {
                        continue;
                    };
                    let stale = self.tabs[i].scene.geometry_epoch != queued_epoch
                        || std::sync::Arc::as_ptr(&queued_wires) as usize != queued_source;
                    let (wires, screen_height) = if stale {
                        (
                            self.tabs[i].scene.hit_test_wires(),
                            self.tabs[i].scene.selection.borrow().view.vp_size.1,
                        )
                    } else {
                        (queued_wires, screen_height)
                    };
                    if let Some(task) = self.prepare_interaction_index_task(i, wires, screen_height)
                    {
                        return task;
                    }
                }
                if self.active_interaction_index.is_none() && !self.tabs.is_empty() {
                    let i = self.active_tab.min(self.tabs.len() - 1);
                    let wires = self.tabs[i].scene.hit_test_wires();
                    let screen_height = self.tabs[i].scene.selection.borrow().view.vp_size.1;
                    self.prepare_interaction_index_task(i, wires, screen_height)
                        .unwrap_or_else(Task::none)
                } else {
                    Task::none()
                }
            }

            Message::VisibilityPick(idx) => {
                if let Some(popup) = self.visibility_popup.take() {
                    self.apply_visibility_state(popup.insert_handle, idx);
                }
                Task::none()
            }
            Message::TableRowPick(idx) => {
                if let Some(popup) = self.table_popup.take() {
                    self.apply_table_row(popup.insert_handle, idx);
                }
                Task::none()
            }
            Message::TestVisibilityPick(idx) => {
                let i = self.active_tab;
                if let Some(insert) = self.tabs[i].block_test.as_ref().map(|test| test.insert) {
                    self.apply_visibility_state(insert, idx);
                    self.finish_pending_history(i);
                    self.refresh_properties();
                }
                Task::none()
            }
            Message::TestLookupPick(idx) => {
                let i = self.active_tab;
                let Some((insert, baseline)) = self.tabs[i]
                    .block_test
                    .as_ref()
                    .map(|test| (test.insert, test.baseline.clone()))
                else {
                    return Task::none();
                };
                if self.reject_locked_edit(i, insert) {
                    return Task::none();
                }
                let Some(value) = self
                    .test_block_widgets(i)
                    .and_then(|widgets| widgets.lookup)
                    .and_then(|widget| widget.items.get(idx).cloned())
                else {
                    return Task::none();
                };
                let result = crate::scene::block_lookup::evaluate_test_choice(
                    &self.tabs[i].scene.document,
                    baseline.as_ref(),
                    insert,
                    &value,
                );
                match result {
                    Ok(Some(staged)) => {
                        self.push_undo_snapshot(i, "Lookup value");
                        self.apply_action_document_and_bump(i, staged);
                        self.tabs[i].dirty = true;
                        self.finish_pending_history(i);
                        self.refresh_properties();
                    }
                    Ok(None) => {}
                    Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
                }
                Task::none()
            }
            Message::GripMenuPick(idx) => self.on_grip_menu_pick(idx),

            // ── Snap / mode toggles ───────────────────────────────────────
            Message::ToggleSnapEnabled => {
                self.snapper.toggle_global();
                self.sync_vport_display(self.active_tab);
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::ToggleSnap3dEnabled => {
                self.snapper.toggle_snap3d();
                self.sync_vport_display(self.active_tab);
                Task::none()
            }
            Message::ToggleGridSnap => {
                self.snapper.toggle_grid_snap();
                self.sync_vport_display(self.active_tab);
                let snap_on = self.snapper.grid_snap();
                self.show_toggle_in_drafting_settings(|state| state.snap_on = snap_on);
                Task::none()
            }
            Message::ToggleIsometricDrafting => {
                self.isometric_drafting = !self.isometric_drafting;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::SetIsoPlane(plane) => {
                self.isometric_drafting = true;
                self.iso_plane = plane;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::CycleIsoPlane => {
                if self.isometric_drafting {
                    self.iso_plane = self.iso_plane.next();
                } else {
                    self.isometric_drafting = true;
                }
                self.command_line.push_output(
                    crate::tf!("Isometric plane: {}.", self.iso_plane.label()).as_ref(),
                );
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::ResetDraftingRotation => {
                self.snap_angle_deg = 0.0;
                let i = self.active_tab;
                if self.tabs[i].active_ucs.is_some() {
                    self.tabs[i].active_ucs = None;
                    self.commit_active_ucs_change(i, "UCS");
                    self.tabs[i].scene.camera_generation += 1;
                }
                self.command_line
                    .push_output(crate::t!("Drafting rotation reset to World at 0°.").as_ref());
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::ToggleGrid => {
                self.show_grid ^= true;
                self.sync_vport_display(self.active_tab);
                let grid_on = self.show_grid;
                self.show_toggle_in_drafting_settings(|state| state.grid_on = grid_on);
                Task::none()
            }
            Message::ToggleOrtho => {
                self.ortho_mode ^= true;
                if self.ortho_mode {
                    self.polar_mode = false;
                }
                // If the user manually toggles ortho during a command that
                // suppressed it (e.g. RECTANG), the toggle is permanent —
                // don't restore the pre-command state when the command ends.
                self.rect_suppressed_ortho = false;
                Task::none()
            }
            Message::ToggleLineweightDisplay => {
                let i = self.active_tab;
                if i < self.tabs.len() {
                    let h = &mut self.tabs[i].scene.document.header;
                    h.lineweight_display = !h.lineweight_display;
                    // No retessellate — the wire shader reads the flag from uniforms.
                    self.tabs[i].dirty = true;
                }
                Task::none()
            }
            Message::CycleCoordsMode => {
                // $COORDS 0 (static) → 1 (live absolute) → 2 (polar) → 0.
                let i = self.active_tab;
                if i < self.tabs.len() {
                    let mode = {
                        let h = &mut self.tabs[i].scene.document.header;
                        h.coords_mode = (h.coords_mode + 1).rem_euclid(3);
                        h.coords_mode
                    };
                    self.tabs[i].dirty = true;
                    let label = match mode {
                        0 => "static",
                        2 => "polar",
                        _ => "live",
                    };
                    self.command_line
                        .push_output(crate::tf!("COORDS = {mode} ({label})").as_ref());
                }
                Task::none()
            }
            Message::ResolveOneParametricConflict => {
                self.resolve_one_parametric_conflict();
                Task::none()
            }
            Message::TogglePolar => {
                self.polar_mode ^= true;
                if self.polar_mode {
                    self.ortho_mode = false;
                }
                Task::none()
            }
            Message::ToggleDynInput => {
                self.set_dyn_input(!self.dyn_input);
                Task::none()
            }
            Message::ToggleViewCube => {
                self.show_viewcube ^= true;
                self.ribbon.set_viewcube(self.show_viewcube);
                Task::none()
            }
            Message::ToggleProperties => {
                let id = crate::ui::dock::PanelId::Properties;
                // Open but tucked away (an auto-hiding edge, another group
                // shown): the shortcut brings it into view (#2251).
                if self.dock_panel_visible(id) && !self.dock_panel_on_screen(id) {
                    self.dock_reveal(id);
                    return Task::none();
                }
                let open = !self.dock_panel_visible(id);
                // Hiding the panel takes its lists with it; a flag left behind
                // would keep the keyboard guard swallowing keys.
                self.tabs[self.active_tab].properties.open_block_picker = None;
                self.tabs[self.active_tab].properties.open_choice = None;
                if self.clean_screen {
                    // Shown over clean screen without changing the panel's
                    // normal state.
                    self.clean_screen_properties = open;
                    if !open {
                        return Task::none();
                    }
                }
                self.dock_set_open(id, open)
            }
            Message::ToggleGraphicAttributes => {
                let id = crate::ui::dock::PanelId::GraphicAttributes;
                let open = !self.show_graphic_attributes;
                if open {
                    self.dock.dock_below_properties(id);
                }
                self.dock_set_open(id, open)
            }
            Message::ToggleFileTabs => {
                self.show_file_tabs ^= true;
                self.ribbon.set_file_tabs(self.show_file_tabs);
                self.save_config();
                Task::none()
            }
            Message::ToggleLayoutTabs => {
                self.show_layout_tabs ^= true;
                self.ribbon.set_layout_tabs(self.show_layout_tabs);
                self.save_config();
                Task::none()
            }
            Message::ToggleOTrack => {
                self.snapper.otrack_enabled ^= true;
                if !self.snapper.otrack_enabled {
                    self.snapper.clear_tracking();
                    self.otrack_active = None;
                    self.otrack_cross = None;
                    self.otrack_kind = None;
                }
                Task::none()
            }
            Message::SetPolarAngle(deg) => {
                self.polar_increment_deg = deg;
                self.polar_mode = true;
                self.ortho_mode = false;
                self.polar_popup_open = false;
                Task::none()
            }
            Message::TogglePolarPopup => {
                // MenuBar owns its open state. Reset only the transient field
                // whenever the caret starts a fresh interaction.
                self.polar_custom_input.clear();
                Task::none()
            }
            Message::ClosePolarPopup => {
                self.polar_popup_open = false;
                Task::none()
            }
            Message::PolarCustomInput(s) => {
                self.polar_custom_input = s;
                Task::none()
            }
            Message::SubmitPolarCustom => {
                // Accept any positive angle up to a full turn; ignore garbage.
                if let Ok(v) = self.polar_custom_input.trim().parse::<f32>() {
                    if v > 0.0 && v <= 360.0 {
                        self.polar_increment_deg = v;
                        self.polar_mode = true;
                        self.ortho_mode = false;
                    }
                }
                self.polar_custom_input.clear();
                self.polar_popup_open = false;
                Task::none()
            }
            Message::SetAnnotationScale(scale) => {
                self.scale_popup_open = false;
                let auto_scale = self.annotation_auto_scale;
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let previous = tab.scene.displayed_annotation_scale_handle();
                    if let Some(handle) = tab.scene.set_annotation_scale_named(&scale) {
                        if auto_scale > 0 {
                            tab.scene.add_annotation_scale_to_objects(
                                handle,
                                previous,
                                auto_scale as u8,
                            );
                        }
                        tab.dirty = true;
                    }
                }
                Task::none()
            }
            Message::SetViewportScale(scale) => {
                self.scale_popup_open = false;
                let auto_scale = self.annotation_auto_scale;
                // Say why nothing changed instead of leaving the list silent
                // (#2626).
                if let Some(tab) = self.tabs.get(self.active_tab) {
                    match tab.scene.scale_target_viewport() {
                        None => {
                            self.command_line.push_error(
                                crate::t!(
                                    "Select a viewport or double-click into one to set its scale."
                                )
                                .as_ref(),
                            );
                            return Task::none();
                        }
                        Some(viewport) if tab.scene.viewport_display_locked(viewport) => {
                            self.command_line.push_error(
                                crate::t!("The viewport's display is locked; unlock it to change its scale.")
                                    .as_ref(),
                            );
                            return Task::none();
                        }
                        Some(_) => {}
                    }
                }
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let previous = tab.scene.displayed_annotation_scale_handle();
                    if let Some(handle) = tab.scene.set_viewport_scale_named(&scale) {
                        if auto_scale > 0 {
                            tab.scene.add_annotation_scale_to_objects(
                                handle,
                                previous,
                                auto_scale as u8,
                            );
                        }
                        tab.dirty = true;
                    }
                }
                Task::none()
            }
            Message::ToggleAnnotationVisibility => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let value = !tab.scene.annotation_all_visible();
                    tab.scene.set_annotation_all_visible(value);
                    tab.dirty = true;
                }
                Task::none()
            }
            Message::ToggleAnnotationAutoAdd => {
                self.annotation_auto_scale = match self.annotation_auto_scale {
                    0 => 4,
                    value => -value,
                };
                Task::none()
            }
            Message::SyncViewportAnnotationScale => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    if tab.scene.sync_viewport_annotation_scale() {
                        tab.dirty = true;
                    }
                }
                Task::none()
            }
            Message::ToggleViewportLock => {
                let i = self.active_tab;
                let scene = &self.tabs[i].scene;
                let lock = scene.viewports_display_locked() == Some(false);
                let handles = scene.lockable_viewports();
                self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                    if let Some(document::EntityType::Viewport(vp)) =
                        app.tabs[i].scene.document.get_entity_mut(handle)
                    {
                        vp.status.locked = lock;
                    }
                });
                Task::none()
            }
            Message::ToggleScalePopup => {
                self.scale_popup_open ^= true;
                Task::none()
            }
            Message::CloseScalePopup => {
                self.scale_popup_open = false;
                Task::none()
            }
            Message::ScaleManager(msg) => self.update_scale_manager(msg),
            Message::AnnoObject(AnnoObjectMsg::ScaleOpen) => {
                // The dialog edits the selected objects' per-scale memberships.
                let i = self.active_tab;
                let handles: Vec<_> = self
                    .property_target_handles(i)
                    .into_iter()
                    .filter(|handle| {
                        self.tabs[i]
                            .scene
                            .document
                            .get_entity(*handle)
                            .is_some_and(crate::scene::annotative::supports_annotation_context)
                    })
                    .collect();
                if handles.is_empty() {
                    self.command_line.push_info(
                        crate::t!("The selected object does not support annotation scales.")
                            .as_ref(),
                    );
                } else {
                    self.anno_object_scale_target = Some(handles[0]);
                    self.anno_object_scale_extra = handles[1..].to_vec();
                    let document = &self.tabs[i].scene.document;
                    self.anno_object_scale = crate::ui::style::anno_object_scale::State {
                        staged: handles
                            .iter()
                            .map(|handle| {
                                let names = crate::scene::annotative::object_scale_memberships(
                                    document, *handle,
                                )
                                .into_iter()
                                .map(|(name, _)| name)
                                .collect();
                                (*handle, names)
                            })
                            .collect(),
                        order: self.tabs[i].scene.scale_names_in_list_order(),
                        ..Default::default()
                    };
                    self.active_modal = Some(crate::app::ModalKind::AnnoObjectScale);
                }
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleCommon(common)) => {
                self.anno_object_scale.common_only = common;
                // The shared list opens on its first scale when none of the
                // selected ones is in it.
                if common && self.anno_object_scale.selected_listed().is_empty() {
                    self.anno_object_scale.selected = self
                        .anno_object_scale
                        .listed()
                        .into_iter()
                        .take(1)
                        .collect();
                }
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleSelect(name)) => {
                let (ctrl, shift) = (self.ctrl_down, self.shift_down);
                self.anno_object_scale.click(name, ctrl, shift);
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleAdd) => {
                self.anno_object_scale.adding = Some(Vec::new());
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleAddToggle(name)) => {
                if let Some(ticked) = self.anno_object_scale.adding.as_mut() {
                    if let Some(at) = ticked.iter().position(|t| t.eq_ignore_ascii_case(&name)) {
                        ticked.remove(at);
                    } else {
                        ticked.push(name);
                    }
                }
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleAddCancel) => {
                self.anno_object_scale.adding = None;
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleAddOk) => {
                // The ticked scales go to every edited object lacking them,
                // in the drawing's list order.
                let ticked = self.anno_object_scale.adding.take().unwrap_or_default();
                let order = self.tabs[self.active_tab].scene.scale_names_in_list_order();
                for name in order
                    .iter()
                    .filter(|name| ticked.iter().any(|t| t.eq_ignore_ascii_case(name)))
                {
                    for (_, scales) in &mut self.anno_object_scale.staged {
                        if !scales.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                            scales.push(name.clone());
                        }
                    }
                }
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleDelete) => {
                if self.anno_object_scale.can_delete() {
                    self.anno_object_scale.delete_picked();
                }
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleOk) => {
                self.apply_anno_object_scale();
                self.close_active_modal();
                Task::none()
            }
            Message::Prop(msg) => self.update_prop(msg),
            Message::HyperlinkUrlChanged(value) => {
                self.hyperlink_editor_url = value;
                self.hyperlink_editor_dirty = true;
                Task::none()
            }
            Message::HyperlinkDescriptionChanged(value) => {
                self.hyperlink_editor_description = value;
                self.hyperlink_editor_dirty = true;
                Task::none()
            }
            Message::HyperlinkApply => {
                if !self.hyperlink_editor_dirty {
                    self.close_active_modal();
                    return Task::none();
                }
                let url = self.hyperlink_editor_url.trim().to_owned();
                if self.hyperlink_editor_mixed
                    && url.is_empty()
                    && !self.hyperlink_options.view_target
                {
                    self.command_line.push_info(
                        crate::t!("Enter a URL, or use Remove to clear all hyperlinks.").as_ref(),
                    );
                    return Task::none();
                }
                let description = self.hyperlink_editor_description.trim().to_owned();
                if self.hyperlink_editor_block.is_some() {
                    return self.apply_block_property_hyperlink(&url, &description);
                }
                if let Some(block_def) = self.block_definition.as_mut() {
                    block_def.hyperlink_url = url;
                    block_def.hyperlink_desc = description;
                    self.active_modal = Some(crate::app::ModalKind::BlockDefinition);
                    return Task::none();
                }
                let link = self.hyperlink_from_dialog();
                let i = self.active_tab;
                let handles = self.hyperlink_editor_handles.clone();
                self.apply_property_op(i, "HYPERLINK", &handles, |app, handle| {
                    let document = &mut app.tabs[i].scene.document;
                    if link.is_empty() {
                        crate::scene::hyperlink::set(document, handle, None);
                    } else {
                        crate::scene::hyperlink::set(document, handle, Some(&link));
                    }
                });
                self.close_active_modal();
                Task::none()
            }
            Message::HyperlinkRemove => {
                if self.hyperlink_editor_block.is_some() {
                    return self.apply_block_property_hyperlink("", "");
                }
                if let Some(block_def) = self.block_definition.as_mut() {
                    block_def.hyperlink_url.clear();
                    block_def.hyperlink_desc.clear();
                    self.active_modal = Some(crate::app::ModalKind::BlockDefinition);
                    return Task::none();
                }
                let i = self.active_tab;
                let handles = self.hyperlink_editor_handles.clone();
                self.apply_property_op(i, "HYPERLINK", &handles, |app, handle| {
                    crate::scene::view::dispatch::set_entity_xdata(
                        &mut app.tabs[i].scene.document,
                        handle,
                        "PE_URL",
                        None,
                    );
                });
                self.close_active_modal();
                Task::none()
            }
            Message::HyperlinkCancel => {
                if self.block_definition.is_some() {
                    self.active_modal = Some(crate::app::ModalKind::BlockDefinition);
                    return Task::none();
                }
                self.close_active_modal();
                Task::none()
            }
            Message::AnnoObject(AnnoObjectMsg::ScaleToggle(name)) => {
                let i = self.active_tab;
                let Some(entity) = self.anno_object_scale_target else {
                    self.command_line.push_info(
                        crate::t!("Select one object first, then run OBJECTSCALE.").as_ref(),
                    );
                    return Task::none();
                };
                if self.tabs[i].scene.is_layer_locked(entity) {
                    self.command_line
                        .push_info(crate::t!("The object is on a locked layer.").as_ref());
                    return Task::none();
                }
                if let Some(sh) = self.tabs[i].scene.scale_handle_ensuring(&name) {
                    self.push_undo_snapshot(i, "OBJECTSCALE");
                    let mut targets = vec![entity];
                    targets.extend(self.anno_object_scale_extra.iter().copied());
                    targets.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
                    let doc = &mut self.tabs[i].scene.document;
                    let has = |doc: &document::Document, handle| {
                        crate::scene::annotative::object_scale_memberships(doc, handle)
                            .iter()
                            .any(|(_, h)| *h == sh)
                    };
                    // A scale every object has is taken off them all (none
                    // loses its last scale); otherwise the others get it.
                    let all = targets.iter().all(|handle| has(doc, *handle));
                    for handle in &targets {
                        if all {
                            if crate::scene::annotative::object_scale_memberships(doc, *handle)
                                .len()
                                > 1
                            {
                                crate::scene::annotative::remove_annotation_context_for_scale(
                                    doc, *handle, sh,
                                );
                            }
                        } else if !has(doc, *handle) {
                            crate::scene::annotative::create_annotation_context(doc, *handle, sh);
                        }
                    }
                    self.tabs[i].dirty = true;
                    let changes: Vec<_> = targets
                        .iter()
                        .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
                        .collect();
                    self.tabs[i].scene.bump_entities(&changes);
                    self.invalidate_property_targets(i, &targets);
                    self.refresh_properties();
                } else {
                    self.command_line
                        .push_info(crate::tf!("Unknown annotation scale '{name}'.").as_ref());
                }
                Task::none()
            }
            Message::ScaleRenameStart(name) => {
                // Double-click or Edit...: the card edits this scale.
                self.scale_edit_adding = false;
                self.scale_edit_error = None;
                self.scale_manager_multi = vec![name.clone()];
                self.load_scale_editor(&name);
                self.scale_rename_buf = name.clone();
                self.scale_rename = Some(name);
                iced::widget::operation::focus(crate::ui::style::scale_manager::rename_input_id())
            }
            Message::ScaleRenameEdit(s) => {
                self.scale_rename_buf = s;
                self.scale_edit_error = None;
                Task::none()
            }
            Message::ScaleRenameCommit => {
                let i = self.active_tab;
                // Refusals as the reference words them: a missing name, a
                // name another scale has, then a ratio that is not positive.
                {
                    let name = self.scale_rename_buf.trim().to_string();
                    let old = self.scale_rename.clone().unwrap_or_default();
                    let units_open = self.scale_edit_adding || !self.scale_units_locked(i, &old);
                    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| *v > 0.0);
                    let refusal = if name.is_empty() {
                        Some(
                            crate::t!("No name specified for this scale.  Please enter a name.")
                                .into_owned(),
                        )
                    } else if !name.eq_ignore_ascii_case(&old)
                        && self.tabs[i].scene.scale_paper_drawing(&name).is_some()
                    {
                        Some(crate::tf!("{} already exists.", name).into_owned())
                    } else if units_open
                        && (number(&self.scale_manager_paper_buf).is_none()
                            || number(&self.scale_manager_drawing_buf).is_none())
                    {
                        Some(crate::t!("Invalid scale number.").into_owned())
                    } else {
                        None
                    };
                    if refusal.is_some() {
                        self.scale_edit_error = refusal;
                        return Task::none();
                    }
                    self.scale_edit_error = None;
                    if !units_open {
                        // Locked units: the stored ratio stays.
                        let selected = self.scale_manager_selected.clone();
                        self.load_scale_editor(&selected);
                        self.scale_rename_buf = name;
                    }
                }
                if self.scale_edit_adding {
                    // Add: a unique name and a positive ratio make the scale.
                    let name = self.scale_rename_buf.trim().to_string();
                    let paper = self.scale_manager_paper_buf.trim().parse::<f64>().ok();
                    let drawing = self.scale_manager_drawing_buf.trim().parse::<f64>().ok();
                    let (Some(paper), Some(drawing)) = (paper, drawing) else {
                        return Task::none();
                    };
                    if name.is_empty()
                        || paper <= 0.0
                        || drawing <= 0.0
                        || self.tabs[i].scene.scale_paper_drawing(&name).is_some()
                    {
                        return Task::none();
                    }
                    if self.tabs[i].scene.add_scale(&name, paper, drawing) {
                        self.scale_stage_mark();
                        self.scale_edit_adding = false;
                        self.scale_rename = None;
                        self.scale_manager_multi = vec![name.clone()];
                        self.load_scale_editor(&name);
                    }
                    return Task::none();
                }
                // Edit: the ratio first, then the name.
                self.scale_apply_current();
                if let Some(old) = self.scale_rename.take() {
                    let new = self.scale_rename_buf.trim().to_string();
                    if !new.is_empty() && !new.eq_ignore_ascii_case(&old) {
                        let (paper, drawing) = self.tabs[i]
                            .scene
                            .scale_paper_drawing(&old)
                            .unwrap_or((1.0, 1.0));
                        // Only fall back to add_scale for a built-in fallback (no
                        // real object); never for a real scale whose rename was
                        // rejected (name collision) — that would duplicate it.
                        let ok = self.tabs[i].scene.edit_scale(&old, &new, paper, drawing)
                            || (self.tabs[i].scene.scale_paper_drawing(&old).is_none()
                                && self.tabs[i].scene.add_scale(&new, paper, drawing));
                        if ok {
                            if self.tabs[i]
                                .scene
                                .document
                                .header
                                .current_annotation_scale
                                .eq_ignore_ascii_case(&old)
                            {
                                self.tabs[i].scene.document.header.current_annotation_scale =
                                    new.clone();
                            }
                            if self.scale_manager_selected.eq_ignore_ascii_case(&old) {
                                self.load_scale_editor(&new);
                            }
                            self.scale_stage_mark();
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleLayoutList => {
                if self.tabs[self.active_tab].is_start {
                    self.layout_list_open = false;
                    return Task::none();
                }
                self.layout_list_open ^= true;
                Task::none()
            }
            Message::CloseLayoutList => {
                self.layout_list_open = false;
                Task::none()
            }
            Message::ToggleStatusBarMenu => {
                self.statusbar_menu_open ^= true;
                Task::none()
            }
            Message::CloseStatusBarMenu => {
                self.statusbar_menu_open = false;
                Task::none()
            }
            Message::ToggleStatusPill(pill) => {
                // Keep the menu open so several pills can be toggled in a row.
                self.statusbar_config.toggle(pill);
                self.save_config();
                Task::none()
            }
            Message::ToggleCleanScreen => {
                self.clean_screen ^= true;
                self.clean_screen_properties = false;
                self.clean_screen_parameters_manager = false;
                self.clean_screen_authoring_palettes = false;
                self.clean_screen_tool_palettes = false;
                if self.clean_screen {
                    // The panel goes with the chrome; its list cannot stay open.
                    self.tabs[self.active_tab].properties.open_block_picker = None;
                    self.tabs[self.active_tab].properties.open_choice = None;
                }
                Task::none()
            }
            Message::ToggleTransparencyDisplay => {
                let i = self.active_tab;
                if i < self.tabs.len() {
                    // No retessellate — the wire shader reads the flag from uniforms.
                    self.tabs[i].scene.transparency_display ^= true;
                }
                Task::none()
            }
            Message::ToggleQuickProperties => {
                self.quick_properties ^= true;
                // The Quick Properties copy of the row, and its list, go with
                // the panel.
                self.tabs[self.active_tab].properties.open_block_picker = None;
                self.tabs[self.active_tab].properties.open_choice = None;
                if self.quick_properties {
                    self.quick_properties_anchor = self.tabs[self.active_tab].last_cursor_screen;
                }
                self.save_config();
                Task::none()
            }
            Message::ToggleSelectionCycling => {
                self.toggle_selection_cycling(self.selection_cycling <= 0);
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::CycleSelect(handle) => {
                let Some(cycle) = self.cycle_candidates.take() else {
                    return Task::none();
                };
                let i = self.active_tab;
                if cycle.tab_id != self.tabs[i].id || !cycle.handles.contains(&handle) {
                    return Task::none();
                }
                self.tabs[i].scene.set_hover_highlight(None);
                if let Some((shift, remove)) = cycle.modifiers {
                    if !self.commit_point_selection(i, handle, shift, remove) {
                        return Task::none();
                    }
                    self.quick_properties_anchor = cycle.point;
                    if self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|cmd| cmd.is_selection_gathering())
                    {
                        let handles = self.tabs[i]
                            .scene
                            .selected_entities()
                            .into_iter()
                            .map(|(handle, _)| handle)
                            .collect();
                        return self
                            .feed_command(crate::command::StepInput::SelectionComplete(handles));
                    }
                } else {
                    self.tabs[i].scene.select_entity(handle, false);
                    self.tabs[i].scene.expand_selection_for_groups(&[handle]);
                    self.queue_properties_refresh(i);
                    self.quick_properties_anchor = cycle.point;
                }
                Task::none()
            }
            Message::CycleHover(handle) => {
                let i = self.active_tab;
                self.tabs[i].scene.set_hover_highlight(handle);
                Task::none()
            }
            Message::CycleHoverExit(handle) => {
                // Only clear if another row hasn't already taken the highlight;
                // enter/exit can fire out of order when moving between rows.
                let i = self.active_tab;
                if self.tabs[i].scene.hover_highlight == Some(handle) {
                    self.tabs[i].scene.set_hover_highlight(None);
                }
                Task::none()
            }
            Message::CycleCancel => {
                self.cycle_candidates = None;
                self.tabs[self.active_tab].scene.set_hover_highlight(None);
                Task::none()
            }
            Message::ToggleSelectionFilterPopup => {
                self.selection_filter_popup_open ^= true;
                Task::none()
            }
            Message::CloseSelectionFilterPopup => {
                self.selection_filter_popup_open = false;
                Task::none()
            }
            Message::ToggleSelectionFilterType(name) => {
                let f = &mut self.tabs[self.active_tab].scene.selection_filter;
                if !f.remove(&name) {
                    f.insert(name);
                }
                Task::none()
            }
            Message::SelectionFilterSelectAll => {
                self.tabs[self.active_tab].scene.selection_filter.clear();
                Task::none()
            }
            Message::SelectionFilterClearAll => {
                let i = self.active_tab;
                let types = self.tabs[i].scene.entity_type_names_in_layout();
                let f = &mut self.tabs[i].scene.selection_filter;
                for t in types.iter() {
                    f.insert(t.clone());
                }
                Task::none()
            }
            Message::ToggleUnitsPopup => {
                self.units_popup_open ^= true;
                Task::none()
            }
            Message::CloseUnitsPopup => {
                self.units_popup_open = false;
                Task::none()
            }
            Message::OpenDrawingUnits => {
                self.units_popup_open = false;
                let header = &self.tabs[self.active_tab].scene.document.header;
                self.drawing_units = Some(crate::ui::window::drawing_units::State {
                    linear_format: header.linear_unit_format,
                    linear_precision: header.linear_unit_precision,
                    angular_format: header.angular_unit_format,
                    angular_precision: header.angular_unit_precision,
                    clockwise: header.angle_direction != 0,
                    base_angle: format!("{:.6}", header.angle_base.to_degrees())
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string(),
                    insertion_units: header.insertion_units,
                });
                self.active_modal = Some(crate::app::ModalKind::DrawingUnits);
                Task::none()
            }
            Message::DrawingUnitsField(field) => {
                use crate::ui::window::drawing_units::Field;
                let Some(state) = self.drawing_units.as_mut() else {
                    return Task::none();
                };
                match field {
                    Field::LinearFormat(v) => state.linear_format = v,
                    Field::LinearPrecision(v) => state.linear_precision = v,
                    Field::AngularFormat(v) => state.angular_format = v,
                    Field::AngularPrecision(v) => state.angular_precision = v,
                    Field::Clockwise(v) => state.clockwise = v,
                    // Kept as typed so a lone "-" or a trailing "." survives
                    // until the number it is becoming is finished.
                    Field::BaseAngle(v) => state.base_angle = v,
                    Field::InsertionUnits(v) => state.insertion_units = v,
                }
                Task::none()
            }
            Message::DrawingUnitsApply => {
                let Some(state) = self.drawing_units.take() else {
                    self.active_modal = None;
                    return Task::none();
                };
                self.active_modal = None;
                let i = self.active_tab;
                self.push_undo_snapshot(i, "UNITS");
                let header = &mut self.tabs[i].scene.document.header;
                header.linear_unit_format = state.linear_format;
                header.linear_unit_precision = state.linear_precision;
                header.angular_unit_format = state.angular_format;
                header.angular_unit_precision = state.angular_precision;
                header.angle_direction = i16::from(state.clockwise);
                // A base angle that will not parse is a half-finished edit, not
                // an instruction to move zero — leave the drawing's own value.
                if let Ok(degrees) = state.base_angle.trim().parse::<f64>() {
                    header.angle_base = degrees.to_radians();
                }
                let units_before = header.insertion_units;
                header.insertion_units = state.insertion_units;
                self.tabs[i].scene.insertion_units_changed(units_before);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.refresh_properties();
                crate::entities::common::set_unit_context(
                    crate::entities::common::UnitContext::from_header(
                        &self.tabs[i].scene.document.header,
                    ),
                );
                // Same relabel-only note as the status-bar unit menu: a new
                // unit with the geometry sitting still reads as a no-op. (#3683)
                if state.insertion_units != units_before {
                    let label = crate::modules::draw::units::label(state.insertion_units);
                    self.command_line.push_output(
                        crate::tf!(
                            "Drawing unit is now {label}. Geometry unchanged — use DWGUNITS to convert it."
                        )
                        .as_ref(),
                    );
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::Name(name)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.name = name;
                    state.error_message = None;
                    state.confirm_redefine = None;
                }
                self.refresh_block_definition_preview();
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::NameSelect(chosen)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.name = chosen.clone();
                    state.error_message = None;
                    state.confirm_redefine = None;
                    // Redefining an existing block starts from the base point
                    // that definition already has, printed at the drawing's
                    // precision; a name that is not a definition starts at zero.
                    let base = crate::scene::render_graph::block_base_point(
                        &self.tabs[self.active_tab].scene.document,
                        &chosen,
                    );
                    state.set_base_point(glam::DVec3::new(base.x, base.y, base.z));
                }
                self.refresh_block_definition_preview();
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::BaseOnScreen(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.base_point_specify_onscreen = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::PickPoint) => {
                self.active_modal = None;
                let cmd = crate::modules::insert::create_block::BlockPickBasePointCommand;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::BaseX(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.base_point_x = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::BaseY(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.base_point_y = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::BaseZ(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.base_point_z = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::ObjectsOnScreen(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.objects_specify_onscreen = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::SelectObjects) => {
                self.active_modal = None;
                use crate::modules::draw::select::SelectObjectsCommand;
                let cmd = SelectObjectsCommand::plain("BLOCK", "BLOCK_OBJECTS_GATHERED");
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::QuickSelect) => {
                self.active_modal = None;
                self.on_qselect_open()
            }
            Message::BlockDef(BlockDefMsg::ObjectMode(mode)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.object_mode = mode;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::Annotative(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.annotative = val;
                    if !val {
                        state.match_orientation = false;
                    }
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::MatchOrientation(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.match_orientation = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::ScaleUniformly(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.scale_uniformly = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::AllowExploding(val)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.allow_exploding = val;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::Unit(unit)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.unit = unit;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::Description(desc)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.description = desc;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::DescriptionAction(action)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.description_content.perform(action);
                    state.description = state.description_content.text();
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::Hyperlink) => {
                self.hyperlink_editor_block = None;
                if let Some(state) = self.block_definition.as_ref() {
                    self.hyperlink_editor_url = state.hyperlink_url.clone();
                    self.hyperlink_editor_description = state.hyperlink_desc.clone();
                    self.hyperlink_editor_mixed = false;
                    self.hyperlink_editor_dirty = false;
                    self.hyperlink_editor_handles.clear();
                    self.hyperlink_options =
                        crate::ui::window::hyperlink_dialog::HyperlinkOptions {
                            edit: !self.hyperlink_editor_url.is_empty(),
                            dwf: true,
                            address_only: true,
                            ..Default::default()
                        };
                    self.active_modal = Some(crate::app::ModalKind::Hyperlink);
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::DismissError) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.error_message = None;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::OpenInEditor(on)) => {
                if let Some(state) = self.block_definition.as_mut() {
                    state.open_in_editor = on;
                }
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::Help) => {
                self.command_line.push_info(
                    crate::t!("BLOCK creates a block definition from objects you select.").as_ref(),
                );
                Task::none()
            }
            Message::BlockDef(BlockDefMsg::ConfirmRedefine(confirmed)) => {
                if !confirmed {
                    if let Some(state) = self.block_definition.as_mut() {
                        state.confirm_redefine = None;
                    }
                    return Task::none();
                }
                self.commit_block_definition(true)
            }
            m @ (Message::BlockDef(BlockDefMsg::Apply) | Message::BlockDef(BlockDefMsg::CreateEmpty)) => {
                let create_empty = matches!(m, Message::BlockDef(BlockDefMsg::CreateEmpty));
                let Some(state) = self.block_definition.as_mut() else {
                    return Task::none();
                };
                let name = state.name.trim().to_string();
                if name.is_empty() {
                    state.error_message = Some(
                        crate::t!("The name must be at least one character long.").into_owned(),
                    );
                    return Task::none();
                }
                if let Some(_ch) = state.invalid_name_char() {
                    state.error_message = Some(
                        crate::t!("The name contains unsupported characters. The following characters are not supported: \\ < > / ? \" : ; * | , = `")
                            .into_owned(),
                    );
                    return Task::none();
                }
                if name.starts_with('*') {
                    state.error_message =
                        Some(crate::t!("Block name cannot start with '*'.").into_owned());
                    return Task::none();
                }
                // No objects: the band offers to select some or to define
                // an empty block.
                if !state.objects_specify_onscreen
                    && state.selected_handles.is_empty()
                    && !create_empty
                {
                    state.empty_prompt = true;
                    return Task::none();
                }
                state.empty_prompt = false;
                let i = self.active_tab;
                if self.tabs[i]
                    .scene
                    .document
                    .block_records
                    .get(&name)
                    .is_some()
                {
                    state.confirm_redefine = Some(name);
                    return Task::none();
                }
                self.commit_block_definition(false)
            }
            Message::ToleranceDialogField(field) => {
                if let Some(state) = self.geometric_tolerance.as_mut() {
                    state.apply_field(field);
                }
                Task::none()
            }
            Message::ToleranceDialogToggle(toggle) => {
                if let Some(state) = self.geometric_tolerance.as_mut() {
                    state.apply_toggle(toggle);
                }
                Task::none()
            }
            Message::ToleranceDialogApply => {
                self.apply_tolerance_dialog_edit();
                Task::none()
            }
            Message::ToleranceDialogOk => {
                let editing = self
                    .geometric_tolerance
                    .as_ref()
                    .and_then(|state| state.editing)
                    .is_some();
                if editing {
                    if self.apply_tolerance_dialog_edit() {
                        self.geometric_tolerance = None;
                        self.active_modal = None;
                        self.reset_modal_geometry();
                    }
                } else {
                    self.begin_tolerance_placement();
                    self.reset_modal_geometry();
                }
                Task::none()
            }
            Message::SetLinearFormat(code) => {
                self.units_popup_open = false;
                let i = self.active_tab;
                if self.tabs[i].scene.document.header.linear_unit_format == code {
                    return Task::none();
                }
                // Every displayed length is written through this, so the whole
                // drawing re-reads at once — no geometry moves, only the way it
                // is written down.
                self.push_undo_snapshot(i, "LUNITS");
                self.tabs[i].scene.document.header.linear_unit_format = code;
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.refresh_properties();
                crate::entities::common::set_unit_context(
                    crate::entities::common::UnitContext::from_header(
                        &self.tabs[i].scene.document.header,
                    ),
                );
                let label = crate::modules::draw::units::linear_format_label(code);
                self.command_line
                    .push_output(crate::tf!("Length format is now {label}.").as_ref());
                Task::none()
            }
            Message::SetDrawingUnits(code) => {
                self.units_popup_open = false;
                let i = self.active_tab;
                let current = self.tabs[i].scene.document.header.insertion_units;
                if current == code {
                    return Task::none();
                }
                // Relabelling only: the geometry keeps every number it had, and
                // now says they count something else. Say so, because picking a
                // unit and seeing the drawing sit still otherwise reads as the
                // menu having done nothing. (#668)
                self.push_undo_snapshot(i, "UNITS");
                self.tabs[i].scene.document.header.insertion_units = code;
                self.tabs[i].scene.insertion_units_changed(current);
                self.tabs[i].dirty = true;
                let label = crate::modules::draw::units::label(code);
                self.command_line.push_output(
                    crate::tf!(
                        "Drawing unit is now {label}. Geometry unchanged — use DWGUNITS to convert it."
                    )
                    .as_ref(),
                );
                // Engineering / Architectural lengths read as feet and inches
                // whatever the unit, so a metric unit alone still shows inches
                // while drawing (#3683).
                let metric = matches!(code, 4..=7 | 12..=17);
                let lunits = self.tabs[i].scene.document.header.linear_unit_format;
                if metric && matches!(lunits, 3 | 4) {
                    self.command_line.push_output(
                        crate::t!(
                            "Lengths still show in feet and inches: set Length type to Decimal in UNITS."
                        )
                        .as_ref(),
                    );
                }
                Task::none()
            }
            Message::ToggleIsolatePopup => {
                self.isolate_popup_open ^= true;
                Task::none()
            }
            Message::CloseIsolatePopup => {
                self.isolate_popup_open = false;
                Task::none()
            }
            Message::ToggleSnap(t) => {
                self.snapper.toggle(t);
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::ToggleSnapPopup => {
                if self.active_modal == Some(super::super::ModalKind::DraftingSettings) {
                    if !self.drafting_settings_close_confirm && self.drafting_settings_dirty() {
                        self.drafting_settings_close_confirm = true;
                        return Task::none();
                    }
                    self.close_active_modal();
                    self.snap_popup_open = false;
                } else {
                    let st =
                        crate::ui::window::drafting_settings::DraftingSettingsState::from_app(self);
                    self.drafting_settings_saved = Some(st.clone());
                    self.drafting_settings_state = Some(st);
                    self.drafting_settings_close_confirm = false;
                    self.active_modal = Some(super::super::ModalKind::DraftingSettings);
                    self.snap_popup_open = true;
                }
                Task::none()
            }
            Message::CloseSnapPopup => {
                self.snap_popup_open = false;
                if self.active_modal == Some(super::super::ModalKind::DraftingSettings) {
                    self.close_active_modal();
                }
                Task::none()
            }
            Message::SnapSelectAll => {
                self.snapper.enable_all();
                Task::none()
            }
            Message::SnapClearAll => {
                self.snapper.disable_all();
                Task::none()
            }

            // ── Drafting Settings Dialog ──────────────────────────────────
            Message::OpenDraftingSettings(tab) => {
                let task = if self.focus_dialog(super::super::ModalKind::DraftingSettings) {
                    Task::none()
                } else {
                    self.update(Message::ToggleSnapPopup)
                };
                if let Some(state) = &mut self.drafting_settings_state {
                    state.active_tab = tab;
                }
                task
            }
            Message::Drafting(msg) => self.update_drafting(msg),
            Message::QuickPropertiesGrab => {
                if !self.quick_properties_float {
                    // Lift the panel from the cursor where it was drawn.
                    self.quick_properties_float = true;
                    self.quick_properties_pos =
                        self.quick_properties_anchor + iced::Vector::new(12.0, 12.0);
                }
                self.dock_drag = Some(crate::ui::dock::DockDrag::QuickProperties);
                self.dock_drag_last = None;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::SelectRow(index)) => {
                if index < self.auto_constrain_settings.priority.len() {
                    self.auto_constrain_selected_row = index;
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::ToggleKind(kind)) => {
                if let Some(index) = self
                    .auto_constrain_settings
                    .enabled
                    .iter()
                    .position(|candidate| *candidate == kind)
                {
                    self.auto_constrain_settings.enabled.remove(index);
                } else {
                    self.auto_constrain_settings.enabled.push(kind);
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::MoveUp) => {
                let index = self.auto_constrain_selected_row;
                if index > 0 && index < self.auto_constrain_settings.priority.len() {
                    self.auto_constrain_settings.priority.swap(index, index - 1);
                    self.auto_constrain_selected_row -= 1;
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::MoveDown) => {
                let index = self.auto_constrain_selected_row;
                if index + 1 < self.auto_constrain_settings.priority.len() {
                    self.auto_constrain_settings.priority.swap(index, index + 1);
                    self.auto_constrain_selected_row += 1;
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::SelectAll) => {
                self.auto_constrain_settings.enabled =
                    super::super::settings::AutoConstraintKind::ALL.to_vec();
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::ClearAll) => {
                self.auto_constrain_settings.enabled.clear();
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::Reset) => {
                self.auto_constrain_settings = super::super::settings::AutoConstrainSettings::default();
                self.auto_constrain_selected_row = 0;
                self.auto_constrain_distance_input =
                    format!("{}", self.auto_constrain_settings.distance_tolerance);
                self.auto_constrain_angle_input =
                    format!("{}", self.auto_constrain_settings.angle_tolerance_deg);
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::ToggleTangentPoint) => {
                self.auto_constrain_settings.tangent_must_share_point =
                    !self.auto_constrain_settings.tangent_must_share_point;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::TogglePerpendicularIntersection) => {
                self.auto_constrain_settings.perpendicular_must_intersect =
                    !self.auto_constrain_settings.perpendicular_must_intersect;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::DistanceChanged(value)) => {
                self.auto_constrain_distance_input = value;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::AngleChanged(value)) => {
                self.auto_constrain_angle_input = value;
                Task::none()
            }
            action @ (Message::AutoConstrain(AutoConstrainMsg::Apply) | Message::AutoConstrain(AutoConstrainMsg::Ok)) => {
                let distance = self.auto_constrain_distance_input.trim().parse::<f64>();
                let angle = self.auto_constrain_angle_input.trim().parse::<f64>();
                match (distance, angle) {
                    (Ok(distance), Ok(angle))
                        if distance.is_finite()
                            && distance >= 0.0
                            && angle.is_finite()
                            && angle >= 0.0 =>
                    {
                        self.auto_constrain_settings.distance_tolerance = distance;
                        self.auto_constrain_settings.angle_tolerance_deg = angle;
                        self.auto_constrain_settings.sanitize();
                        self.auto_constrain_saved = Some(self.auto_constrain_settings.clone());
                        self.persist_settings_if_changed();
                        if matches!(action, Message::AutoConstrain(AutoConstrainMsg::Ok)) {
                            self.close_active_modal();
                        }
                    }
                    _ => self.command_line.push_error(
                        crate::t!("Distance and angle tolerances must be non-negative numbers.")
                            .as_ref(),
                    ),
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::Cancel) => {
                if let Some(saved) = self.auto_constrain_saved.take() {
                    self.auto_constrain_settings = saved;
                }
                self.close_active_modal();
                Task::none()
            }

            // ── Ribbon dropdowns ──────────────────────────────────────────
            Message::ToggleRibbonDropdown(id) => {
                let mut task = Task::none();
                // The minimize button's menu works without a drawing.
                if self.tabs[self.active_tab].is_start
                    && !crate::ui::ribbon::works_without_drawing(&id)
                {
                    self.ribbon.close_dropdown();
                } else {
                    if id == crate::modules::insert::insert_block::GALLERY_ID
                        && self.ribbon.open_dropdown.as_deref() != Some(id.as_str())
                    {
                        if self.block_palette_stale() {
                            self.refresh_block_palette();
                        }
                        // Its previews in view are worked out after this
                        // message, like the palette's.
                        task = self.block_palette.open_gallery();
                    }
                    // The per-viewport freeze column follows the active viewport.
                    if crate::ui::ribbon::qat_list_source(&id).unwrap_or(&id)
                        == crate::ui::ribbon::widgets::LAYER_COMBO_ID
                    {
                        self.refresh_layer_panel();
                        // Refreshing the table restores creation defaults;
                        // the combo must still show the selected object's layer.
                        self.sync_ribbon_from_selection();
                        if self.ribbon.open_dropdown.as_deref() != Some(id.as_str()) {
                            self.ribbon.layer_filter.clear();
                        }
                    }
                    self.ribbon.toggle_dropdown(&id);
                    // Typing goes straight to the layer list's search box.
                    if self.ribbon.open_dropdown.as_deref().is_some_and(|open| {
                        crate::ui::ribbon::qat_list_source(open).unwrap_or(open)
                            == crate::ui::ribbon::widgets::LAYER_COMBO_ID
                    }) {
                        task = task.chain(iced::widget::operation::focus(iced::widget::Id::new(
                            crate::ui::ribbon::widgets::LAYER_SEARCH_ID,
                        )));
                    }
                }
                task
            }
            Message::ToggleRibbonPanel(id) => {
                if self.tabs[self.active_tab].is_start {
                    self.ribbon.close_dropdown();
                } else {
                    self.ribbon.toggle_collapsed_panel(&id);
                }
                Task::none()
            }
            Message::CloseRibbonDropdown => {
                self.ribbon.close_dropdown();
                Task::none()
            }
            Message::Xref(XrefMsg::FadeSlide(amount)) => {
                let sign = if self.ribbon.xref_fade < 0 { -1 } else { 1 };
                self.ribbon.xref_fade = sign * amount as i32;
                Task::none()
            }
            Message::Xref(XrefMsg::FadeCommit) => {
                self.set_xref_fade(self.ribbon.xref_fade);
                Task::none()
            }
            // The text goes to Find and Replace, which lists where it occurs.
            Message::Xref(XrefMsg::FadeToggle) => {
                let fade = crate::scene::cache::block_cache::xref_fade_ctl();
                self.set_xref_fade(if fade == 0 { 50 } else { -fade });
                Task::none()
            }
            Message::DropdownSelectItem { dropdown_id, cmd } => {
                // A tool picked from a minimized ribbon's popup closes it.
                self.ribbon.close_popup();
                if self.tabs[self.active_tab].is_start {
                    self.ribbon.close_dropdown();
                    return Task::none();
                }
                // Save As is a secondary operation; the save face keeps BSAVE.
                let face = if dropdown_id == "BLOCK_SAVE" {
                    "BSAVE"
                } else {
                    cmd
                };
                self.ribbon.select_dropdown_item(dropdown_id, face);
                self.ribbon.activate_tool(cmd);
                self.dispatch_ribbon_command(cmd)
            }

            Message::DeleteSelected => {
                // In the MText preview, Delete removes text at the caret.
                if self.mtext_editor.as_ref().is_some_and(|e| e.show_preview) {
                    self.mtext_delete();
                    return Task::none();
                }
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                // A selected constraint-glyph pill takes Delete before entity
                // erase — the two selections are mutually exclusive (see
                // `Scene::selected_constraint`).
                if let Some(id) = self.tabs[i].scene.selected_constraint {
                    self.delete_parametric_constraint(id);
                    return Task::none();
                }
                if let (Some(handle), Some(session)) = (
                    self.tabs[i].selected_authoring,
                    self.tabs[i].active_block_edit_session(),
                ) {
                    let definition = session.br_handle;
                    let mut staged = self.tabs[i].scene.document.clone();
                    match crate::scene::block_authoring::edit::remove_parameter(
                        &mut staged,
                        definition,
                        handle,
                    ) {
                        Ok(()) => {
                            self.push_undo_snapshot(i, "Delete block parameter");
                            // Deleting a visibility parameter unhides objects.
                            self.tabs[i]
                                .scene
                                .document
                                .record_all_entities_for_transaction();
                            self.tabs[i].scene.document = staged;
                            self.tabs[i].selected_authoring = None;
                            self.tabs[i].scene.bump_geometry();
                            self.tabs[i].dirty = true;
                            self.finish_pending_history(i);
                            self.refresh_properties();
                        }
                        Err(message) => self.command_line.push_error(crate::t!(message).as_ref()),
                    }
                    return Task::none();
                }
                // Picked table cells: Delete empties them, not the table.
                if self.tabs[i].scene.table_cells.is_some() {
                    if let Some(task) = self.dispatch_table_cells("_TCELLCLEAR", i) {
                        return task;
                    }
                }
                let handles: Vec<_> = self.tabs[i].scene.selected.iter().cloned().collect();
                if !handles.is_empty() {
                    self.erase_selected_handles(i, &handles);
                }
                Task::none()
            }

            Message::SetModifiers { shift, ctrl, alt } => {
                self.alt_down = alt;
                let ctrl_changed = self.ctrl_down != ctrl;
                self.shift_down = shift;
                self.ctrl_down = ctrl;
                // Releasing Shift drops the hard axis lock immediately (#312)
                // — without this a lock could linger until the next move.
                if !shift {
                    self.axis_lock_dir = None;
                    self.release_held_override();
                }
                // A live command may key its preview off Ctrl (arc-direction
                // flip). Rebuild it at the current cursor so the flip shows
                // without waiting for the next mouse move.
                let i = self.active_tab;
                if ctrl_changed
                    && ctrl
                    && self.tabs[i].active_cmd.is_none()
                    && self.tabs[i].active_grip.is_some()
                {
                    return self.cycle_grip_ctrl_mode();
                }
                if ctrl_changed && self.tabs[i].active_cmd.is_some() {
                    if ctrl
                        && self.tabs[i]
                            .active_cmd
                            .as_mut()
                            .is_some_and(|command| command.cycle_insertion_point())
                    {
                        if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                            self.command_line.push_info(&command.prompt());
                        }
                        self.refresh_active_cmd_preview(i);
                    }
                    let p = self.tabs[i].last_cursor_screen;
                    return Task::done(Message::ViewportMove(p));
                }
                Task::none()
            }

            // ── In-place MText editor ───────────────────────────────────
            Message::TableEditorClick(point) => self.table_editor_click(point),
            Message::MTextEdit(action) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.content.perform(action);
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextFmt(kind) => {
                self.mtext_apply_fmt(kind);
                Task::none()
            }
            Message::MTextHeight(s) => {
                self.mtext_apply_span_number("height", s);
                Task::none()
            }
            Message::MTextColorChanged(color) => {
                self.mtext_apply_color(color);
                Task::none()
            }
            Message::MTextColorPickerToggle => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = None;
                    ed.color_picker_open = !ed.color_picker_open;
                }
                Task::none()
            }
            Message::MTextStyle(s) => {
                self.mtext_pick_style(s);
                Task::none()
            }
            Message::MTextImport(path) => self.mtext_import(&path),
            Message::MTextImportRead(opened, read) => {
                self.finish_mtext_import(opened, read);
                Task::none()
            }
            Message::MTextFontPicker(event) => {
                let is_toggle = matches!(event, crate::ui::font_picker::FontPickerEvent::Toggle);
                let doc = &self.tabs[self.active_tab].scene.document;
                let picked = self
                    .mtext_editor
                    .as_mut()
                    .and_then(|ed| ed.font_picker.update(event, doc, true));
                match picked {
                    Some(FontChoice::StyleDefault) => self.mtext_apply_font("[Style default]"),
                    Some(FontChoice::Stroke(font) | FontChoice::TrueType(font)) => {
                        self.mtext_apply_font(&font)
                    }
                    None => {}
                }
                if is_toggle
                    && self
                        .mtext_editor
                        .as_ref()
                        .is_some_and(|ed| ed.font_picker.open)
                {
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::font_picker::FONT_PICKER_SEARCH_ID,
                    ));
                }
                Task::none()
            }
            Message::MTextResetToStyle(field) => {
                self.mtext_reset_to_style(field);
                Task::none()
            }
            Message::MTextNewStyleOpen => self.mtext_new_style_open(),
            Message::MTextNewStyleName(name) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.new_style_name = name;
                }
                Task::none()
            }
            Message::MTextNewStyleCreate => {
                let name = self
                    .mtext_editor
                    .as_ref()
                    .map(|ed| ed.new_style_name.clone());
                if let Some(name) = name {
                    self.mtext_style_from_selection(Some(name));
                }
                Task::none()
            }
            Message::MTextUpdateStyleFromSelection => {
                self.mtext_style_from_selection(None);
                Task::none()
            }
            Message::MTextStyleManager => {
                let style = self.mtext_editor.as_ref().map(|ed| ed.style.clone());
                let task = self.on_text_style_dialog_open();
                let i = self.active_tab;
                if let Some(style) =
                    style.filter(|s| self.tabs[i].scene.document.text_styles.get(s).is_some())
                {
                    self.textstyle_selected = style;
                    self.load_textstyle_draft(i);
                }
                task
            }
            Message::MTextOblique(s) => {
                self.mtext_apply_span_number("oblique", s);
                Task::none()
            }
            Message::MTextWidth(s) => {
                self.mtext_apply_span_number("width", s);
                Task::none()
            }
            Message::MTextCharSpace(s) => {
                self.mtext_apply_span_number("tracking", s);
                Task::none()
            }
            Message::MTextUndo => {
                self.mtext_undo();
                Task::none()
            }
            Message::MTextRedo => {
                self.mtext_redo();
                Task::none()
            }
            Message::MTextInsertField => {
                self.mtext_insert_field_open();
                Task::none()
            }
            Message::MTextStack => {
                self.mtext_stack_selection();
                Task::none()
            }
            Message::MTextScript(superscript) => {
                self.mtext_script_selection(superscript);
                Task::none()
            }
            Message::MTextClearFormatting => {
                self.mtext_clear_formatting();
                Task::none()
            }
            Message::MTextInsert(value) => {
                self.mtext_type(&value);
                Task::none()
            }
            Message::MTextMenu(menu) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = if ed.menu == menu { None } else { menu };
                    ed.color_picker_open = false;
                }
                Task::none()
            }
            Message::MTextList(kind) => {
                self.mtext_list(kind);
                Task::none()
            }
            Message::MTextTab => {
                self.mtext_type("\t");
                Task::none()
            }
            Message::MTextLineSpacingInput(value) => {
                self.mtext_line_spacing_input(value);
                Task::none()
            }
            Message::MTextLineSpacingMode(exact) => {
                self.mtext_line_spacing_mode(exact);
                Task::none()
            }
            Message::MTextMaskToggle => {
                self.mtext_mask_toggle();
                Task::none()
            }
            Message::MTextMaskColor(color) => {
                self.mtext_mask_color(color);
                Task::none()
            }
            Message::MTextMaskScale(value) => {
                self.mtext_mask_scale(value);
                Task::none()
            }
            Message::MTextDirection(direction) => {
                self.mtext_direction(direction);
                Task::none()
            }
            Message::MTextFractionOpen => {
                self.mtext_fraction_open();
                Task::none()
            }
            Message::MTextFractionPart(part, value) => {
                self.mtext_fraction_part(part, value);
                Task::none()
            }
            Message::MTextFractionKind(kind) => {
                self.mtext_fraction_kind(kind);
                Task::none()
            }
            Message::MTextFractionInsert => {
                self.mtext_fraction_insert();
                Task::none()
            }
            Message::MTextRectWidthField(value) => {
                self.mtext_rect_width_field(value);
                Task::none()
            }
            Message::MTextHeightDrag(height) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    if let Some(height) = height.filter(|h| h.is_finite() && *h > 0.0) {
                        if !ed.height_dragging {
                            ed.record_undo();
                            ed.height_dragging = true;
                        }
                        ed.rect_height = height.to_string();
                    } else {
                        ed.height_dragging = false;
                    }
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextBoxDrag(width) => {
                self.mtext_box_drag(width);
                Task::none()
            }
            Message::MTextContextOpen(at, offset) => {
                self.mtext_context_open(at, offset);
                Task::none()
            }
            Message::MTextContextGroup(group) => {
                if let Some(menu) = self.mtext_editor.as_mut().and_then(|ed| ed.context_menu.as_mut()) {
                    menu.open = if menu.open == group { None } else { group };
                }
                Task::none()
            }
            Message::MTextContextClose => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.context_menu = None;
                    ed.smart_tag_open = false;
                }
                Task::none()
            }
            Message::MTextContextRun(command) => self.mtext_context_run(&command),
            Message::MTextSmartTag(open) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.smart_tag_open = open;
                    ed.context_menu = None;
                }
                Task::none()
            }
            Message::MTextPasteAs(mode, text) => {
                self.mtext_paste_as(&mode, text);
                Task::none()
            }
            Message::MTextMenuPick(message) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = None;
                }
                self.update(*message)
            }
            Message::MTextRotation(value) => {
                self.mtext_rotation(value);
                Task::none()
            }
            Message::MTextAnnotative(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.record_undo();
                    ed.annotative = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextColumnMode(mode) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    match mode.as_str() {
                        "Static" => {
                            ed.column_type = 1;
                            ed.column_auto_height = false;
                        }
                        "Dynamic auto" => {
                            ed.column_type = 2;
                            ed.column_auto_height = true;
                        }
                        "Dynamic manual" => {
                            ed.column_type = 2;
                            ed.column_auto_height = false;
                        }
                        _ => ed.column_type = 0,
                    }
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextColumnCount(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_count = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextColumnWidth(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_width = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextColumnGutter(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_gutter = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextColumnHeight(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.rect_height = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextColumnFlowReversed(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_flow_reversed = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextParagraphNumber(field, value) => {
                self.mtext_apply_paragraph_number(field, value);
                Task::none()
            }
            Message::MTextFindText(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.find_text = value;
                }
                Task::none()
            }
            Message::MTextReplaceText(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.replace_text = value;
                }
                Task::none()
            }
            Message::MTextFindNext => {
                self.mtext_find_next();
                Task::none()
            }
            Message::MTextReplaceNext => {
                self.mtext_replace_next();
                Task::none()
            }
            Message::MTextReplaceAll => {
                self.mtext_replace_all();
                Task::none()
            }
            Message::MTextJustify(ap) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.record_undo();
                    ed.attachment = ap;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextAlign(a) => {
                self.mtext_apply_align(a);
                Task::none()
            }
            Message::MTextLineSpacing(f) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.record_undo();
                    ed.line_spacing = f;
                    ed.line_spacing_draft = None;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            Message::MTextShowPreview(on) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.show_preview = on;
                }
                self.rebuild_mtext_preview();
                // Focus the text area when switching to Edit so the caret
                // shows and typing/clicking edits immediately.
                if on {
                    Task::none()
                } else {
                    iced::widget::operation::focus(iced::widget::Id::new(
                        super::super::view::MTEXT_TEXT_ID,
                    ))
                }
            }
            Message::MTextSelStart(off) => {
                // A hit past the last glyph (an empty text's phantom line)
                // is the end of the text.
                let off = off.min(self.mtext_vis_count());
                // Count quick same-spot clicks: 1 = place caret, 2 = select the
                // word, 3 = select all.
                let now = Instant::now();
                let count = match self.mtext_click_time {
                    Some(t)
                        if now.duration_since(t).as_millis() < 400
                            && off.abs_diff(self.mtext_click_off) <= 1 =>
                    {
                        (self.mtext_click_count + 1).min(3)
                    }
                    _ => 1,
                };
                self.mtext_click_time = Some(now);
                self.mtext_click_off = off;
                self.mtext_click_count = count;
                match count {
                    2 => self.mtext_select_word(off),
                    3 => self.mtext_select_all(),
                    _ => {
                        if let Some(ed) = self.mtext_editor.as_mut() {
                            ed.typing_format = Default::default();
                            ed.sel_anchor = off;
                            ed.sel = Some((off, off));
                            ed.caret = off;
                            ed.caret_blink_on = true;
                        }
                    }
                }
                self.unfocus_widgets()
            }
            Message::MTextSelTo(off) => {
                let off = off.min(self.mtext_vis_count());
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.typing_format = Default::default();
                    let a = ed.sel_anchor;
                    ed.sel = Some((a.min(off), a.max(off)));
                    ed.caret = off;
                    ed.caret_blink_on = true;
                }
                Task::none()
            }
            Message::MTextFieldSubmit => self.unfocus_widgets(),
            Message::MTextSelEnd => {
                self.mtext_match_apply();
                Task::none()
            }
            Message::MTextCaretMove(d) => {
                if self.tabs[self.active_tab]
                    .properties
                    .hatch_pattern_picker_open
                    || self.graphic_attributes.hatch_editor.is_some()
                {
                    return self.update(Message::Prop(PropMsg::HatchPatternNavigate(d as i8)));
                }
                self.mtext_caret_move(d, false);
                Task::none()
            }
            Message::MTextCaretBlink => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.caret_blink_on = !ed.caret_blink_on;
                }
                Task::none()
            }
            Message::MTextOk => {
                let committed = self.mtext_commit();
                // A draft that could not be saved stays open with its message.
                if self.mtext_editor.is_some() {
                    return Task::none();
                }
                self.post_editor_closed(committed)
            }
            Message::MTextApply => {
                self.mtext_apply();
                Task::none()
            }
            Message::MTextCancel => {
                self.mtext_cancel();
                self.post_editor_closed(false)
            }

            Message::TextInlineInput(s) => {
                if let Some(ed) = self.text_inline.as_mut() {
                    ed.value = s;
                }
                Task::none()
            }

            // Ctrl+V. The MText editor and (on the web) the TEXT editor read the
            // system clipboard asynchronously — the only paste path that works
            // in the browser, where the synchronous clipboard the iced
            // text_input expects is empty. With no editor open, drawing objects
            // take priority and system text is used when that clipboard is empty.
            Message::PasteShortcut => self.on_paste_shortcut(),

            // A focused text input pastes text natively: another field keeps
            // Ctrl+V to itself, and the command line must not get the text a
            // second time. Copied objects still paste over the command line.
            // The paste shortcut already places the drawing's own copy; only
            // markup from another program is read back to come in as a picture.
            Message::CommandPasteMarkup => {
                if self.clipboard.is_empty() {
                    self.read_system_clipboard_for_paste()
                } else {
                    Task::none()
                }
            }

            Message::PasteShortcutResolved(focus) => {
                use super::super::PasteFocus;
                if focus == PasteFocus::Field {
                    Task::none()
                } else if self.mtext_editor.is_none()
                    && self.tabs[self.active_tab].scene.table_cells.is_some()
                {
                    // Selected cells take the clipboard text; the command
                    // line's own paste of it is undone.
                    if focus == PasteFocus::CommandLine {
                        self.command_line.input.clear();
                    }
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(
                        crate::sys::read_clipboard_text(),
                        Message::TableCellsPaste,
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    iced::clipboard::read_text().map(|result| {
                        Message::TableCellsPaste(result.ok().map(|text| (*text).clone()))
                    })
                } else if !self.clipboard.is_empty() {
                    self.update(Message::Command("PASTECLIP".to_string()))
                } else if focus == PasteFocus::CommandLine
                    && !(self.dyn_capturing()
                        && self.text_inline.is_none()
                        && !self.mtext_editor.as_ref().is_some_and(|e| e.show_preview))
                {
                    // The command line pasted it natively. While dynamic input
                    // holds the keystrokes the field is read-only, so the
                    // text is read here and typed in as rows. (#1883)
                    Task::none()
                } else {
                    self.read_system_clipboard_for_paste()
                }
            }

            Message::PasteAsHyperlink(text) => self.paste_as_hyperlink(text),

            Message::PasteSpecial(text, picture, link) => {
                let i = self.active_tab;
                let waiting = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|command| command.name() == "PASTESPEC");
                if !waiting {
                    return Task::none();
                }
                let text = text.filter(|text| !text.trim().is_empty());
                let nothing = text.is_none() && picture.is_none() && link.is_none();
                if nothing && self.clipboard.is_empty() {
                    // Nothing to paste in any format.
                    self.tabs[i].active_cmd = None;
                    self.command_line
                        .push_error(crate::tr!("clipboard", "no-supported-content").as_ref());
                    return Task::none();
                }
                // Every format is known now: ask for one of them.
                let command = self.paste_special_command(i, text.as_deref(), link, picture);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(command);
                self.push_ucs_to_cmd(i);
                Task::none()
            }

            Message::SystemClipboardPaste(result) => {
                use super::super::SystemClipboardText as Text;

                match result {
                    // SVG markup (from another program, or another OCS)
                    // comes in as drawing, placed by the insertion prompts.
                    Text::Text(text)
                        if text.trim_start().starts_with('<') && text.contains("<svg") =>
                    {
                        self.paste_svg_text(self.active_tab, text)
                    }
                    Text::Text(text) => {
                        // As if typed: rows submit one after another.
                        let typed = format!("{}{text}", self.command_line.input);
                        Task::batch([
                            self.update(Message::CommandInput(typed)),
                            self.focus_cmd_input(),
                        ])
                    }
                    Text::EmptyOrUnsupported => {
                        // No text — the clipboard may still hold an IMAGE (a
                        // pasted screenshot). Read it and attach it the way the
                        // IMAGE command's pick does; only when that also finds
                        // nothing does the unsupported-content error surface.
                        self.read_system_clipboard_image()
                    }
                    Text::Unavailable => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "unavailable").as_ref());
                        Task::none()
                    }
                    Text::Occupied => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "occupied").as_ref());
                        Task::none()
                    }
                    Text::ConversionFailed => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "conversion-failed").as_ref());
                        Task::none()
                    }
                }
            }

            // The clipboard-image fallback of a text-less paste either
            // attaches the image or falls back to the same error the text
            // path reports when nothing readable was on the clipboard.
            Message::SystemClipboardPasteImage(image) => match image {
                Some((name, bytes)) => self.paste_clipboard_image(name, bytes),
                None => {
                    self.command_line
                        .push_error(crate::tr!("clipboard", "no-supported-content").as_ref());
                    Task::none()
                }
            },

            Message::SelectAllShortcut => {
                let i = self.active_tab;
                if self.mtext_editor.as_ref().is_some_and(|e| e.show_preview) {
                    // Ctrl+A in the MText editor selects all of its text.
                    self.mtext_select_all();
                    Task::none()
                } else if self.dock_panel_visible(crate::ui::dock::PanelId::Layers)
                    && self.tabs[i].layers.selected.is_some()
                {
                    // Select every row in the Layer Manager (#236) while the
                    // user is working in it (a layer row is selected).
                    let n = self.tabs[i].layers.layers.len();
                    self.tabs[i].layers.selected_multi = (0..n).collect();
                    self.tabs[i].layers.selected = (n > 0).then_some(0);
                    Task::none()
                } else {
                    self.dispatch_command("SELECTALL")
                }
            }
            Message::FindReplaceOpen => self.open_find_replace(),
            Message::Find(message) => self.on_find_message(message),
            Message::OverkillSettingsChanged(settings) => {
                if let Some(state) = &mut self.overkill_dialog {
                    state.settings = settings;
                }
                Task::none()
            }
            Message::OverkillToleranceChanged(value) => {
                if let Some(state) = &mut self.overkill_dialog {
                    state.tolerance = value;
                }
                Task::none()
            }
            Message::OverkillOk => {
                let Some(settings) = self.overkill_dialog.take().and_then(|s| s.parsed()) else {
                    return Task::none();
                };
                self.close_active_modal();
                self.dispatch_command(&settings.apply_command())
            }
            Message::MTextPasteClip(text) => {
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // CR/LF arrive as line breaks; MText keeps "\n", drop "\r".
                    let text = text.replace('\r', "");
                    match self.mtext_clipboard.clone() {
                        // Copied in this editor: paste it with its formatting.
                        Some((plain, fragment)) if plain.replace('\r', "") == text => {
                            self.raw_paste_fragment(&fragment)
                        }
                        _ => self.mtext_type(&text),
                    }
                    self.rebuild_mtext_preview();
                }
                Task::none()
            }
            Message::TextInlinePasteClip(text) => {
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // Single-line field: collapse newlines, append at the end.
                    let flat = text.replace(['\r', '\n'], " ");
                    if let Some(ed) = self.text_inline.as_mut() {
                        ed.value.push_str(&flat);
                    }
                }
                Task::none()
            }
            Message::TextInlineOk => {
                let committed = self.text_inline_commit();
                self.post_editor_closed(committed)
            }

            Message::ContextMenuPick(action) => self.on_context_menu_pick(action),
            Message::ContextMenuSubmenuToggle(id) => self.on_context_menu_submenu_toggle(id),
            Message::ContextMenuNavigate(nav) => self.on_context_menu_navigate(nav),

            // Quad cursor menu interactions and display options
            // (docs/quad-menu.md); the glue lives next to the context-menu
            // router it mirrors.
            Message::Quad(quad) => self.on_quad_msg(quad),
            Message::QuadOption(option) => self.on_quad_option(option),

            Message::DrawOrderPickRef(above) => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                let to_move: Vec<_> = self.tabs[i].scene.selected.iter().cloned().collect();
                if to_move.is_empty() {
                    self.command_line
                        .push_error(crate::t!("DRAWORDER: select entities first.").as_ref());
                } else {
                    use crate::command::CadCommand;
                    let cmd = super::super::commands::DrawOrderCommand::for_reference_pick(to_move, above);
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                }
                Task::none()
            }

            Message::SelectSimilar => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                let added = self.tabs[i].scene.select_similar(self.select_similar_mode);
                self.command_line
                    .push_output(crate::tf!("Select Similar: {} added.", added).as_ref());
                self.refresh_properties();
                Task::none()
            }

            Message::InvertSelection => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                let count = self.tabs[i].scene.invert_selection();
                self.command_line.push_output(
                    crate::tf!("Invert Selection: {} object(s) selected.", count).as_ref(),
                );
                self.refresh_properties();
                Task::none()
            }

            Message::QSelectOpen => self.on_qselect_open(),

            Message::QSelectAdvanced => self.qselect_advanced(),

            Message::FilterDialog(msg) => self.on_filter_message(msg),

            Message::QSelectClose => {
                self.qselect_clear_preview();
                if self.transparent_select.is_some() {
                    if let Some(state) = self.qselect.take() {
                        self.qselect_settings = Some((&state).into());
                    }
                    self.reset_modal_geometry();
                    return self.finish_transparent_select(None);
                }
                if let Some(state) = self.qselect.take() {
                    self.qselect_settings = Some((&state).into());
                }
                self.reset_modal_geometry();
                self.return_to_block_dialog(false);
                Task::none()
            }

            Message::QSelectSetScope(scope) => {
                let i = self.active_tab;
                let available_types = self.tabs[i].scene.qselect_type_counts(scope);
                let type_filter = self.qselect.as_ref().and_then(|state| {
                    state
                        .type_filter
                        .as_ref()
                        .filter(|selected| {
                            available_types.iter().any(|(item, _)| item == *selected)
                        })
                        .cloned()
                });
                let available_properties = self.tabs[i]
                    .scene
                    .qselect_properties(type_filter.as_deref(), scope);
                let candidate_count = self.tabs[i].scene.qselect_candidate_count(scope);
                if let Some(state) = self.qselect.as_mut() {
                    state.scope = scope;
                    state.available_types = available_types;
                    state.available_properties = available_properties;
                    state.candidate_count = candidate_count;
                    state.type_filter = type_filter;
                    state.property = state.property.as_ref().and_then(|selected| {
                        state
                            .available_properties
                            .iter()
                            .find(|available| available.field == selected.field)
                            .cloned()
                    });
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSetType(t) => {
                let i = self.active_tab;
                let scope = self
                    .qselect
                    .as_ref()
                    .map_or(crate::app::QSelectScope::CurrentSpace, |state| state.scope);
                let properties = self.tabs[i].scene.qselect_properties(t.as_deref(), scope);
                if let Some(state) = self.qselect.as_mut() {
                    let kept_property = state.property.as_ref().and_then(|selected| {
                        properties
                            .iter()
                            .find(|available| available.field == selected.field)
                            .cloned()
                    });
                    state.type_filter = t;
                    state.available_properties = properties;
                    state.property = kept_property;
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSetProperty(p) => {
                if let Some(state) = self.qselect.as_mut() {
                    state.property = p;
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSetOperator(op) => {
                if let Some(state) = self.qselect.as_mut() {
                    state.operator = op;
                    state.error = None;
                }
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSetValue(v) => {
                if let Some(state) = self.qselect.as_mut() {
                    state.value = v;
                    state.error = None;
                }
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSetMode(mode) => {
                if let Some(state) = self.qselect.as_mut() {
                    state.mode = mode;
                    state.error = None;
                }
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSetResult(result) => {
                if let Some(state) = self.qselect.as_mut() {
                    state.result = result;
                }
                Task::none()
            }

            Message::QSelectSetShow(show) => {
                if let Some(state) = self.qselect.as_mut() {
                    state.show = show;
                }
                self.qselect_refresh_live();
                Task::none()
            }

            Message::QSelectSampleToggle(index) => {
                if let Some(row) = self
                    .qselect
                    .as_mut()
                    .and_then(|state| state.sample.as_mut())
                    .and_then(|sample| sample.rows.get_mut(index))
                {
                    row.1 = !row.1;
                }
                Task::none()
            }

            Message::QSelectSampleAdd => {
                self.on_qselect_sample_add();
                Task::none()
            }

            Message::QSelectSampleCancel => {
                if let Some(state) = self.qselect.as_mut() {
                    state.sample = None;
                }
                Task::none()
            }

            Message::QSelectPickObject => self.on_qselect_pick_object(),
            Message::QSelectWindow => self.scope_window_pick(true),
            Message::QSelectAddCondition => {
                if let Some(state) = self.qselect.as_mut() {
                    let condition = state.draft_condition();
                    if let Some(error) = condition.validation_error() {
                        state.error = Some(error);
                        return Task::none();
                    }
                    if let Some(index) = state.editing_condition.take() {
                        if let Some(existing) = state.conditions.get_mut(index) {
                            *existing = condition;
                        }
                    } else {
                        state.conditions.push(condition);
                    }
                    state.error = None;
                }
                self.qselect_refresh_live();
                Task::none()
            }
            Message::QSelectEditCondition(index) => {
                let condition = self
                    .qselect
                    .as_ref()
                    .and_then(|state| state.conditions.get(index).cloned());
                if let Some(condition) = condition {
                    let scope = self.qselect.as_ref().unwrap().scope;
                    let properties = self.tabs[self.active_tab]
                        .scene
                        .qselect_properties(condition.type_filter.as_deref(), scope);
                    if let Some(state) = self.qselect.as_mut() {
                        state.available_properties = properties;
                        state.type_filter = condition.type_filter;
                        state.property = condition.property;
                        state.operator = condition.operator;
                        state.value = condition.value;
                        state.editing_condition = Some(index);
                        state.error = None;
                    }
                    self.qselect_refresh_values();
                }
                Task::none()
            }
            Message::QSelectRemoveCondition(index) => {
                if let Some(state) = self.qselect.as_mut() {
                    if index < state.conditions.len() {
                        state.conditions.remove(index);
                        state.editing_condition = match state.editing_condition {
                            Some(editing) if editing == index => None,
                            Some(editing) if editing > index => Some(editing - 1),
                            other => other,
                        };
                    }
                    state.error = None;
                }
                self.qselect_refresh_live();
                Task::none()
            }
            Message::QSelectClearConditions => {
                if let Some(state) = self.qselect.as_mut() {
                    state.conditions.clear();
                    state.editing_condition = None;
                    state.error = None;
                }
                self.qselect_refresh_live();
                Task::none()
            }
            Message::QSelectCancelEdit => {
                if let Some(state) = self.qselect.as_mut() {
                    state.editing_condition = None;
                    state.error = None;
                }
                Task::none()
            }
            Message::QSelectApply => {
                let validation_error = self.qselect.as_ref().and_then(|state| {
                    let candidate_count = self.tabs[self.active_tab]
                        .scene
                        .qselect_candidate_count(state.scope);
                    state.validation_error(candidate_count)
                });
                if let Some(error) = validation_error {
                    if let Some(state) = self.qselect.as_mut() {
                        state.error = Some(error);
                    }
                    return Task::none();
                }
                self.qselect_clear_preview();
                let Some(state) = self.qselect.take() else {
                    return Task::none();
                };
                self.qselect_settings = Some((&state).into());
                self.reset_modal_geometry();
                let i = self.active_tab;
                let conditions = if state.conditions.is_empty() {
                    vec![state.draft_condition()]
                } else {
                    state.conditions.clone()
                };
                let matched = self.tabs[i].scene.qselect_conditions(
                    state.scope,
                    &conditions,
                    state.mode,
                    state.result,
                );
                if self.transparent_select.is_some() {
                    return self.finish_transparent_select(Some(matched));
                }
                self.command_line
                    .push_output(crate::tf!("QSELECT: {} object(s) selected.", matched).as_ref());
                self.refresh_properties();
                if self.return_to_block_dialog(true) {
                    return Task::none();
                }
                // FILTER may be opened from a still-focused command input.
                // Release text focus so Delete and clipboard shortcuts act
                // on the resulting pick-first selection, not on that input.
                self.unfocus_widgets()
            }

            // ── Properties panel messages ─────────────────────────────────

            Message::LayoutSwitch(name) => {
                self.layout_list_open = false;
                self.on_layout_switch(name)
            }

            Message::BlockEditSwitch(name) => {
                self.layout_list_open = false;
                self.on_block_edit_switch(name)
            }

            Message::LayoutReorder { from, to, after } => {
                let i = self.active_tab;
                if self.tabs[i].is_start {
                    return Task::none();
                }
                let mut paper: Vec<String> = self.tabs[i]
                    .scene
                    .layout_names()
                    .into_iter()
                    .skip(1)
                    .collect();
                let Some(from_index) = paper.iter().position(|name| name == &from) else {
                    return Task::none();
                };
                let Some(to_index) = paper.iter().position(|name| name == &to) else {
                    return Task::none();
                };
                let Some(insertion) =
                    reorder_insertion_index(from_index, to_index, after, paper.len())
                else {
                    return Task::none();
                };

                let moved = paper.remove(from_index);
                paper.insert(insertion, moved);
                self.push_undo_snapshot(i, "LAYOUT REORDER");
                self.tabs[i].scene.set_layout_tab_order(&paper);
                self.tabs[i].dirty = true;
                Task::none()
            }

            Message::LayoutCreate => self.on_layout_create(),

            Message::LayoutCopy(name) => self.on_layout_copy(name),

            Message::LayoutPageSetup(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, self.on_plot_dialog_open()])
            }

            Message::LayoutPlot(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, Task::done(Message::Command("PLOT".into()))])
            }

            Message::LayoutDelete(name) => {
                let i = self.active_tab;
                let deleting_current = self.tabs[i].scene.current_layout == name;
                let cancel_task = if deleting_current {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                self.push_undo_snapshot(i, "LAYOUT DEL");
                let switch_task = if deleting_current {
                    self.on_layout_switch("Model".to_string())
                } else {
                    Task::none()
                };
                if self.tabs[i].scene.delete_layout(&name) {
                    self.layout_rename_state = None;
                    self.command_line
                        .push_output(crate::tf!("Layout \"{name}\" silindi").as_ref());
                    self.tabs[i].dirty = true;
                }
                Task::batch([cancel_task, switch_task])
            }

            Message::LayoutRenameStart(name) => {
                if name != "Model" {
                    self.layout_rename_state = Some((name.clone(), name));
                    // Focus the inline field so the user types into it
                    // directly instead of the command line (issue #86).
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::statusbar::LAYOUT_RENAME_INPUT_ID,
                    ));
                }
                Task::none()
            }

            Message::LayoutRenameEdit(val) => {
                if let Some((orig, _)) = &self.layout_rename_state {
                    let orig = orig.clone();
                    self.layout_rename_state = Some((orig, val));
                }
                Task::none()
            }

            Message::LayoutRenameCommit => self.on_layout_rename_commit(),

            Message::LayoutRenameCancel => {
                self.layout_rename_state = None;
                Task::none()
            }

            // ── Layout Manager Panel ──────────────────────────────────────────
            Message::LayoutManager(msg) => self.update_layout_manager(msg),

            Message::SetTheme(theme) => {
                if self.ui_theme.name == "Custom" {
                    self.saved_custom_palette = Some(self.ui_theme.palette);
                }
                self.ui_theme.name = theme.to_string();
                self.ui_theme.palette = crate::app::config::UiThemePalette::from_iced(theme.seed());
                self.theme_color_inputs = self.ui_theme.palette.hex_values();
                self.active_theme = theme;
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }

            // ── Keyboard Shortcuts Panel ──────────────────────────────────────
            Message::ShortcutsPanelOpen => {
                let mut rows: Vec<(String, String)> = self
                    .shortcut_bindings
                    .iter()
                    .map(|(key, command)| (key.clone(), command.clone()))
                    .collect();
                rows.sort_by(|a, b| a.0.cmp(&b.0));
                self.shortcut_editor_rows = rows;
                self.shortcut_filter.clear();
                self.shortcut_capture_row = None;
                self.shortcut_pending_add = false;
                self.shortcut_suggest = None;
                self.shortcut_reset_confirm = false;
                self.shortcut_close_confirm = false;
                self.active_modal = Some(super::super::ModalKind::Shortcuts);
                Task::none()
            }
            Message::Shortcut(msg) => self.update_shortcut(msg),
            Message::ShortcutsPanelClose => {
                if !self.shortcut_close_confirm && self.shortcut_editor_dirty() {
                    self.shortcut_close_confirm = true;
                    return Task::none();
                }
                self.shortcut_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }

            // ── Command Alias Editor (ALIASEDIT) ──────────────────────────────
            Message::Alias(msg) => self.update_alias(msg),
            Message::HatchPanel(msg) => self.on_hatch_panel(msg),
            Message::RibbonCustomize(msg) => self.on_ribbon_customize(msg),
            Message::ContextMenuEdit(msg) => self.on_context_menu_edit(msg),
            Message::KeyListExport(aliases) => {
                let (header, rows, name) = if aliases {
                    (
                        [crate::t!("Alias"), crate::t!("Command")],
                        &self.alias_editor_rows,
                        "aliases",
                    )
                } else {
                    (
                        [crate::t!("Key"), crate::t!("Command")],
                        &self.shortcut_editor_rows,
                        "shortcuts",
                    )
                };
                let table: Vec<Vec<String>> =
                    std::iter::once(header.map(|h| h.into_owned()).to_vec())
                        .chain(rows.iter().map(|(a, b)| vec![a.clone(), b.clone()]))
                        .collect();
                #[cfg(target_arch = "wasm32")]
                {
                    // The web build downloads it as a workbook.
                    let path = std::path::PathBuf::from(format!("{name}.xlsx"));
                    return Task::done(Message::KeyListExportTo(Some(path), table));
                }
                #[cfg(not(target_arch = "wasm32"))]
                Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_file_name(format!("{name}.xlsx"))
                            .add_filter("Excel (*.xlsx)", &["xlsx"])
                            .add_filter("CSV (*.csv)", &["csv"])
                            .add_filter("Text (*.txt)", &["txt"])
                            .save_file()
                            .await
                            .map(|handle| crate::sys::handle_path(&handle));
                        (path, table)
                    },
                    |(path, table)| Message::KeyListExportTo(path, table),
                )
            }
            Message::KeyListExportTo(path, table) => {
                if let Some(path) = path {
                    match crate::app::annotation_data::write_extraction_file(&path, &table) {
                        Ok(()) => self
                            .command_line
                            .push_info(crate::tf!("Exported: {}", path.display()).as_ref()),
                        Err(error) => self.command_line.push_error(&error),
                    }
                }
                Task::none()
            }

            // ── Named Parameters (PARAMETERS) ─────────────────────────────────
            Message::NamedParameters(NamedParametersMsg::Open) => {
                let i = self.active_tab;
                self.named_parameter_editor_rows = self.tabs[i]
                    .scene
                    .named_parameters()
                    .iter()
                    .map(|p| crate::ui::window::named_parameters::ParamEditorRow {
                        name: p.name.clone(),
                        formula: p.source.clone(),
                    })
                    .collect();
                self.active_modal = Some(super::super::ModalKind::NamedParameters);
                Task::none()
            }
            Message::BlockCycleSelect(index) => {
                if let Some(state) = self.block_cycle_order.as_mut() {
                    if index < state.rows.len() {
                        state.selected = Some(index);
                    }
                }
                Task::none()
            }
            Message::BlockCycleEnable(index, enabled) => {
                if let Some(state) = self.block_cycle_order.as_mut() {
                    if let Some(row) = state.rows.get_mut(index) {
                        row.enabled = enabled;
                        state.selected = Some(index);
                    }
                    state.error = None;
                }
                Task::none()
            }
            Message::BlockCycleMove(index, up) => {
                if let Some(state) = self.block_cycle_order.as_mut() {
                    let target = if up {
                        index.checked_sub(1)
                    } else {
                        index.checked_add(1)
                    };
                    if let Some(target) = target
                        .filter(|target| *target < state.rows.len() && index < state.rows.len())
                    {
                        state.rows.swap(index, target);
                        state.selected = state.selected.map(|selected| {
                            if selected == index {
                                target
                            } else if selected == target {
                                index
                            } else {
                                selected
                            }
                        });
                        state.error = None;
                    }
                }
                Task::none()
            }
            Message::BlockCycleApply => self.apply_block_cycle_order(),
            Message::BlockActionBarSelect(handle) => self.handle_action_bar(handle, false),
            Message::BlockActionBarEdit(handle) => self.handle_action_bar(handle, true),
            Message::BlockActionBarMove(handle, offset) => {
                self.move_action_bar(handle, offset);
                Task::none()
            }
            Message::BlockActionBarHide(handle) => {
                let i = self.active_tab;
                if self.action_bar_error().is_none()
                    && self.tabs[i].active_cmd.is_none()
                    && self.tabs[i]
                        .active_block_edit_session()
                        .is_some_and(|session| {
                            crate::scene::block_action_bars::groups(
                                &self.tabs[i].scene.document,
                                session.br_handle,
                            )
                            .iter()
                            .any(|group| group.parameter == handle)
                        })
                {
                    self.tabs[i].action_bars.hidden.insert(handle);
                }
                Task::none()
            }
            Message::VisualStylesCreaseInput(value) => {
                if let Some(crease) = &mut self.visual_styles_crease {
                    *crease = value;
                }
                Task::none()
            }
            Message::VisualStylesCreaseApply => {
                let Some(value) = self.visual_styles_crease.clone() else {
                    return Task::none();
                };
                let task =
                    self.run_one_command_line(&format!("SETVAR VSEDGESMOOTH {}", value.trim()));
                // A refused value goes back to the one in force.
                self.visual_styles_crease = Some(self.model_space.edge_smooth.to_string());
                task
            }
            Message::VisualStylesOccludedEdges(on) => {
                self.run_one_command_line(&format!("SETVAR VSOCCLUDEDEDGES {}", u8::from(on)))
            }
            Message::BlockEditorSettingsInput(index, value) => {
                if let Some(state) = &mut self.block_editor_settings {
                    if let Some(field) = state.values.get_mut(index) {
                        *field = value;
                    }
                    state.error = None;
                }
                Task::none()
            }
            Message::BlockConstraintColorInput(index, value) => {
                if let Some(state) = &mut self.block_editor_settings {
                    if let Some(color) = state.constraint_colors.get_mut(index) {
                        *color = value;
                    }
                    state.error = None;
                }
                Task::none()
            }
            Message::ToggleBlockConstraintStatus => self.dispatch_command("BCONSTATUSMODE TOGGLE"),
            Message::BlockEditorSettingsReset => {
                if self.block_editor_settings.is_some() {
                    self.block_editor_settings =
                        Some(crate::ui::window::block_editor_settings::State::new(
                            &super::super::settings::BlockEditorPreferences::default(),
                        ));
                }
                Task::none()
            }
            Message::BlockEditorSettingsApply => {
                if self.active_modal == Some(super::super::ModalKind::BlockEditorSettings) {
                    if let Some(state) = &mut self.block_editor_settings {
                        let mut staged = self.block_editor_preferences.clone();
                        for ((name, _), value) in super::super::settings::BLOCK_DISPLAY_VARIABLES
                            .iter()
                            .zip(&state.values)
                        {
                            if let Err(error) = staged.set_display_variable(name, value) {
                                state.error = Some(format!("{name}: {}", crate::t!(error)));
                                return Task::none();
                            }
                        }
                        for (index, value) in state.constraint_colors.iter().enumerate() {
                            let normalized = crate::ui::overlay::authoring::normalize_color(value);
                            let Some(color) =
                                normalized.filter(|value| value != "BYLAYER" && value != "BYBLOCK")
                            else {
                                state.error = Some(crate::t!("Constraint colors require an index from 1 to 255 or RGB:r,g,b.").into_owned());
                                return Task::none();
                            };
                            staged.constraint_colors[index] = color;
                        }
                        self.block_editor_preferences = staged;
                        self.sync_block_constraint_colors();
                        self.refresh_properties();
                        self.persist_settings_if_changed();
                        self.block_editor_settings = None;
                        self.close_active_modal();
                    }
                }
                Task::none()
            }
            Message::NamedParameters(NamedParametersMsg::Input { idx, field, value }) => {
                use crate::ui::window::named_parameters::ParamField;
                if let Some(row) = self.named_parameter_editor_rows.get_mut(idx) {
                    match field {
                        ParamField::Name => row.name = value,
                        ParamField::Formula => row.formula = value,
                    }
                }
                Task::none()
            }
            Message::NamedParameters(NamedParametersMsg::Add) => {
                self.named_parameter_editor_rows
                    .push(crate::ui::window::named_parameters::ParamEditorRow::default());
                Task::none()
            }
            Message::NamedParameters(NamedParametersMsg::Remove(idx)) => {
                if idx < self.named_parameter_editor_rows.len() {
                    self.named_parameter_editor_rows.remove(idx);
                }
                Task::none()
            }
            Message::NamedParameters(NamedParametersMsg::Apply) => {
                self.apply_named_parameter_editor_rows();
                Task::none()
            }

            // ── Parameters / Constraints sections embedded in the
            // Properties panel ──────────────────────────────────────────────
            // ── Options / About windows ───────────────────────────────────
            Message::Options(msg) => self.update_options(msg),

            #[cfg(not(target_arch = "wasm32"))]
            Message::GraphicsBackendChanged(choice) => {
                self.graphics_prefs.backend = choice;
                crate::gpu_backend::save_prefs(self.graphics_prefs);
                Task::none()
            }

            #[cfg(not(target_arch = "wasm32"))]
            Message::GraphicsCompatToggled(on) => {
                self.graphics_prefs.compat_renderer = on;
                crate::gpu_backend::save_prefs(self.graphics_prefs);
                Task::none()
            }

            #[cfg(not(target_arch = "wasm32"))]
            Message::GraphicsLegacyGlToggled(on) => {
                self.graphics_prefs.legacy_gl = on;
                crate::gpu_backend::save_prefs(self.graphics_prefs);
                Task::none()
            }

            Message::CursorSizeChanged(value) => {
                self.cursor_size = value.clamp(1, 100);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::PickBoxChanged(value) => {
                self.pick_box = value.clamp(0, 50);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ApertureChanged(value) => {
                self.snapper.osnap_radius_px = (value as f32).clamp(
                    crate::snap::MIN_OSNAP_RADIUS_PX,
                    crate::snap::MAX_OSNAP_RADIUS_PX,
                );
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::DoubleClickBlockRefeditChanged(enabled) => {
                self.double_click_block_refedit = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::DoubleClickBlockAtteditChanged(enabled) => {
                self.double_click_block_attedit = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::CursorTypeChanged(value) => {
                self.cursor_type = value;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::LineweightDisplayScaleChanged(value) => {
                self.lineweight_display_scale = value.clamp(25, 200);
                let scale = self.lineweight_display_scale as f32 / 100.0;
                for tab in &mut self.tabs {
                    tab.scene.model_lineweight_scale = scale;
                }
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::CrosshairColorChanged(value) => {
                self.crosshair_color_input = value.clone();
                if value.trim().is_empty() {
                    self.crosshair_color = None;
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
                    self.crosshair_color = Some(rgb);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::QnewTemplateChanged(path) => {
                self.qnew_template = path;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::TransmittalLayoutChanged(layout) => {
                self.transmittal_layout = layout;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::StartTemplates(open) => {
                self.start_templates = open.then(|| self.template_folder_files());
                if self.start_templates.as_ref().is_some_and(Vec::is_empty) {
                    // No folder of templates: ask for one the usual way.
                    self.start_templates = None;
                    return self.dispatch_command("NEW");
                }
                Task::none()
            }
            Message::NewFromTemplate(Some(path)) => {
                self.start_templates = None;
                let task = self.update(Message::TabNew);
                let idx = self.active_tab;
                match self.apply_template(&path.to_string_lossy()) {
                    Ok(_) => {
                        self.tabs[idx].dirty = false;
                        self.refresh_layer_panel();
                        self.sync_ribbon_styles();
                    }
                    Err(error) => self
                        .command_line
                        .push_error(error["error"].as_str().unwrap_or("template")),
                }
                task
            }
            Message::NewFromTemplate(None) => Task::none(),
            Message::QnewTemplateBrowse => Task::perform(
                async {
                    crate::sys::file_dialog()
                        .add_filter(
                            crate::t!("Drawing Template (*.dwt)").as_ref(),
                            &["dwt", "DWT", "dwg", "DWG", "dxf", "DXF"],
                        )
                        .pick_file()
                        .await
                        .map(|handle| crate::sys::handle_path(&handle).display().to_string())
                },
                |path| match path {
                    Some(path) => Message::QnewTemplateChanged(path),
                    None => Message::Noop,
                },
            ),
            Message::CommandTextColorChanged(value) => {
                self.command_text_color_input = value.clone();
                let color = if value.trim().is_empty() {
                    None
                } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
                    Some(rgb)
                } else {
                    return Task::none();
                };
                self.command_text_color = color;
                crate::ui::command_line::set_text_color(color);
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::SnapMarkerColorChanged(value) => {
                self.snap_marker_color_input = value.clone();
                if value.trim().is_empty() {
                    self.snap_marker_color = None;
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
                    self.snap_marker_color = Some(rgb);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::DefaultSaveFormatChanged(format) => {
                self.default_save_format = crate::io::canonical_save_format(&format).to_string();
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ModelSpaceModeChanged(mode) => {
                self.model_space.mode = mode;
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ModelSpaceBgChanged(hex) => {
                self.model_bg_input = hex.clone();
                if hex.trim().is_empty() {
                    self.model_space.custom_bg = None;
                    self.model_space.mode = crate::app::config::ModelSpaceMode::MatchTheme;
                    self.sync_model_space_theme(true);
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&hex) {
                    self.model_space.custom_bg = Some(rgb);
                    self.model_space.mode = crate::app::config::ModelSpaceMode::Custom;
                    self.sync_model_space_theme(true);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::PaperSpaceBgChanged(hex) => {
                self.paper_bg_input = hex.clone();
                if hex.trim().is_empty() {
                    self.model_space.custom_paper_bg = None;
                    self.sync_model_space_theme(true);
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&hex) {
                    self.model_space.custom_paper_bg = Some(rgb);
                    self.sync_model_space_theme(true);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::DeskSpaceBgChanged(hex) => {
                self.desk_bg_input = hex.clone();
                if hex.trim().is_empty() {
                    self.model_space.custom_desk_bg = None;
                    self.sync_model_space_theme(false);
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&hex) {
                    self.model_space.custom_desk_bg = Some(rgb);
                    self.sync_model_space_theme(false);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::GridOpacityChanged(opacity) => {
                self.model_space.grid_opacity = opacity.clamp(5, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionAreaToggled(enabled) => {
                self.model_space.selection_area = enabled;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionOpacityChanged(opacity) => {
                self.model_space.selection_opacity = opacity.clamp(0, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionWindowColorChanged(color) => {
                self.model_space.selection_window_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionCrossingColorChanged(color) => {
                self.model_space.selection_crossing_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionHighlightColorChanged(color) => {
                self.model_space.selection_highlight_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionHighlightOpacityChanged(opacity) => {
                self.model_space.selection_highlight_opacity = opacity.clamp(10, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionHighlightWidenChanged(widen) => {
                self.model_space.selection_highlight_widen = widen.min(6);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::GripSizeChanged(size) => {
                self.model_space.grip_size = size.clamp(1, 25);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SnapMarkerSizeChanged(size) => {
                self.model_space.snap_marker_size = size.clamp(1, 20);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::AutoSnapMagnetChanged(on) => {
                self.autosnap_magnet = on;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::GripColorChanged(color) => {
                self.model_space.grip_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::GripHotChanged(color) => {
                self.model_space.grip_hot = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::GripHoverChanged(color) => {
                self.model_space.grip_hover = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::RestoreModelSpaceDisplayDefaults => {
                self.model_space.mode = crate::app::config::ModelSpaceMode::MatchTheme;
                self.model_space.custom_bg = None;
                self.model_space.custom_paper_bg = None;
                self.model_space.custom_desk_bg = None;
                self.model_space.grid_opacity = 18;
                self.model_bg_input.clear();
                self.paper_bg_input.clear();
                self.desk_bg_input.clear();
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::GripObjectLimitChanged(limit) => {
                self.grip_object_limit = limit.clamp(0, 32767);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionEffectToggled(enabled) => {
                self.model_space.selection_effect = enabled;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            // SELECTIONPREVIEW is a bitmask and the two checkboxes own one bit
            // each: 1 = rollover while idle, 2 = rollover during a command.
            Message::SelectionPreviewIdleToggled(enabled) => {
                self.model_space.selection_preview =
                    set_preview_bit(self.model_space.selection_preview, 1, enabled);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SelectionPreviewCommandToggled(enabled) => {
                self.model_space.selection_preview =
                    set_preview_bit(self.model_space.selection_preview, 2, enabled);
                self.persist_settings_if_changed();
                Task::none()
            }

            // "Use Shift to add" is the inverse of PICKADD.
            Message::ShiftToAddToggled(shift_to_add) => {
                self.pick_add = !shift_to_add;
                self.pick_add_retains = !shift_to_add;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::SaveTimeChanged(minutes) => {
                self.savetime_min = minutes.max(0);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::PageSetupImportFile(path) => self.on_page_setup_import_file(path),
            Message::PageSetupOnNewLayoutChanged(enabled) => {
                self.plot_dialog.page_setup_on_new_layout = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::BackupOnSaveChanged(enabled) => {
                self.backup_on_save = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::CheckMissingFontsChanged(enabled) => {
                self.check_missing_fonts = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::TextFillChanged(filled) => {
                crate::scene::text::sdf_atlas::set_textfill(filled);
                self.invalidate_text_everywhere();
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ClipromptLinesChanged(lines) => {
                let lines = crate::app::settings::clamp_clipromptlines(lines);
                self.cliprompt_lines = lines;
                self.command_line
                    .set_cliprompt_lines(lines.clamp(0, 50) as u8);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::CommandLineOpacityChanged(percent) => {
                self.command_line.set_opacity_percent(percent);
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::CommandLineFontChanged(family) => {
                let size = self.command_line.font_size();
                self.command_line.set_font(&family, size);
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::CommandLineFontSizeChanged(size) => {
                let family = self.command_line.font_family().to_owned();
                self.command_line.set_font(&family, size);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::CommandLineFadeChanged(ms) => {
                let ms = crate::app::settings::clamp_commandline_fade_ms(ms);
                self.commandline_fade_ms = ms;
                self.command_line.set_commandline_fade_ms(ms.max(0) as u32);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ZoomWheelReversedChanged(reversed) => {
                self.zoom_wheel_reversed = reversed;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ToggleDynamicUcs => {
                self.dynamic_ucs = !self.dynamic_ucs;
                self.command_line.push_output(
                    if self.dynamic_ucs {
                        crate::t!("Dynamic UCS: on")
                    } else {
                        crate::t!("Dynamic UCS: off")
                    }
                    .as_ref(),
                );
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::NavigationStyleChanged(style) => {
                self.navigation_style = style;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::MenuBarChanged(shown) => {
                self.show_menu_bar = shown;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::TitleBar(msg) => self.on_title_bar(msg),

            Message::Interface(msg) => self.on_interface(msg),

            Message::MenuBarPositionChanged(position) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::MenuBarPosition(position),
            ),

            Message::QatPositionChanged(position) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::QatPosition(position),
            ),

            Message::StatusBarChanged(shown) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::StatusBarShown(shown),
            ),

            Message::HatchAssociativeChanged(associative) => {
                self.hatch_associative = associative;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::TouchpadPanChanged(enabled) => {
                self.touchpad_pan = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::KeypadDecimalPointChanged(enabled) => {
                crate::app::view::set_keypad_decimal_point(enabled);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::UiScaleChanged(percent) => {
                self.ui_scale_percent = crate::app::settings::clamp_ui_scale(percent);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ZoomFactorChanged(factor) => {
                self.zoom_factor = crate::app::settings::clamp_zoom_factor(factor);
                // The field beside the slider reads the same value, so the
                // two never disagree about what the wheel is set to.
                self.zoom_factor_input = self.zoom_factor.to_string();
                self.persist_settings_if_changed();
                Task::none()
            }

            // Typed into freely; only committed when it parses, so clearing
            // the field to retype does not drop the wheel to its minimum.
            // This is the surface that reaches past the range the system
            // variable has.
            Message::ZoomFactorInputChanged(value) => {
                self.zoom_factor_input = value;
                if let Ok(factor) = self.zoom_factor_input.trim().parse::<i32>() {
                    self.zoom_factor = crate::app::settings::clamp_zoom_factor(factor);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::RightClickModeChanged(mode) => {
                self.right_click_mode = mode;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::RightClickHoldMsChanged(ms) => {
                self.right_click_hold_ms = super::super::settings::clamp_right_click_hold_ms(ms);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::TextEditModeChanged(single) => {
                self.texteditmode = single;
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::DimContinueModeChanged(inherit) => {
                self.dimension_continue_mode = i16::from(inherit);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::QdimSnapPriorityChanged(priority) => {
                self.quick_dimension_snap_priority = priority.min(1);
                self.persist_settings_if_changed();
                Task::none()
            }

            // The sign carries on/off and the magnitude the mode, so switching
            // off and back on has to return to the mode that was chosen — the
            // same convention the status-bar pill uses when it negates.
            Message::AnnoAutoScaleChanged(mode) => {
                self.annotation_auto_scale = if mode == 0 {
                    -self.annotation_auto_scale.abs().max(1)
                } else {
                    mode.clamp(1, 4)
                };
                self.persist_settings_if_changed();
                Task::none()
            }

            // Typed into freely; only committed when it parses, so clearing
            // the field to retype does not snap the crosshair back to zero.
            Message::SnapAngleInputChanged(value) => {
                self.snap_angle_input = value;
                if let Ok(angle) = self.snap_angle_input.trim().parse::<f32>() {
                    if angle.is_finite() {
                        self.snap_angle_deg = angle.rem_euclid(360.0);
                        self.persist_settings_if_changed();
                    }
                }
                Task::none()
            }

            Message::PolarIncrementChanged(deg) => {
                if deg.is_finite() && deg > 0.0 {
                    self.polar_increment_deg = deg;
                    self.persist_settings_if_changed();
                }
                Task::none()
            }

            Message::ShowViewCubeChanged(show) => {
                self.show_viewcube = show;
                self.ribbon.set_viewcube(show);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::ShowUcsIconChanged(show) => {
                self.show_ucs_icon = show;
                self.ribbon.set_ucs_icon(show);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::UcsIconAtOriginChanged(at_origin) => {
                self.ucs_icon_at_origin = at_origin;
                self.persist_settings_if_changed();
                Task::none()
            }

            // ISOLINES is baked into solid meshes, so rebuild once on release.
            Message::IsolinesChanged(value) => {
                let value = value.max(0);
                let changed = self
                    .tabs
                    .get(self.active_tab)
                    .is_some_and(|tab| tab.scene.document.header.isolines != value);
                if changed {
                    self.set_drawing_var(|header| header.isolines = value);
                    self.isolines_awaiting_regen = true;
                }
                Task::none()
            }

            Message::IsolinesReleased => {
                if std::mem::take(&mut self.isolines_awaiting_regen) {
                    self.regenerate_meshes();
                }
                Task::none()
            }

            Message::DispSilhChanged(on) => {
                self.set_drawing_var(|header| header.display_silhouette = on);
                Task::none()
            }

            Message::SurfaceUChanged(value) => {
                self.set_drawing_var(|header| header.surface_u_density = value.clamp(0, 200));
                Task::none()
            }

            Message::SurfaceVChanged(value) => {
                self.set_drawing_var(|header| header.surface_v_density = value.clamp(0, 200));
                Task::none()
            }

            Message::SurfaceTypeChanged(value) => {
                self.set_drawing_var(|header| header.surface_type = value);
                Task::none()
            }

            Message::SolidHistChanged(record) => {
                self.set_drawing_var(|header| header.record_solid_history = record);
                Task::none()
            }

            Message::ShowHistChanged(mode) => {
                self.set_drawing_var(|header| header.show_solid_history = mode.clamp(0, 2));
                let i = self.active_tab;
                if let Some(tab) = self.tabs.get_mut(i) {
                    tab.scene.bump_geometry();
                }
                Task::none()
            }

            Message::SelectionCyclingChanged(on) => {
                self.toggle_selection_cycling(on);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::OpenFolder(path) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // The fonts folder exists only once something is put in it.
                    let _ = std::fs::create_dir_all(&path);
                    crate::sys::open_local_path(std::path::Path::new(&path), None)
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = path;
                    Task::none()
                }
            }

            #[cfg(target_arch = "wasm32")]
            Message::ChooseFolder(_) | Message::FolderChosen(..) => Task::none(),
            #[cfg(not(target_arch = "wasm32"))]
            Message::ChooseFolder(folder) => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .pick_folder()
                        .await
                        .map(|handle| crate::sys::handle_path(&handle))
                },
                move |picked| match picked {
                    Some(path) => Message::FolderChosen(folder, Some(path)),
                    None => Message::Noop,
                },
            ),
            #[cfg(not(target_arch = "wasm32"))]
            Message::FolderChosen(folder, path) => {
                use crate::ui::window::options::MovableFolder;
                match folder {
                    MovableFolder::Fonts => crate::io::font_repo::set_fonts_folder(path),
                    MovableFolder::PlotStyles => {
                        crate::io::plot_style::set_plot_styles_folder(path)
                    }
                    MovableFolder::Support => crate::io::font_repo::set_support_folder(path),
                }
                self.save_config();
                Task::none()
            }

            Message::PickDragModeChanged(mode) => {
                self.pick_drag_mode = mode;
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::PickAutoBitToggled(bit, checked) => {
                self.pick_auto = (self.pick_auto & !bit) | if checked { bit } else { 0 };
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::PickFirstToggled(enabled) => {
                self.set_pick_first(enabled);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::RestoreSelectionVisualDefaults => {
                self.model_space.selection_area = true;
                self.model_space.selection_opacity = 12;
                self.model_space.selection_window_color = 0;
                self.model_space.selection_crossing_color = 0;
                self.model_space.selection_highlight_color = 0;
                self.model_space.selection_effect = true;
                self.model_space.selection_preview = 3;
                self.model_space.selection_preview_limit = 20_000;
                self.model_space.grip_size = 5;
                self.model_space.grip_color = 0;
                self.model_space.grip_hot = 0;
                self.model_space.grip_hover = 0;
                // The button restores the *visual* defaults, which is why the
                // grip limit is here and PICKADD / PICKDRAG are not — those are
                // how selection behaves, not how it looks.
                self.grip_object_limit = crate::app::settings::DEFAULT_GRIP_OBJECT_LIMIT;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }

            Message::FileAssocChanged(enabled) => {
                // The same two calls FILEASSOC makes, so the checkbox and the
                // command cannot leave the setting and the registration
                // disagreeing.
                self.file_assoc_enabled = enabled;
                self.persist_settings_if_changed();
                let outcome = if enabled {
                    crate::io::file_association::register_as_handler()
                } else {
                    crate::io::file_association::unregister_handler()
                };
                match outcome {
                    Ok(()) => {
                        let said = if enabled {
                            crate::t!("Registered as a .dwg/.dxf handler.")
                        } else {
                            crate::t!("No longer registered as a file handler.")
                        };
                        self.command_line.push_output(said.as_ref());
                    }
                    Err(why) => {
                        // The setting is what the user asked for; the
                        // registration is what the system allowed. Put the
                        // checkbox back rather than showing a state that is not
                        // true.
                        self.file_assoc_enabled = !enabled;
                        self.persist_settings_if_changed();
                        self.command_line
                            .push_error(crate::tf!("File association failed: {why}").as_ref());
                    }
                }
                Task::none()
            }
            Message::ShowConstraintValuesChanged(enabled) => {
                self.show_constraint_values = enabled;
                self.persist_settings_if_changed();
                // The no-selection Properties page caches this flag in its
                // On/Off row; rebuild it so the button shows the new state
                // and its next press sends the opposite value.
                self.refresh_properties();
                Task::none()
            }
            Message::LanguageChanged(language) => {
                if self.language == language {
                    return Task::none();
                }
                match crate::i18n::set_language(language) {
                    Ok(()) => {
                        self.language = language;
                        self.persist_settings_if_changed();
                        // Ribbon labels are built in the language they were
                        // made in; rebuild them so no restart is needed.
                        self.rebuild_ribbon_modules();
                        // Plugins build theirs in the language their runner
                        // started with: start them again in this one.
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            self.plugin_restart_pending =
                                crate::plugin::external::with_manager(|manager| {
                                    !manager.ids().is_empty()
                                });
                            self.restart_plugins_when_idle();
                        }
                        #[cfg(target_arch = "wasm32")]
                        {
                            let script = crate::scene::text::web_font::preload_language(
                                &crate::i18n::active_language_tag(),
                            );
                            return Task::batch([
                                Task::done(Message::PollWebFonts),
                                Task::done(Message::ApplyWebFont(script)),
                            ]);
                        }
                    }
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("Unable to change UI language: {error}").as_ref()),
                }
                Task::none()
            }

            Message::AboutOpen => {
                self.active_modal = Some(super::super::ModalKind::About);
                Task::none()
            }

            Message::GpuWarningOpen => {
                self.active_modal = Some(super::super::ModalKind::GpuWarning);
                Task::none()
            }
            Message::GpuWarningSilence => {
                self.gpu_warning_silenced = self.gpu_status.identity().unwrap_or_default();
                self.close_active_modal();
                Task::none()
            }

            // ✕ on the outdated extraction table window leaves every table
            // as it is; the event goes on.
            Message::CloseModal
                if self.active_modal == Some(super::super::ModalKind::ExtractionOutdated) =>
            {
                self.on_extraction_outdated(
                    crate::ui::window::extraction_outdated::OutdatedChoice::SkipAll,
                )
            }
            Message::CloseModal => {
                // Cancel or ✕ in the multiple-material window of a 3D Studio
                // import stops the import at the asked mesh; the meshes
                // before it are converted off the UI thread.
                if self.active_modal == Some(super::super::ModalKind::TdsMaterial) {
                    if let Some(state) = self.import_dialogs.tds_material.take() {
                        self.close_active_modal();
                        return self.stop_tds_import(state);
                    }
                }
                // The multileader style window's ✕ closes its topmost face.
                if self.active_modal == Some(super::super::ModalKind::MLeaderStyle)
                    && self.mleader_style_close_face()
                {
                    return Task::none();
                }
                if self.active_modal == Some(super::super::ModalKind::DimStyle)
                    && self.dim_style_close_face()
                {
                    return Task::none();
                }
                // The text style window's ✕ closes a card first, and asks
                // before dropping changes Apply has not written.
                if self.active_modal == Some(super::super::ModalKind::TextStyle)
                    && self.style_parent_stage.is_none()
                {
                    if self.textstyle_card.is_some() {
                        return self.on_text_style_card(
                            crate::ui::style::textstyle::CardMsg::NoticeClose,
                        );
                    }
                    if self.textstyle_modified() {
                        self.textstyle_card = Some(crate::ui::style::textstyle::Card::Modified(
                            crate::ui::style::textstyle::Pending::Close,
                        ));
                        return Task::none();
                    }
                }
                if self.active_modal == Some(super::super::ModalKind::BlockLookup) {
                    self.block_lookup = None;
                }
                if self.active_modal == Some(super::super::ModalKind::BlockPropertiesTable) {
                    self.block_properties_table = None;
                }
                if self.active_modal == Some(super::super::ModalKind::BlockVisibility) {
                    self.block_visibility = None;
                }
                // The Invalid Area dialog's ✕ undoes the boundary change, as its Cancel does.
                if self.active_modal == Some(super::super::ModalKind::CountInvalidArea) {
                    return self.update(Message::Count(
                        crate::ui::window::count_palette::CountMsg::InvalidUndo,
                    ));
                }
                if self.active_modal == Some(super::super::ModalKind::SheetSet) {
                    self.close_sheet_set_dialog();
                    return Task::none();
                }
                // The Background dialog returns to -VIEW's settings prompt.
                if self.active_modal == Some(super::super::ModalKind::ViewBackground) {
                    self.view_background = None;
                    self.close_active_modal();
                    let i = self.active_tab;
                    return self.run_dash_view("SETTINGS", i);
                }
                if self.active_modal == Some(super::super::ModalKind::ImageAdjust) {
                    self.image_adjust = None;
                }
                if self.active_modal == Some(super::super::ModalKind::PluginDialog) {
                    return self.update(Message::PluginDialog(PluginDialogMsg::Cancel));
                }
                if self.active_modal == Some(super::super::ModalKind::Field) {
                    self.close_field_dialog();
                    return Task::none();
                }
                // Closing the attribute manager is its Cancel: live changes
                // are taken back.
                if self.active_modal == Some(super::super::ModalKind::AttMan) {
                    return self.on_attman(crate::ui::window::attman_dialog::AttManMsg::Cancel);
                }
                if matches!(
                    self.active_modal,
                    Some(super::super::ModalKind::AttDef | super::super::ModalKind::AttDefEdit)
                ) {
                    self.attdef_dialog = None;
                    let editing = self.attdef_edit.take().is_some();
                    self.close_active_modal();
                    return if editing {
                        self.post_editor_closed(false)
                    } else {
                        Task::none()
                    };
                }
                if self.active_modal == Some(super::super::ModalKind::InsertAttributes) {
                    let i = self.active_tab;
                    // ATTEDIT's Cancel leaves the values as they were.
                    if self
                        .insert_attr_dialog
                        .as_ref()
                        .is_some_and(|d| d.edit.is_some())
                    {
                        self.insert_attr_dialog = None;
                        self.close_active_modal();
                        return Task::none();
                    }
                    if self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|c| c.attreq_cancel_keeps_defaults())
                    {
                        return self.keep_insert_attr_defaults();
                    }
                    self.cancel_insert_attr_dialog();
                    self.close_active_modal();
                    return Task::none();
                }
                if self.active_modal == Some(super::super::ModalKind::RefEdit) {
                    self.refedit_dialog = None;
                }
                if self.active_modal == Some(super::super::ModalKind::PdfPassword) {
                    return self.cancel_pdf_password();
                }
                // Cancel returns to PDFSHXTEXT's selection prompt.
                if self.active_modal == Some(super::super::ModalKind::PdfShxSettings) {
                    self.pdf_shx_dialog = None;
                    self.close_active_modal();
                    let i = self.active_tab;
                    self.start_pdf_shx_gather(i);
                    return self.focus_cmd_input();
                }
                // Cancelling the section settings drops the waiting extraction.
                if self.active_modal == Some(super::super::ModalKind::PcSection) {
                    crate::modules::insert::pc_extract::drop_job();
                    self.pc_section = None;
                }
                if self.active_modal == Some(super::super::ModalKind::RecoveryPrompt) {
                    return self.update(Message::RecoveryDecline);
                }
                // The title-bar X, Escape, and MCP `close_modal` action mean
                // the same thing as Skip for this prompt. Record that choice
                // so reopening the drawing does not immediately nag again.
                if self.active_modal == Some(super::super::ModalKind::MissingFonts) {
                    return self.update(Message::MissingFonts(MissingFontsMsg::Dismiss));
                }
                // The Options window's × and Esc behave like its Close button.
                if self.active_modal == Some(super::super::ModalKind::Options) {
                    return self.update(Message::Options(OptionsMsg::Close));
                }
                // Closing the crash-recovery prompt (✕ or Escape) DEFERS:
                // one stray keystroke must not delete the only recovery
                // copy, so the snapshot survives and is re-offered on the
                // next boot. Only the Discard button deletes.
                #[cfg(target_arch = "wasm32")]
                if self.active_modal == Some(super::super::ModalKind::AutosaveRestore) {
                    return self.update(Message::WebAutosaveDefer);
                }
                // Closing the shortcut editor with un-applied rows needs an
                // explicit discard; a second close attempt (or the overlay's
                // Discard button) goes through.
                if self.active_modal == Some(super::super::ModalKind::Shortcuts)
                    && !self.shortcut_close_confirm
                    && self.shortcut_editor_dirty()
                {
                    self.shortcut_close_confirm = true;
                    return Task::none();
                }
                self.shortcut_close_confirm = false;
                if self.active_modal == Some(super::super::ModalKind::Aliases)
                    && !self.alias_close_confirm
                    && self.alias_editor_dirty()
                {
                    self.alias_close_confirm = true;
                    return Task::none();
                }
                self.alias_close_confirm = false;
                if self.active_modal == Some(super::super::ModalKind::DraftingSettings)
                    && !self.drafting_settings_close_confirm
                    && self.drafting_settings_dirty()
                {
                    self.drafting_settings_close_confirm = true;
                    return Task::none();
                }
                self.drafting_settings_close_confirm = false;
                if self.active_modal == Some(super::super::ModalKind::AutoConstrainSettings) {
                    if let Some(saved) = self.auto_constrain_saved.take() {
                        self.auto_constrain_settings = saved;
                    }
                }
                let resume_open_queue = self.active_modal == Some(super::super::ModalKind::Recovery);
                self.close_active_modal();
                if resume_open_queue {
                    self.drain_pending_open()
                } else {
                    Task::none()
                }
            }
            Message::RecoveryClose => {
                self.close_active_modal();
                self.drain_pending_open()
            }
            Message::RecoveryAttempt => {
                let open_id = self.next_open_id();
                let Some(opening) = self.opening.as_mut() else {
                    self.close_active_modal();
                    return Task::none();
                };
                let model_bg = self
                    .default_bg_color
                    .unwrap_or_else(|| self.model_space.resolve_model_bg(&self.active_theme));
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(path) = opening.source_path.clone() {
                    let current_fingerprint =
                        crate::io::edit_lock::FileFingerprint::capture(&path).ok();
                    if current_fingerprint.as_ref() != opening.fingerprint.as_ref() {
                        let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                            super::super::OPEN_PHASE_READING,
                        ));
                        opening.id = open_id;
                        opening.state = progress.clone();
                        opening.started = Instant::now();
                        opening.recovery_error = None;
                        opening.recovery_read_stats = None;
                        opening.fingerprint = current_fingerprint;
                        opening.size_bytes = std::fs::metadata(&path)
                            .map(|metadata| metadata.len())
                            .unwrap_or(0);
                        self.close_active_modal();
                        return Task::perform(
                            crate::loader::open_path_with_phase(path, progress, model_bg),
                            move |result| Message::FileOpened(open_id, result),
                        );
                    }
                }
                let Some(initial_error) = opening.recovery_error.take() else {
                    self.close_active_modal();
                    return Task::none();
                };
                let initial_stats = opening.recovery_read_stats.take();
                let Some(path) = opening.source_path.clone() else {
                    // Nothing on disk to read again: the open fails with the
                    // strict read's error.
                    self.opening = None;
                    let e = initial_error;
                    self.command_line
                        .push_error(crate::tf!("Open failed: {e}").as_ref());
                    self.close_active_modal();
                    return self.drain_pending_open();
                };
                let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    super::super::OPEN_PHASE_READING,
                ));
                opening.id = open_id;
                opening.state = progress.clone();
                opening.started = Instant::now();
                #[cfg(target_arch = "wasm32")]
                let recovery_bytes = opening.recovery_bytes.take();
                self.close_active_modal();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        crate::loader::recover_path_with_phase(
                            path,
                            progress,
                            model_bg,
                            initial_error,
                            initial_stats,
                        ),
                        move |result| Message::FileOpened(open_id, result),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = model_bg;
                    let Some(bytes) = recovery_bytes else {
                        self.opening = None;
                        return self.drain_pending_open();
                    };
                    Task::perform(
                        crate::loader::recover_web_bytes(
                            path.to_string_lossy().into_owned(),
                            bytes,
                            progress,
                            initial_error,
                            initial_stats,
                        ),
                        move |outcome| Message::WebFileOpened(open_id, outcome),
                    )
                }
            }
            Message::RecoveryDecline => {
                let declined = self.opening.take();
                self.close_active_modal();
                if let Some(opening) = declined {
                    self.command_line
                        .push_info(crate::tf!("Recovery cancelled: \"{}\"", opening.name).as_ref());
                }
                self.drain_pending_open()
            }
            Message::RecoverySaveAs => {
                if !self.pending_opens.is_empty() {
                    self.close_active_modal();
                    return self.drain_pending_open();
                }
                let Some(tab_id) = self
                    .recovery_report
                    .as_ref()
                    .and_then(|report| report.tab_id)
                else {
                    self.close_active_modal();
                    return Task::none();
                };
                let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                    self.close_active_modal();
                    return Task::none();
                };
                self.close_active_modal();
                self.active_tab = i;
                self.open_save_dialog_window(i)
            }
            Message::RecoveryShowLog => {
                let Some(report) = self.recovery_report.as_ref() else {
                    return Task::none();
                };
                #[cfg(not(target_arch = "wasm32"))]
                {
                    if let Some(path) = &report.log_path {
                        if let Err(error) = crate::sys::reveal_in_file_manager(path) {
                            self.command_line.push_error(
                                crate::tf!("Could not show recovery log: {error}").as_ref(),
                            );
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let name = report.suggested_download_name();
                    let body = report.log_text(&crate::BUILD_INFO);
                    crate::sys::download_bytes(&name, body.as_bytes());
                }
                Task::none()
            }
            Message::Attr(AttrMsg::EditorOpen(handle)) => {
                self.open_attribute_editor(handle);
                Task::none()
            }
            Message::Attr(AttrMsg::EditorTab(t)) => {
                self.attr_editor_tab = t;
                Task::none()
            }
            Message::Attr(AttrMsg::EditorSelect(idx)) => {
                if idx < self.attr_editor_rows.len() {
                    self.attr_editor_selected = idx;
                }
                Task::none()
            }
            Message::Attr(AttrMsg::EditorInput { idx, value }) => {
                if let Some(r) = self.attr_editor_rows.get_mut(idx) {
                    r.value = value;
                    // Retyping a picked field drops it.
                    if r.field.take().is_some() {
                        r.field_changed = false;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorTextStyle(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.text_style = s;
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorJustify(label)) => {
                if let Some((h, v)) =
                    crate::ui::window::attribute_editor::justify_from_label(&label)
                {
                    if let Some(r) = self.attr_row_selected_mut() {
                        r.h_align = h;
                        r.v_align = v;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorHeight(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.height = s;
                }
                self.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Height);
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorRotation(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.rotation = s;
                }
                self.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Rotation);
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorWidth(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.width_factor = s;
                }
                self.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Width);
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorOblique(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.oblique = s;
                }
                self.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Oblique);
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorBackwards(b)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.backwards = b;
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorUpsideDown(b)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.upside_down = b;
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorLayer(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.layer = s;
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorLinetype(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.linetype = if s == "ByLayer" { String::new() } else { s };
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorColor(label)) => {
                if label == crate::ui::window::attribute_editor::SELECT_COLOR {
                    let current = self
                        .attr_editor_rows
                        .get(self.attr_editor_selected)
                        .map(|r| r.color)
                        .unwrap_or(document::types::Color::ByLayer);
                    return self.update(Message::OpenColorWindow(
                        crate::app::ColorPickTarget::AttrEditor,
                        current,
                    ));
                }
                if let Some(c) = crate::ui::window::attribute_editor::color_from_label(&label) {
                    if let Some(r) = self.attr_row_selected_mut() {
                        r.color = c;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorLineweight(lw)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.line_weight = lw;
                }
                self.attr_editor_preview();
                Task::none()
            }
            Message::Attr(AttrMsg::EditorApply)
            | Message::Attr(AttrMsg::EditorOk)
            | Message::Attr(AttrMsg::EditorCancel)
            | Message::Attr(AttrMsg::EditorHelp)
            | Message::Attr(AttrMsg::EditorSelectBlock)
            | Message::Attr(AttrMsg::EditorAnswer(_))
            | Message::Attr(AttrMsg::EditorDismissError)
            | Message::Attr(AttrMsg::EditorEditValue)
            | Message::Attr(AttrMsg::EditorInsertField)
            | Message::Attr(AttrMsg::EditorBoundary(_))
            | Message::Attr(AttrMsg::EditorAnnotative(_))
            | Message::Attr(AttrMsg::EditorColorValue(_)) => self.on_attr_editor_msg(msg),
            Message::ToolWindow(kind, inner) => {
                // Working in a dialog gives it the keyboard; its own layout
                // pass measuring it does not.
                if !matches!(*inner, Message::ModalContentResized(_)) {
                    self.keyboard_tool = Some(kind);
                }
                self.on_tool_window_msg(kind, *inner)
            }
            Message::ToolWindowTask(kind, inner) => self.on_tool_window_task(kind, *inner),
            Message::ToolWindowGrab(kind) => {
                self.keyboard_tool = Some(kind);
                self.on_tool_grab(kind, false)
            }
            Message::ToolWindowResizeGrab(kind) => self.on_tool_grab(kind, true),
            Message::ToolWindowDragMove(point) => self.on_tool_drag_move(point),
            Message::ToolWindowDragRelease => self.on_tool_drag_release(),
            Message::ToolWindowRaise(kind) => {
                self.keyboard_tool = Some(kind);
                self.raise_tool(kind)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::OsWindowReturn(id) => self.return_os_window(id),
            #[cfg(not(target_arch = "wasm32"))]
            Message::OsWindowKey(id, key) => self.os_window_key(id, key),
            #[cfg(not(target_arch = "wasm32"))]
            Message::OsWindowResized(id, w, h) => {
                self.os_window_resized(id, w, h);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::OsWindowMoved(id, at) => {
                self.os_window_moved(id, at);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::OsWindowScale(id, scale) => self.os_window_scale(id, scale),
            #[cfg(target_arch = "wasm32")]
            Message::OsWindowReturn(_)
            | Message::OsWindowKey(..)
            | Message::OsWindowResized(..)
            | Message::OsWindowMoved(..)
            | Message::OsWindowScale(..) => Task::none(),
            Message::MTextToolbarGrab => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.toolbar_dragging = true;
                    ed.toolbar_drag_last = None;
                }
                Task::none()
            }
            Message::MTextToolbarMove(p) => {
                if let Some(ed) = self.mtext_editor.as_mut().filter(|ed| ed.toolbar_dragging) {
                    if let Some(last) = ed.toolbar_drag_last {
                        ed.toolbar_offset += p - last;
                    }
                    ed.toolbar_drag_last = Some(p);
                }
                Task::none()
            }
            Message::MTextToolbarRelease => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.toolbar_dragging = false;
                    ed.toolbar_drag_last = None;
                }
                Task::none()
            }
            Message::ModalGrab => {
                // Start a drag; the first ModalDragMove seeds the reference.
                self.modal_dragging = true;
                self.modal_drag_last = None;
                Task::none()
            }
            Message::ModalResizeGrab => {
                // Start a resize; the first ModalDragMove seeds the reference.
                self.modal_resizing = true;
                self.modal_drag_last = None;
                Task::none()
            }
            Message::ModalContentResized(size) => {
                if !size.width.is_finite()
                    || !size.height.is_finite()
                    || size.width <= 0.0
                    || size.height <= 0.0
                {
                    return Task::none();
                }
                let first_measurement = self.modal_content_size.replace(size).is_none();
                self.mark_startup_modal_shown();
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
            Message::ModalDragMove(p) => {
                if let Some(last) = self.modal_drag_last {
                    let (dx, dy) = (p.x - last.x, p.y - last.y);
                    if self.modal_resizing {
                        // The grip sits bottom-right, so dragging out grows the
                        // box. The delta is added to each dialog's natural size,
                        // so clamp it at zero — dragging in past the natural size
                        // does nothing (the natural size is the floor).
                        let nx = (self.modal_resize.x + dx).max(0.0);
                        let ny = (self.modal_resize.y + dy).max(0.0);
                        let (rx, ry) = (nx - self.modal_resize.x, ny - self.modal_resize.y);
                        self.modal_resize.x = nx;
                        self.modal_resize.y = ny;
                        // The box is centred, so shift the centre by half the
                        // growth to pin the top-left corner — the grip then
                        // tracks the cursor instead of drifting at half speed.
                        self.modal_offset.x += rx * 0.5;
                        self.modal_offset.y += ry * 0.5;
                    } else if self.modal_dragging {
                        self.modal_offset.x += dx;
                        self.modal_offset.y += dy;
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
                            self.modal_offset.x = self.modal_offset.x.clamp(-max_x, max_x);
                            self.modal_offset.y = self.modal_offset.y.clamp(-max_y, max_y);
                        }
                    }
                }
                if self.modal_dragging || self.modal_resizing {
                    self.modal_drag_last = Some(p);
                }
                Task::none()
            }
            Message::ModalDragRelease => {
                self.modal_dragging = false;
                self.modal_resizing = false;
                self.modal_drag_last = None;
                Task::none()
            }

            Message::AboutCopyInfo => {
                let info = crate::ui::window::about::report();
                crate::sys::clipboard_write(info)
            }

            // ── Plugin Manager window ─────────────────────────────────────
            Message::PluginManagerOpen => {
                #[cfg(target_arch = "wasm32")]
                {
                    self.active_modal = Some(super::super::ModalKind::PluginManager);
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // Refresh the on-disk external-plugin list each time the manager
                    // opens so newly dropped-in packages show up.
                    self.external_plugins = crate::plugin::external::discover();
                    self.pending_plugin_approvals =
                        crate::plugin::external::collect_pending_approvals(&self.external_plugins);
                    self.plugin_lockfile_error =
                        crate::plugin::external::lockfile_error_summary();
                    self.refresh_plugin_tools();
                    self.marketplace_status.clear();
                    self.active_modal = Some(super::super::ModalKind::PluginManager);
                    // Fetch the curated registry and release lists for linked repos.
                    self.plugin_registry_loading = true;
                    self.plugin_registry_error = None;
                    self.plugin_registry_error_details_open = false;
                    let mut tasks = vec![self.fetch_registry_task()];
                    let release_repos: rustc_hash::FxHashSet<String> = self
                        .plugin_repos
                        .iter()
                        .cloned()
                        .chain(
                            self.external_plugins
                                .iter()
                                .filter_map(|plugin| plugin.repository.clone()),
                        )
                        .collect();
                    tasks.extend(
                        release_repos
                            .into_iter()
                            .map(|r| self.fetch_releases_task(r)),
                    );
                    if self.selected_plugin_repo.is_none() {
                        self.selected_plugin_repo = self
                            .external_plugins
                            .iter()
                            .find_map(|plugin| plugin.repository.clone())
                            .or_else(|| {
                                self.plugin_registry.first().map(|entry| entry.repo.clone())
                            })
                            .or_else(|| self.plugin_repos.first().cloned());
                    }
                    if let Some(repo) = self.selected_plugin_repo.clone() {
                        if !self.plugin_readmes.contains_key(&repo)
                            && self.plugin_readme_loading.insert(repo.clone())
                        {
                            tasks.push(self.fetch_plugin_readme_task(repo));
                        }
                    }
                    Task::batch(tasks)
                }
            }
            Message::PluginManagerClose => {
                self.close_active_modal();
                Task::none()
            }
            Message::SetPluginEnabled(id, enabled) => {
                if enabled {
                    self.disabled_plugins.remove(&id);
                } else {
                    self.disabled_plugins.insert(id);
                }
                self.rebuild_ribbon_modules();
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::PluginRepoInput(s) => {
                self.plugin_repo_input = s;
                Task::none()
            }
            Message::PluginSearchInput(s) => {
                self.plugin_search_input = s;
                Task::none()
            }
            Message::PluginRepoAdd => {
                let Some(repo) =
                    crate::plugin::external::normalize_repository(&self.plugin_repo_input)
                else {
                    self.marketplace_status =
                        crate::t!("Enter a GitHub URL or repository in owner/repo format.")
                            .into_owned();
                    return Task::none();
                };
                if self.plugin_repos.contains(&repo)
                    || self.plugin_registry.iter().any(|entry| entry.repo == repo)
                {
                    self.marketplace_status =
                        crate::tf!("{repo} is already in the catalog.").into_owned();
                    self.selected_plugin_repo = Some(repo.clone());
                    if !self.plugin_readmes.contains_key(&repo)
                        && self.plugin_readme_loading.insert(repo.clone())
                    {
                        return self.fetch_plugin_readme_task(repo);
                    }
                    return Task::none();
                }
                if self
                    .external_plugins
                    .iter()
                    .any(|plugin| plugin.repository.as_deref() == Some(repo.as_str()))
                {
                    self.marketplace_status =
                        crate::tf!("{repo} is already installed.").into_owned();
                    self.selected_plugin_repo = Some(repo.clone());
                    if !self.plugin_readmes.contains_key(&repo)
                        && self.plugin_readme_loading.insert(repo.clone())
                    {
                        return self.fetch_plugin_readme_task(repo);
                    }
                    return Task::none();
                }
                self.plugin_repos.push(repo.clone());
                self.plugin_repo_input.clear();
                self.persist_settings_if_changed();
                self.marketplace_status = crate::tf!("Fetching releases for {repo}…").into_owned();
                self.selected_plugin_repo = Some(repo.clone());
                self.plugin_readmes.remove(&repo);
                self.plugin_readme_loading.insert(repo.clone());
                Task::batch(vec![
                    self.fetch_releases_task(repo.clone()),
                    self.fetch_plugin_readme_task(repo),
                ])
            }
            Message::PluginRepoRemove(repo) => {
                self.plugin_repos.retain(|r| r != &repo);
                self.repo_release_tags.remove(&repo);
                self.repo_selected_tag.remove(&repo);
                if self.selected_plugin_repo.as_deref() == Some(repo.as_str())
                    && !self.plugin_registry.iter().any(|entry| entry.repo == repo)
                {
                    self.selected_plugin_repo =
                        self.plugin_registry.first().map(|entry| entry.repo.clone());
                }
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::PluginRegistryFetched(Ok(entries)) => {
                self.plugin_registry_loading = false;
                self.plugin_registry_error = None;
                self.plugin_registry_error_details_open = false;
                // Fetch releases for every curated repo so the dropdowns fill in.
                #[cfg(not(target_arch = "wasm32"))]
                {
                    if self.selected_plugin_repo.is_none() {
                        self.selected_plugin_repo = self
                            .external_plugins
                            .iter()
                            .find_map(|plugin| {
                                plugin.repository.clone().or_else(|| {
                                    entries
                                        .iter()
                                        .find(|entry| entry.name.eq_ignore_ascii_case(&plugin.name))
                                        .map(|entry| entry.repo.clone())
                                })
                            })
                            .or_else(|| entries.first().map(|entry| entry.repo.clone()));
                    }
                    let mut tasks: Vec<_> = entries
                        .iter()
                        .map(|e| self.fetch_releases_task(e.repo.clone()))
                        .collect();
                    self.plugin_registry = entries;
                    if let Some(repo) = self.selected_plugin_repo.clone() {
                        if !self.plugin_readmes.contains_key(&repo)
                            && self.plugin_readme_loading.insert(repo.clone())
                        {
                            tasks.push(self.fetch_plugin_readme_task(repo));
                        }
                    }
                    Task::batch(tasks)
                }
                #[cfg(target_arch = "wasm32")]
                {
                    self.plugin_registry = entries;
                    Task::none()
                }
            }
            Message::PluginRegistryFetched(Err(e)) => {
                self.plugin_registry_loading = false;
                self.plugin_registry_error = Some(e);
                self.plugin_registry_error_details_open = false;
                Task::none()
            }
            Message::PluginRegistryRetry => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.plugin_registry_loading = true;
                    self.plugin_registry_error = None;
                    self.plugin_registry_error_details_open = false;
                    self.fetch_registry_task()
                }
                #[cfg(target_arch = "wasm32")]
                Task::none()
            }
            Message::PluginRegistryErrorDetailsToggle => {
                if self.plugin_registry_error.is_some() {
                    self.plugin_registry_error_details_open =
                        !self.plugin_registry_error_details_open;
                }
                Task::none()
            }
            Message::PluginRegistryCopyDiagnostics => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(error) = &self.plugin_registry_error {
                    return iced::clipboard::write(format!(
                        "Open CAD Studio v{}\nOS: {}\nArchitecture: {}\nRegistry: {}\nError: {}",
                        env!("OCS_FULL_VERSION"),
                        std::env::consts::OS,
                        std::env::consts::ARCH,
                        crate::plugin::marketplace::REGISTRY_URL,
                        error,
                    ))
                    .discard();
                }
                Task::none()
            }
            Message::PatronsFetched(Ok(names)) => {
                // Merge the hand-maintained supporters and rank everyone by
                // amount (also sorts the web list, which arrives unsorted).
                self.patrons = crate::patreon::merge_manual(names);
                Task::none()
            }
            // No token / offline: still show any hand-maintained supporters
            // (Start page shows a "Support on Patreon" prompt when empty).
            Message::PatronsFetched(Err(_)) => {
                self.patrons = crate::patreon::merge_manual(Vec::new());
                Task::none()
            }
            Message::VideosFetched(Ok(videos)) => {
                self.videos_loading = false;
                self.set_videos(videos);
                Task::none()
            }
            // Offline / markup change: keep whatever the on-disk cache seeded.
            Message::VideosFetched(Err(_)) => {
                self.videos_loading = false;
                Task::none()
            }
            Message::DiscussionsFetched(Ok(discussions)) => {
                self.discussions_loading = false;
                self.discussions = discussions;
                Task::none()
            }
            // Offline: keep the native cache (web leaves the panel empty).
            Message::DiscussionsFetched(Err(_)) => {
                self.discussions_loading = false;
                Task::none()
            }
            Message::RecentThumbsLoaded(thumbs) => {
                for (path, handle) in thumbs {
                    self.recent_thumbs.insert(path, handle);
                }
                Task::none()
            }
            Message::PluginReleasesFetched(repo, Ok(releases)) => {
                self.plugin_releases_loading.remove(&repo);
                if let Some(first) = releases.first() {
                    self.repo_selected_tag
                        .entry(repo.clone())
                        .or_insert_with(|| first.tag.clone());
                }
                if self.marketplace_status
                    == crate::tf!("Fetching releases for {repo}…").into_owned()
                {
                    self.marketplace_status = crate::tf!(
                        "Repository added. {} installable release(s) found.",
                        releases.len()
                    )
                    .into_owned();
                }
                self.repo_release_tags.insert(repo, releases);
                Task::none()
            }
            Message::PluginReleasesFetched(repo, Err(e)) => {
                self.plugin_releases_loading.remove(&repo);
                self.marketplace_status = format!("{repo}: {e}");
                Task::none()
            }
            Message::PluginReleaseSelect(repo, tag) => {
                self.repo_selected_tag.insert(repo, tag);
                Task::none()
            }
            Message::PluginReadmeSelect(repo) => {
                self.selected_plugin_repo = Some(repo.clone());
                if self.plugin_readme_loading.contains(&repo) {
                    return Task::none();
                }
                if matches!(self.plugin_readmes.get(&repo), Some(Ok(_))) {
                    return Task::none();
                }
                // A second click on an error state acts as retry.
                self.plugin_readmes.remove(&repo);
                self.plugin_readme_loading.insert(repo.clone());
                self.fetch_plugin_readme_task(repo)
            }
            Message::PluginReadmeFetched(repo, result) => {
                self.plugin_readme_loading.remove(&repo);
                self.plugin_readmes.insert(
                    repo,
                    result.map(|source| iced::widget::markdown::Content::parse(&source)),
                );
                Task::none()
            }
            Message::PluginInstall(repo) => {
                let Some(tag) = self.repo_selected_tag.get(&repo).cloned() else {
                    return Task::none();
                };
                if !self.plugin_installing.insert(repo.clone()) {
                    return Task::none();
                }
                self.plugin_installed_now.insert(repo.clone(), true);
                self.marketplace_status = crate::tf!("Installing {repo} {tag}…").into_owned();
                self.install_task(repo, tag)
            }
            Message::PluginUpdate(repo, tag) => {
                if !self.plugin_installing.insert(repo.clone()) {
                    return Task::none();
                }
                self.plugin_installed_now.insert(repo.clone(), false);
                self.marketplace_status = crate::tf!("Updating {repo} to {tag}…").into_owned();
                self.install_task(repo, tag)
            }
            Message::PluginInstalled(repo, Ok(id)) => {
                self.plugin_installing.remove(&repo);
                self.marketplace_status =
                    crate::tf!("Installed '{id}'. Restart to load it.").into_owned();
                for id in id.split(", ") {
                    self.plugin_load_errors.remove(id);
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.external_plugins = crate::plugin::external::discover();
                    self.pending_plugin_approvals =
                        crate::plugin::external::collect_pending_approvals(&self.external_plugins);
                    self.plugin_lockfile_error =
                        crate::plugin::external::lockfile_error_summary();
                }
                Task::none()
            }
            Message::PluginInstalled(repo, Err(e)) => {
                self.plugin_installing.remove(&repo);
                self.plugin_installed_now.remove(&repo);
                self.marketplace_status = crate::tf!("Install failed: {e}").into_owned();
                Task::none()
            }
            Message::PluginRestart => {
                #[cfg(not(target_arch = "wasm32"))]
                super::super::RESTART_AFTER_EXIT.store(true, std::sync::atomic::Ordering::Relaxed);
                self.request_quit_with_block_edits()
            }
            Message::PluginUninstall(id) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // Stop the plugin runner first so Windows releases the DLL
                    // and allows the package directory to be deleted.
                    if !crate::plugin::external::remove_plugin(&id) {
                        self.marketplace_status =
                            crate::tf!("Uninstall failed: plugin '{id}' did not stop in time")
                                .into_owned();
                        return Task::none();
                    }
                    match crate::plugin::external::uninstall(&id) {
                        Ok(()) => {
                            self.marketplace_status =
                                crate::tf!("Uninstalled '{id}'.").into_owned();
                            self.plugin_load_errors.remove(&id);
                            self.loaded_plugin_ids.remove(&id);
                            self.pending_plugin_approvals.retain(|a| a.id != id);
                            self.rebuild_ribbon_modules();
                            self.external_plugins = crate::plugin::external::discover();
                        }
                        Err(e) => {
                            self.marketplace_status =
                                crate::tf!("Uninstall failed: {e}").into_owned();
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                let _ = id;
                Task::none()
            }
            Message::PluginApprove {
                id,
                expected_sha256,
            } => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.external_plugins = crate::plugin::external::discover();
                    if let Some(plugin) = self
                        .external_plugins
                        .iter()
                        .find(|plugin| plugin.id == id)
                        .cloned()
                    {
                        match crate::plugin::external::approve_plugin(&plugin, &expected_sha256) {
                            Ok(_) => {
                                self.plugin_load_errors.remove(&id);
                                self.marketplace_status = crate::t!(
                                    "Approved '%{id}'. Restart to load.",
                                    id = id
                                )
                                .into_owned();
                            }
                            Err(err) => {
                                self.marketplace_status = crate::t!(
                                    "Approval failed for '%{id}': %{error}",
                                    id = id,
                                    error = err
                                )
                                .into_owned();
                            }
                        }
                    }
                    self.pending_plugin_approvals =
                        crate::plugin::external::collect_pending_approvals(&self.external_plugins);
                    self.plugin_lockfile_error =
                        crate::plugin::external::lockfile_error_summary();
                    if self.pending_plugin_approvals.is_empty()
                        && self.focus_dialog(super::super::ModalKind::PluginConsent)
                    {
                        self.close_active_modal();
                    }
                }
                #[cfg(target_arch = "wasm32")]
                let _ = (id, expected_sha256);
                Task::none()
            }
            Message::PluginLockfileReset => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    match crate::plugin::external::reset_lockfile() {
                        Ok(_) => {
                            self.plugin_load_errors
                                .retain(|_, err| !err.starts_with("plugin_lockfile_error:"));
                            self.external_plugins = crate::plugin::external::discover();
                            self.pending_plugin_approvals =
                                crate::plugin::external::collect_pending_approvals(
                                    &self.external_plugins,
                                );
                            self.plugin_lockfile_error =
                                crate::plugin::external::lockfile_error_summary();
                            self.marketplace_status = crate::t!(
                                "Reset plugin.lock.json (backed up previous file)."
                            )
                            .into_owned();
                        }
                        Err(err) => {
                            self.marketplace_status = crate::t!(
                                "Failed to reset plugin.lock.json: %{error}",
                                error = err
                            )
                            .into_owned();
                        }
                    }
                }
                Task::none()
            }
            Message::PluginConsentDismiss => {
                if self.focus_dialog(super::super::ModalKind::PluginConsent) {
                    self.close_active_modal();
                }
                Task::none()
            }
            Message::PointStyleSetMode(mode) => {
                self.set_point_mode_bits(!0, mode);
                Task::none()
            }
            Message::PointStyleSizeRelative(relative) => {
                self.point_size_relative = relative;
                Task::none()
            }
            Message::PointStyleSizeInput(s) => {
                self.point_size_buf = s;
                Task::none()
            }
            Message::PointStyleApplySize => {
                self.validate_point_size_input();
                Task::none()
            }
            Message::PointStyleOk => {
                if self.commit_point_style_dialog() {
                    self.close_active_modal();
                }
                Task::none()
            }

            Message::EnterViewport(handle) => {
                let i = self.active_tab;
                let context_changed = self.tabs[i].scene.active_viewport != Some(handle);
                // Ctrl+R and CHSPACE's target choice move within the command.
                let keep_command = std::mem::take(&mut self.viewport_switch_keeps_command)
                    || self.chspace_pending.is_some();
                let cancel_task = if context_changed && !keep_command {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                let perf = crate::perf::enabled();
                let total = Instant::now();
                if context_changed {
                    self.tabs[i].scene.clear_preview_wire();
                }
                // Clear paper-space selection before entering model space.
                if !keep_command {
                    self.tabs[i].scene.deselect_all();
                }
                self.tabs[i].scene.active_viewport = Some(handle);
                // Fold a stale UTM saved view onto the effective (auto-fit)
                // centre so pan/zoom, paper↔model and the display all agree —
                // otherwise the camera auto-fits to the model while the cursor
                // math stays at the origin, jittering as pan toggles the two.
                let phase = Instant::now();
                self.tabs[i].scene.normalize_active_viewport_view();
                let normalize_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // Grid/snap follow the entered viewport.
                let phase = Instant::now();
                self.adopt_view_display(i);
                let display_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // Adopt the entered viewport's own per-viewport UCS.
                let phase = Instant::now();
                self.tabs[i].refresh_active_ucs();
                let ucs_ms = phase.elapsed().as_secs_f64() * 1000.0;
                let phase = Instant::now();
                self.refresh_properties();
                let properties_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // The entered viewport is now the space being walked.
                self.walk_space_changed();
                self.command_line.push_output(crate::t!("MSPACE").as_ref());
                if perf {
                    crate::perf_record!(
                        "[perf] viewport-enter total={:.2}ms normalize={:.2}ms display={:.2}ms ucs={:.2}ms properties={:.2}ms handle={}",
                        total.elapsed().as_secs_f64() * 1000.0,
                        normalize_ms,
                        display_ms,
                        ucs_ms,
                        properties_ms,
                        handle.value(),
                    );
                }
                if context_changed {
                    self.sync_dyn_fields();
                }
                cancel_task
            }

            Message::ExitViewport => {
                let i = self.active_tab;
                let context_changed = self.tabs[i].scene.active_viewport.is_some();
                let keep_command = std::mem::take(&mut self.viewport_switch_keeps_command);
                let cancel_task = if context_changed && !keep_command {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                if context_changed {
                    self.tabs[i].scene.clear_preview_wire();
                }
                // Clear model-space selection before returning to paper space.
                self.tabs[i].scene.deselect_all();
                self.tabs[i].scene.active_viewport = None;
                // Grid/snap return to the paper sheet's own state.
                self.adopt_view_display(i);
                // Paper space has no UCS — drop the viewport's UCS.
                self.tabs[i].refresh_active_ucs();
                self.refresh_properties();
                // Back on the sheet, the walk follows the space it belongs to.
                self.walk_space_changed();
                self.command_line.push_output(crate::t!("PSPACE").as_ref());
                if context_changed {
                    self.sync_dyn_fields();
                }
                cancel_task
            }

            Message::MspaceCommand => {
                let i = self.active_tab;
                if self.tabs[i].scene.current_layout == "Model" {
                    self.command_line.push_error(
                        crate::t!("MS is only available in paper space layouts.").as_ref(),
                    );
                    return Task::none();
                }
                if self.tabs[i].scene.active_viewport.is_some() {
                    // Already in MSPACE — nothing to do.
                    return Task::none();
                }
                match self.tabs[i].scene.first_user_viewport() {
                    Some(handle) => Task::done(Message::EnterViewport(handle)),
                    None => {
                        self.command_line
                            .push_error(crate::t!("No viewport found in this layout.").as_ref());
                        Task::none()
                    }
                }
            }

            Message::PspaceCommand => Task::done(Message::ExitViewport),

            Message::Undo => {
                if self.table_cell_editor.is_some() {
                    self.mtext_undo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                // Mid-command Ctrl+Z: a drawing command steps itself back
                // (PLINE pops the last vertex) instead of the document undo
                // swallowing the whole in-progress object.
                let i = self.active_tab;
                let step = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|c| c.on_undo_step());
                if let Some(r) = step {
                    return self.apply_cmd_result(r);
                }
                self.undo_active_tab();
                Task::none()
            }
            Message::Redo => {
                if self.table_cell_editor.is_some() {
                    self.mtext_redo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.redo_active_tab();
                Task::none()
            }

            Message::UndoMany(steps) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.undo_steps(steps);
                Task::none()
            }

            Message::RedoMany(steps) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.redo_steps(steps);
                Task::none()
            }

            Message::Noop => Task::none(),
            Message::StatusMenuTooltipHidden(hidden) => {
                self.status_menu_tooltip_hidden = hidden;
                if hidden {
                    self.polar_custom_input.clear();
                }
                Task::none()
            }

            // ── Unsaved-changes dialog ────────────────────────────────────
            Message::UnsavedDialogCancel => {
                self.pending_close = None;
                self.pending_tab_closes.clear();
                self.close_unsaved_dialog_window()
            }

            Message::UnsavedDialogDiscard => self.on_unsaved_dialog_discard(),

            Message::UnsavedDialogSave => self.on_unsaved_dialog_save(),
            Message::BlockEditChangesSave => self.resolve_block_edit_close(true),
            Message::BlockSaveAsName(name) => {
                let i = self.active_tab;
                let error = self.validate_block_save_as_name(i, &name).err();
                if let Some(state) = self.block_save_as.as_mut() {
                    state.name = name;
                    state.error = error;
                }
                Task::none()
            }
            Message::BlockSaveAsApply => self.apply_block_save_as_dialog(),
            Message::BlockVisibility(action) => self.handle_block_visibility(action),
            Message::BlockLookup(action) => self.handle_block_lookup(action),
            Message::BlockPropertiesTable(action) => self.handle_block_properties_table(action),
            Message::Parameters(msg) => self.update_parameters(msg),
            // The two fields narrow the list and the footer's count; they write
            // no parameter.
            // A click moved focus off the open cell: keep what was typed, as
            // Enter would. An untouched numeric field stays open, an untouched
            // description keeps the text it opened on, and an emptied
            // description is a text to write.
            Message::BlockEditPickerName(name) => {
                if let Some(state) = self.block_edit_picker.as_mut() {
                    state.name = name.clone();
                    let trimmed = name.trim();
                    state.error = if trimmed.is_empty() {
                        None
                    } else {
                        crate::scene::block_service::validate_block_name(trimmed)
                            .err()
                            .map(|e| e.to_string())
                    };
                    if let Some(tab_idx) = self.tabs.iter().position(|t| t.id == state.document_id)
                    {
                        if let Some(matched) = state
                            .existing_names
                            .iter()
                            .find(|n| n.eq_ignore_ascii_case(trimmed))
                        {
                            state.preview = self.tabs[tab_idx].scene.block_preview_wires(matched);
                            state.description = self.tabs[tab_idx]
                                .scene
                                .document
                                .block_records
                                .get(matched)
                                .map(|b| b.description.clone())
                                .unwrap_or_default();
                        } else {
                            state.preview.clear();
                            state.description.clear();
                        }
                    }
                }
                Task::none()
            }
            Message::BlockEditPickerSelect(name) => {
                if let Some(state) = self.block_edit_picker.as_mut() {
                    state.name = name.clone();
                    state.error = None;
                    if let Some(tab_idx) = self.tabs.iter().position(|t| t.id == state.document_id)
                    {
                        state.preview = self.tabs[tab_idx].scene.block_preview_wires(&name);
                        state.description = self.tabs[tab_idx]
                            .scene
                            .document
                            .block_records
                            .get(&name)
                            .map(|b| b.description.clone())
                            .unwrap_or_default();
                    }
                }
                Task::none()
            }
            Message::BlockEditPickerApply => self.apply_bedit_dialog(),
            Message::Rename(msg) => self.on_rename_dialog(msg),
            Message::DesignCenter(msg) => self.on_design_center(msg),
            Message::Purge(msg) => self.on_purge_dialog(msg),
            Message::DwgProps(msg) => self.on_drawing_properties(msg),
            Message::GeographicLocation(msg) => self.on_geographic_location(msg),
            Message::SelectSimilarSettingsToggle(bit) => {
                if let Some(mode) = self.select_similar_settings.as_mut() {
                    *mode ^= bit;
                }
                Task::none()
            }
            Message::SelectSimilarSettingsOk => {
                if let Some(mode) = self.select_similar_settings {
                    self.select_similar_mode = mode;
                    self.persist_settings_if_changed();
                }
                self.close_active_modal();
                Task::none()
            }
            Message::BlockEditChangesDiscard => self.resolve_block_edit_close(false),
            Message::BlockEditChangesCancel => {
                self.cancel_block_edit_close();
                Task::none()
            }

            Message::AecDropSameVersion => self.on_aec_drop_same_version(),
            Message::AecDropProceed => self.on_aec_drop_proceed(),
            Message::AecDropBack => {
                self.active_modal = Some(crate::app::ModalKind::SaveDialog);
                Task::none()
            }
            Message::ConversionLossProceed => self.on_conversion_loss_proceed(),
            Message::IfccadAlphaProceed => self.on_ifccad_alpha_proceed(),
            Message::ConversionLossBack => {
                self.active_modal = None;
                self.pending_conversion_save = None;
                self.conversion_losses.clear();
                Task::none()
            }

            Message::AutoSave => self.on_autosave(),

            Message::ThumbnailCaptureFrame => self.on_thumbnail_capture_frame(),

            Message::ThumbnailCaptureFinished => {
                self.thumbnail_capture_clean = false;
                Task::none()
            }

            #[cfg(not(target_arch = "wasm32"))]
            Message::SaveFinished(outcome) => {
                let task = self.on_save_finished(outcome);
                if self.terminating && self.active_save_jobs.is_empty() {
                    return self.leave_keeping_recovery();
                }
                task
            }
            // A service manager stopping the program (a container closing at
            // logout): unsaved work goes to the recovery copies, which are
            // kept, and the program leaves once they are written.
            #[cfg(not(target_arch = "wasm32"))]
            Message::Terminate => {
                self.terminating = true;
                let task = self.on_autosave();
                if self.active_save_jobs.is_empty() {
                    return self.leave_keeping_recovery();
                }
                task
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebSaveScreenshot {
                tab_id,
                filename,
                ext,
                version,
                bounds,
                screenshot,
            } => self.on_web_save_screenshot(tab_id, filename, ext, version, bounds, screenshot),

            #[cfg(target_arch = "wasm32")]
            Message::WebSaveSerialized {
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
            Message::WebSaveHandlePicked {
                tab_id,
                filename,
                ext,
                version,
                picked,
            } => self.on_web_save_handle_picked(tab_id, filename, ext, version, picked),

            #[cfg(target_arch = "wasm32")]
            Message::WebSaveWritten {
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
            Message::WebSaveallSerialized { skipped, results } => {
                self.on_web_saveall_serialized(skipped, results)
            }

            #[cfg(target_arch = "wasm32")]
            Message::WebArchiveSerialized {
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

            #[cfg(not(target_arch = "wasm32"))]
            Message::SaveFileInUseRetry => self.on_save_file_in_use_retry(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::SaveFileInUseSaveAs => self.on_save_file_in_use_save_as(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::SaveFileInUseCancel => {
                self.close_active_modal();
                Task::none()
            }

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChangeReload => self.on_external_change_reload(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChangeSaveAs => self.on_external_change_save_as(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChangeOverwrite => self.on_external_change_overwrite(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChangeCancel => {
                self.close_active_modal();
                Task::none()
            }

            // ── Page Setup ────────────────────────────────────────────────
            Message::UpdateCheckResult(latest) => {
                let Some(info) = latest else {
                    return Task::none();
                };
                self.update_notice_version = Some(info.version);
                self.update_notice_body = Some(info.body);
                self.pending_startup_modals
                    .push_back(super::super::ModalKind::UpdateNotice);
                Task::none()
            }
            Message::UpdateCheckManual(latest) => {
                let Some(info) = latest else {
                    self.command_line.push_output(&crate::tr!(
                        "view",
                        "no-newer-release",
                        version = env!("OCS_APP_VERSION")
                    ));
                    return Task::none();
                };
                self.update_notice_version = Some(info.version);
                self.update_notice_body = Some(info.body);
                self.active_modal = Some(super::super::ModalKind::UpdateNotice);
                self.reset_modal_geometry();
                Task::none()
            }
            Message::DonationPromptDonate => {
                self.close_active_modal();
                self.dispatch_view("DONATE", self.active_tab)
                    .unwrap_or_else(Task::none)
            }
            Message::UpdateNoticeClose => {
                self.close_active_modal();
                Task::none()
            }
            Message::UpdateNoticeOpenRelease => {
                let open =
                    crate::sys::open_url(crate::io::update_check::DOWNLOAD_PAGE, self.main_window);
                self.close_active_modal();
                open
            }
            Message::AssocPromptYes => {
                self.file_assoc_enabled = true;
                self.mark_assoc_prompted();
                self.close_active_modal();
                // set_default_app registers the handler first, then makes us the
                // default — boot no longer does this automatically.
                Task::perform(
                    crate::io::file_association::set_default_app(),
                    Message::AssocResult,
                )
            }
            Message::AssocPromptNo => {
                self.file_assoc_enabled = false;
                self.mark_assoc_prompted();
                self.close_active_modal();
                Task::none()
            }
            Message::AssocResult(result) => {
                match result {
                    Ok(msg) => self.command_line.push_info(&msg),
                    Err(err) => self
                        .command_line
                        .push_error(crate::tf!("Could not set default app: {err}").as_ref()),
                }
                Task::none()
            }
            Message::Plot(PlotMsg::DialogOpen) => self.on_plot_dialog_open(),
            Message::Plot(PlotMsg::Dlg(m)) => self.on_plot_dlg(m),
            Message::BlockPalette(m) => self.on_block_palette(m),
            Message::ToolPalettes(m) => self.on_tool_palettes(m),
            Message::GraphicAttributes(m) => self.on_graphic_attributes(m),
            Message::Dock(m) => self.on_dock(m),
            Message::AuthoringPaletteTabSelected(tab) => {
                if self.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes) {
                    self.authoring_palette_tab = tab;
                }
                Task::none()
            }
            Message::Print(msg) => self.update_print(msg),

            // ── Plot / Export ─────────────────────────────────────────────
            export @ (Message::Plot(PlotMsg::Export) | Message::Plot(PlotMsg::ExportDwf)) => {
                let dwf = matches!(export, Message::Plot(PlotMsg::ExportDwf));
                #[cfg(target_arch = "wasm32")]
                if dwf {
                    self.command_line.push_error(
                        crate::t!("DWF export is not available in the web version.").as_ref(),
                    );
                    return Task::none();
                }
                let (stem, preset) = self.plot_output_target();
                if let Some(path) = preset {
                    let path = if dwf {
                        path.with_extension("dwf")
                    } else {
                        path
                    };
                    return Task::done(Message::Plot(PlotMsg::ExportPath(Some(path))));
                }
                // The save dialog follows the dialog's file device, so the
                // SVG choice proposes `stem.svg` up front; EXPORTDWF
                // proposes `stem.dwf`.
                #[cfg(not(target_arch = "wasm32"))]
                let svg = if self.plot_dialog.file_image && !dwf {
                    crate::output::pdf_export::PlotFileKind::Image
                } else if dwf || self.plot_dialog.file_dwf {
                    crate::output::pdf_export::PlotFileKind::Dwf
                } else if self.plot_dialog.file_svg {
                    crate::output::pdf_export::PlotFileKind::Svg
                } else {
                    crate::output::pdf_export::PlotFileKind::Pdf
                };
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.main_window else {
                        return Task::done(Message::Plot(PlotMsg::ExportPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(stem, parent, svg)
                    })
                    .map(|v0| Message::Plot(PlotMsg::ExportPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(stem, svg),
                        |v0| Message::Plot(PlotMsg::ExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Plot(PlotMsg::ExportPath(v0)),
                    )
                }
            }
            Message::Plot(PlotMsg::ExportPath(None)) => Task::none(),
            Message::Plot(PlotMsg::ExportPath(Some(path))) => self.on_plot_export_path_some(path),

            Message::Plot(PlotMsg::WindowExport) => {
                let (stem, preset) = self.plot_output_target();
                if let Some(path) = preset {
                    return Task::done(Message::Plot(PlotMsg::WindowExportPath(Some(path))));
                }
                #[cfg(not(target_arch = "wasm32"))]
                let svg = if self.plot_dialog.file_image {
                    crate::output::pdf_export::PlotFileKind::Image
                } else if self.plot_dialog.file_dwf {
                    crate::output::pdf_export::PlotFileKind::Dwf
                } else if self.plot_dialog.file_svg {
                    crate::output::pdf_export::PlotFileKind::Svg
                } else {
                    crate::output::pdf_export::PlotFileKind::Pdf
                };
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.main_window else {
                        return Task::done(Message::Plot(PlotMsg::WindowExportPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(stem, parent, svg)
                    })
                    .map(|v0| Message::Plot(PlotMsg::WindowExportPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(stem, svg),
                        |v0| Message::Plot(PlotMsg::WindowExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Plot(PlotMsg::WindowExportPath(v0)),
                    )
                }
            }
            Message::Plot(PlotMsg::WindowExportPath(None)) => Task::none(),
            Message::Plot(PlotMsg::WindowExportPath(Some(path))) => {
                self.on_plot_window_export_path_some(path)
            }

            Message::BackgroundIoFinished(result, reopen_plot) => {
                match result {
                    Ok(message) => self.command_line.push_info(&message),
                    Err(error) => self.command_line.push_error(&error),
                }
                if reopen_plot {
                    self.active_modal = Some(crate::app::ModalKind::Plot);
                }
                Task::none()
            }

            Message::BackgroundTaskFailed { context, detail } => {
                self.command_line
                    .push_error(crate::tf!("{context} failed: {detail}").as_ref());
                if context == crate::app::commands::GEOMETRY_CLEANUP_SCAN_TASK {
                    self.geometry_cleanup_stop_scan();
                }
                Task::none()
            }
            Message::UnderlayRastersDrawn(tab_id, generation, done) => {
                self.finish_underlay_reseed(tab_id, generation, *done);
                Task::none()
            }
            Message::PointCloudRead(done) => {
                self.finish_point_cloud_display_read(&done);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::EmbedImageRead(tab_id, generation, read) => {
                self.finish_control_embed_image(tab_id, generation, *read);
                Task::none()
            }

            // ── Print to system printer ───────────────────────────────────────

            // ── Plot Style Table ──────────────────────────────────────────────
            Message::LinetypeLoaded(Some((lin_dir, source))) => {
                let i = self.active_tab;
                // In the open Linetype Manager a load is staged like its
                // other changes: Apply keeps it, Close drops it.
                let staged = self.linetypes_are_staged();
                let before_names: rustc_hash::FxHashSet<String> = if staged {
                    rustc_hash::FxHashSet::default()
                } else {
                    self.tabs[i]
                        .scene
                        .document
                        .line_types
                        .iter()
                        .map(|lt| lt.name.to_ascii_uppercase())
                        .collect()
                };
                if !staged {
                    self.push_undo_snapshot(i, "LINETYPE");
                }
                let added = crate::io::linetypes::populate_document_from_source(
                    &mut self.tabs[i].scene.document,
                    &source,
                    lin_dir.as_deref(),
                );
                if staged {
                    self.load_linetype_bufs(i);
                } else if added > 0 {
                    let added_names: Vec<String> = self.tabs[i]
                        .scene
                        .document
                        .line_types
                        .iter()
                        .filter(|lt| !before_names.contains(&lt.name.to_ascii_uppercase()))
                        .map(|lt| lt.name.clone())
                        .collect();
                    self.tabs[i].dirty = true;
                    self.tabs[i]
                        .scene
                        .invalidate_linetype_dependencies(&added_names);
                }
                self.command_line
                    .push_output(crate::tf!("{added} linetype(s) loaded.").as_ref());
                Task::none()
            }
            Message::LinetypeLoaded(None) => Task::none(),
            Message::Plot(PlotMsg::StyleLoad) => {
                let tab = &self.tabs[self.active_tab];
                let id = tab.id;
                let layout = tab.scene.current_layout.clone();
                Task::perform(crate::io::pick_plot_style(), move |result| {
                    Message::Plot(PlotMsg::StyleLoaded(id, layout.clone(), result))
                })
            }
            Message::Plot(PlotMsg::StyleLoaded(id, layout, Ok(Some(picked)))) => {
                let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return Task::none();
                };
                if let Err(error) = self.bind_picked_plot_style(i, &layout, &picked) {
                    self.command_line.push_error(&error);
                    return Task::none();
                }
                if i != self.active_tab || self.tabs[i].scene.current_layout != layout {
                    return Task::none();
                }
                let table = picked.table;
                self.plot_dialog.style_name = table.name.clone();
                self.plot_dialog.apply_plot_styles = true;
                self.plot_dialog.style_missing = false;
                self.plot_dialog.style_error = None;
                self.report_plot_style_warnings(&table);
                self.command_line.push_output(
                    crate::tf!(
                        "Plot style '{}' loaded ({} color entries).",
                        table.name,
                        table
                            .aci_entries
                            .iter()
                            .filter(|e| e.color.is_some())
                            .count()
                    )
                    .as_ref(),
                );
                self.active_plot_style = Some(table);
                if self.dialog_open(super::super::ModalKind::Plotstyle) {
                    self.plotstyle_panel_baseline = Some(self.active_plot_style.clone());
                }
                self.plot_dialog.plot_styles = crate::io::plot_style::available_table_names();
                Task::none()
            }
            Message::Plot(PlotMsg::StyleLoaded(_, _, Ok(None))) => Task::none(),
            Message::Plot(PlotMsg::StyleLoaded(id, layout, Err(error))) => {
                // The file the user pointed at could not be read: say why,
                // in the dialog as well as on the command line.
                self.command_line.push_error(&error);
                let tab = &self.tabs[self.active_tab];
                if tab.id == id && tab.scene.current_layout == layout {
                    self.plot_dialog.style_error = Some(error);
                }
                Task::none()
            }
            Message::Plot(PlotMsg::StyleClear) => {
                self.active_plot_style = None;
                self.plot_dialog.style_name.clear();
                self.plot_dialog.style_missing = false;
                self.commit_plotstyle_panel_baseline();
                self.command_line
                    .push_output(crate::t!("Plot style table cleared.").as_ref());
                Task::none()
            }

            // ── Plot Style Panel ──────────────────────────────────────────────
            Message::Plot(PlotMsg::StylePanelOpen) => {
                // The Plot dialog's selected table is authoritative. Make sure
                // the editor opens that table rather than a stale active table.
                let selected_style = self.plot_dialog.style_name.clone();

                if selected_style.is_empty() {
                    self.active_plot_style = None;
                } else {
                    let needs_load = self
                        .active_plot_style
                        .as_ref()
                        .is_none_or(|table| !table.name.eq_ignore_ascii_case(&selected_style));

                    if needs_load {
                        let base =
                            crate::io::drawing_dir(&self.tabs[self.active_tab].scene.document);
                        match crate::io::plot_style::PlotStyleTable::load_named_at(
                            &selected_style,
                            base,
                        ) {
                            Ok(table) => {
                                self.report_plot_style_warnings(&table);
                                self.active_plot_style = Some(table);
                                self.plot_dialog.style_missing = false;
                                self.plot_dialog.style_error = None;
                            }
                            Err(error) => {
                                self.plot_dialog.style_missing = true;
                                self.command_line.push_error(&error);
                                self.plot_dialog.style_error = Some(error);
                                return Task::none();
                            }
                        }
                    }
                }
                // Initialise edit buffers for ACI 1.
                self.plotstyle_panel_aci = 1;
                let entry = self
                    .active_plot_style
                    .as_ref()
                    .and_then(|t| t.aci_entries.get(1));
                self.ps_color_buf = entry
                    .and_then(|e| {
                        e.color
                            .map(|[r, g, b]| format!("#{:02X}{:02X}{:02X}", r, g, b))
                    })
                    .unwrap_or_default();
                self.ps_lineweight_buf = entry
                    .map(|e| e.lineweight.to_string())
                    .unwrap_or("255".into());
                self.ps_screening_buf = entry
                    .map(|e| e.screening.to_string())
                    .unwrap_or("100".into());
                // When launched from PLOT, preserve the parent dialog so the Plot Style
                // editor can appear above it instead of replacing it.
                if self.active_modal == Some(super::super::ModalKind::Plot) {
                    self.plotstyle_parent_plot_geometry =
                        Some((self.modal_offset, self.modal_resize));

                    // The child editor starts with its own centred geometry.
                    self.reset_modal_geometry();
                } else {
                    // Direct command launch: Plotstyle is a normal standalone modal.
                    self.plotstyle_parent_plot_geometry = None;
                }

                self.active_modal = Some(super::super::ModalKind::Plotstyle);
                self.plotstyle_panel_baseline = Some(self.active_plot_style.clone());
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelClose) => {
                self.close_active_modal();
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelSelectAci(aci)) => {
                self.plotstyle_panel_aci = aci;
                let entry = self
                    .active_plot_style
                    .as_ref()
                    .and_then(|t| t.aci_entries.get(aci as usize));
                self.ps_color_buf = entry
                    .and_then(|e| {
                        e.color
                            .map(|[r, g, b]| format!("#{:02X}{:02X}{:02X}", r, g, b))
                    })
                    .unwrap_or_default();
                self.ps_lineweight_buf = entry
                    .map(|e| e.lineweight.to_string())
                    .unwrap_or("255".into());
                self.ps_screening_buf = entry
                    .map(|e| e.screening.to_string())
                    .unwrap_or("100".into());
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelColorBuf(s)) => {
                self.ps_color_buf = s;
                self.on_plot_style_panel_apply()
            }

            Message::Plot(PlotMsg::StylePanelLwBuf(s)) => {
                self.ps_lineweight_buf = s;
                self.on_plot_style_panel_apply()
            }
            Message::Plot(PlotMsg::StylePanelLwSet(index)) => {
                self.ps_lineweight_buf = index.to_string();
                self.on_plot_style_panel_apply()
            }

            Message::Plot(PlotMsg::StylePanelScreenBuf(s)) => {
                self.ps_screening_buf = s;
                self.on_plot_style_panel_apply()
            }

            Message::Plot(PlotMsg::StylePanelApply) => self.on_plot_style_panel_apply(),

            Message::Plot(PlotMsg::StylePanelSaveDirect) => {
                if self.active_plot_style.is_none() {
                    self.command_line.push_error(
                        crate::t!("No plot style table loaded. Load or create one first.").as_ref(),
                    );
                    return Task::none();
                }

                #[cfg(not(target_arch = "wasm32"))]
                {
                    let table = self.active_plot_style.as_ref().expect("checked above");
                    let table_name = table.name.clone();

                    let result = crate::io::plot_style::ensure_plot_styles_dir().and_then(|dir| {
                        let path = dir.join(&table_name);
                        table.save(&path)?;
                        Ok(path)
                    });

                    match result {
                        Ok(path) => {
                            self.plot_dialog.style_name = table_name;
                            self.plot_dialog.style_missing = false;
                            self.plot_dialog.plot_styles =
                                crate::io::plot_style::available_table_names();
                            self.tabs[self.active_tab]
                                .scene
                                .invalidate_display_plot_style();
                            self.commit_plotstyle_panel_baseline();

                            self.command_line.push_output(
                                crate::tf!("Plot style table saved to \"{}\".", path.display())
                                    .as_ref(),
                            );
                        }
                        Err(error) => {
                            self.command_line
                                .push_error(crate::tf!("Save error: {error}").as_ref());
                        }
                    }

                    Task::none()
                }

                #[cfg(target_arch = "wasm32")]
                {
                    // Browsers cannot overwrite a local file directly, so fall back
                    // to the existing Save As flow.
                    self.on_plot_style_panel_save()
                }
            }

            Message::Plot(PlotMsg::StylePanelSave) => self.on_plot_style_panel_save(),
            Message::Plot(PlotMsg::StylePanelSavePath(Some(path))) => {
                let path = if path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("ctb"))
                {
                    path
                } else {
                    path.with_extension("ctb")
                };
                if let Some(table) = &self.active_plot_style {
                    match table.save(&path) {
                        Ok(()) => {
                            let name = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            if let Some(table) = self.active_plot_style.as_mut() {
                                table.name = name.clone();
                            }
                            self.plot_dialog.style_name = name;
                            self.plot_dialog.style_missing = false;
                            self.plot_dialog.plot_styles =
                                crate::io::plot_style::available_table_names();
                            self.tabs[self.active_tab]
                                .scene
                                .invalidate_display_plot_style();
                            self.commit_plotstyle_panel_baseline();
                            self.command_line.push_output(
                                crate::tf!("Plot style table saved to \"{}\".", path.display())
                                    .as_ref(),
                            );
                        }
                        Err(e) => self
                            .command_line
                            .push_error(crate::tf!("Save error: {e}").as_ref()),
                    }
                }
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelSavePath(None)) => Task::none(),

            // ── TextStyle Font Browser ────────────────────────────────────────
            Message::TextStyle(TextStyleMsg::DialogOpen) => self.on_text_style_dialog_open(),
            Message::StyleImport(StyleImportMsg::Pick(kind)) => self.style_import_pick(kind),
            Message::StyleImport(StyleImportMsg::File(kind, path)) => self.style_import_file(kind, path),
            Message::StyleImport(StyleImportMsg::Loaded(kind, result)) => self.style_import_loaded(kind, result),
            Message::StyleImport(StyleImportMsg::Toggle(name)) => {
                self.style_import_toggle(&name);
                Task::none()
            }
            Message::StyleImport(StyleImportMsg::Apply) => {
                self.style_import_apply();
                Task::none()
            }
            Message::StyleImport(StyleImportMsg::Confirm(overwrite)) => {
                self.style_import_confirm(overwrite);
                Task::none()
            }
            Message::StyleImport(StyleImportMsg::Cancel) => {
                self.style_import_cancel();
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::DialogClose) => {
                self.close_active_modal();
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::DialogSelect(name)) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text)
                    || name == self.textstyle_selected
                {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Select(name))
            }
            Message::TextStyle(TextStyleMsg::InUseFilter(on)) => {
                self.textstyle_in_use_only = on;
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::Sample(text)) => {
                self.textstyle_sample = text;
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::DialogCompare(name)) => {
                self.textstyle_compare = name;
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::DialogSetCurrent) => {
                self.text_style_go_on(crate::ui::style::textstyle::Pending::SetCurrent)
            }
            Message::TextStyle(TextStyleMsg::DialogNew) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::New)
            }
            Message::TextStyle(TextStyleMsg::DialogCopy) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Copy)
            }
            Message::TextStyle(TextStyleMsg::DialogDelete) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Delete)
            }
            Message::TextStyleCard(message) => self.on_text_style_card(message),
            Message::TextStyle(TextStyleMsg::Context(name)) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                let task = if name == self.textstyle_selected {
                    Task::none()
                } else {
                    self.text_style_go_on(crate::ui::style::textstyle::Pending::Select(name.clone()))
                };
                self.textstyle_context = Some(name);
                task
            }
            // ── Shared inline rename (all style managers) ─────────────────
            Message::StyleRenameStart(crate::app::StyleKind::Text, name)
                if self.active_modal == Some(super::super::ModalKind::TextStyle) =>
            {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Rename(name))
            }
            Message::StyleRenameStart(kind, name) => {
                self.style_rename_start(kind, name);
                // Focus the freshly-shown rename field so the user can type
                // immediately after the double click.
                iced::widget::operation::focus(crate::ui::style::style_list::rename_input_id())
            }
            Message::StyleRenameEdit(s) => {
                self.style_rename_buf = s;
                Task::none()
            }
            Message::StyleRenameCommit(kind) => {
                self.style_rename_commit(kind);
                Task::none()
            }
            Message::StyleRenameFocus(focused) => {
                let typed = self
                    .style_rename
                    .as_ref()
                    .is_some_and(|name| *name != self.style_rename_buf);
                if typed && focused != Some(crate::ui::style::style_list::rename_input_id()) {
                    if let Some(kind) = self.style_rename_kind {
                        self.style_rename_commit(kind);
                    }
                }
                Task::none()
            }
            Message::StyleRenameCancel => {
                self.style_rename_cancel();
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::Edit { field, value }) => {
                let draft = &mut self.textstyle_draft;
                match field {
                    "width" => draft.width.text = value,
                    "oblique" => draft.oblique.text = value,
                    "height" => draft.height.text = value,
                    "bigfont" if draft.big_font_on => draft.style.big_font_file = value,
                    _ => {}
                }
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::Toggle(field)) => {
                if self.selected_textstyle_is_read_only() {
                    return Task::none();
                }
                let s = &mut self.textstyle_draft.style;
                match field {
                    "backward" => s.flags.backward = !s.flags.backward,
                    "upside_down" => s.flags.upside_down = !s.flags.upside_down,
                    "vertical" => s.is_vertical = !s.is_vertical,
                    "annotative" => s.annotative = !s.annotative,
                    "orientation" => {
                        self.textstyle_draft.orientation = !self.textstyle_draft.orientation
                    }
                    "use_big_font" => {
                        self.textstyle_draft.toggle_big_font();
                        // Turned on with no big font named, the first big
                        // font of the list is taken.
                        if self.textstyle_draft.big_font_on
                            && self.textstyle_draft.style.big_font_file.trim().is_empty()
                        {
                            let mut big_fonts: Vec<String> =
                                crate::io::font_repo::folder_shx_fonts()
                                    .into_iter()
                                    .filter(|file| {
                                        crate::io::font_repo::font_file_path(file, None)
                                            .is_some_and(|path| {
                                                crate::scene::text::shx::is_bigfont(&path)
                                            })
                                    })
                                    .collect();
                            big_fonts.sort_by_key(|file| file.to_ascii_lowercase());
                            if let Some(first) = big_fonts.into_iter().next() {
                                self.textstyle_draft.style.big_font_file = first;
                            }
                        }
                    }
                    _ => {}
                }
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::Apply) => self.on_text_style_apply(),
            Message::TextStyle(TextStyleMsg::Font(event)) => {
                if self.selected_textstyle_is_read_only() {
                    return Task::none();
                }
                self.textstyle_bigfont_picker.open = false;
                let is_toggle = matches!(event, crate::ui::font_picker::FontPickerEvent::Toggle);
                let doc = &self.tabs[self.active_tab].scene.document;
                match self.textstyle_font_picker.update(event, doc, false) {
                    // A stroke font replaces the system font, which would
                    // otherwise keep taking precedence.
                    Some(FontChoice::Stroke(file)) => self.textstyle_draft.pick_stroke_font(file),
                    Some(FontChoice::TrueType(family)) => {
                        self.textstyle_draft.pick_system_font(family)
                    }
                    Some(FontChoice::StyleDefault) | None => {}
                }
                if is_toggle && self.textstyle_font_picker.open {
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::font_picker::FONT_PICKER_SEARCH_ID,
                    ));
                }
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::BigFont(event)) => {
                if self.selected_textstyle_is_read_only() || !self.textstyle_draft.big_font_on {
                    return Task::none();
                }
                self.textstyle_font_picker.open = false;
                let is_toggle = matches!(event, crate::ui::font_picker::FontPickerEvent::Toggle);
                let doc = &self.tabs[self.active_tab].scene.document;
                if let Some(picked) = self.textstyle_bigfont_picker.update_bigfont(event, doc) {
                    if let FontChoice::Stroke(file) = picked {
                        self.textstyle_draft.style.big_font_file = file;
                    }
                }
                if is_toggle && self.textstyle_bigfont_picker.open {
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::font_picker::FONT_PICKER_SEARCH_ID,
                    ));
                }
                Task::none()
            }
            Message::TextStyle(TextStyleMsg::FaceStyle(face)) => {
                if !self.selected_textstyle_is_read_only() {
                    self.textstyle_draft.set_face(face.bold(), face.italic());
                }
                Task::none()
            }

            // ── TableStyle Dialog ─────────────────────────────────────────────
            Message::TableStyle(msg) => self.update_table_style(msg),

            Message::TableColorMore(field) => {
                self.ts_color_open = if self.ts_color_open == Some(field) {
                    None
                } else {
                    Some(field)
                };
                Task::none()
            }
            Message::TableStyleCells(message) => self.on_table_style_cells(message),

            // ── MLineStyle Dialog ─────────────────────────────────────────────
            Message::Linetype(message) => self.on_linetype_message(message),
            Message::Ml(msg) => self.update_ml(msg),

            // ── MLeaderStyle Dialog ───────────────────────────────────────────
            Message::MLeader(msg) => self.update_m_leader(msg),
            Message::MLeaderStyleDlg(message) => self.on_mleader_style_dlg(message),

            // ── DimStyle Dialog ───────────────────────────────────────────────
            Message::DimStyleDialogOpen => self.on_dim_style_dialog_open(),
            Message::DimStyleDlg(message) => self.on_dim_style_dlg(message),
            Message::OpenColorWindow(target, color) => {
                if matches!(
                    target,
                    crate::app::ColorPickTarget::GraphicAttributesLine
                        | crate::app::ColorPickTarget::GraphicAttributesSolid
                ) {
                    self.graphic_attributes.open_menu = None;
                }
                let (current, varies, name) = self.color_picker_current(&target, color);
                let mut picker = crate::ui::color_select::ColorPicker::new(target, current, varies);
                if !matches!(picker.target, crate::app::ColorPickTarget::Interface(_)) {
                    self.read_color_books();
                    let by_layer = self.color_picker_layer_color(&picker.target);
                    let tab = &self.tabs[self.active_tab];
                    picker = picker.with_drawing(
                        crate::ui::color_select::drawing_colors::collect(&tab.scene.document),
                        &tab.recent_colors,
                        std::sync::Arc::clone(&self.color_books),
                        name,
                        by_layer,
                    );
                }
                self.color_picker = Some(picker);
                self.modal_offset = iced::Vector::ZERO;
                self.dsd.open_list = None;
                self.mls_color_open = None;
                self.ts_color_open = None;
                self.ribbon.close_dropdown();

                let i = self.active_tab;
                self.tabs[i].properties.color_picker_open = false;
                self.tabs[i].properties.open_color_field = None;
                self.tabs[i].layers.color_picker_row = None;

                Task::none()
            }

            Message::ColorPicker(msg) => {
                let Some(picker) = self.color_picker.as_mut() else {
                    return Task::none();
                };
                match picker.update(msg) {
                    Some(crate::ui::color_select::Outcome::Commit(color, name)) => {
                        self.update(Message::ColorWindowPick(color, name))
                    }
                    Some(crate::ui::color_select::Outcome::LoadBook) => Task::perform(
                        crate::ui::color_select::book::load_from_dialog(),
                        Message::ColorBookLoaded,
                    ),
                    Some(crate::ui::color_select::Outcome::Cancel) => {
                        self.color_picker = None;
                        Task::none()
                    }
                    Some(crate::ui::color_select::Outcome::Screenshot) => {
                        use crate::ui::color_select::{eyedropper::EyedropperMsg, ColorPickerMsg};
                        match self.main_window {
                            Some(id) => iced::window::screenshot(id).map(|shot| {
                                Message::ColorPicker(ColorPickerMsg::Eyedropper(
                                    EyedropperMsg::Shot(shot),
                                ))
                            }),
                            // Nothing to capture: leave the eyedropper instead
                            // of waiting for a screenshot that never comes.
                            None => self.update(Message::ColorPicker(ColorPickerMsg::Cancel)),
                        }
                    }
                    None => Task::none(),
                }
            }
            Message::CloseColorPicker => {
                self.color_picker = None;
                Task::none()
            }

            Message::ColorWindowPick(color, name) => {
                // Interface colours are not drawing colours: keep them out of
                // the recent list.
                if !matches!(
                    self.color_picker.as_ref().map(|picker| &picker.target),
                    Some(crate::app::ColorPickTarget::Interface(_))
                ) {
                    self.note_recent_color(color);
                }
                self.on_color_window_pick(color, name)
            }
            Message::ColorBookLoaded(Ok(book)) => {
                // A book loaded again replaces the earlier copy.
                let index = crate::ui::color_select::book::add_or_replace(
                    std::sync::Arc::make_mut(&mut self.color_books),
                    book,
                );
                if let Some(picker) = self.color_picker.as_mut() {
                    picker.show_book(std::sync::Arc::clone(&self.color_books), index);
                }
                Task::none()
            }
            Message::ColorBookLoaded(Err(error)) => {
                if let Some(picker) = self.color_picker.as_mut().filter(|_| error != "Cancelled") {
                    picker.set_status(error);
                }
                Task::none()
            }
        }
    }
}
