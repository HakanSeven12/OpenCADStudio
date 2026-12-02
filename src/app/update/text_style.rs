//! How the application handles `TextStyleMsg`, the messages of `crate::ui::style::textstyle`.

use super::*;
use crate::ui::style::textstyle::TextStyleMsg;

impl OpenCADStudio {
    pub(super) fn update_text_style(&mut self, msg: TextStyleMsg) -> Task<Message> {
        match msg {
            // ── TextStyle Font Browser ────────────────────────────────────────
            TextStyleMsg::DialogOpen => self.on_text_style_dialog_open(),
            TextStyleMsg::DialogClose => {
                self.close_active_modal();
                Task::none()
            }
            TextStyleMsg::DialogSelect(name) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text)
                    || name == self.text_style_manager.textstyle_selected
                {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Select(name))
            }
            TextStyleMsg::InUseFilter(on) => {
                self.text_style_manager.textstyle_in_use_only = on;
                Task::none()
            }
            TextStyleMsg::Sample(text) => {
                self.text_style_manager.textstyle_sample = text;
                Task::none()
            }
            TextStyleMsg::DialogCompare(name) => {
                self.text_style_manager.textstyle_compare = name;
                Task::none()
            }
            TextStyleMsg::DialogSetCurrent => {
                self.text_style_go_on(crate::ui::style::textstyle::Pending::SetCurrent)
            }
            TextStyleMsg::DialogNew => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::New)
            }
            TextStyleMsg::DialogCopy => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Copy)
            }
            TextStyleMsg::DialogDelete => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Delete)
            }
            TextStyleMsg::Context(name) => {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                let task = if name == self.text_style_manager.textstyle_selected {
                    Task::none()
                } else {
                    self.text_style_go_on(crate::ui::style::textstyle::Pending::Select(name.clone()))
                };
                self.text_style_manager.textstyle_context = Some(name);
                task
            }
            TextStyleMsg::Edit { field, value } => {
                let draft = &mut self.text_style_manager.textstyle_draft;
                match field {
                    "width" => draft.width.text = value,
                    "oblique" => draft.oblique.text = value,
                    "height" => draft.height.text = value,
                    "bigfont" if draft.big_font_on => draft.style.big_font_file = value,
                    _ => {}
                }
                Task::none()
            }
            TextStyleMsg::Toggle(field) => {
                if self.selected_textstyle_is_read_only() {
                    return Task::none();
                }
                let s = &mut self.text_style_manager.textstyle_draft.style;
                match field {
                    "backward" => s.flags.backward = !s.flags.backward,
                    "upside_down" => s.flags.upside_down = !s.flags.upside_down,
                    "vertical" => s.is_vertical = !s.is_vertical,
                    "annotative" => s.annotative = !s.annotative,
                    "orientation" => {
                        self.text_style_manager.textstyle_draft.orientation = !self.text_style_manager.textstyle_draft.orientation
                    }
                    "use_big_font" => {
                        self.text_style_manager.textstyle_draft.toggle_big_font();
                        // Turned on with no big font named, the first big
                        // font of the list is taken.
                        if self.text_style_manager.textstyle_draft.big_font_on
                            && self.text_style_manager.textstyle_draft.style.big_font_file.trim().is_empty()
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
                                self.text_style_manager.textstyle_draft.style.big_font_file = first;
                            }
                        }
                    }
                    _ => {}
                }
                Task::none()
            }
            TextStyleMsg::Apply => self.on_text_style_apply(),
            TextStyleMsg::Font(event) => {
                if self.selected_textstyle_is_read_only() {
                    return Task::none();
                }
                self.text_style_manager.textstyle_bigfont_picker.open = false;
                let is_toggle = matches!(event, crate::ui::font_picker::FontPickerEvent::Toggle);
                let doc = &self.tabs[self.active_tab].scene.session.document;
                match self.text_style_manager.textstyle_font_picker.update(event, doc, false) {
                    // A stroke font replaces the system font, which would
                    // otherwise keep taking precedence.
                    Some(FontChoice::Stroke(file)) => self.text_style_manager.textstyle_draft.pick_stroke_font(file),
                    Some(FontChoice::TrueType(family)) => {
                        self.text_style_manager.textstyle_draft.pick_system_font(family)
                    }
                    Some(FontChoice::StyleDefault) | None => {}
                }
                if is_toggle && self.text_style_manager.textstyle_font_picker.open {
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::font_picker::FONT_PICKER_SEARCH_ID,
                    ));
                }
                Task::none()
            }
            TextStyleMsg::BigFont(event) => {
                if self.selected_textstyle_is_read_only() || !self.text_style_manager.textstyle_draft.big_font_on {
                    return Task::none();
                }
                self.text_style_manager.textstyle_font_picker.open = false;
                let is_toggle = matches!(event, crate::ui::font_picker::FontPickerEvent::Toggle);
                let doc = &self.tabs[self.active_tab].scene.session.document;
                if let Some(picked) = self.text_style_manager.textstyle_bigfont_picker.update_bigfont(event, doc) {
                    if let FontChoice::Stroke(file) = picked {
                        self.text_style_manager.textstyle_draft.style.big_font_file = file;
                    }
                }
                if is_toggle && self.text_style_manager.textstyle_bigfont_picker.open {
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::font_picker::FONT_PICKER_SEARCH_ID,
                    ));
                }
                Task::none()
            }
            TextStyleMsg::FaceStyle(face) => {
                if !self.selected_textstyle_is_read_only() {
                    self.text_style_manager.textstyle_draft.set_face(face.bold(), face.italic());
                }
                Task::none()
            }
        }
    }
}
