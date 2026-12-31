//! How the application handles `MTextMsg`, the messages of the MTEXT editor (`crate::ui::messages`).

use super::*;
use crate::ui::properties::PropMsg;
use crate::ui::messages::MTextMsg;

impl OpenCADStudio {
    pub(super) fn update_mtext(&mut self, msg: MTextMsg) -> Task<Message> {
        match msg {
            MTextMsg::Fmt(kind) => self.mtext_apply_fmt(kind),
            MTextMsg::Height(s) => self.mtext_apply_span_number("height", s),
            MTextMsg::ColorChanged(color) => self.mtext_apply_color(color),
            MTextMsg::ColorPickerToggle(list) => return self.on_m_text_color_picker_toggle(list),
            MTextMsg::Style(s) => self.mtext_pick_style(s),
            MTextMsg::FontPicker(event) => return self.on_m_text_font_picker(event),
            MTextMsg::ResetToStyle(field) => self.mtext_reset_to_style(field),
            MTextMsg::NewStyleOpen => return self.mtext_new_style_open(),
            MTextMsg::NewStyleName(name) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.new_style_name = name;
                }
            }
            MTextMsg::NewStyleCreate => return self.on_m_text_new_style_create(),
            MTextMsg::UpdateStyleFromSelection => self.mtext_style_from_selection(None),
            MTextMsg::StyleManager => return self.on_m_text_style_manager(),
            MTextMsg::Oblique(s) => self.mtext_apply_span_number("oblique", s),
            MTextMsg::Width(s) => self.mtext_apply_span_number("width", s),
            MTextMsg::CharSpace(s) => self.mtext_apply_span_number("tracking", s),
            MTextMsg::Stack => self.mtext_stack_selection(),
            MTextMsg::Script(superscript) => self.mtext_script_selection(superscript),
            MTextMsg::ClearFormatting => self.mtext_clear_formatting(),
            MTextMsg::List(kind) => self.mtext_list(kind),
            MTextMsg::LineSpacingInput(value) => self.mtext_line_spacing_input(value),
            MTextMsg::LineSpacingMode(exact) => self.mtext_line_spacing_mode(exact),
            MTextMsg::MaskToggle => self.mtext_mask_toggle(),
            MTextMsg::MaskColor(color) => self.mtext_mask_color(color),
            MTextMsg::MaskScale(value) => self.mtext_mask_scale(value),
            MTextMsg::Direction(direction) => self.mtext_direction(direction),
            MTextMsg::RectWidthField(value) => self.mtext_rect_width_field(value),
            MTextMsg::HeightDrag(height) => return self.on_m_text_height_drag(height),
            MTextMsg::BoxDrag(width) => self.mtext_box_drag(width),
            MTextMsg::Rotation(value) => self.mtext_rotation(value),
            MTextMsg::Annotative(value) => return self.on_m_text_annotative(value),
            MTextMsg::ColumnMode(mode) => return self.on_m_text_column_mode(mode),
            MTextMsg::ColumnCount(value) => return self.on_m_text_column_count(value),
            MTextMsg::ColumnWidth(value) => return self.on_m_text_column_width(value),
            MTextMsg::ColumnGutter(value) => return self.on_m_text_column_gutter(value),
            MTextMsg::ColumnHeight(value) => return self.on_m_text_column_height(value),
            MTextMsg::ColumnFlowReversed(value) => return self.on_m_text_column_flow_reversed(value),
            MTextMsg::ParagraphNumber(field, value) => self.mtext_apply_paragraph_number(field, value),
            MTextMsg::Justify(ap) => return self.on_m_text_justify(ap),
            MTextMsg::Align(a) => self.mtext_apply_align(a),
            MTextMsg::LineSpacing(f) => return self.on_m_text_line_spacing(f),
            MTextMsg::Edit(action) => return self.on_m_text_edit(action),
            MTextMsg::Import(path) => return self.mtext_import(&path),
            MTextMsg::ImportRead(opened, read) => self.finish_mtext_import(opened, read),
            MTextMsg::Undo => self.mtext_undo(),
            MTextMsg::Redo => self.mtext_redo(),
            MTextMsg::InsertField => self.mtext_insert_field_open(),
            MTextMsg::Insert(value) => self.mtext_type(&value),
            MTextMsg::Menu(menu) => return self.on_m_text_menu(menu),
            MTextMsg::Tab => self.mtext_type("\t"),
            MTextMsg::FractionOpen => self.mtext_fraction_open(),
            MTextMsg::FractionPart(part, value) => self.mtext_fraction_part(part, value),
            MTextMsg::FractionKind(kind) => self.mtext_fraction_kind(kind),
            MTextMsg::FractionInsert => self.mtext_fraction_insert(),
            MTextMsg::ContextOpen(at, offset) => self.mtext_context_open(at, offset),
            MTextMsg::ContextGroup(group) => return self.on_m_text_context_group(group),
            MTextMsg::ContextClose => return self.on_m_text_context_close(),
            MTextMsg::ContextRun(command) => return self.mtext_context_run(&command),
            MTextMsg::SmartTag(open) => return self.on_m_text_smart_tag(open),
            MTextMsg::PasteAs(mode, text) => self.mtext_paste_as(&mode, text),
            MTextMsg::MenuPick(message) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.menu = None;
                }
                return self.update(*message);
            }
            MTextMsg::FindText(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.find_text = value;
                }
            }
            MTextMsg::ReplaceText(value) => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.replace_text = value;
                }
            }
            MTextMsg::FindNext => self.mtext_find_next(),
            MTextMsg::ReplaceNext => self.mtext_replace_next(),
            MTextMsg::ReplaceAll => self.mtext_replace_all(),
            MTextMsg::ShowPreview(on) => return self.on_m_text_show_preview(on),
            MTextMsg::SelStart(off) => return self.on_m_text_sel_start(off),
            MTextMsg::SelTo(off) => return self.on_m_text_sel_to(off),
            MTextMsg::FieldSubmit => return self.unfocus_widgets(),
            MTextMsg::SelEnd => self.mtext_match_apply(),
            MTextMsg::CaretMove(d) => return self.on_m_text_caret_move(d),
            MTextMsg::CaretBlink => {
                if let Some(ed) = self.mtext_editor.as_mut() {
                    ed.caret_blink_on = !ed.caret_blink_on;
                }
            }
            MTextMsg::Ok => return self.on_m_text_ok(),
            MTextMsg::Apply => self.mtext_apply(),
            MTextMsg::Cancel => {
                self.mtext_cancel();
                return self.post_editor_closed(false);
            }
            MTextMsg::PasteClip(text) => return self.on_m_text_paste_clip(text),
            MTextMsg::ToolbarGrab => return self.on_m_text_toolbar_grab(),
            MTextMsg::ToolbarMove(p) => return self.on_m_text_toolbar_move(p),
            MTextMsg::ToolbarRelease => return self.on_m_text_toolbar_release(),
        }
        Task::none()
    }

    /// Text-area edit action from the multi-line editor widget.
    fn on_m_text_edit(&mut self, action: iced::widget::text_editor::Action) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.content.perform(action);
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    /// Open / close one of the MText colour lists.
    fn on_m_text_color_picker_toggle(
        &mut self,
        list: crate::ui::messages::MTextColorList,
    ) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.menu = None;
            ed.color_list_open = (ed.color_list_open != Some(list)).then_some(list);
        }
        Task::none()
    }

    /// Style menu: make the new style from the selection.
    fn on_m_text_new_style_create(&mut self) -> Task<Message> {
        let name = self
            .mtext_editor
            .as_ref()
            .map(|ed| ed.new_style_name.clone());
        if let Some(name) = name {
            self.mtext_style_from_selection(Some(name));
        }
        Task::none()
    }

    /// Open a toolbar menu, or close it (`None`, or its own trigger again).
    fn on_m_text_menu(&mut self, menu: Option<crate::ui::messages::EditorMenu>) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.menu = if ed.menu == menu { None } else { menu };
            ed.color_list_open = None;
        }
        Task::none()
    }

    /// Open (or close) a submenu of the editor's right-click menu.
    fn on_m_text_context_group(
        &mut self,
        group: Option<crate::ui::messages::ContextGroup>,
    ) -> Task<Message> {
        if let Some(menu) = self.mtext_editor.as_mut().and_then(|ed| ed.context_menu.as_mut()) {
            // Set, not toggled: the row sends it both on hover and on
            // press, as the shared menu's submenus do.
            menu.open = group;
        }
        Task::none()
    }

    /// Close the editor's right-click menu and the tag menu.
    fn on_m_text_context_close(&mut self) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.context_menu = None;
            ed.smart_tag_open = false;
        }
        Task::none()
    }

    /// Open or close the menu of the tag under the text.
    fn on_m_text_smart_tag(&mut self, open: bool) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.smart_tag_open = open;
            ed.context_menu = None;
        }
        Task::none()
    }

    /// Per-object annotation flag edited from the text toolbar.
    fn on_m_text_annotative(&mut self, value: bool) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.record_undo();
            ed.annotative = value;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    fn on_m_text_column_count(&mut self, value: String) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.column_count = value;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    fn on_m_text_column_width(&mut self, value: String) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.column_width = value;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    fn on_m_text_column_gutter(&mut self, value: String) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.column_gutter = value;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    fn on_m_text_column_height(&mut self, value: String) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.rect_height = value;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    fn on_m_text_column_flow_reversed(&mut self, value: bool) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.column_flow_reversed = value;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    /// Toolbar justification / attachment-point change.
    fn on_m_text_justify(
        &mut self,
        ap: document::entities::mtext::AttachmentPoint,
    ) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.record_undo();
            ed.attachment = ap;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    /// Toolbar line-spacing change.
    fn on_m_text_line_spacing(&mut self, f: f64) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.record_undo();
            ed.line_spacing = f;
            ed.line_spacing_draft = None;
        }
        self.rebuild_mtext_preview();
        Task::none()
    }

    /// Extend the preview selection to the given visible-character offset.
    fn on_m_text_sel_to(&mut self, off: usize) -> Task<Message> {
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

    /// Move the preview caret by N visible characters.
    fn on_m_text_caret_move(&mut self, d: i32) -> Task<Message> {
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

    /// Commit the editor: create or update the MText entity.
    fn on_m_text_ok(&mut self) -> Task<Message> {
        let committed = self.mtext_commit();
        // A draft that could not be saved stays open with its message.
        if self.mtext_editor.is_some() {
            return Task::none();
        }
        self.post_editor_closed(committed)
    }

    fn on_m_text_toolbar_grab(&mut self) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.toolbar_dragging = true;
            ed.toolbar_drag_last = None;
        }
        Task::none()
    }

    fn on_m_text_toolbar_move(&mut self, p: iced::Point) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut().filter(|ed| ed.toolbar_dragging) {
            if let Some(last) = ed.toolbar_drag_last {
                ed.toolbar_offset += p - last;
            }
            ed.toolbar_drag_last = Some(p);
        }
        Task::none()
    }

    fn on_m_text_toolbar_release(&mut self) -> Task<Message> {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.toolbar_dragging = false;
            ed.toolbar_drag_last = None;
        }
        Task::none()
    }

    /// The toolbar font picker: open, search or pick.
    fn on_m_text_font_picker(
        &mut self,
        event: crate::ui::font_picker::FontPickerEvent,
    ) -> Task<Message> {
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

    /// Style menu: open the Text Style Manager on the text's style.
    fn on_m_text_style_manager(&mut self) -> Task<Message> {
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

    fn on_m_text_height_drag(&mut self, height: Option<f64>) -> Task<Message> {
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

    /// Column layout controls.
    fn on_m_text_column_mode(&mut self, mode: String) -> Task<Message> {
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

    /// Switch the editor body between raw code input (`false`) and the
    /// rendered preview (`true`).
    fn on_m_text_show_preview(&mut self, on: bool) -> Task<Message> {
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

    /// Begin a preview text selection at the given visible-character offset.
    fn on_m_text_sel_start(&mut self, off: usize) -> Task<Message> {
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

    /// System-clipboard text read for the MText editor (`None` = empty/denied).
    fn on_m_text_paste_clip(&mut self, text: Option<String>) -> Task<Message> {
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
}
