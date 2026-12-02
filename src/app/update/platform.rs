//! How the application handles `PlatformMsg`, the messages of `crate::ui::messages`.

use super::*;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::ControlMsg;
use crate::ui::messages::WebMsg;
use crate::ui::messages::PlatformMsg;

impl OpenCADStudio {
    pub(super) fn update_platform(&mut self, msg: PlatformMsg) -> Task<Message> {
        match msg {
            #[cfg(target_arch = "wasm32")]
            PlatformMsg::PollWebControl => {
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
            #[cfg(not(target_arch = "wasm32"))]
            PlatformMsg::PollWebControl => Task::none(),
            // Drain plugin-to-host requests that arrived outside of a host call.
            // This runs on a periodic timer so long-lived plugin sessions such
            // as the Python REPL can mutate the document without requiring a
            // user-generated message. Desktop only.
            #[cfg(not(target_arch = "wasm32"))]
            PlatformMsg::DrainPluginRequests => {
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
            PlatformMsg::PollWebFonts => {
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
}
