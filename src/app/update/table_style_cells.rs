//! The table style window's cell style cards (New Cell Style, Manage Cell
//! Styles), its Borders page (line properties applied to edge sets with
//! the border buttons) and the Format / Text style "…" windows.

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::style::mleaderstyle::{LoadDraft, ReloadAsk};
use crate::ui::style::tablestyle::{
    cell_style_label, sorted_cell_styles, CreateCell, ManageCells, TsCellMsg,
    BORDER_BUTTONS, OTHER_LINETYPE,
};
use crate::ui::style::textstyle::{name_notice, NameNotice};
use document::objects::{TableBorderType, TableStyle, TABLE_GRID_EDGES};
use iced::Task;

/// Why `name` cannot name a cell style of `style` (`except` is the one
/// being renamed). A shown name (Title, Header, Data) counts as taken.
fn cell_name_notice(style: &TableStyle, name: &str, except: Option<&str>) -> Option<NameNotice> {
    if name.trim().is_empty() {
        return Some(NameNotice::Empty);
    }
    name_notice(name, |typed| {
        style.cell_styles().any(|cell| {
            except.is_none_or(|except| !cell.name.eq_ignore_ascii_case(except))
                && (cell.name.eq_ignore_ascii_case(typed)
                    || cell_style_label(&cell.name).eq_ignore_ascii_case(typed)
                    || row_english_name(&cell.name).is_some_and(|n| n.eq_ignore_ascii_case(typed)))
        })
    })
}

fn row_english_name(name: &str) -> Option<&'static str> {
    match name {
        document::objects::TITLE_CELL_STYLE => Some("Title"),
        document::objects::HEADER_CELL_STYLE => Some("Header"),
        document::objects::DATA_CELL_STYLE => Some("Data"),
        _ => None,
    }
}

/// "Copy of <source>", then "Copy(2) of <source>"… until it is free.
fn copy_name(style: &TableStyle, source: &str) -> String {
    let shown = cell_style_label(source).into_owned();
    let mut name = crate::i18n::plain(crate::tr!("table-style-cells", "copy-of", name = shown.clone()));
    let mut n = 2;
    while cell_name_notice(style, &name, None).is_some() {
        name = crate::i18n::plain(crate::tr!(
            "table-style-cells",
            "copy-n-of",
            n = n,
            name = shown.clone()
        ));
        n += 1;
    }
    name
}

impl OpenCADStudio {
    fn ts_style(&self) -> Option<&TableStyle> {
        use document::objects::ObjectType;
        (self.tabs[self.active_tab]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::TableStyle(style) if style.name == self.table_style_manager.tablestyle_selected => {
                    Some(style)
                }
                _ => None,
            })).map(|b| &**b)
    }

    pub(super) fn on_table_style_cells(&mut self, message: TsCellMsg) -> Task<Message> {
        let i = self.active_tab;
        self.table_style_dialog.ts_color_open = None;
        let Some(message) = self.table_style_dialog.edit(message) else {
            return Task::none();
        };
        match message {
            TsCellMsg::CreateOpen => return self.ts_create_open(false),
            TsCellMsg::ManageNew => return self.ts_create_open(true),
            TsCellMsg::CreateOk => return self.ts_create_ok(),
            TsCellMsg::ManageOpen => return self.on_table_style_cells_manage_open(),
            TsCellMsg::RenameStart => {
                if let Some(manage) = self.table_style_dialog.ts_cards.manage.as_mut() {
                    if !document::objects::is_row_cell_style(&manage.selected) {
                        manage.rename = Some(manage.selected.clone());
                        return iced::widget::operation::focus(iced::widget::Id::new(
                            crate::ui::style::tablestyle::RENAME_ID,
                        ));
                    }
                }
            }
            TsCellMsg::RenameCommit => self.ts_rename_commit(),
            TsCellMsg::DeleteAnswer(yes) => self.ts_delete_answer(yes),
            TsCellMsg::ManageOk => return self.on_table_style_cells_manage_ok(i),
            TsCellMsg::ManageCancel => {
                if let Some(manage) = self.table_style_dialog.ts_cards.manage.take() {
                    if let Some(style) = self.tablestyle_mut(i) {
                        style.modern_overrides = manage.before;
                        style.sync_rows_from_cell_styles();
                    }
                    self.load_tablestyle_bufs(i);
                }
            }
            TsCellMsg::ManageHelp => self
                .command_line
                .push_info(crate::tr!("table-style-cells", "manage-help").as_str()),
            TsCellMsg::QuickRename => return self.on_table_style_cells_quick_rename(),
            TsCellMsg::QuickRenameText(value) => {
                if let Some(typed) = self.table_style_dialog.ts_cards.quick_rename.as_mut() {
                    *typed = value;
                }
            }
            TsCellMsg::QuickRenameCommit => return self.on_table_style_cells_quick_rename_commit(i),
            TsCellMsg::QuickDelete => {
                let name = self.table_style_dialog.ts_cell.clone();
                if !document::objects::is_row_cell_style(&name)
                    && !self.table_cell_style_in_use(i, &name)
                {
                    self.table_style_dialog.ts_cards.quick_rename = None;
                    self.table_style_dialog.ts_cards.quick_notice = None;
                    self.table_style_dialog.ts_cards.quick_delete = true;
                }
            }
            TsCellMsg::QuickDeleteAnswer(yes) => {
                let asked = std::mem::take(&mut self.table_style_dialog.ts_cards.quick_delete);
                if yes && asked {
                    let name = self.table_style_dialog.ts_cell.clone();
                    if let Some(next) = self.ts_delete_cell(&name) {
                        self.table_style_dialog.ts_cell = next;
                    }
                    self.load_tablestyle_bufs(i);
                }
            }
            TsCellMsg::FormatOpen => self.ts_format_open(),
            TsCellMsg::TextStyles => return self.ts_open_text_styles(),
            TsCellMsg::BorderLinetype(code) => {
                if code == OTHER_LINETYPE {
                    let name = self.ts_border_linetype_name();
                    self.table_style_dialog.ts_cards.linetype = Some(name);
                } else {
                    self.table_style_dialog.ts_border.linetype = code;
                }
            }
            TsCellMsg::BorderApply(index) => self.ts_border_apply(index as usize),
            TsCellMsg::LinetypeOk => {
                if let Some(name) = self.table_style_dialog.ts_cards.linetype.take() {
                    if let Some(code) = self.ts_linetype_code(&name) {
                        self.table_style_dialog.ts_border.linetype = code;
                    }
                }
            }
            // Load… lists the program's linetypes first; File… picks a
            // `.lin` file instead.
            TsCellMsg::LinetypeLoad => {
                let source = crate::io::linetypes::catalog_source();
                self.table_style_dialog.ts_cards.load = Some(LoadDraft {
                    file: String::new(),
                    dir: None,
                    entries: crate::io::linetypes::source_entries(&source),
                    source,
                    picked: Vec::new(),
                });
            }
            TsCellMsg::LoadFile => {
                return Task::perform(crate::io::pick_linetype_file_named(), |picked| {
                    Message::TableStyleCells(TsCellMsg::LoadFileChosen(picked))
                });
            }
            TsCellMsg::LoadFileChosen(Some(file)) => {
                if let Some(load) = self.table_style_dialog.ts_cards.load.as_mut() {
                    load.entries = crate::io::linetypes::source_entries(&file.source);
                    load.file = file.name;
                    load.source = file.source;
                    load.dir = file.dir;
                    load.picked.clear();
                }
            }
            TsCellMsg::LoadFileChosen(None) => {}
            // OK asks about the ticked linetypes the drawing already has,
            // one by one, before loading anything.
            TsCellMsg::LoadOk => {
                if let Some(load) = self.table_style_dialog.ts_cards.load.as_ref() {
                    match ReloadAsk::for_load(load, &self.tabs[i].scene.session.document) {
                        Some(ask) => self.table_style_dialog.ts_cards.reload_ask = Some(ask),
                        None => self.ts_finish_load(Vec::new()),
                    }
                }
            }
            TsCellMsg::ReloadAnswer(answer) => {
                if let Some(mut ask) = self.table_style_dialog.ts_cards.reload_ask.take() {
                    match ask.answer(answer) {
                        Some(Ok(reload)) => self.ts_finish_load(reload),
                        Some(Err(())) => self.table_style_dialog.ts_cards.load = None,
                        None => self.table_style_dialog.ts_cards.reload_ask = Some(ask),
                    }
                }
            }
            // `TableStyleDialog::edit` applied the rest.
            _ => {}
        }
        Task::none()
    }

    fn on_table_style_cells_manage_open(&mut self) -> Task<Message> {
        let Some(style) = self.ts_style() else {
            return Task::none();
        };
        self.table_style_dialog.ts_cards.manage = Some(ManageCells {
            before: style.modern_overrides.clone(),
            selected: self.table_style_dialog.ts_cell.clone(),
            rename: None,
            notice: None,
            delete_ask: false,
            in_use: false,
        });
        Task::none()
    }

    fn on_table_style_cells_manage_ok(&mut self, i: usize) -> Task<Message> {
        // A name being typed is committed first; a refused one
        // keeps the card open with its notice.
        self.ts_rename_commit();
        if self
            .table_style_dialog.ts_cards
            .manage
            .as_ref()
            .is_some_and(|manage| manage.notice.is_some())
        {
            return Task::none();
        }
        self.table_style_dialog.ts_cards.manage = None;
        let exists = self
            .ts_style()
            .is_some_and(|style| style.cell_style(&self.table_style_dialog.ts_cell).is_some());
        if !exists {
            self.table_style_dialog.ts_cell = document::objects::DATA_CELL_STYLE.to_string();
        }
        self.load_tablestyle_bufs(i);
        Task::none()
    }

    /// Rename / Delete under the cell style list act on the edited cell
    /// style in place: its row turns into a name field, or the question
    /// shows under the list.
    fn on_table_style_cells_quick_rename(&mut self) -> Task<Message> {
        if document::objects::is_row_cell_style(&self.table_style_dialog.ts_cell) {
            return Task::none();
        }
        self.table_style_dialog.ts_cards.quick_delete = false;
        self.table_style_dialog.ts_cards.quick_notice = None;
        let label = cell_style_label(&self.table_style_dialog.ts_cell).into_owned();
        self.table_style_dialog.ts_cards.quick_rename = Some(label);
        iced::widget::operation::focus(iced::widget::Id::new(
            crate::ui::style::tablestyle::QUICK_RENAME_ID,
        ))
    }

    fn on_table_style_cells_quick_rename_commit(&mut self, i: usize) -> Task<Message> {
        let Some(typed) = self.table_style_dialog.ts_cards.quick_rename.take() else {
            return Task::none();
        };
        let old = self.table_style_dialog.ts_cell.clone();
        match self.ts_rename_cell(&old, &typed) {
            Ok(Some(new_name)) => {
                self.table_style_dialog.ts_cards.quick_notice = None;
                self.table_style_dialog.ts_cell = new_name;
                self.load_tablestyle_bufs(i);
            }
            Ok(None) => self.table_style_dialog.ts_cards.quick_notice = None,
            Err(notice) => {
                // The name stays in the field with why it is refused.
                self.table_style_dialog.ts_cards.quick_notice = Some(notice);
                self.table_style_dialog.ts_cards.quick_rename = Some(typed);
            }
        }
        Task::none()
    }

    /// New Cell Style: named a copy of the selected cell style (the edited
    /// one, or Manage's selection), which it starts with.
    fn ts_create_open(&mut self, from_manage: bool) -> Task<Message> {
        let source = match (&self.table_style_dialog.ts_cards.manage, from_manage) {
            (Some(manage), true) => manage.selected.clone(),
            _ => self.table_style_dialog.ts_cell.clone(),
        };
        let Some(style) = self.ts_style() else {
            return Task::none();
        };
        let name = copy_name(style, &source);
        self.table_style_dialog.ts_cards.create = Some(CreateCell {
            name,
            start: source,
            notice: None,
            from_manage,
        });
        iced::widget::operation::focus(iced::widget::Id::new(
            crate::ui::style::tablestyle::CREATE_NAME_ID,
        ))
    }

    /// Continue: the cell style is made, or the name is refused.
    fn ts_create_ok(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(create) = self.table_style_dialog.ts_cards.create.clone() else {
            return Task::none();
        };
        let Some(style) = self.ts_style() else {
            return Task::none();
        };
        if let Some(notice) = cell_name_notice(style, &create.name, None) {
            if let Some(card) = self.table_style_dialog.ts_cards.create.as_mut() {
                card.notice = Some(notice);
            }
            return Task::none();
        }
        let name = create.name.trim().to_string();
        if let Some(style) = self.tablestyle_mut(i) {
            style.create_cell_style(&name, Some(&create.start));
            style.sync_rows_from_cell_styles();
        }
        self.table_style_dialog.ts_cards.create = None;
        match self.table_style_dialog.ts_cards.manage.as_mut().filter(|_| create.from_manage) {
            // Manage selects it; the edited cell style stays until OK.
            Some(manage) => manage.selected = name,
            None => {
                self.table_style_dialog.ts_cell = name;
                self.load_tablestyle_bufs(i);
            }
        }
        Task::none()
    }

    /// The inline rename ends: an empty name keeps the old one, a taken or
    /// unusable one is refused.
    fn ts_rename_commit(&mut self) {
        let Some((old, typed)) = self
            .table_style_dialog.ts_cards
            .manage
            .as_mut()
            .and_then(|m| m.rename.take().map(|typed| (m.selected.clone(), typed)))
        else {
            return;
        };
        match self.ts_rename_cell(&old, &typed) {
            Ok(Some(new_name)) => {
                if let Some(manage) = self.table_style_dialog.ts_cards.manage.as_mut() {
                    manage.selected = new_name;
                }
            }
            Ok(None) => {}
            Err(notice) => {
                if let Some(manage) = self.table_style_dialog.ts_cards.manage.as_mut() {
                    manage.notice = Some(notice);
                }
            }
        }
    }

    /// Renames a user cell style: an empty or unchanged name keeps the old
    /// one (`Ok(None)`), a taken or unusable one is refused. Tables keep
    /// their cells' style: they name it by number, not by name.
    fn ts_rename_cell(&mut self, old: &str, typed: &str) -> Result<Option<String>, NameNotice> {
        let i = self.active_tab;
        if typed.trim().is_empty() || typed.trim() == old {
            return Ok(None);
        }
        if let Some(notice) = self
            .ts_style()
            .and_then(|style| cell_name_notice(style, typed, Some(old)))
        {
            return Err(notice);
        }
        let new_name = typed.trim().to_string();
        let renamed = self
            .tablestyle_mut(i)
            .is_some_and(|style| style.rename_cell_style(old, &new_name));
        if !renamed {
            return Ok(None);
        }
        if self.table_style_dialog.ts_cell.eq_ignore_ascii_case(old) {
            self.table_style_dialog.ts_cell = new_name.clone();
        }
        Ok(Some(new_name))
    }

    /// Deletes a user cell style no table of the style uses; returns the
    /// cell style above it (below, for the first) to select.
    fn ts_delete_cell(&mut self, name: &str) -> Option<String> {
        let i = self.active_tab;
        if self.table_cell_style_in_use(i, name) {
            return None;
        }
        let above = self.ts_style().and_then(|style| {
            let list = sorted_cell_styles(style);
            let at = list
                .iter()
                .position(|cell| cell.name.eq_ignore_ascii_case(name))?;
            list.get(at.saturating_sub(1))
                .filter(|_| at > 0)
                .or_else(|| list.get(at + 1))
                .map(|cell| cell.name.clone())
        });
        let deleted = self.tablestyle_mut(i).is_some_and(|style| {
            let deleted = style.delete_cell_style(name);
            if deleted {
                style.sync_rows_from_cell_styles();
            }
            deleted
        });
        deleted.then_some(above).flatten()
    }

    /// Delete's question answered: a cell style a table of the style uses
    /// stays; otherwise it goes and the one above it is selected.
    fn ts_delete_answer(&mut self, yes: bool) {
        let Some(manage) = self.table_style_dialog.ts_cards.manage.as_mut() else {
            return;
        };
        let was_asked = std::mem::take(&mut manage.delete_ask);
        manage.in_use = false;
        if !yes || !was_asked {
            return;
        }
        let name = manage.selected.clone();
        if self.table_cell_style_in_use(self.active_tab, &name) {
            if let Some(manage) = self.table_style_dialog.ts_cards.manage.as_mut() {
                manage.in_use = true;
            }
            return;
        }
        if let Some(above) = self.ts_delete_cell(&name) {
            if let Some(manage) = self.table_style_dialog.ts_cards.manage.as_mut() {
                manage.selected = above;
            }
        }
    }

    /// A border button: the line properties go on its edges, which become
    /// visible; No Border hides every edge and keeps their properties.
    fn ts_border_apply(&mut self, index: usize) {
        let Some(&(_, mask)) = BORDER_BUTTONS.get(index) else {
            return;
        };
        let hide = index + 1 == BORDER_BUTTONS.len();
        self.table_style_dialog.ts_border.last = Some(index as u8);
        let border = self.table_style_dialog.ts_border.clone();
        let linetype = u64::from_str_radix(border.linetype.trim(), 16)
            .map(document::Handle::new)
            .ok()
            .filter(|handle| !handle.is_null())
            .unwrap_or_else(|| self.ts_by_block_linetype());
        let spacing = crate::entities::common::parse_prop(
            &border.spacing,
            crate::entities::common::PropKind::Length,
        )
        .filter(|v| *v > 0.0);
        self.edit_table_cell_style(|cell| {
            for edge in TABLE_GRID_EDGES.iter().copied().filter(|edge| mask & edge != 0) {
                let data = &mut cell.cell_style;
                if hide {
                    data.set_edge_hidden(edge, true);
                    continue;
                }
                let grid = data.grid_mut(edge);
                grid.line_type = linetype;
                grid.border.line_weight = document::types::LineWeight::from_value(border.line_weight);
                grid.border.color = border.color;
                grid.border.border_type = if border.double {
                    TableBorderType::Double
                } else {
                    TableBorderType::Single
                };
                if let Some(spacing) = spacing {
                    grid.border.double_line_spacing = spacing;
                }
                data.set_edge_hidden(edge, false);
            }
        });
    }

    /// The drawing's ByBlock linetype record: what a ByBlock edge names.
    fn ts_by_block_linetype(&self) -> document::Handle {
        self.tabs[self.active_tab]
            .scene
            .session.document
            .line_types
            .iter()
            .find(|lt| lt.name.eq_ignore_ascii_case("ByBlock"))
            .map_or(document::Handle::NULL, |lt| lt.handle)
    }

    /// Apply writes every edge of the edited table style's cell styles
    /// as the window shows it: an edge without a linetype names the
    /// ByBlock record, and an edge without a double line spacing gets a
    /// quarter of the data text height.
    pub(in crate::app) fn ts_settle_grids(&mut self) {
        let i = self.active_tab;
        let by_block = self.ts_by_block_linetype();
        let Some(style) = self.tablestyle_mut(i) else {
            return;
        };
        let data_height = style
            .cell_style(document::objects::DATA_CELL_STYLE)
            .map_or(style.data_row_style.text_height, |cell| {
                cell.cell_style.content_format.text_height
            });
        let mut changed = false;
        for (_, cell) in style.modern_overrides.iter_mut() {
            let data = &mut cell.cell_style;
            for edge in TABLE_GRID_EDGES {
                let missing = data.grid(edge).is_none();
                let grid = data.grid_mut(edge);
                if grid.line_type.is_null() && !by_block.is_null() {
                    grid.line_type = by_block;
                    changed = true;
                }
                if missing || grid.border.double_line_spacing == 0.0 {
                    grid.border.double_line_spacing = 0.25 * data_height;
                    changed = true;
                }
            }
        }
        if changed {
            style.sync_rows_from_cell_styles();
        }
    }

    /// The border linetype's name, for Select Linetype.
    fn ts_border_linetype_name(&self) -> String {
        let code = &self.table_style_dialog.ts_border.linetype;
        if code == "0" {
            return "ByBlock".into();
        }
        let handle = u64::from_str_radix(code, 16).unwrap_or(0);
        self.tabs[self.active_tab]
            .scene
            .session.document
            .line_types
            .iter()
            .find(|lt| lt.handle.value() == handle)
            .map_or_else(|| "ByBlock".into(), |lt| lt.name.clone())
    }

    /// A linetype name as the border linetype code.
    fn ts_linetype_code(&self, name: &str) -> Option<String> {
        if name.eq_ignore_ascii_case("ByBlock") {
            return Some("0".into());
        }
        self.tabs[self.active_tab]
            .scene
            .session.document
            .line_types
            .iter()
            .find(|lt| lt.name.eq_ignore_ascii_case(name))
            .map(|lt| format!("{:X}", lt.handle.value()))
    }

    /// Load Linetypes ends: the ticked linetypes the drawing lacks are
    /// added, `reload` are read again; Select Linetype keeps its choice.
    fn ts_finish_load(&mut self, reload: Vec<String>) {
        let Some(load) = self.table_style_dialog.ts_cards.load.take() else {
            return;
        };
        let doc = &mut self.tabs[self.active_tab].scene.session.document;
        crate::io::linetypes::populate_document_named(
            doc,
            &load.source,
            load.dir.as_deref(),
            &load.picked,
        );
        crate::io::linetypes::reload_document_named(doc, &load.source, load.dir.as_deref(), &reload);
    }

    /// Format "…": the Cell Data Format window on the cell style's data
    /// type and format; it returns here.
    fn ts_format_open(&mut self) {
        let Some(cell) = self
            .ts_style()
            .and_then(|style| style.cell_style(&self.table_style_dialog.ts_cell))
            .cloned()
        else {
            return;
        };
        let format = &cell.cell_style.content_format;
        let mut state = cell_format_state(format);
        state.preview = crate::app::commands::table_cells::format_preview(
            &self.tabs[self.active_tab].scene.session.document,
            &state,
        );
        self.table_edit_ui.table_cell_format = Some(state);
        self.table_style_dialog.ts_format_return = true;
        self.active_modal = Some(ModalKind::TableCellFormat);
        self.reset_modal_geometry();
    }

    /// The Cell Data Format window closes: OK (`state`) writes the data
    /// type and format into the cell style; the table style window comes
    /// back either way.
    pub(in crate::app) fn table_style_format_back(
        &mut self,
        state: Option<crate::ui::window::table_cell_dialog::CellFormatState>,
    ) {
        use crate::ui::window::table_cell_dialog::FORMAT_KINDS;
        self.table_style_dialog.ts_format_return = false;
        self.table_edit_ui.table_cell_format = None;
        if let Some(state) = state {
            let picture = state.picture();
            let category = FORMAT_KINDS[state.kind.min(8)];
            if let Some(&(_, data_type, unit_type)) = crate::entities::table::CELL_DATA_CATEGORIES
                .iter()
                .find(|(name, _, _)| *name == category)
            {
                self.edit_table_cell_style(|cell| {
                    let format = &mut cell.cell_style.content_format;
                    format.value_data_type = data_type;
                    format.value_unit_type = unit_type;
                    format.value_format_string = picture;
                });
            }
        }
        self.active_modal = Some(ModalKind::TableStyle);
        self.reset_modal_geometry();
    }

    /// Text style "…": the Text Style manager opens on the cell style's
    /// text style, made current, as a child of this window's transaction.
    fn ts_open_text_styles(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let name = self
            .ts_style()
            .and_then(|style| style.cell_style(&self.table_style_dialog.ts_cell))
            .map(|cell| cell.cell_style.content_format.text_style)
            .and_then(|handle| doc.text_styles.iter().find(|t| t.handle == handle))
            .map(|t| t.name.clone());
        if let Some(name) = name {
            self.tabs[i].scene.session.document.header.current_text_style_name = name;
            self.sync_ribbon_styles();
        }
        let parent = self.style_manager.style_stage.take();
        let task = self.on_text_style_dialog_open();
        self.style_manager.style_parent_stage = parent;
        self.table_style_dialog.ts_text_return = true;
        task
    }

    /// Back from the Text Style manager: the cell style takes the text
    /// style current when it closed.
    pub(in crate::app) fn table_style_back_from_text_styles(&mut self) {
        let i = self.active_tab;
        self.table_style_dialog.ts_text_return = false;
        self.style_stage_child_close();
        let doc = &self.tabs[i].scene.session.document;
        let current = &doc.header.current_text_style_name;
        let handle = doc
            .text_styles
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(current))
            .map(|t| t.handle);
        if let Some(handle) = handle {
            self.edit_table_cell_style(|cell| {
                cell.cell_style.content_format.text_style = handle;
            });
        }
        self.active_modal = Some(ModalKind::TableStyle);
        self.reset_modal_geometry();
    }
}

/// The Cell Data Format settings a cell style's data type and format read
/// as.
pub(in crate::app) fn cell_format_state(
    format: &document::objects::TableContentFormat,
) -> crate::ui::window::table_cell_dialog::CellFormatState {
    use crate::ui::window::table_cell_dialog::{CellFormatState, FORMAT_KINDS};
    let category =
        crate::entities::table::cell_data_category(format.value_data_type, format.value_unit_type);
    let kind = FORMAT_KINDS
        .iter()
        .position(|name| *name == category)
        .unwrap_or(4);
    let mut state = CellFormatState {
        kind,
        unit: 0,
        precision: if matches!(kind, 1 | 5) { 3 } else { 0 },
        symbol: crate::entities::field::os_currency_symbol(),
        append: kind == 5,
        negative_parens: false,
        separator: 0,
        axes: [true; 3],
        date: String::new(),
        sample: None,
        preview: String::new(),
        conversion: "1".into(),
        prefix: String::new(),
        suffix: String::new(),
        decimal: 0,
        thousands: 0,
        zeros: 0,
    };
    state.read_picture(&format.value_format_string);
    state
}
