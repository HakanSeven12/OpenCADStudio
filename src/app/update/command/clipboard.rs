use super::*;
use super::super::util::*;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::ImageMsg;
use crate::command::result::DocumentEdit;
use crate::ui::messages::ClipboardMsg;
use crate::ui::messages::TextInlineMsg;

/// Which text input, if any, holds focus when Ctrl+V arrives: a focused
/// text input pastes natively, so the shortcut must not paste again.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct PasteFocusProbe {
    /// The id and the bounds of the last text input. Its `focusable` call
    /// comes next, with the same bounds, unless the input is disabled: then
    /// there is none, and the next call is another widget's.
    pending: Option<(Option<iced::advanced::widget::Id>, iced::Rectangle)>,
    focus: Option<crate::app::PasteFocus>,
}

#[cfg(not(target_arch = "wasm32"))]
impl iced::advanced::widget::Operation<crate::app::PasteFocus> for PasteFocusProbe {
    fn text_input(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.pending = Some((id.cloned(), bounds));
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        // A text input reports `text_input` then `focusable`; other
        // focusables (text editors) only the latter.
        let Some((id, _)) = self.pending.take().filter(|(_, at)| *at == bounds) else {
            return;
        };
        if state.is_focused() {
            let command_line =
                iced::advanced::widget::Id::new(crate::ui::command_line::CMD_INPUT_ID);
            self.focus = Some(if id.as_ref() == Some(&command_line) {
                crate::app::PasteFocus::CommandLine
            } else {
                crate::app::PasteFocus::Field
            });
        }
    }

    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<crate::app::PasteFocus>),
    ) {
        if self.focus.is_none() {
            operate(self);
        }
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<crate::app::PasteFocus> {
        iced::advanced::widget::operation::Outcome::Some(
            self.focus.unwrap_or(crate::app::PasteFocus::None),
        )
    }
}

/// The pixels read off the system clipboard (RGBA, row by row) as a PNG.
#[cfg(not(target_arch = "wasm32"))]
fn clipboard_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let pixels = image::RgbaImage::from_raw(width, height, rgba.to_vec())?;
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The file name, without its extension, of a picture pasted now.
#[cfg(not(target_arch = "wasm32"))]
fn pasted_image_stem() -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    format!("pasted-{stamp}")
}

/// Write a pasted picture into `folder` as `stem.png`, or under the next
/// name not taken there, and give the file's path.
#[cfg(not(target_arch = "wasm32"))]
fn save_pasted_png(
    folder: &std::path::Path,
    stem: &str,
    png: &[u8],
) -> std::io::Result<std::path::PathBuf> {
    let name = crate::sys::unique_pasted_image_name(stem, "png", |name| folder.join(name).exists());
    let path = folder.join(name);
    std::fs::create_dir_all(folder)?;
    std::fs::write(&path, png)?;
    Ok(path)
}

/// Save a clipboard image as a PNG in `folder`: its path and bytes.
#[cfg(not(target_arch = "wasm32"))]
fn save_clipboard_image(
    image: Option<iced::clipboard::Image>,
    folder: Option<std::path::PathBuf>,
) -> Option<(String, Vec<u8>)> {
    let (image, folder) = image.zip(folder)?;
    let png = clipboard_png(image.size.width, image.size.height, &image.rgba)?;
    let path = save_pasted_png(&folder, &pasted_image_stem(), &png).ok()?;
    Some((path.to_string_lossy().into_owned(), png))
}

impl OpenCADStudio {
    pub(in crate::app) fn on_paste_shortcut(&mut self) -> Task<Message> {
        if self.mtext_editor.is_some() {
            // Web reads via the browser's async Clipboard API (iced's
            // sync clipboard read returns nothing there); native uses
            // iced's clipboard.
            #[cfg(target_arch = "wasm32")]
            return Task::perform(crate::sys::read_clipboard_text(), |v0| Message::MText(MTextMsg::PasteClip(v0)));
            #[cfg(not(target_arch = "wasm32"))]
            return iced::clipboard::read_text()
                .map(|result| Message::MText(MTextMsg::PasteClip(result.ok().map(|text| (*text).clone()))));
        }
        if self.text_inline.is_some() {
            // Web: the iced text_input can't reach the async clipboard,
            // so paste it ourselves. Native: the focused text_input
            // already handled Ctrl+V — doing it here would duplicate.
            #[cfg(target_arch = "wasm32")]
            return Task::perform(
                crate::sys::read_clipboard_text(),
                |v0| Message::TextInline(TextInlineMsg::PasteClip(v0)),
            );
            #[cfg(not(target_arch = "wasm32"))]
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            iced::advanced::widget::operate(PasteFocusProbe::default())
                .map(|v0| Message::Clipboard(ClipboardMsg::PasteShortcutResolved(v0)))
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.copied.clipboard.is_empty() {
                self.read_system_clipboard_for_paste()
            } else {
                Task::done(Message::Command("PASTECLIP".to_string()))
            }
        }
    }

    pub(in crate::app) fn read_system_clipboard_for_paste(&self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            Task::perform(crate::sys::read_clipboard_text(), |text| {
                Message::Clipboard(ClipboardMsg::SystemClipboardPaste(match text {
                    Some(text) if !text.is_empty() => crate::app::SystemClipboardText::Text(text),
                    _ => crate::app::SystemClipboardText::EmptyOrUnsupported,
                }))
            })
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            iced::clipboard::read_text().map(|result| {
                use crate::app::SystemClipboardText as Text;
                use iced::clipboard::Error;

                let result = match result {
                    Ok(text) if !text.is_empty() => Text::Text((*text).clone()),
                    Ok(_) | Err(Error::ContentNotAvailable) => Text::EmptyOrUnsupported,
                    Err(Error::ClipboardUnavailable) | Err(Error::Unknown { .. }) => {
                        Text::Unavailable
                    }
                    Err(Error::ClipboardOccupied) => Text::Occupied,
                    Err(Error::ConversionFailure) => Text::ConversionFailed,
                };
                Message::Clipboard(ClipboardMsg::SystemClipboardPaste(result))
            })
        }
    }

    /// Read the system clipboard for PASTESPEC — its text, then its picture
    /// and the link a copied range of cells comes with — and report them at
    /// once, so the prompt lists every format on hand. The web gets the
    /// picture's encoded file from the Clipboard API; native gets pixels,
    /// kept as a PNG.
    pub(in crate::app) fn read_system_clipboard_formats(&self) -> Task<Message> {
        use crate::io::ole_embed::EmbeddedImage;
        #[cfg(target_arch = "wasm32")]
        {
            Task::perform(
                async {
                    let text = crate::sys::read_clipboard_text().await;
                    let picture = crate::sys::read_clipboard_image(
                        crate::scene::model::image_model::has_source,
                        crate::scene::model::image_model::register_source,
                    )
                    .await
                        .and_then(|(name, bytes)| EmbeddedImage::from_bytes(name, bytes).ok());
                    (text, picture)
                },
                |(text, picture)| Message::Clipboard(ClipboardMsg::PasteSpecial(text, picture, None)),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            iced::clipboard::read_text().then(|text| {
                let text = text.ok().map(|text| (*text).clone());
                iced::clipboard::read_image().map(move |picture| {
                    let picture = picture.ok().and_then(|picture| {
                        let (width, height) = (picture.size.width, picture.size.height);
                        Some(EmbeddedImage {
                            bytes: clipboard_png(width, height, &picture.rgba)?,
                            pixel_width: width,
                            pixel_height: height,
                            name: format!("{}.png", pasted_image_stem()),
                            source: None,
                        })
                    });
                    Message::Clipboard(ClipboardMsg::PasteSpecial(text.clone(), picture, crate::sys::clipboard_link::read()))
                })
            })
        }
    }

    /// PASTESPEC's Image formats: place the picture read off the clipboard
    /// as IMAGEEMBED places a picked file, inside the drawing, or as IMAGE
    /// does, a file the drawing points at. For that the picture is saved
    /// where a plain paste saves it: beside the drawing, or in the config
    /// folder for a drawing never saved.
    pub(in crate::app) fn place_pasted_image(
        &mut self,
        image: crate::io::ole_embed::EmbeddedImage,
        embedded: bool,
    ) -> Task<Message> {
        if embedded {
            return self.update(Message::Image(ImageMsg::EmbedPickResult(Ok(image))));
        }
        // The web has no folder to save in: the read left the picture in
        // the image registry under its name.
        #[cfg(target_arch = "wasm32")]
        let saved: Result<std::path::PathBuf, String> = Ok(std::path::PathBuf::from(&image.name));
        #[cfg(not(target_arch = "wasm32"))]
        let saved = self
            .pasted_image_folder()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|folder| {
                let stem = image.name.strip_suffix(".png").unwrap_or(&image.name);
                save_pasted_png(&folder, stem, &image.bytes)
            })
            .map_err(|error| error.to_string());
        self.update(Message::Image(ImageMsg::PickResult(
            saved.map(|path| (path, image.pixel_width, image.pixel_height)),
        )))
    }

    /// Where a pasted picture is saved: beside the drawing, or in the config
    /// folder for a drawing never saved.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn pasted_image_folder(&self) -> Option<std::path::PathBuf> {
        self.tabs[self.active_tab]
            .current_path
            .as_ref()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
            .filter(|folder| !folder.as_os_str().is_empty())
            .or_else(|| crate::config::config_dir().map(|dir| dir.join("pasted")))
    }

    /// Read an image off the system clipboard for a paste that found no
    /// text. The web gets the encoded file from the Clipboard API; native
    /// gets pixels, which are written as a PNG beside the drawing (or, for a
    /// drawing never saved, in the config folder) so the image entity keeps
    /// a file to point at.
    pub(in crate::app) fn read_system_clipboard_image(&self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            Task::perform(
                crate::sys::read_clipboard_image(
                    crate::scene::model::image_model::has_source,
                    crate::scene::model::image_model::register_source,
                ),
                |v0| Message::Clipboard(ClipboardMsg::SystemClipboardPasteImage(v0)),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folder = self.pasted_image_folder();
            iced::clipboard::read_image().map(move |image| {
                Message::Clipboard(ClipboardMsg::SystemClipboardPasteImage(save_clipboard_image(
                    image.ok(),
                    folder.clone(),
                )))
            })
        }
    }

    /// Paste the image on the system clipboard (saved as a PNG the way
    /// [`Self::read_system_clipboard_image`] saves it), or send `otherwise`
    /// when the clipboard holds no image.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn clipboard_image_or(
        folder: Option<std::path::PathBuf>,
        otherwise: Message,
    ) -> Task<Message> {
        iced::clipboard::read_image().map(move |image| {
            match save_clipboard_image(image.ok(), folder.clone()) {
                Some(saved) => Message::Clipboard(ClipboardMsg::SystemClipboardPasteImage(Some(saved))),
                None => otherwise.clone(),
            }
        })
    }

    /// Attach a clipboard image (a pasted screenshot) the way the IMAGE
    /// command does: register the bytes name-keyed, decode for the file's
    /// true pixel size, then ask for the insertion point (the outline follows
    /// the cursor) and place it at the IMAGE command's default width, one
    /// unit per 100 px.
    pub(in crate::app) fn paste_clipboard_image(&mut self, name: String, bytes: Vec<u8>) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].is_start {
            self.command_line
                .push_error(crate::tr!("common", "no-drawing-open-use-new-or-open-first").as_ref());
            return Task::none();
        }
        crate::scene::model::image_model::register_source(&name, std::sync::Arc::new(bytes));
        let Some(decoded) = crate::scene::model::image_model::resolve_image(&name) else {
            self.command_line.push_error(
                crate::tr!("clipboard", "image-unsupported", name = name.clone()).as_ref(),
            );
            return Task::none();
        };
        let (pixels_w, pixels_h) = (decoded.source_width, decoded.source_height);
        use crate::command::CadCommand;
        let short = std::path::Path::new(&name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&name)
            .to_string();
        self.command_line.push_output(
            crate::tr!(
                "clipboard",
                "pasted-image",
                name = short,
                width = pixels_w,
                height = pixels_h
            )
            .as_ref(),
        );
        let mut cmd = crate::modules::draw::draw::raster_image::ImageCommand::pasted(
            name, pixels_w, pixels_h,
        );
        self.reset_command_start_state(i);
        // A selection left on screen goes, so only the image is in hand.
        self.tabs[i].scene.session.deselect_all();
        self.refresh_properties();
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        cmd.set_working_plane(plane);
        self.command_line.push_info(&cmd.prompt());
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.sync_dyn_fields();
        self.refresh_active_cmd_preview(i);
        self.focus_cmd_input()
    }

}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "clipboard_focus_tests.rs"]
mod clipboard_focus_tests;
