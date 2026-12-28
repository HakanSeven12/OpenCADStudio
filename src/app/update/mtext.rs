//! How the application handles `MTextMsg`, the messages of the MTEXT editor (`crate::ui::messages`).

use super::*;
use crate::ui::properties::PropMsg;
use crate::ui::messages::MTextMsg;

impl OpenCADStudio {
    pub(super) fn update_mtext(&mut self, msg: MTextMsg) -> Task<Message> {
        match msg {
            MTextMsg::Edit(action) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.content.perform(action);
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::Fmt(kind) => {
                self.mtext_apply_fmt(kind);
                Task::none()
            }
            MTextMsg::Height(s) => {
                self.mtext_apply_span_number("height", s);
                Task::none()
            }
            MTextMsg::ColorChanged(color) => {
                self.mtext_apply_color(color);
                Task::none()
            }
            MTextMsg::ColorPickerToggle(list) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = None;
                    ed.color_list_open = (ed.color_list_open != Some(list)).then_some(list);
                }
                Task::none()
            }
            MTextMsg::Style(s) => {
                self.mtext_pick_style(s);
                Task::none()
            }
            MTextMsg::Import(path) => self.mtext_import(&path),
            MTextMsg::ImportRead(opened, read) => {
                self.finish_mtext_import(opened, read);
                Task::none()
            }
            MTextMsg::FontPicker(event) => {
                let is_toggle = matches!(event, crate::ui::font_picker::FontPickerEvent::Toggle);
                let doc = &self.tabs[self.active_tab].scene.session.document;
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
            MTextMsg::ResetToStyle(field) => {
                self.mtext_reset_to_style(field);
                Task::none()
            }
            MTextMsg::NewStyleOpen => self.mtext_new_style_open(),
            MTextMsg::NewStyleName(name) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.new_style_name = name;
                }
                Task::none()
            }
            MTextMsg::NewStyleCreate => {
                let name = self
                    .mtext_editor
                    .as_ref()
                    .map(|ed| ed.new_style_name.clone());
                if let Some(name) = name {
                    self.mtext_style_from_selection(Some(name));
                }
                Task::none()
            }
            MTextMsg::UpdateStyleFromSelection => {
                self.mtext_style_from_selection(None);
                Task::none()
            }
            MTextMsg::StyleManager => {
                let style = self.mtext_editor.as_ref().map(|ed| ed.style.clone());
                let task = self.on_text_style_dialog_open();
                let i = self.active_tab;
                if let Some(style) =
                    style.filter(|s| self.tabs[i].scene.session.document.text_styles.get(s).is_some())
                {
                    self.text_style_manager.textstyle_selected = style;
                    self.load_textstyle_draft(i);
                }
                task
            }
            MTextMsg::Oblique(s) => {
                self.mtext_apply_span_number("oblique", s);
                Task::none()
            }
            MTextMsg::Width(s) => {
                self.mtext_apply_span_number("width", s);
                Task::none()
            }
            MTextMsg::CharSpace(s) => {
                self.mtext_apply_span_number("tracking", s);
                Task::none()
            }
            MTextMsg::Undo => {
                self.mtext_undo();
                Task::none()
            }
            MTextMsg::Redo => {
                self.mtext_redo();
                Task::none()
            }
            MTextMsg::InsertField => {
                self.mtext_insert_field_open();
                Task::none()
            }
            MTextMsg::Stack => {
                self.mtext_stack_selection();
                Task::none()
            }
            MTextMsg::Script(superscript) => {
                self.mtext_script_selection(superscript);
                Task::none()
            }
            MTextMsg::ClearFormatting => {
                self.mtext_clear_formatting();
                Task::none()
            }
            MTextMsg::Insert(value) => {
                self.mtext_type(&value);
                Task::none()
            }
            MTextMsg::Menu(menu) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = if ed.menu == menu { None } else { menu };
                    ed.color_list_open = None;
                }
                Task::none()
            }
            MTextMsg::List(kind) => {
                self.mtext_list(kind);
                Task::none()
            }
            MTextMsg::Tab => {
                self.mtext_type("\t");
                Task::none()
            }
            MTextMsg::LineSpacingInput(value) => {
                self.mtext_line_spacing_input(value);
                Task::none()
            }
            MTextMsg::LineSpacingMode(exact) => {
                self.mtext_line_spacing_mode(exact);
                Task::none()
            }
            MTextMsg::MaskToggle => {
                self.mtext_mask_toggle();
                Task::none()
            }
            MTextMsg::MaskColor(color) => {
                self.mtext_mask_color(color);
                Task::none()
            }
            MTextMsg::MaskScale(value) => {
                self.mtext_mask_scale(value);
                Task::none()
            }
            MTextMsg::Direction(direction) => {
                self.mtext_direction(direction);
                Task::none()
            }
            MTextMsg::FractionOpen => {
                self.mtext_fraction_open();
                Task::none()
            }
            MTextMsg::FractionPart(part, value) => {
                self.mtext_fraction_part(part, value);
                Task::none()
            }
            MTextMsg::FractionKind(kind) => {
                self.mtext_fraction_kind(kind);
                Task::none()
            }
            MTextMsg::FractionInsert => {
                self.mtext_fraction_insert();
                Task::none()
            }
            MTextMsg::RectWidthField(value) => {
                self.mtext_rect_width_field(value);
                Task::none()
            }
            MTextMsg::HeightDrag(height) => {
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
            MTextMsg::BoxDrag(width) => {
                self.mtext_box_drag(width);
                Task::none()
            }
            MTextMsg::ContextOpen(at, offset) => {
                self.mtext_context_open(at, offset);
                Task::none()
            }
            MTextMsg::ContextGroup(group) => {
                if let Some(menu) = self.mtext_editor.as_mut().and_then(|ed| ed.context_menu.as_mut()) {
                    // Set, not toggled: the row sends it both on hover and on
                    // press, as the shared menu's submenus do.
                    menu.open = group;
                }
                Task::none()
            }
            MTextMsg::ContextClose => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.context_menu = None;
                    ed.smart_tag_open = false;
                }
                Task::none()
            }
            MTextMsg::ContextRun(command) => self.mtext_context_run(&command),
            MTextMsg::SmartTag(open) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.smart_tag_open = open;
                    ed.context_menu = None;
                }
                Task::none()
            }
            MTextMsg::PasteAs(mode, text) => {
                self.mtext_paste_as(&mode, text);
                Task::none()
            }
            MTextMsg::MenuPick(message) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = None;
                }
                self.update(*message)
            }
            MTextMsg::Rotation(value) => {
                self.mtext_rotation(value);
                Task::none()
            }
            MTextMsg::Annotative(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.record_undo();
                    ed.annotative = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ColumnMode(mode) => {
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
            MTextMsg::ColumnCount(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_count = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ColumnWidth(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_width = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ColumnGutter(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_gutter = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ColumnHeight(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.rect_height = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ColumnFlowReversed(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.column_flow_reversed = value;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ParagraphNumber(field, value) => {
                self.mtext_apply_paragraph_number(field, value);
                Task::none()
            }
            MTextMsg::FindText(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.find_text = value;
                }
                Task::none()
            }
            MTextMsg::ReplaceText(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.replace_text = value;
                }
                Task::none()
            }
            MTextMsg::FindNext => {
                self.mtext_find_next();
                Task::none()
            }
            MTextMsg::ReplaceNext => {
                self.mtext_replace_next();
                Task::none()
            }
            MTextMsg::ReplaceAll => {
                self.mtext_replace_all();
                Task::none()
            }
            MTextMsg::Justify(ap) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.record_undo();
                    ed.attachment = ap;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::Align(a) => {
                self.mtext_apply_align(a);
                Task::none()
            }
            MTextMsg::LineSpacing(f) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.record_undo();
                    ed.line_spacing = f;
                    ed.line_spacing_draft = None;
                }
                self.rebuild_mtext_preview();
                Task::none()
            }
            MTextMsg::ShowPreview(on) => {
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
            MTextMsg::SelStart(off) => {
                // A hit past the last glyph (an empty text's phantom line)
                // is the end of the text.
                let off = off.min(self.mtext_vis_count());
                // Count quick same-spot clicks: 1 = place caret, 2 = select the
                // word, 3 = select all.
                let now = Instant::now();
                let count = match self.mtext_ui.mtext_click_time {
                    Some(t)
                        if now.duration_since(t).as_millis() < 400
                            && off.abs_diff(self.mtext_ui.mtext_click_off) <= 1 =>
                    {
                        (self.mtext_ui.mtext_click_count + 1).min(3)
                    }
                    _ => 1,
                };
                self.mtext_ui.mtext_click_time = Some(now);
                self.mtext_ui.mtext_click_off = off;
                self.mtext_ui.mtext_click_count = count;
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
            MTextMsg::SelTo(off) => {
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
            MTextMsg::FieldSubmit => self.unfocus_widgets(),
            MTextMsg::SelEnd => {
                self.mtext_match_apply();
                Task::none()
            }
            MTextMsg::CaretMove(d) => {
                if self.tabs[self.active_tab]
                    .properties
                    .hatch_pattern_picker_open
                    || self.palettes.graphic_attributes.hatch_editor.is_some()
                {
                    return self.update(Message::Prop(PropMsg::HatchPatternNavigate(d as i8)));
                }
                self.mtext_caret_move(d, false);
                Task::none()
            }
            MTextMsg::CaretBlink => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.caret_blink_on = !ed.caret_blink_on;
                }
                Task::none()
            }
            MTextMsg::Ok => {
                let committed = self.mtext_commit();
                // A draft that could not be saved stays open with its message.
                if self.mtext_editor.is_some() {
                    return Task::none();
                }
                self.post_editor_closed(committed)
            }
            MTextMsg::Apply => {
                self.mtext_apply();
                Task::none()
            }
            MTextMsg::Cancel => {
                self.mtext_cancel();
                self.post_editor_closed(false)
            }
            MTextMsg::PasteClip(text) => {
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // CR/LF arrive as line breaks; MText keeps "\n", drop "\r".
                    let text = text.replace('\r', "");
                    match self.mtext_ui.mtext_clipboard.clone() {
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
            MTextMsg::ToolbarGrab => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.toolbar_dragging = true;
                    ed.toolbar_drag_last = None;
                }
                Task::none()
            }
            MTextMsg::ToolbarMove(p) => {
                if let Some(ed) = self.mtext_editor.as_mut().filter(|ed| ed.toolbar_dragging) {
                    if let Some(last) = ed.toolbar_drag_last {
                        ed.toolbar_offset += p - last;
                    }
                    ed.toolbar_drag_last = Some(p);
                }
                Task::none()
            }
            MTextMsg::ToolbarRelease => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.toolbar_dragging = false;
                    ed.toolbar_drag_last = None;
                }
                Task::none()
            }
        }
    }
}
