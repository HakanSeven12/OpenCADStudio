//! How the application handles the style windows' messages: text, multiline, multileader, table and point styles, visual styles, renames, imports and the annotation scale list.

use super::*;
use crate::ui::style::textstyle::TextStyleMsg;
use crate::ui::messages::StyleRenameMsg;
use crate::ui::style::style_manager::StyleImportMsg;
use crate::ui::style::mlstyle::MlMsg;
use crate::ui::style::mleaderstyle::MLeaderMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::messages::PointStyleMsg;
use crate::ui::window::visual_styles::VisualStylesMsg;
use crate::ui::style::scale_manager::ScaleRenameMsg;
use crate::ui::style::scale_manager::ScaleManagerMsg;

// ── text_style ──
// How the application handles `TextStyleMsg`, the messages of `crate::ui::style::textstyle`.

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
            TextStyleMsg::Toggle("usage_open") => {
                self.text_style_manager.textstyle_usage_open =
                    !self.text_style_manager.textstyle_usage_open;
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

// ── style_rename ──
// How the application handles `StyleRenameMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_style_rename(&mut self, msg: StyleRenameMsg) -> Task<Message> {
        match msg {
            // ── Shared inline rename (all style managers) ─────────────────
            StyleRenameMsg::Start(crate::app::StyleKind::Text, name)
                if self.active_modal == Some(super::super::ModalKind::TextStyle) =>
            {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Rename(name))
            }
            StyleRenameMsg::Start(kind, name) => {
                self.style_rename_start(kind, name);
                // Focus the freshly-shown rename field so the user can type
                // immediately after the double click.
                iced::widget::operation::focus(crate::ui::style::style_list::rename_input_id())
            }
            StyleRenameMsg::Edit(s) => {
                self.style_manager.style_rename_buf = s;
                Task::none()
            }
            StyleRenameMsg::Commit(kind) => {
                self.style_rename_commit(kind);
                Task::none()
            }
            StyleRenameMsg::Focus(focused) => {
                let typed = self
                    .style_manager.style_rename
                    .as_ref()
                    .is_some_and(|name| *name != self.style_manager.style_rename_buf);
                if typed && focused != Some(crate::ui::style::style_list::rename_input_id()) {
                    if let Some(kind) = self.style_manager.style_rename_kind {
                        self.style_rename_commit(kind);
                    }
                }
                Task::none()
            }
            StyleRenameMsg::Cancel => {
                self.style_rename_cancel();
                Task::none()
            }
        }
    }
}

// ── style_imports ──
// How the application handles `StyleImportMsg`, the messages of `crate::ui::style::style_manager`.

impl OpenCADStudio {
    pub(super) fn update_style_imports(&mut self, msg: StyleImportMsg) -> Task<Message> {
        match msg {
            StyleImportMsg::Pick(kind) => self.style_import_pick(kind),
            StyleImportMsg::File(kind, path) => self.style_import_file(kind, path),
            StyleImportMsg::Loaded(kind, result) => self.style_import_loaded(kind, result),
            StyleImportMsg::Toggle(name) => {
                self.style_import_toggle(&name);
                Task::none()
            }
            StyleImportMsg::Apply => {
                self.style_import_apply();
                Task::none()
            }
            StyleImportMsg::Confirm(overwrite) => {
                self.style_import_confirm(overwrite);
                Task::none()
            }
            StyleImportMsg::Cancel => {
                self.style_import_cancel();
                Task::none()
            }
        }
    }
}

// ── ml ──
// How the application handles `MlMsg`, the messages of `crate::ui::style::mlstyle`.

impl OpenCADStudio {
    pub(super) fn update_ml(&mut self, msg: MlMsg) -> Task<Message> {
        match msg {
            MlMsg::StyleDialogOpen => self.on_ml_style_dialog_open(),
            MlMsg::StyleDialogClose => {
                self.close_active_modal();
                Task::none()
            }
            MlMsg::StyleDialogSelect(name) => {
                self.stage_mlstyle_bufs();
                self.style_dialogs.mlstyle_selected = name;
                let i = self.active_tab;
                self.load_mlstyle_bufs(i);
                Task::none()
            }
            MlMsg::StyleDialogTab(tab) => {
                self.style_dialogs.mlstyle_tab = tab;
                Task::none()
            }
            MlMsg::StyleDialogCompare(name) => {
                self.style_dialogs.mlstyle_compare = name;
                Task::none()
            }
            MlMsg::StyleDialogSetCurrent => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                let name = self.style_dialogs.mlstyle_selected.clone();
                let exists = self.tabs[i]
                    .scene
                    .session.document
                    .objects
                    .values()
                    .any(|o| matches!(o, ObjectType::MLineStyle(s) if s.name == name));
                if exists {
                    // Staged: persists on Apply.
                    self.tabs[i].scene.session.document.header.multiline_style = name.clone();
                    self.command_line
                        .push_output(crate::tf!("Current multiline style: {}", name).as_ref());
                }
                Task::none()
            }
            MlMsg::StyleApply => {
                self.stage_mlstyle_bufs();
                self.style_stage_commit();
                Task::none()
            }
            MlMsg::StyleDialogNew => self.style_new(crate::app::StyleKind::MLine),
            MlMsg::StyleDialogCopy => self.style_copy(crate::app::StyleKind::MLine),
            MlMsg::StyleDialogDelete => {
                self.style_delete(crate::app::StyleKind::MLine);
                Task::none()
            }
            MlMsg::StyleEdit { field, value } => {
                self.mline_style_dialog.set_field(field, value);
                self.stage_mlstyle_bufs();
                Task::none()
            }
            MlMsg::StyleToggle(field) => {
                let i = self.active_tab;
                if let Some(style) = self.mlstyle_mut(i) {
                    match field {
                        "fill" => style.flags.fill_on = !style.flags.fill_on,
                        "joints" => style.flags.display_joints = !style.flags.display_joints,
                        "start_square" => {
                            style.flags.start_square_cap = !style.flags.start_square_cap
                        }
                        "start_inner" => {
                            style.flags.start_inner_arcs_cap = !style.flags.start_inner_arcs_cap
                        }
                        "start_round" => style.flags.start_round_cap = !style.flags.start_round_cap,
                        "end_square" => style.flags.end_square_cap = !style.flags.end_square_cap,
                        "end_inner" => {
                            style.flags.end_inner_arcs_cap = !style.flags.end_inner_arcs_cap
                        }
                        "end_round" => style.flags.end_round_cap = !style.flags.end_round_cap,
                        _ => {}
                    }
                }
                Task::none()
            }
            MlMsg::StyleElementEdit {
                index,
                field,
                value,
            } => {
                self.mline_style_dialog.set_element(index, field, value);
                self.stage_mlstyle_bufs();
                Task::none()
            }
            MlMsg::StyleElementAdd => {
                let i = self.active_tab;
                if let Some(style) = self.mlstyle_mut(i) {
                    style
                        .elements
                        .push(document::objects::MLineStyleElement::default());
                }
                self.load_mlstyle_bufs(i);
                Task::none()
            }
            MlMsg::StyleElementDelete(index) => {
                let i = self.active_tab;
                if let Some(style) = self.mlstyle_mut(i) {
                    if style.elements.len() > 1 && index < style.elements.len() {
                        style.elements.remove(index);
                    }
                }
                self.load_mlstyle_bufs(i);
                Task::none()
            }
        }
    }
}

// ── m_leader ──
// How the application handles `MLeaderMsg`, the messages of `crate::ui::style::mleaderstyle`.

impl OpenCADStudio {
    pub(super) fn update_m_leader(&mut self, msg: MLeaderMsg) -> Task<Message> {
        match msg {
            MLeaderMsg::StyleDialogOpen => self.on_mleader_style_dialog_open(),
            MLeaderMsg::StyleEdit { field, value } => {
                self.mls_mark_dirty();
                self.on_mleader_style_edit(field, value)
            }
            MLeaderMsg::StyleToggle(field) => {
                self.mls_mark_dirty();
                self.on_mleader_style_toggle(field)
            }
            MLeaderMsg::ColorMore(field) => {
                self.mleader_style_dialog.toggle_color(field);
                Task::none()
            }
            MLeaderMsg::StyleSetEnum { field, value } => {
                self.mls_mark_dirty();
                self.on_mleader_style_set_enum(field, value)
            }
            MLeaderMsg::StyleLineWeightChanged(line_weight) => {
                self.mls_mark_dirty();
                self.mleader_style_dialog.mls_color_open = None;
                let i = self.active_tab;
                if let Some(s) = self.mleaderstyle_mut(i) {
                    s.line_weight = line_weight;
                }
                Task::none()
            }
            MLeaderMsg::StyleSetHandle { field, value } => {
                self.mls_mark_dirty();
                self.on_mleader_style_set_handle(field, value)
            }
        }
    }
}

// ── table_style ──
// How the application handles `TableStyleMsg`, the messages of `crate::ui::style::tablestyle`.

impl OpenCADStudio {
    pub(super) fn update_table_style(&mut self, msg: TableStyleMsg) -> Task<Message> {
        let Some(msg) = self.table_style_manager.edit(msg) else {
            return Task::none();
        };
        match msg {
            TableStyleMsg::DialogOpen => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                // The dialog opens on the current style.
                let document = &self.tabs[i].scene.session.document;
                let current = &document.header.current_table_style_name;
                let names: Vec<&String> = document
                    .objects
                    .values()
                    .filter_map(|o| match o {
                        ObjectType::TableStyle(s) => Some(&s.name),
                        _ => None,
                    })
                    .collect();
                self.table_style_manager.tablestyle_selected = names
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(current))
                    .or(names.first())
                    .map_or_else(|| "Standard".to_string(), |name| (*name).clone());
                self.table_style_manager.tablestyle_parent_table = false;
                self.table_style_dialog.ts_cards = Default::default();
                self.load_tablestyle_bufs(i);
                self.active_modal = Some(super::super::ModalKind::TableStyle);
                self.style_stage_begin();
                Task::none()
            }
            TableStyleMsg::DialogClose => {
                self.close_active_modal();
                Task::none()
            }
            TableStyleMsg::DialogSelect(name) => {
                self.stage_tablestyle_bufs();
                self.table_style_dialog.ts_cards = Default::default();
                self.table_style_manager.tablestyle_selected = name;
                let i = self.active_tab;
                self.load_tablestyle_bufs(i);
                Task::none()
            }
            TableStyleMsg::Edit { field, value } => {
                if field == "description" {
                    self.table_style_dialog.ts_description = value;
                    // Written at once like the other fields: picking another
                    // cell style reloads the buffers from the style.
                    self.stage_tablestyle_bufs();
                }
                Task::none()
            }
            TableStyleMsg::Apply => {
                self.stage_tablestyle_bufs();
                self.ts_settle_grids();
                self.style_stage_commit();
                Task::none()
            }
            TableStyleMsg::SetFlow(value) => {
                use document::objects::TableFlowDirection;
                let i = self.active_tab;
                if let Some(s) = self.tablestyle_mut(i) {
                    s.flow_direction = match value.as_str() {
                        "Up" => TableFlowDirection::Up,
                        _ => TableFlowDirection::Down,
                    };
                    s.sync_rows_from_cell_styles();
                }
                self.drop_table_style_pictures(i);
                Task::none()
            }
            TableStyleMsg::CellSelect(name) => {
                self.table_style_dialog.ts_cell = name;
                self.table_style_dialog.ts_color_open = None;
                let i = self.active_tab;
                self.load_tablestyle_bufs(i);
                Task::none()
            }
            TableStyleMsg::CellEdit { field, value } => {
                self.table_style_dialog.ts_color_open = None;
                self.on_table_cell_style_edit(field, value)
            }
            TableStyleMsg::TemplatePick => self.on_table_style_template_pick(),
            TableStyleMsg::TemplateRemove => self.on_table_style_template_remove(),
            TableStyleMsg::Toggle(field) => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                let name = self.table_style_manager.tablestyle_selected.clone();
                for obj in self.tabs[i].scene.session.document.objects.values_mut() {
                    if let ObjectType::TableStyle(s) = obj {
                        if s.name == name {
                            match field {
                                "title_sup" => s.title_suppressed = !s.title_suppressed,
                                "header_sup" => s.header_suppressed = !s.header_suppressed,
                                _ => {}
                            }
                        }
                    }
                }
                Task::none()
            }
            TableStyleMsg::ToggleAnnotative => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                let name = self.table_style_manager.tablestyle_selected.clone();
                for obj in self.tabs[i].scene.session.document.objects.values_mut() {
                    if let ObjectType::TableStyle(s) = obj {
                        if s.name == name {
                            s.annotative = !s.annotative;
                        }
                    }
                }
                Task::none()
            }
            TableStyleMsg::DialogNew => self.style_new(crate::app::StyleKind::Table),
            TableStyleMsg::DialogCopy => self.style_copy(crate::app::StyleKind::Table),
            TableStyleMsg::DialogDelete => {
                self.style_delete(crate::app::StyleKind::Table);
                Task::none()
            }
            TableStyleMsg::DialogSetCurrent => {
                // Staged: persists on Apply. The header field is the round-trip
                // source of truth ($CTABLESTYLE); the ribbon mirrors it.
                let i = self.active_tab;
                let name = self.table_style_manager.tablestyle_selected.clone();
                if self
                    .style_names(crate::app::StyleKind::Table)
                    .contains(&name)
                {
                    self.tabs[i].scene.session.document.header.current_table_style_name = name.clone();
                    self.ribbon.active_table_style = name.clone();
                    self.command_line
                        .push_output(crate::tf!("Current table style: {name}").as_ref());
                }
                Task::none()
            }
            // `TableStyleManager::edit` applied the rest.
            _ => Task::none(),
        }
    }
}

// ── point_style ──
// How the application handles `PointStyleMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_point_style(&mut self, msg: PointStyleMsg) -> Task<Message> {
        match msg {
            PointStyleMsg::SetMode(mode) => {
                self.point_ui.point_style_keys_active = true;
                self.set_point_mode_bits(!0, mode);
                Task::none()
            }
            PointStyleMsg::SizeRelative(relative) => {
                self.point_ui.point_size_relative = relative;
                Task::none()
            }
            PointStyleMsg::SizeInput(s) => {
                // The size field keeps the arrows until a cell is picked again.
                self.point_ui.point_style_keys_active = false;
                self.point_ui.point_size_buf = s;
                Task::none()
            }
            PointStyleMsg::ApplySize => {
                self.validate_point_size_input();
                Task::none()
            }
            PointStyleMsg::Ok => {
                if self.commit_point_style_dialog() {
                    self.close_active_modal();
                }
                Task::none()
            }
        }
    }
}

// ── visual_styles ──
// How the application handles `VisualStylesMsg`, the messages of `crate::ui::window::visual_styles`.

impl OpenCADStudio {
    pub(super) fn update_visual_styles(&mut self, msg: VisualStylesMsg) -> Task<Message> {
        match msg {
            VisualStylesMsg::CreaseInput(value) => {
                if let Some(crease) = &mut self.dialogs.visual_styles_crease {
                    *crease = value;
                }
                Task::none()
            }
            VisualStylesMsg::CreaseApply => {
                let Some(value) = self.dialogs.visual_styles_crease.clone() else {
                    return Task::none();
                };
                let task =
                    self.run_one_command_line(&format!("SETVAR VSEDGESMOOTH {}", value.trim()));
                // A refused value goes back to the one in force.
                self.dialogs.visual_styles_crease = Some(self.theme.model_space.edge_smooth.to_string());
                task
            }
            VisualStylesMsg::OccludedEdges(on) => {
                self.run_one_command_line(&format!("SETVAR VSOCCLUDEDEDGES {}", u8::from(on)))
            }
        }
    }
}

// ── scale_rename ──
// How the application handles `ScaleRenameMsg`, the messages of `crate::ui::style::scale_manager`.

impl OpenCADStudio {
    pub(super) fn update_scale_rename(&mut self, msg: ScaleRenameMsg) -> Task<Message> {
        match msg {
            ScaleRenameMsg::Start(name) => {
                // Double-click or Edit...: the card edits this scale.
                self.scale_list.scale_edit_adding = false;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_manager_multi = vec![name.clone()];
                self.load_scale_editor(&name);
                self.scale_list.scale_rename_buf = name.clone();
                self.scale_list.scale_rename = Some(name);
                iced::widget::operation::focus(crate::ui::style::scale_manager::rename_input_id())
            }
            ScaleRenameMsg::Edit(s) => {
                self.scale_list.scale_rename_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            ScaleRenameMsg::Commit => {
                let i = self.active_tab;
                // Refusals as the reference words them: a missing name, a
                // name another scale has, then a ratio that is not positive.
                {
                    let name = self.scale_list.scale_rename_buf.trim().to_string();
                    let old = self.scale_list.scale_rename.clone().unwrap_or_default();
                    let units_open = self.scale_list.scale_edit_adding || !self.scale_units_locked(i, &old);
                    // Each side of a scale is a factor: arithmetic, no unit name.
                    let number = |text: &str| scale_number(text).filter(|v| *v > 0.0);
                    let refusal = if name.is_empty() {
                        Some(
                            crate::t!("No name specified for this scale.  Please enter a name.")
                                .into_owned(),
                        )
                    } else if !name.eq_ignore_ascii_case(&old)
                        && self.tabs[i].scene.session.scale_paper_drawing(&name).is_some()
                    {
                        Some(crate::tf!("{} already exists.", name).into_owned())
                    } else if units_open
                        && (number(&self.scale_list.scale_manager_paper_buf).is_none()
                            || number(&self.scale_list.scale_manager_drawing_buf).is_none())
                    {
                        Some(crate::t!("Invalid scale number.").into_owned())
                    } else {
                        None
                    };
                    if refusal.is_some() {
                        self.scale_list.scale_edit_error = refusal;
                        return Task::none();
                    }
                    self.scale_list.scale_edit_error = None;
                    if !units_open {
                        // Locked units: the stored ratio stays.
                        let selected = self.scale_list.scale_manager_selected.clone();
                        self.load_scale_editor(&selected);
                        self.scale_list.scale_rename_buf = name;
                    }
                }
                if self.scale_list.scale_edit_adding {
                    // Add: a unique name and a positive ratio make the scale.
                    let name = self.scale_list.scale_rename_buf.trim().to_string();
                    let paper = scale_number(&self.scale_list.scale_manager_paper_buf);
                    let drawing = scale_number(&self.scale_list.scale_manager_drawing_buf);
                    let (Some(paper), Some(drawing)) = (paper, drawing) else {
                        return Task::none();
                    };
                    if name.is_empty()
                        || paper <= 0.0
                        || drawing <= 0.0
                        || self.tabs[i].scene.session.scale_paper_drawing(&name).is_some()
                    {
                        return Task::none();
                    }
                    if self.tabs[i].scene.add_scale(&name, paper, drawing) {
                        self.scale_stage_mark();
                        self.scale_list.scale_edit_adding = false;
                        self.scale_list.scale_rename = None;
                        self.scale_list.scale_manager_multi = vec![name.clone()];
                        self.load_scale_editor(&name);
                    }
                    return Task::none();
                }
                // Edit: the ratio first, then the name.
                self.scale_apply_current();
                if let Some(old) = self.scale_list.scale_rename.take() {
                    let new = self.scale_list.scale_rename_buf.trim().to_string();
                    if !new.is_empty() && !new.eq_ignore_ascii_case(&old) {
                        let (paper, drawing) = self.tabs[i]
                            .scene
                            .session.scale_paper_drawing(&old)
                            .unwrap_or((1.0, 1.0));
                        // Only fall back to add_scale for a built-in fallback (no
                        // real object); never for a real scale whose rename was
                        // rejected (name collision) — that would duplicate it.
                        let ok = self.tabs[i].scene.edit_scale(&old, &new, paper, drawing)
                            || (self.tabs[i].scene.session.scale_paper_drawing(&old).is_none()
                                && self.tabs[i].scene.add_scale(&new, paper, drawing));
                        if ok {
                            if self.tabs[i]
                                .scene
                                .session.document
                                .header
                                .current_annotation_scale
                                .eq_ignore_ascii_case(&old)
                            {
                                self.tabs[i].scene.session.document.header.current_annotation_scale =
                                    new.clone();
                            }
                            if self.scale_list.scale_manager_selected.eq_ignore_ascii_case(&old) {
                                self.load_scale_editor(&new);
                            }
                            self.scale_stage_mark();
                        }
                    }
                }
                Task::none()
            }
        }
    }
}

// ── scale_manager ──
// How the application handles `ScaleManagerMsg`, the messages of `crate::ui::style::scale_manager`.

impl OpenCADStudio {
    pub(super) fn update_scale_manager(&mut self, msg: ScaleManagerMsg) -> Task<Message> {
        match msg {
            ScaleManagerMsg::Open => {
                let i = self.active_tab;
                self.scale_list.scale_popup_open = false;
                // Snapshot so New / Copy / Delete / edits revert if closed
                // without Apply.
                self.scale_stage_begin();
                self.scale_list.scale_reset_asking = false;
                self.scale_list.scale_delete_asking = false;
                self.scale_list.scale_edit_adding = false;
                // Fallback scales are virtual (no real objects), so they can't
                // be edited or renamed. Materialise the standard set into real
                // staged objects so the manager behaves like a drawing with its
                // own list; the stage reverts them on close unless applied.
                if self.tabs[i].scene.ensure_real_scale_list() {
                    self.scale_stage_materialized();
                }
                self.scale_list.scale_rename = None;
                let cur = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_annotation_scale
                    .clone();
                // Select the current scale, or the first one if it isn't listed.
                if self.tabs[i].scene.session.scale_paper_drawing(&cur).is_some() {
                    self.load_scale_editor(&cur);
                } else if let Some((first, _, _)) =
                    self.tabs[i].scene.scale_list().into_iter().next()
                {
                    self.load_scale_editor(&first);
                }
                self.scale_list.scale_manager_multi = vec![self.scale_list.scale_manager_selected.clone()];
                self.active_modal = Some(crate::app::ModalKind::ScaleManager);
                Task::none()
            }
            ScaleManagerMsg::Select(name) => {
                // Ctrl toggles a row, Shift picks the run from the last
                // clicked row, a plain click picks the row alone.
                let i = self.active_tab;
                let order = self.tabs[i].scene.scale_names_in_list_order();
                let at = |n: &str| order.iter().position(|o| o.eq_ignore_ascii_case(n));
                let anchor = self.scale_list.scale_manager_selected.clone();
                if self.keys.shift_down && !anchor.is_empty() {
                    if let (Some(a), Some(b)) = (at(&anchor), at(&name)) {
                        let (a, b) = if a <= b { (a, b) } else { (b, a) };
                        self.scale_list.scale_manager_multi = order[a..=b].to_vec();
                    }
                    return Task::none();
                }
                if self.keys.ctrl_down {
                    if let Some(pos) = self
                        .scale_list.scale_manager_multi
                        .iter()
                        .position(|s| s.eq_ignore_ascii_case(&name))
                    {
                        self.scale_list.scale_manager_multi.remove(pos);
                        // Edit and Move act on the selected row: the last
                        // one still picked, not the one just dropped.
                        if let Some(last) = self.scale_list.scale_manager_multi.last().cloned() {
                            self.load_scale_editor(&last);
                        }
                        return Task::none();
                    }
                    self.scale_list.scale_manager_multi.push(name.clone());
                } else {
                    self.scale_list.scale_manager_multi = vec![name.clone()];
                }
                self.load_scale_editor(&name);
                Task::none()
            }
            ScaleManagerMsg::PaperBuf(s) => {
                if self.scale_card_units_locked() {
                    return Task::none();
                }
                self.scale_list.scale_manager_paper_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            ScaleManagerMsg::DrawingBuf(s) => {
                if self.scale_card_units_locked() {
                    return Task::none();
                }
                self.scale_list.scale_manager_drawing_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            ScaleManagerMsg::New => {
                // Add opens the card with a fresh name and 1 : 1; the scale
                // joins the list's end only when the card is applied.
                // The name starts empty as the reference's Add Scale does.
                self.scale_list.scale_edit_adding = true;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_rename_buf = String::new();
                self.scale_list.scale_rename = Some(String::new());
                self.scale_list.scale_manager_paper_buf = "1".into();
                self.scale_list.scale_manager_drawing_buf = "1".into();
                iced::widget::operation::focus(crate::ui::style::scale_manager::rename_input_id())
            }
            ScaleManagerMsg::Edit => {
                let name = self.scale_list.scale_manager_selected.clone();
                if name.is_empty() || self.scale_list.scale_manager_multi.len() > 1 {
                    return Task::none();
                }
                self.update(Message::ScaleRename(ScaleRenameMsg::Start(name)))
            }
            ScaleManagerMsg::EditCancel => {
                self.scale_list.scale_rename = None;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_edit_adding = false;
                let selected = self.scale_list.scale_manager_selected.clone();
                self.load_scale_editor(&selected);
                Task::none()
            }
            ScaleManagerMsg::Copy => {
                // Duplicate the selected scale under a unique name (staged).
                self.scale_apply_current();
                let i = self.active_tab;
                let sel = self.scale_list.scale_manager_selected.clone();
                if !sel.is_empty() {
                    let (paper, drawing) = self.tabs[i]
                        .scene
                        .session.scale_paper_drawing(&sel)
                        .unwrap_or((1.0, 1.0));
                    let name = self.unique_scale_name(&sel);
                    if self.tabs[i].scene.add_scale(&name, paper, drawing) {
                        self.load_scale_editor(&name);
                        self.scale_stage_mark();
                    }
                }
                Task::none()
            }
            ScaleManagerMsg::Move(step) => {
                if self.scale_list.scale_manager_multi.len() > 1 {
                    return Task::none();
                }
                let i = self.active_tab;
                let selected = self.scale_list.scale_manager_selected.clone();
                if self.tabs[i].scene.move_scale(&selected, step) {
                    self.scale_stage_mark();
                }
                Task::none()
            }
            ScaleManagerMsg::Reset => {
                self.scale_list.scale_reset_asking = true;
                Task::none()
            }
            ScaleManagerMsg::ResetChoice(choice) => {
                self.scale_list.scale_reset_asking = false;
                if choice < 3 {
                    // Reset takes effect at once, as the reference's does:
                    // the scales in use stay, the rest go, the chosen default
                    // list is added after them.
                    let i = self.active_tab;
                    let keep: Vec<String> = self.tabs[i]
                        .scene
                        .scale_names_in_list_order()
                        .into_iter()
                        .filter(|name| self.anno_scale_referenced(i, name))
                        .collect();
                    self.tabs[i]
                        .scene
                        .reset_scale_list_to(&keep, choice != 1, choice != 0);
                    self.scale_stage_mark();
                    self.scale_stage_commit();
                    let first = self.tabs[i]
                        .scene
                        .scale_names_in_list_order()
                        .into_iter()
                        .next();
                    if let Some(first) = first {
                        self.scale_list.scale_manager_multi = vec![first.clone()];
                        self.load_scale_editor(&first);
                    }
                }
                Task::none()
            }
            ScaleManagerMsg::Ok => {
                self.scale_stage_commit();
                self.close_active_modal();
                Task::none()
            }
            ScaleManagerMsg::Apply => {
                // Fold the editor into the selected scale, then commit the staged
                // transaction (this edit plus any New / Copy / Delete since open)
                // as one undo entry.
                self.scale_apply_current();
                self.scale_stage_commit();
                Task::none()
            }
            ScaleManagerMsg::Delete => {
                // Staged: reverted on close unless OK commits it. A scale in
                // use is never deleted; with some in use among the picked
                // ones the window asks before dropping the rest.
                let i = self.active_tab;
                let picked = self.scale_list.scale_manager_multi.clone();
                let used = picked
                    .iter()
                    .filter(|name| self.anno_scale_referenced(i, name))
                    .count();
                if picked.is_empty() || used == picked.len() {
                    return Task::none();
                }
                if used > 0 {
                    self.scale_list.scale_delete_asking = true;
                    return Task::none();
                }
                self.update(Message::ScaleManager(ScaleManagerMsg::DeleteChoice(true)))
            }
            ScaleManagerMsg::DeleteChoice(delete) => {
                self.scale_list.scale_delete_asking = false;
                if delete {
                    let i = self.active_tab;
                    let picked = std::mem::take(&mut self.scale_list.scale_manager_multi);
                    let unused: Vec<String> = picked
                        .into_iter()
                        .filter(|name| !self.anno_scale_referenced(i, name))
                        .collect();
                    let mut removed = false;
                    for name in &unused {
                        removed |= self.tabs[i].scene.remove_scale(name);
                    }
                    if removed {
                        self.scale_list.scale_manager_selected.clear();
                        self.scale_list.scale_manager_paper_buf.clear();
                        self.scale_list.scale_manager_drawing_buf.clear();
                        self.scale_stage_mark();
                    }
                }
                Task::none()
            }
            ScaleManagerMsg::SetCurrent => {
                // Set Current takes effect immediately, exactly like the scale
                // pill — it isn't part of the staged list transaction, so it is
                // never rolled back when the manager closes.
                let i = self.active_tab;
                let sel = self.scale_list.scale_manager_selected.clone();
                let previous = self.tabs[i].scene.displayed_annotation_scale_handle();
                if let Some(scale) = self.tabs[i].scene.set_annotation_scale_named(&sel) {
                    if self.anno_scale.annotation_auto_scale > 0 {
                        self.tabs[i].scene.add_annotation_scale_to_objects(
                            scale,
                            previous,
                            self.anno_scale.annotation_auto_scale as u8,
                        );
                    }
                    self.tabs[i].dirty = true;
                }
                Task::none()
            }
        }
    }
}

/// A typed side of a scale (paper or drawing units): a factor, so
/// arithmetic works (`=1/4`) and a unit name does not.
pub(super) fn scale_number(text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
        .ok()
        .filter(|value| value.is_finite())
}
