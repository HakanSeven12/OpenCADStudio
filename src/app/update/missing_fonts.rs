//! How the application handles `MissingFontsMsg`, the messages of `crate::ui::window::missing_fonts`.

use super::*;
use crate::ui::window::missing_fonts::MissingFontsMsg;
use crate::ui::messages::FileOpenMsg;

impl OpenCADStudio {
    pub(super) fn update_missing_fonts(&mut self, msg: MissingFontsMsg) -> Task<Message> {
        match msg {
            MissingFontsMsg::SourceChanged(url) => {
                self.missing_fonts_ui.font_source_input = url;
                Task::none()
            }
            MissingFontsMsg::Download => {
                if self.missing_fonts_ui.missing_fonts_downloading {
                    return Task::none();
                }
                // Remember the source across sessions — and across drawings.
                let source = self.missing_fonts_ui.font_source_input.trim().to_string();
                if self.missing_fonts_ui.font_source_url != source {
                    self.missing_fonts_ui.font_source_url = source.clone();
                    self.save_config();
                }
                let fonts = self.missing_fonts_ui.missing_fonts.clone().unwrap_or_default();
                if fonts.is_empty() {
                    return Task::none();
                }
                self.missing_fonts_ui.missing_fonts_downloading = true;
                Task::perform(
                    async move {
                        let source = crate::io::font_repo::FontSource::from_url(&source);
                        crate::io::font_repo::download_fonts(&fonts, &source)
                    },
                    |v0| Message::MissingFonts(MissingFontsMsg::Result(v0)),
                )
            }
            MissingFontsMsg::Dismiss => {
                if self.missing_fonts_ui.missing_fonts_downloading {
                    return Task::none();
                }
                for name in self.missing_fonts_ui.missing_fonts.take().unwrap_or_default() {
                    self.missing_fonts_ui.suppressed_missing_fonts
                        .insert(crate::io::font_repo::font_key(&name));
                }
                self.missing_fonts_ui.missing_fonts_path = None;
                self.close_active_modal();
                // Later drawings list their missing fonts on the command line.
                if std::mem::take(&mut self.missing_fonts_ui.missing_fonts_silence) {
                    self.prefs.check_missing_fonts = false;
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            MissingFontsMsg::Silence(on) => {
                self.missing_fonts_ui.missing_fonts_silence = on;
                Task::none()
            }
            MissingFontsMsg::Result(result) => {
                self.missing_fonts_ui.missing_fonts_downloading = false;
                match result {
                    Ok(pairs) if pairs.is_empty() => {
                        let unavailable = self.missing_fonts_ui.missing_fonts.take().unwrap_or_default();
                        for name in &unavailable {
                            self.missing_fonts_ui.suppressed_missing_fonts
                                .insert(crate::io::font_repo::font_key(name));
                        }
                        self.missing_fonts_ui.missing_fonts_path = None;
                        self.close_active_modal();
                        self.command_line.push_warning(crate::t!(
                            "None of the requested fonts are available from the selected source. Substitute fonts remain active; this notice will not repeat during this session."
                        ).as_ref());
                    }
                    Ok(pairs) => {
                        let requested = self.missing_fonts_ui.missing_fonts.take().unwrap_or_default();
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
                            self.missing_fonts_ui.suppressed_missing_fonts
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
                        let path = self.missing_fonts_ui.missing_fonts_path.take();
                        self.close_active_modal();
                        if let Some(path) = path {
                            return Task::done(Message::FileOpen(FileOpenMsg::OpenExternal(path)));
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
        }
    }
}
