use super::*;
use crate::ui::window::print_all::PrintMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::window::drafting_settings::DraftingMsg;
use crate::ui::window::annotation_data::DataLinkMsg;
pub use crate::ui::window::annotation_data::{DataLinkCsv, DataLinkRead};
use crate::ui::style::anno_object_scale::AnnoObjectMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::window::drawing_units::DrawingUnitsMsg;
use crate::ui::messages::ModelExchangeMsg;
use crate::ui::messages::FileImportMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["FILETAB", "LAYOUTTAB"]));

impl OpenCADStudio {
    pub(super) fn dispatch_display(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        match cmd {
            // View menu steps: move the view a quarter of its height that way.
            "PANLEFT" | "PANRIGHT" | "PANUP" | "PANDOWN" => {
                let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
                let step = self.tabs[i].scene.active_model_tile_bounds(vw, vh).height * 0.25;
                let (dx, dy) = match cmd {
                    "PANLEFT" => (step, 0.0),
                    "PANRIGHT" => (-step, 0.0),
                    "PANUP" => (0.0, step),
                    _ => (0.0, -step),
                };
                self.tabs[i].scene.remember_current_view();
                self.pan_active_view(i, dx, dy, iced::time::Instant::now());
            }

            // ── TABLE structure and cell editing ───────────────────────────────
            cmd if cmd.starts_with("TABLE ") => {
                let rest = cmd.trim_start_matches("TABLE").trim();
                #[derive(Clone)]
                enum TableAction {
                    Cell(usize, usize, String),
                    InsertRow(usize),
                    DeleteRow(usize),
                    InsertColumn(usize),
                    DeleteColumn(usize),
                    Merge(usize, usize, usize, usize),
                    Unmerge(usize, usize),
                    RowHeight(usize, f64),
                    ColumnWidth(usize, f64),
                    Lock(usize, usize, bool),
                    Block(usize, usize, String),
                    Formula(usize, usize, String),
                    Field(usize, usize, document::Handle),
                }
                let words: Vec<&str> = rest.split_whitespace().collect();
                let integer = |index: usize| {
                    words
                        .get(index)
                        .and_then(|value| value.parse::<usize>().ok())
                };
                let real =
                    |index: usize| words.get(index).and_then(|value| value.parse::<f64>().ok());
                let action = match words
                    .first()
                    .map(|word| word.to_ascii_uppercase())
                    .as_deref()
                {
                    Some("CELL") => {
                        let parts: Vec<&str> = rest.splitn(4, char::is_whitespace).collect();
                        match (integer(1), integer(2)) {
                            (Some(row), Some(column)) => Some(TableAction::Cell(
                                row,
                                column,
                                parts.get(3).copied().unwrap_or("").to_string(),
                            )),
                            _ => None,
                        }
                    }
                    Some("INSERTROW") => integer(1).map(TableAction::InsertRow),
                    Some("DELETEROW") => integer(1).map(TableAction::DeleteRow),
                    Some("INSERTCOLUMN") | Some("INSERTCOL") => {
                        integer(1).map(TableAction::InsertColumn)
                    }
                    Some("DELETECOLUMN") | Some("DELETECOL") => {
                        integer(1).map(TableAction::DeleteColumn)
                    }
                    Some("MERGE") => match (integer(1), integer(2), integer(3), integer(4)) {
                        (Some(r1), Some(c1), Some(r2), Some(c2)) => {
                            Some(TableAction::Merge(r1, c1, r2, c2))
                        }
                        _ => None,
                    },
                    Some("UNMERGE") => match (integer(1), integer(2)) {
                        (Some(row), Some(column)) => Some(TableAction::Unmerge(row, column)),
                        _ => None,
                    },
                    Some("ROWHEIGHT") => match (integer(1), real(2)) {
                        (Some(row), Some(height)) if height > 0.0 => {
                            Some(TableAction::RowHeight(row, height))
                        }
                        _ => None,
                    },
                    Some("COLUMNWIDTH") | Some("COLWIDTH") => match (integer(1), real(2)) {
                        (Some(column), Some(width)) if width > 0.0 => {
                            Some(TableAction::ColumnWidth(column, width))
                        }
                        _ => None,
                    },
                    Some("LOCK") => match (integer(1), integer(2), words.get(3)) {
                        (Some(row), Some(column), Some(value)) => Some(TableAction::Lock(
                            row,
                            column,
                            !value.eq_ignore_ascii_case("OFF"),
                        )),
                        _ => None,
                    },
                    Some("BLOCK") => {
                        let parts: Vec<&str> = rest.splitn(4, char::is_whitespace).collect();
                        match (integer(1), integer(2), parts.get(3)) {
                            (Some(row), Some(column), Some(name)) if !name.trim().is_empty() => {
                                Some(TableAction::Block(row, column, name.trim().to_string()))
                            }
                            _ => None,
                        }
                    }
                    Some("FORMULA") => {
                        let parts: Vec<&str> = rest.splitn(4, char::is_whitespace).collect();
                        match (integer(1), integer(2), parts.get(3)) {
                            (Some(row), Some(column), Some(expression))
                                if !expression.trim().is_empty() =>
                            {
                                Some(TableAction::Formula(
                                    row,
                                    column,
                                    expression.trim().to_string(),
                                ))
                            }
                            _ => None,
                        }
                    }
                    Some("FIELD") => match (integer(1), integer(2), words.get(3)) {
                        (Some(row), Some(column), Some(value)) => {
                            u64::from_str_radix(value.trim_start_matches("0x"), 16)
                                .ok()
                                .map(|handle| {
                                    TableAction::Field(row, column, document::Handle::new(handle))
                                })
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let Some(action) = action else {
                    self.command_line.push_info(
                        crate::t!("Usage: TABLE CELL | INSERTROW | DELETEROW | INSERTCOL | DELETECOL | MERGE | UNMERGE | ROWHEIGHT | COLWIDTH | LOCK | BLOCK | FORMULA | FIELD").as_ref(),
                    );
                    return Some(Task::none());
                };
                let selected_handles: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(handle, _)| *handle)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if selected_handles.is_empty() {
                    self.command_line
                        .push_error(crate::t!("TABLE: select a table first.").as_ref());
                    return Some(Task::none());
                }
                let block_handle = if let TableAction::Block(_, _, name) = &action {
                    self.tabs[i]
                        .scene
                        .session.document
                        .block_records
                        .iter()
                        .find(|record| record.name.eq_ignore_ascii_case(name))
                        .map(|record| record.handle)
                } else {
                    None
                };
                if matches!(action, TableAction::Block(_, _, _)) && block_handle.is_none() {
                    self.command_line
                        .push_error(crate::t!("TABLE: block definition not found.").as_ref());
                    return Some(Task::none());
                }
                if let TableAction::Field(_, _, field_handle) = &action {
                    if !self.tabs[i]
                        .scene
                        .session.document
                        .fields
                        .contains_key(field_handle)
                    {
                        self.command_line
                            .push_error(crate::t!("TABLE: field handle not found.").as_ref());
                        return Some(Task::none());
                    }
                }
                self.push_undo_snapshot(i, "TABLE EDIT");
                let mut changed = false;
                for handle in &selected_handles {
                    let Some(document::EntityType::Table(table)) =
                        self.tabs[i].scene.session.document.get_entity_mut(*handle)
                    else {
                        continue;
                    };
                    // `changed` tracks this table while the action runs.
                    let changed_before = std::mem::take(&mut changed);
                    match &action {
                        TableAction::Cell(row, column, text) => {
                            if let Some(cell) = table.cell_mut(*row, *column) {
                                use document::entities::table::CellStateFlags;
                                if !cell.state.intersects(
                                    CellStateFlags::CONTENT_LOCKED
                                        | CellStateFlags::CONTENT_READ_ONLY,
                                ) {
                                    cell.set_text(text);
                                    changed = true;
                                }
                            }
                        }
                        TableAction::InsertRow(row) if *row <= table.row_count() => {
                            let height = table
                                .rows
                                .get((*row).min(table.row_count().saturating_sub(1)))
                                .map(|row| row.height)
                                .unwrap_or(0.5);
                            table.insert_row(*row);
                            table.set_row_height(*row, height);
                            changed = true;
                        }
                        TableAction::DeleteRow(row)
                            if table.row_count() > 1 && *row < table.row_count() =>
                        {
                            table.remove_row(*row);
                            changed = true;
                        }
                        TableAction::InsertColumn(column) if *column <= table.column_count() => {
                            let width = table
                                .columns
                                .get((*column).min(table.column_count().saturating_sub(1)))
                                .map(|column| column.width)
                                .unwrap_or(2.0);
                            table.insert_column(*column, width);
                            changed = true;
                        }
                        TableAction::DeleteColumn(column)
                            if table.column_count() > 1 && *column < table.column_count() =>
                        {
                            table.remove_column(*column);
                            changed = true;
                        }
                        TableAction::Merge(r1, c1, r2, c2)
                            if *r1 < table.row_count()
                                && *r2 < table.row_count()
                                && *c1 < table.column_count()
                                && *c2 < table.column_count() =>
                        {
                            table.merge_cells(document::entities::table::CellRange::new(
                                (*r1).min(*r2),
                                (*c1).min(*c2),
                                (*r1).max(*r2),
                                (*c1).max(*c2),
                            ));
                            changed = true;
                        }
                        TableAction::Unmerge(row, column) => {
                            table.unmerge_cell(*row, *column);
                            changed = true;
                        }
                        TableAction::RowHeight(row, height) if *row < table.row_count() => {
                            table.set_row_height(*row, *height);
                            changed = true;
                        }
                        TableAction::ColumnWidth(column, width)
                            if *column < table.column_count() =>
                        {
                            table.set_column_width(*column, *width);
                            changed = true;
                        }
                        TableAction::Lock(row, column, locked) => {
                            if let Some(cell) = table.cell_mut(*row, *column) {
                                use document::entities::table::CellStateFlags;
                                cell.state.set(CellStateFlags::CONTENT_LOCKED, *locked);
                                cell.state.set(CellStateFlags::FORMAT_LOCKED, *locked);
                                changed = true;
                            }
                        }
                        TableAction::Block(row, column, _) => {
                            if let (Some(handle), Some(cell)) =
                                (block_handle, table.cell_mut(*row, *column))
                            {
                                use document::entities::table::{
                                    CellContent, CellStateFlags, CellType,
                                };
                                if !cell.state.intersects(
                                    CellStateFlags::CONTENT_LOCKED
                                        | CellStateFlags::CONTENT_READ_ONLY,
                                ) {
                                    cell.contents.clear();
                                    cell.contents.push(CellContent::block(handle));
                                    cell.cell_type = CellType::Block;
                                    changed = true;
                                }
                            }
                        }
                        TableAction::Formula(row, column, expression) => {
                            if let Some(cell) = table.cell_mut(*row, *column) {
                                use document::entities::table::CellStateFlags;
                                if !cell.state.intersects(
                                    CellStateFlags::CONTENT_LOCKED
                                        | CellStateFlags::CONTENT_READ_ONLY,
                                ) {
                                    let formula = if expression.starts_with('=') {
                                        expression.clone()
                                    } else {
                                        format!("={expression}")
                                    };
                                    cell.set_text(&formula);
                                    changed = true;
                                }
                            }
                        }
                        TableAction::Field(row, column, field_handle) => {
                            let mut attached = false;
                            if let Some(cell) = table.cell_mut(*row, *column) {
                                use document::entities::table::{
                                    CellContent, CellStateFlags, CellType,
                                };
                                if !cell.state.intersects(
                                    CellStateFlags::CONTENT_LOCKED
                                        | CellStateFlags::CONTENT_READ_ONLY,
                                ) {
                                    let mut content = CellContent::text("");
                                    content.field_handle = Some(*field_handle);
                                    cell.contents.clear();
                                    cell.contents.push(content);
                                    cell.cell_type = CellType::Text;
                                    attached = true;
                                }
                            }
                            if attached {
                                if !table.field_handles.contains(field_handle) {
                                    table.field_handles.push(*field_handle);
                                }
                                changed = true;
                            }
                        }
                        _ => {}
                    }
                    if changed {
                        // The stored picture no longer shows the cells: draw
                        // from them, and redraw the picture.
                        table.block_record_handle = None;
                        // The table's formulas follow their cells, as in a
                        // spreadsheet.
                        use crate::entities::table::TableLineEdit;
                        let line_edit = match &action {
                            TableAction::InsertRow(row) => {
                                Some(TableLineEdit::InsertRows { at: *row, count: 1 })
                            }
                            TableAction::DeleteRow(row) => Some(TableLineEdit::DeleteRows {
                                first: *row,
                                last: *row,
                            }),
                            TableAction::InsertColumn(column) => {
                                Some(TableLineEdit::InsertColumns {
                                    at: *column,
                                    count: 1,
                                })
                            }
                            TableAction::DeleteColumn(column) => {
                                Some(TableLineEdit::DeleteColumns {
                                    first: *column,
                                    last: *column,
                                })
                            }
                            _ => None,
                        };
                        if let Some(edit) = line_edit {
                            crate::entities::table::remap_table_formulas(
                                &mut self.tabs[i].scene.session.document,
                                *handle,
                                edit,
                            );
                        }
                    }
                    changed |= changed_before;
                }
                if changed {
                    self.invalidate_property_targets(i, &selected_handles);
                    self.tabs[i].dirty = true;
                    self.refresh_properties();
                    self.command_line
                        .push_output(crate::t!("TABLE: edit applied.").as_ref());
                } else {
                    self.command_line.push_error(
                        crate::t!("TABLE: row/column is out of range or the cell is locked.")
                            .as_ref(),
                    );
                }
            }

            // ── UCSICON — toggle UCS icon visibility on all viewports ────────────
            // UCSICON ON       — show UCS icon in all viewports
            // UCSICON OFF      — hide UCS icon in all viewports
            // UCSICON NOORIGIN — show icon but not at origin (show at corner)
            // UCSICON ORIGIN   — show icon at UCS origin
            cmd if cmd.starts_with("UCSICON ") => {
                let sub = cmd.split_whitespace().nth(1).unwrap_or("").to_uppercase();
                match sub.as_str() {
                    "ON" | "OFF" | "NOORIGIN" | "ORIGIN" => {
                        self.push_undo_snapshot(i, "UCSICON");
                        let visible = sub != "OFF";
                        let at_origin = sub == "ORIGIN";
                        // Update model-space icon flags.
                        self.prefs.show_ucs_icon = visible;
                        self.ribbon.set_ucs_icon(visible);
                        if sub == "NOORIGIN" || sub == "ORIGIN" {
                            self.prefs.ucs_icon_at_origin = at_origin;
                        }
                        self.tabs[i]
                            .scene
                            .session.set_active_vport_ucs_icon(self.prefs.show_ucs_icon, self.prefs.ucs_icon_at_origin);
                        let mut count = 0usize;
                        for entity in self.tabs[i].scene.session.document.entities_mut() {
                            if let document::EntityType::Viewport(vp) = entity {
                                vp.status.ucs_icon_visible = visible;
                                if sub == "NOORIGIN" || sub == "ORIGIN" {
                                    vp.status.ucs_icon_at_origin = at_origin;
                                }
                                count += 1;
                            }
                        }
                        self.tabs[i].dirty = true;
                        self.command_line.push_output(
                            crate::tf!("UCSICON {sub}: updated {count} viewport(s) + model space.")
                                .as_ref(),
                        );
                    }
                    "" | "TOGGLE" => {
                        // Bare UCSICON toggles visibility; the ribbon button
                        // sends TOGGLE instead of opening the prompt.
                        self.push_undo_snapshot(i, "UCSICON");
                        let visible = !self.prefs.show_ucs_icon;
                        self.prefs.show_ucs_icon = visible;
                        self.ribbon.set_ucs_icon(visible);
                        self.tabs[i]
                            .scene
                            .session.set_active_vport_ucs_icon(visible, self.prefs.ucs_icon_at_origin);
                        for entity in self.tabs[i].scene.session.document.entities_mut() {
                            if let document::EntityType::Viewport(vp) = entity {
                                vp.status.ucs_icon_visible = visible;
                            }
                        }
                        self.tabs[i].dirty = true;
                        let state = if visible { "ON" } else { "OFF" };
                        self.command_line
                            .push_output(crate::tf!("UCSICON {state}").as_ref());
                    }
                    _ => {
                        self.command_line.push_info(
                            crate::t!("Usage: UCSICON ON | OFF | NOORIGIN | ORIGIN").as_ref(),
                        );
                    }
                }
            }

            // ── LIMITS — drawing/grid boundary for the active space ─────────────
            "LIMITS" => {
                use crate::modules::view::limits::LimitsCommand;
                let (min, max) = self.tabs[i]
                    .scene
                    .current_drawing_limits()
                    .unwrap_or((glam::DVec2::ZERO, glam::DVec2::new(12.0, 9.0)));
                let command = LimitsCommand::new(min, max);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            "LIMITS ON" | "LIMITS OFF" => {
                let enabled = cmd.ends_with("ON");
                if self.tabs[i].scene.session.drawing_limit_check_enabled() != enabled {
                    self.push_undo_snapshot(i, "LIMITS");
                    self.tabs[i].scene.session.set_drawing_limit_check(enabled);
                    self.tabs[i].dirty = true;
                }
                self.command_line.push_output(
                    crate::t!(if enabled {
                        "Limits checking ON."
                    } else {
                        "Limits checking OFF."
                    })
                    .as_ref(),
                );
            }
            cmd if cmd.starts_with("LIMITS SET ") => {
                let tokens: Vec<&str> = cmd["LIMITS SET ".len()..].split_whitespace().collect();
                let values: Result<Vec<f64>, _> =
                    tokens.iter().map(|value| value.parse()).collect();
                let Ok(values) = values else {
                    self.command_line.push_error(
                        crate::t!("LIMITS: four numeric coordinates required.").as_ref(),
                    );
                    return Some(Task::none());
                };
                if tokens.len() != 4 || !values.iter().all(|value| value.is_finite()) {
                    self.command_line.push_error(
                        crate::t!("LIMITS: four finite numeric coordinates required.").as_ref(),
                    );
                } else {
                    let first = glam::DVec2::new(values[0], values[1]);
                    let opposite = glam::DVec2::new(values[2], values[3]);
                    let min = first.min(opposite);
                    let max = first.max(opposite);
                    if min.x == max.x || min.y == max.y {
                        self.command_line.push_error(
                            crate::t!("LIMITS: corners must define a non-zero area.").as_ref(),
                        );
                    } else {
                        self.push_undo_snapshot(i, "LIMITS");
                        self.tabs[i].scene.set_current_drawing_limits(min, max);
                        self.tabs[i].dirty = true;
                        self.command_line.push_output(
                            crate::tf!(
                                "Drawing limits: {:.4},{:.4} to {:.4},{:.4}.",
                                min.x,
                                min.y,
                                max.x,
                                max.y
                            )
                            .as_ref(),
                        );
                    }
                }
            }

            // ISOPLANE — cycle the isometric drafting axis pair (F5).
            "ISOPLANE" => {
                return Some(Task::done(Message::StatusBar(StatusBarMsg::CycleIsoPlane)));
            }
            cmd if cmd.starts_with("ISOPLANE ") => {
                let plane = match cmd.trim_start_matches("ISOPLANE").trim() {
                    "LEFT" | "L" => Some(crate::app::settings::IsoPlane::Left),
                    "TOP" | "T" => Some(crate::app::settings::IsoPlane::Top),
                    "RIGHT" | "R" => Some(crate::app::settings::IsoPlane::Right),
                    _ => None,
                };
                if let Some(plane) = plane {
                    return Some(Task::done(Message::StatusBar(StatusBarMsg::SetIsoPlane(plane))));
                }
                self.command_line
                    .push_error(crate::t!("ISOPLANE: expected Left, Top, or Right.").as_ref());
            }
            // ISODRAFT — enable or disable isometric drafting.
            "ISODRAFT" => {
                return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleIsometricDrafting)));
            }
            cmd if cmd.starts_with("ISODRAFT ") => {
                let requested = match cmd.trim_start_matches("ISODRAFT").trim() {
                    "1" | "ON" => Some(true),
                    "0" | "OFF" => Some(false),
                    _ => None,
                };
                match requested {
                    Some(value) if value != self.prefs.isometric_drafting => {
                        return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleIsometricDrafting)));
                    }
                    Some(_) => {}
                    None => self
                        .command_line
                        .push_error(crate::t!("ISODRAFT: expected On or Off.").as_ref()),
                }
            }

            // ── CLEANSCREEN — collapse the surrounding panels for a full canvas ──
            "CLEANSCREEN" | "CLEANSCREENON" | "CLEANSCREENOFF" => {
                let want = match cmd {
                    "CLEANSCREENON" => true,
                    "CLEANSCREENOFF" => false,
                    _ => !self.clean_screen,
                };
                if self.clean_screen != want {
                    return Some(Task::done(Message::Panels(PanelsMsg::ToggleCleanScreen)));
                }
                return Some(Task::none());
            }
            // ── TOOLBAR — the ribbon's panels as floating toolbars ──────────────
            // TOOLBAR lists them; TOOLBAR / -TOOLBAR <tab/panel | panel>
            // [Show|Hide|Left|Right|Float] shows one over the drawing, docks
            // it at a window side or puts it back (a bare name toggles it).
            // They stay while the ribbon is closed.
            cmd if cmd == "TOOLBAR"
                || cmd == "-TOOLBAR"
                || cmd.starts_with("TOOLBAR ")
                || cmd.starts_with("-TOOLBAR ") =>
            {
                let rest = cmd
                    .trim_start_matches('-')
                    .trim_start_matches("TOOLBAR")
                    .trim();
                if rest.is_empty() {
                    let list: Vec<String> = self
                        .ribbon
                        .toolbars()
                        .into_iter()
                        .map(|(module, title, shown)| {
                            format!("{}{module}/{title}", if shown { "● " } else { "  " })
                        })
                        .collect();
                    self.command_line
                        .push_output(&crate::tr!("toolbar", "list"));
                    for line in list {
                        self.command_line.push_output(&line);
                    }
                    return Some(Task::none());
                }
                let words: Vec<&str> = rest.split_whitespace().collect();
                let (name, action) = match words.last().map(|w| w.to_ascii_uppercase()) {
                    Some(last)
                        if words.len() > 1
                            && matches!(
                                last.as_str(),
                                "SHOW" | "S" | "HIDE" | "H" | "LEFT" | "L" | "RIGHT" | "R"
                                    | "FLOAT" | "F"
                            ) =>
                    {
                        (words[..words.len() - 1].join(" "), Some(last))
                    }
                    _ => (words.join(" "), None),
                };
                // A name with spaces may come quoted, as in a script.
                let name = name.trim_matches('"').to_string();
                match self.ribbon.find_toolbar(&name) {
                    Some((module, title)) => {
                        let shown = self
                            .ribbon
                            .toolbars()
                            .into_iter()
                            .any(|(m, t, shown)| m == module && t == title && shown);
                        let origin = self.toolbar_origin();
                        use crate::ui::ribbon::ToolbarEdge;
                        let changed = match action.as_deref().and_then(|a| a.chars().next()) {
                            Some('L') => {
                                self.ribbon.dock_toolbar(module, title, ToolbarEdge::Left)
                            }
                            Some('R') => {
                                self.ribbon.dock_toolbar(module, title, ToolbarEdge::Right)
                            }
                            // Show keeps a docked toolbar where it is.
                            Some('S') if shown => false,
                            Some('S' | 'F') => {
                                self.ribbon.show_toolbar(module, title, true, origin)
                            }
                            Some(_) => self.ribbon.show_toolbar(module, title, false, origin),
                            None => self.ribbon.show_toolbar(module, title, !shown, origin),
                        };
                        if changed {
                            self.save_config();
                        }
                    }
                    None => self.command_line.push_error(&crate::tr!(
                        "toolbar",
                        "not-found",
                        name = name.clone()
                    )),
                }
                return Some(Task::none());
            }
            // ── WSCURRENT — the workspace: Classic (menu bar and toolbars, no
            // ribbon) or Ribbon. Classic shows the Draw, Modify, Layers and
            // Properties toolbars when no toolbar is shown yet.
            cmd if cmd == "WSCURRENT" || cmd.starts_with("WSCURRENT ") => {
                let value = cmd
                    .trim_start_matches("WSCURRENT")
                    .trim()
                    .to_ascii_uppercase();
                match value.as_str() {
                    // The Toolbar and Ribbon layouts of Interface Settings.
                    "CLASSIC" | "C" => self.set_interface_layout(true),
                    "RIBBON" | "R" => self.set_interface_layout(false),
                    _ => {
                        let current = if self.prefs.ribbon_closed {
                            "Classic"
                        } else {
                            "Ribbon"
                        };
                        self.command_line.push_output(&crate::tr!(
                            "toolbar",
                            "workspace",
                            current = current
                        ));
                    }
                }
                return Some(Task::none());
            }
            // ── RIBBON / RIBBONCLOSE — show or hide the ribbon ───────────────────
            "RIBBON" | "RIBBONCLOSE" => {
                self.prefs.ribbon_closed = cmd == "RIBBONCLOSE";
                self.persist_settings_if_changed();
            }
            // ── COMMANDLINE / COMMANDLINEHIDE — show or hide the command line ──
            // Hidden, it still takes the typing; Dynamic Input shows the
            // prompt and what is typed at the cursor.
            "COMMANDLINE" | "COMMANDLINEHIDE" | "COMMANDLINETOGGLE" => {
                self.prefs.command_line_hidden = match cmd {
                    "COMMANDLINE" => false,
                    "COMMANDLINEHIDE" => true,
                    // Ctrl+9: one way or the other, as the command line stands.
                    _ => !self.prefs.command_line_hidden,
                };
                self.persist_settings_if_changed();
            }

            // ── XDATA — read/write extended entity data ──────────────────────────
            // XDATA LIST             — show all xdata records on selected entities
            // XDATA SET <app> <str>  — append a string xdata value for <app>
            // XDATA CLEAR            — remove all xdata from selected entities
            // XDATA CLEAR <app>      — remove xdata for a specific application
            "XDATA" => {
                use crate::command::SelectThenKeywordCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = SelectThenKeywordCommand::new(
                    "XDATA",
                    "XDATA  [List / Clear]  (SET <app> <value> by typing):",
                    vec![("List", "LIST", None), ("Clear", "CLEAR", None)],
                    has_sel,
                );
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("XDATA ") => {
                use document::xdata::{ExtendedDataRecord, XDataValue};
                let rest = cmd.trim_start_matches("XDATA").trim();
                let parts: Vec<&str> = rest.splitn(3, char::is_whitespace).collect();
                let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
                let selected_handles: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(h, _)| *h)
                    .collect();
                if selected_handles.is_empty() {
                    self.command_line
                        .push_error(crate::t!("XDATA: select entities first.").as_ref());
                } else {
                    match sub.as_str() {
                        "LIST" | "" => {
                            for sh in &selected_handles {
                                if let Some(entity) = self.tabs[i].scene.session.document.get_entity(*sh) {
                                    let xd = &entity.common().extended_data;
                                    if xd.is_empty() {
                                        self.command_line.push_output(
                                            crate::tf!("  {:x}: no xdata.", sh.value()).as_ref(),
                                        );
                                    } else {
                                        for rec in xd.records() {
                                            self.command_line.push_output(
                                                crate::tf!(
                                                    "  {:x} [{}]: {} value(s)",
                                                    sh.value(),
                                                    rec.application_name,
                                                    rec.values.len()
                                                )
                                                .as_ref(),
                                            );
                                            for v in &rec.values {
                                                self.command_line.push_output(
                                                    crate::tf!("    {:?}", v).as_ref(),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        "SET" => {
                            let app = parts.get(1).copied().unwrap_or("OpenCADStudio");
                            let val = parts.get(2).copied().unwrap_or("");
                            let editable: Vec<_> = selected_handles
                                .iter()
                                .copied()
                                .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                                .collect();
                            if editable.is_empty() {
                                self.command_line.push_error(
                                    crate::t!("XDATA: selected entities are on locked layers.")
                                        .as_ref(),
                                );
                                return Some(Task::none());
                            }
                            self.push_undo_snapshot(i, "XDATA SET");
                            for sh in &editable {
                                if let Some(entity) =
                                    self.tabs[i].scene.session.document.get_entity_mut(*sh)
                                {
                                    let mut rec = ExtendedDataRecord::new(app);
                                    rec.add_value(XDataValue::String(val.to_string()));
                                    entity.common_mut().extended_data.add_record(rec);
                                }
                            }
                            self.tabs[i].dirty = true;
                            self.command_line.push_output(
                                crate::tf!(
                                    "XDATA: set [{app}] = \"{val}\" on {} entity/entities.",
                                    editable.len()
                                )
                                .as_ref(),
                            );
                        }
                        "CLEAR" => {
                            let app_filter = parts.get(1).copied();
                            let editable: Vec<_> = selected_handles
                                .iter()
                                .copied()
                                .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                                .collect();
                            if editable.is_empty() {
                                self.command_line.push_error(
                                    crate::t!("XDATA: selected entities are on locked layers.")
                                        .as_ref(),
                                );
                                return Some(Task::none());
                            }
                            self.push_undo_snapshot(i, "XDATA CLEAR");
                            for sh in &editable {
                                if let Some(entity) =
                                    self.tabs[i].scene.session.document.get_entity_mut(*sh)
                                {
                                    let xd = &mut entity.common_mut().extended_data;
                                    if let Some(app) = app_filter {
                                        // Rebuild without the matching app.
                                        let kept: Vec<_> = xd
                                            .records()
                                            .iter()
                                            .filter(|r| r.application_name != app)
                                            .cloned()
                                            .collect();
                                        xd.clear();
                                        for r in kept {
                                            xd.add_record(r);
                                        }
                                    } else {
                                        xd.clear();
                                    }
                                }
                            }
                            self.tabs[i].dirty = true;
                            self.command_line
                                .push_output(crate::t!("XDATA: cleared.").as_ref());
                        }
                        _ => {
                            self.command_line.push_info(
                                crate::t!("Usage: XDATA LIST | SET <app> <value> | CLEAR [app]")
                                    .as_ref(),
                            );
                        }
                    }
                }
            }

            // STEPOUT [AP203|AP214|AP242] — export the drawing's 3D objects
            // to STEP, exact B-reps where they have one (AP214 by default).
            cmd if ["STEPOUT", "EXPORTSTEP", "STPOUT"]
                .contains(&cmd.split_whitespace().next().unwrap_or("")) =>
            {
                let keyword = cmd.split_whitespace().nth(1);
                match keyword.map(crate::io::step::parse_schema) {
                    None => self.step_schema = crate::io::step::Schema::Ap214,
                    Some(Some(schema)) => self.step_schema = schema,
                    Some(None) => {
                        let error = format!(
                            "unknown schema {} (AP203, AP214 or AP242)",
                            keyword.unwrap_or("")
                        );
                        self.command_line
                            .push_error(crate::tf!("STEPOUT: {error}").as_ref());
                        return Some(Task::none());
                    }
                }
                return Some(Task::done(Message::ModelExchange(ModelExchangeMsg::StepExport)));
            }

            // PUBLISH: the layouts of the drawing, each with its own page
            // setup, into one multi-page PDF or to the printer.
            "PRINTALL" | "PUBLISH" => {
                return Some(Task::done(Message::Print(PrintMsg::AllOpen)));
            }
            // A sheet list PUBLISH's step between two drawings.
            #[cfg(not(target_arch = "wasm32"))]
            crate::app::sheet_publish::NEXT_STEP => {
                return Some(self.sheet_publish_step());
            }
            // PRINTERS — what the system reports about printing, on the
            // command line: the default printer, every printer it lists (or
            // why it could not), and how a plot will reach them. The report
            // a user pastes into a bug report instead of a screenshot.
            "PRINTERS" => {
                for line in crate::output::print_to_printer::printer_report() {
                    self.command_line.push_output(&line);
                }
            }
            // PRINTERS <name> — what that printer reports about its sheets
            // and printable area (asks the driver; may take a moment for an
            // offline network queue).
            cmd if cmd.starts_with("PRINTERS ") => {
                let name = cmd["PRINTERS ".len()..].trim();
                for line in crate::output::print_to_printer::printer_media_report(name) {
                    self.command_line.push_output(&line);
                }
            }
            "EXPORT" => {
                // An image device left in the Plot dialog is not an export
                // format: EXPORT offers PDF, SVG and DWF (#3901).
                self.plot_ui.plot_dialog.file_image = false;
                return Some(Task::done(Message::Plot(PlotMsg::Export)));
            }
            // PREVIEW [path] — render the plot page to SVG through the plot
            // pipeline, including the plot style, and report its paper size and
            // scale before committing to paper.
            cmd if cmd == "PREVIEW"
                || cmd == "-PREVIEW"
                || cmd.starts_with("PREVIEW ")
                || cmd.starts_with("-PREVIEW ") =>
            {
                let rest = cmd
                    .trim_start_matches('-')
                    .trim_start_matches("PREVIEW")
                    .trim();
                let path = if rest.is_empty() {
                    std::env::temp_dir().join(format!("ocs-preview-{}.svg", std::process::id()))
                } else {
                    std::path::PathBuf::from(rest.trim_matches('"'))
                };
                match self.export_preview_svg(&path) {
                    Ok((pages, bytes, (width, height), scale, style)) => {
                        self.command_line.push_output(
                            crate::tf!(
                                "Preview: {}  {pages} page(s), {width:.1}×{height:.1} mm, \
                                 scale {scale:.4}, style {style}, {bytes} bytes",
                                path.display()
                            )
                            .as_ref(),
                        );
                    }
                    Err(error) => self.command_line.push_error(&error),
                }
                return Some(Task::none());
            }
            // PUBLISH <file.pdf> [sheets…] — batch publish without the dialog:
            // every named layout (or all paper layouts) into one multi-page
            // PDF, each sheet with its own page setup, with per-sheet status.
            cmd if cmd.starts_with("PUBLISH ") || cmd.starts_with("-PUBLISH ") => {
                let line = cmd.trim_start_matches('-');
                let rest = line
                    .split_once(char::is_whitespace)
                    .map(|(_, rest)| rest.trim())
                    .unwrap_or("");
                // PUBLISH <list.style_dialogs.dsd>: the sheets of a sheet list, from every
                // drawing it names.
                #[cfg(not(target_arch = "wasm32"))]
                if crate::io::dsd::is_sheet_list_path(rest) {
                    let path = std::path::PathBuf::from(rest.trim_matches('"'));
                    return Some(self.start_sheet_publish(&path));
                }
                let (path_text, sheet_text) = if let Some(stripped) = rest.strip_prefix('"') {
                    match stripped.split_once('"') {
                        Some((path, tail)) => (path, tail.trim()),
                        None => (stripped, ""),
                    }
                } else {
                    match rest.split_once(char::is_whitespace) {
                        Some((path, tail)) => (path, tail.trim()),
                        None => (rest, ""),
                    }
                };
                if path_text.is_empty() {
                    self.command_line
                        .push_info(crate::t!("Usage: PUBLISH <file.pdf> [sheet names…]").as_ref());
                    return Some(Task::none());
                }
                let available: Vec<String> = self.tabs[i]
                    .scene
                    .layout_names()
                    .into_iter()
                    .filter(|name| name != "Model")
                    .collect();
                let mut names: Vec<String> = Vec::new();
                if !sheet_text.is_empty() {
                    let requested: Vec<&str> = if sheet_text.contains(',') {
                        sheet_text.split(',').collect()
                    } else {
                        sheet_text.split_whitespace().collect()
                    };
                    for sheet in requested {
                        let sheet = sheet.trim().trim_matches('"').trim();
                        if sheet.is_empty() {
                            continue;
                        }
                        match available
                            .iter()
                            .find(|name| name.eq_ignore_ascii_case(sheet))
                        {
                            Some(name) => names.push(name.clone()),
                            None => {
                                self.command_line.push_error(
                                    crate::tf!(
                                        "PUBLISH: no layout named '{sheet}'. Layouts: {}",
                                        available.join(", ")
                                    )
                                    .as_ref(),
                                );
                                return Some(Task::none());
                            }
                        }
                    }
                } else {
                    names = available.clone();
                }
                let path = std::path::PathBuf::from(path_text);
                self.command_line.push_output(
                    crate::tf!("Publishing {} sheet(s) to {}", names.len(), path.display())
                        .as_ref(),
                );
                match self.export_pdf_layout_names(&path, &names) {
                    Ok((pages, bytes, sheets)) => {
                        for (name, (_, width, height)) in names.iter().zip(sheets.iter()) {
                            self.command_line.push_output(
                                crate::tf!("  {name}: {width:.1}×{height:.1} mm").as_ref(),
                            );
                        }
                        self.command_line.push_output(
                            crate::tf!(
                                "Published: {}  {pages} page(s), {bytes} bytes",
                                path.display()
                            )
                            .as_ref(),
                        );
                    }
                    Err(error) => {
                        self.command_line.push_error(&error);
                    }
                }
                return Some(Task::none());
            }
            cmd if cmd.starts_with("EXPORTPDF ") || cmd.starts_with("EXPORT ") => {
                let rest = cmd
                    .split_once(' ')
                    .map(|(_, rest)| rest.trim())
                    .unwrap_or("");
                let (path_text, all_layouts) = match rest.rsplit_once(char::is_whitespace) {
                    Some((head, tail)) if tail.eq_ignore_ascii_case("ALL") => (head.trim(), true),
                    _ => (rest, false),
                };
                let path_text = path_text.trim().trim_matches('"');
                if path_text.is_empty() {
                    self.command_line
                        .push_info(crate::t!("Usage: EXPORTPDF <file.pdf> [ALL]").as_ref());
                    return Some(Task::none());
                }
                let path = std::path::PathBuf::from(path_text);
                match self.export_pdf_direct(&path, all_layouts) {
                    Ok((pages, bytes, (width, height))) => {
                        self.command_line.push_output(
                            crate::tf!(
                                "Exported: {}  {pages} page(s), {bytes} bytes, {width:.1}×{height:.1} mm",
                                path.display()
                            )
                            .as_ref(),
                        );
                    }
                    Err(error) => {
                        self.command_line.push_error(&error);
                    }
                }
                return Some(Task::none());
            }
            "EXPORTPDF" => {
                self.plot_ui.plot_dialog.file_svg = false;
                self.plot_ui.plot_dialog.file_dwf = false;
                self.plot_ui.plot_dialog.file_image = false;
                return Some(Task::done(Message::Plot(PlotMsg::Export)));
            }
            // EXPORTDWF <file.dwf> [ALL] — the direct form of EXPORTPDF,
            // writing a DWF with one sheet for each page.
            cmd if cmd.starts_with("EXPORTDWF ") => {
                let rest = cmd
                    .split_once(' ')
                    .map(|(_, rest)| rest.trim())
                    .unwrap_or("");
                let (path_text, all_layouts) = match rest.rsplit_once(char::is_whitespace) {
                    Some((head, tail)) if tail.eq_ignore_ascii_case("ALL") => (head.trim(), true),
                    _ => (rest, false),
                };
                let path_text = path_text.trim().trim_matches('"');
                if path_text.is_empty() {
                    self.command_line
                        .push_info(crate::t!("Usage: EXPORTDWF <file.dwf> [ALL]").as_ref());
                    return Some(Task::none());
                }
                let path = std::path::PathBuf::from(path_text);
                match self.export_dwf_direct(&path, all_layouts) {
                    Ok((sheets, bytes, (width, height))) => {
                        self.command_line.push_output(&crate::tf!(
                            "Exported: {}  {sheets} sheet(s), {bytes} bytes, {width:.1}×{height:.1} mm",
                            path.display()
                        ));
                    }
                    Err(error) => {
                        self.command_line.push_error(&error);
                    }
                }
                return Some(Task::none());
            }
            // EXPORTDWF — the same direct export, with the save dialog
            // proposing `stem.dwf`.
            "EXPORTDWF" => {
                self.plot_ui.plot_dialog.to_file = true;
                return Some(Task::done(Message::Plot(PlotMsg::ExportDwf)));
            }
            // PLOTSTYLE — load or clear CTB/STB plot style table
            cmd if cmd == "PLOTSTYLE" || cmd.starts_with("PLOTSTYLE ") => {
                let sub = cmd
                    .split_once(' ')
                    .map(|(_, r)| r.trim().to_uppercase())
                    .unwrap_or_default();
                match sub.as_str() {
                    "CLEAR" | "NONE" => {
                        return Some(Task::done(Message::Plot(PlotMsg::StyleClear)));
                    }
                    "" | "LOAD" => {
                        let active = self
                            .plot_style_panel.active_plot_style
                            .as_ref()
                            .map(|t| crate::tf!("Active: {}", t.name).into_owned())
                            .unwrap_or_else(|| crate::t!("No plot style loaded.").into_owned());
                        self.command_line.push_info(&active);
                        return Some(Task::done(Message::Plot(PlotMsg::StyleLoad)));
                    }
                    "?" | "STATUS" => {
                        let msg = self
                            .plot_style_panel.active_plot_style
                            .as_ref()
                            .map(|t| {
                                crate::tf!(
                                    "Plot style: {}  ({} color overrides)",
                                    t.name,
                                    t.aci_entries.iter().filter(|e| e.color.is_some()).count()
                                )
                                .into_owned()
                            })
                            .unwrap_or_else(|| {
                                crate::t!("No plot style table loaded.").into_owned()
                            });
                        self.command_line.push_output(&msg);
                    }
                    _ => {
                        self.command_line.push_error(
                            crate::t!("Usage: PLOTSTYLE [LOAD | CLEAR | STATUS]").as_ref(),
                        );
                    }
                }
            }
            // TRANSPARENCY — raster images show transparent pixels (ON) or
            // draw every pixel in its colour (OFF).
            "TRANSPARENCY" => {
                let c = crate::modules::insert::image_transparency::TransparencyCommand::new();
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            "TRANSPARENCY MODE" | "TRANSPARENCY ON" | "TRANSPARENCY OFF" => {
                use document::entities::ImageDisplayFlags;
                let images: Vec<(document::Handle, bool)> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .filter(|(handle, _)| !self.tabs[i].scene.is_layer_locked(*handle))
                    .filter_map(|(handle, _)| {
                        match self.tabs[i].scene.session.document.get_entity(*handle) {
                            Some(document::EntityType::RasterImage(image)) => Some((
                                *handle,
                                image.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON),
                            )),
                            _ => None,
                        }
                    })
                    .collect();
                let Some(&(_, first_on)) = images.first() else {
                    return Some(Task::none());
                };
                let handles: Vec<document::Handle> =
                    images.iter().map(|(handle, _)| *handle).collect();
                if cmd == "TRANSPARENCY MODE" {
                    let c = crate::modules::insert::image_transparency::TransparencyCommand::mode(
                        handles, first_on,
                    );
                    self.command_line.push_info(&c.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(c));
                } else {
                    let on = cmd == "TRANSPARENCY ON";
                    self.push_undo_snapshot(i, "TRANSPARENCY");
                    for handle in &handles {
                        if let Some(document::EntityType::RasterImage(image)) =
                            self.tabs[i].scene.session.document.get_entity_mut(*handle)
                        {
                            image.flags.set(ImageDisplayFlags::TRANSPARENCY_ON, on);
                        }
                    }
                    let changes: Vec<_> = handles
                        .iter()
                        .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
                        .collect();
                    self.tabs[i].scene.bump_entities(&changes);
                    self.tabs[i].dirty = true;
                }
            }
            // UNDERLAY — edit properties of selected PDF/DWF/DGN underlay entities.
            // Usage:
            //   UNDERLAY FADE <0-80>
            //   UNDERLAY CONTRAST <0-100>
            //   UNDERLAY ON | OFF
            //   UNDERLAY CLIP ON | OFF
            //   UNDERLAY MONO ON | OFF
            "UNDERLAY" => {
                use crate::command::SelectThenKeywordCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = SelectThenKeywordCommand::new(
                    "UNDERLAY",
                    "UNDERLAY  [Fade / Contrast / On / Off / Mono / Clip]:",
                    vec![
                        ("Fade", "FADE", Some("UNDERLAY  fade 0-100:")),
                        ("Contrast", "CONTRAST", Some("UNDERLAY  contrast 0-100:")),
                        ("On", "ON", None),
                        ("Off", "OFF", None),
                        ("Mono", "MONO", Some("UNDERLAY MONO  [On / Off]:")),
                        ("Clip", "CLIP", Some("UNDERLAY CLIP  [On / Off]:")),
                    ],
                    has_sel,
                );
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("UNDERLAY ") => {
                let sub = cmd
                    .split_once(' ')
                    .map(|(_, r)| r.trim().to_uppercase())
                    .unwrap_or_default();
                let handles: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(h, _)| *h)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    self.command_line.push_error(
                        crate::t!("UNDERLAY: select underlay entities first.").as_ref(),
                    );
                } else {
                    let parts: Vec<&str> = sub.splitn(2, char::is_whitespace).collect();
                    let action = parts.first().copied().unwrap_or("");
                    let arg = parts.get(1).copied().unwrap_or("").trim();
                    let mut changed = 0usize;
                    self.push_undo_snapshot(i, "UNDERLAY");
                    for h in &handles {
                        if let Some(document::EntityType::Underlay(ul)) = self.tabs[i]
                            .scene
                            .session.document
                            .entities_mut()
                            .find(|e| e.common().handle == *h)
                        {
                            match action {
                                "FADE" => {
                                    if let Ok(v) = arg.parse::<u8>() {
                                        ul.set_fade(v);
                                        changed += 1;
                                    }
                                }
                                "CONTRAST" => {
                                    if let Ok(v) = arg.parse::<u8>() {
                                        ul.set_contrast(v);
                                        changed += 1;
                                    }
                                }
                                "ON" => {
                                    ul.set_on(true);
                                    changed += 1;
                                }
                                "OFF" => {
                                    ul.set_on(false);
                                    changed += 1;
                                }
                                "CLIP" => match arg {
                                    "ON" => {
                                        ul.flags |=
                                            document::entities::UnderlayDisplayFlags::CLIPPING;
                                        changed += 1;
                                    }
                                    "OFF" => {
                                        ul.clear_clip();
                                        changed += 1;
                                    }
                                    _ => {}
                                },
                                "MONO" => match arg {
                                    "ON" => {
                                        ul.set_monochrome(true);
                                        changed += 1;
                                    }
                                    "OFF" => {
                                        ul.set_monochrome(false);
                                        changed += 1;
                                    }
                                    _ => {}
                                },
                                _ => {
                                    // No sub-command: print status.
                                    self.command_line.push_output(crate::tf!(
                                        "Underlay {:x}: fade={}, contrast={}, on={}, clip={}, mono={}",
                                        h.value(),
                                        ul.fade,
                                        ul.contrast,
                                        ul.is_on(),
                                        ul.is_clipping(),
                                        ul.is_monochrome(),
                                    ).as_ref());
                                }
                            }
                        }
                    }
                    if changed > 0 {
                        self.tabs[i].dirty = true;
                        self.command_line
                            .push_info(crate::tf!("Updated {changed} underlay(s).").as_ref());
                    } else if !action.is_empty() {
                        self.command_line.push_error(
                            crate::t!("Usage: UNDERLAY [FADE <n>|CONTRAST <n>|ON|OFF|CLIP ON|OFF|MONO ON|OFF]").as_ref()
                        );
                    }
                }
            }

            // PAGESETUP is folded into the unified plot dialog. Its scriptable
            // form manages the named page setups the drawing already stores in
            // its ACAD_PLOTSETTINGS dictionary:
            //   -PAGESETUP SAVE <name>    capture the current layout's setup
            //   -PAGESETUP APPLY <name>   apply it to the current layout
            //   -PAGESETUP RENAME <old> <new>
            //   -PAGESETUP LIST
            //   -PAGESETUP DELETE <name>
            cmd if cmd == "-PAGESETUP" || cmd.starts_with("-PAGESETUP ") => {
                let rest = cmd.trim_start_matches("-PAGESETUP").trim();
                let mut words = rest.split_whitespace();
                let action = words.next().unwrap_or("").to_uppercase();
                let name = words.next().unwrap_or("");
                match action.as_str() {
                    "" => self.command_line.push_info(
                        crate::t!(
                            "Usage: -PAGESETUP SAVE <name> | APPLY <name> | RENAME <old> <new> | DELETE <name> | LIST"
                        )
                        .as_ref(),
                    ),
                    "SAVE" => {
                        if name.is_empty() {
                            self.command_line.push_error(
                                crate::t!("-PAGESETUP SAVE: name the setup.").as_ref(),
                            );
                            return Some(Task::none());
                        }
                        if self.tabs[i].scene.session.current_layout == "Model" {
                            self.command_line.push_error(
                                crate::t!("-PAGESETUP: switch to a paper layout first.").as_ref(),
                            );
                            return Some(Task::none());
                        }
                        let Some(ps) = self.tabs[i].scene.session.effective_plot_settings() else {
                            self.command_line.push_error(
                                crate::t!("-PAGESETUP: this layout has no plot settings.")
                                    .as_ref(),
                            );
                            return Some(Task::none());
                        };
                        self.push_undo_snapshot(i, "-PAGESETUP SAVE");
                        self.tabs[i].scene.page_setup_save(name, ps);
                        self.tabs[i].dirty = true;
                        self.command_line.push_output(
                            crate::tf!("PAGESETUP: saved '{name}'.").as_ref(),
                        );
                    }
                    "APPLY" | "SET" => {
                        let Some(mut ps) = self.tabs[i].scene.page_setup_get(name) else {
                            self.command_line.push_error(
                                crate::tf!("-PAGESETUP: no setup named '{name}'.").as_ref(),
                            );
                            return Some(Task::none());
                        };
                        if self.tabs[i].scene.session.current_layout == "Model" {
                            self.command_line.push_error(
                                crate::t!("-PAGESETUP: switch to a paper layout first.").as_ref(),
                            );
                            return Some(Task::none());
                        }
                        let layout = self.tabs[i].scene.session.current_layout.clone();
                        ps.page_name = name.to_string();
                        self.push_undo_snapshot(i, "-PAGESETUP APPLY");
                        self.tabs[i]
                            .scene
                            .set_layout_plot_settings(&layout, &ps);
                        self.tabs[i].dirty = true;
                        self.command_line.push_output(
                            crate::tf!(
                                "PAGESETUP: applied '{name}' to {layout}: {:.1}×{:.1} mm, style {}",
                                ps.paper_width,
                                ps.paper_height,
                                if ps.current_style_sheet.is_empty() {
                                    "None"
                                } else {
                                    ps.current_style_sheet.as_str()
                                }
                            )
                            .as_ref(),
                        );
                    }
                    "RENAME" => {
                        let new = words.next().unwrap_or("");
                        if name.is_empty() || new.is_empty() {
                            self.command_line.push_error(
                                crate::t!("-PAGESETUP RENAME: give the old and new names.")
                                    .as_ref(),
                            );
                            return Some(Task::none());
                        }
                        if self.tabs[i].scene.page_setup_get(name).is_none() {
                            self.command_line.push_error(
                                crate::tf!("-PAGESETUP: no setup named '{name}'.").as_ref(),
                            );
                            return Some(Task::none());
                        }
                        self.push_undo_snapshot(i, "-PAGESETUP RENAME");
                        self.tabs[i].scene.page_setup_rename(name, new);
                        self.tabs[i].dirty = true;
                        self.command_line.push_output(
                            crate::tf!("PAGESETUP: renamed '{name}' to '{new}'.").as_ref(),
                        );
                    }
                    "DELETE" | "DEL" => {
                        if self.tabs[i].scene.page_setup_get(name).is_none() {
                            self.command_line.push_error(
                                crate::tf!("-PAGESETUP: no setup named '{name}'.").as_ref(),
                            );
                            return Some(Task::none());
                        }
                        self.push_undo_snapshot(i, "-PAGESETUP DELETE");
                        self.tabs[i].scene.page_setup_delete(name);
                        self.tabs[i].dirty = true;
                        self.command_line
                            .push_output(crate::tf!("PAGESETUP: deleted '{name}'.").as_ref());
                    }
                    "LIST" => {
                        let names = self.tabs[i].scene.page_setup_names();
                        if names.is_empty() {
                            self.command_line
                                .push_info(crate::t!("No named page setups.").as_ref());
                        } else {
                            self.command_line
                                .push_output(crate::t!("Named page setups:").as_ref());
                            for name in names {
                                let Some(ps) = self.tabs[i].scene.page_setup_get(&name) else {
                                    continue;
                                };
                                let style = if ps.current_style_sheet.is_empty() {
                                    "None".to_string()
                                } else {
                                    ps.current_style_sheet.clone()
                                };
                                self.command_line.push_output(
                                    crate::tf!(
                                        "  {name}: {:.1}×{:.1} mm  style={style}",
                                        ps.paper_width,
                                        ps.paper_height
                                    )
                                    .as_ref(),
                                );
                            }
                        }
                    }
                    other => {
                        self.command_line.push_error(
                            crate::tf!("-PAGESETUP: unknown option '{other}'.").as_ref(),
                        );
                    }
                }
                return Some(Task::none());
            }

            // Add or remove a scale on the selected annotative objects. With
            // no preselection, gather one through the regular selection engine
            // before applying the action; a bare ADD/DELETE acts on the drawing's
            // active annotation scale, `ADD|DELETE <scale>` on that named scale.
            cmd if cmd == "OBJECTSCALE ADD"
                || cmd == "OBJECTSCALE DELETE"
                || cmd.starts_with("OBJECTSCALE ADD ")
                || cmd.starts_with("OBJECTSCALE DELETE ") =>
            {
                let adding = cmd == "OBJECTSCALE ADD" || cmd.starts_with("OBJECTSCALE ADD ");
                let explicit: Option<String> = if adding {
                    cmd.strip_prefix("OBJECTSCALE ADD")
                        .map(|r| r.trim().to_string())
                } else {
                    cmd.strip_prefix("OBJECTSCALE DELETE")
                        .map(|r| r.trim().to_string())
                };
                let explicit_scale = explicit
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string);
                let scale = if let Some(name) = explicit_scale.as_deref() {
                    self.tabs[i].scene.scale_handle_ensuring(name)
                } else {
                    self.tabs[i].scene.creation_annotation_scale_handle()
                };
                let Some(scale) = scale else {
                    self.command_line.push_error(
                        crate::t!("OBJECTSCALE: the active annotation scale is unavailable.")
                            .as_ref(),
                    );
                    return Some(Task::none());
                };
                let scale_label: &str = explicit_scale
                    .as_deref()
                    .unwrap_or("the current annotation scale");

                let selected: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(h, _)| *h)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if selected.is_empty() {
                    let command = crate::modules::annotate::annotation_scale::AnnotationScaleSelectionCommand::new(
                        "OBJECTSCALE",
                        if adding { "OBJECTSCALE ADD" } else { "OBJECTSCALE DELETE" },
                    );
                    self.command_line
                        .push_info(&crate::command::CadCommand::prompt(&command));
                    self.tabs[i].active_cmd = Some(Box::new(command));
                    return Some(Task::none());
                }

                let handles: Vec<_> = selected
                    .into_iter()
                    .filter(|handle| {
                        let memberships = crate::scene::annotative::object_scale_memberships(
                            &self.tabs[i].scene.session.document,
                            *handle,
                        );
                        let member = memberships.iter().any(|(_, current)| *current == scale);
                        if adding {
                            !member
                                && self.tabs[i].scene.session.document.get_entity(*handle).is_some_and(
                                    crate::scene::annotative::supports_annotation_context,
                                )
                        } else {
                            member
                        }
                    })
                    .collect();
                if handles.is_empty() {
                    self.command_line.push_info(
                        if adding {
                            crate::t!("OBJECTSCALE: the selected objects already have the current scale, or do not support annotation scales.")
                        } else {
                            crate::t!("OBJECTSCALE: the selected objects do not have the current scale.")
                        }
                        .as_ref(),
                    );
                    return Some(Task::none());
                }

                self.push_undo_snapshot(i, "OBJECTSCALE");
                let mut changed = Vec::new();
                for handle in handles {
                    let ok = if adding {
                        let created = crate::scene::annotative::create_annotation_context(
                            &mut self.tabs[i].scene.session.document,
                            handle,
                            scale,
                        );
                        if created {
                            crate::scene::annotative::set_entity_annotative(
                                &mut self.tabs[i].scene.session.document,
                                handle,
                                true,
                            );
                        }
                        created
                    } else {
                        crate::scene::annotative::remove_annotation_context_for_scale(
                            &mut self.tabs[i].scene.session.document,
                            handle,
                            scale,
                        )
                    };
                    if ok {
                        changed.push(handle);
                    }
                }
                let changes: Vec<_> = changed
                    .iter()
                    .copied()
                    .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                    .collect();
                self.tabs[i].scene.bump_entities(&changes);
                self.tabs[i].dirty = true;
                self.command_line.push_output(
                    crate::tf!(
                        "OBJECTSCALE: {} the scale on {} object(s) ({}).",
                        if adding { "added" } else { "removed" },
                        changed.len(),
                        scale_label
                    )
                    .as_ref(),
                );
                return Some(Task::none());
            }

            // ADJUST / -IMAGEADJUST / PDFADJUST / DWFADJUST / DGNADJUST:
            // chosen images or underlays (pickfirst first), then the option
            // and the value.
            "ADJUST" | "-IMAGEADJUST" | "PDFADJUST" | "DWFADJUST" | "DGNADJUST" => {
                let mode = match cmd {
                    "-IMAGEADJUST" => "I",
                    "PDFADJUST" => "P",
                    "DWFADJUST" => "W",
                    "DGNADJUST" => "G",
                    _ => "A",
                };
                let keep = crate::modules::insert::xadjust::keeps(mode);
                let chosen: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .filter(|(_, e)| keep(e))
                    .map(|(h, _)| h)
                    .collect();
                if !chosen.is_empty() {
                    self.tabs[i]
                        .scene
                        .replace_selection(chosen.into_iter().collect());
                    return Some(self.dispatch_command(&format!("_ADJUSTSEL {mode}")));
                }
                self.start_adjust_selection(i, cmd, mode);
            }
            // The gathered objects: one kind at a time, then the option.
            c if c.starts_with("_ADJUSTSEL ") => {
                use crate::command::CadCommand;
                use crate::modules::insert::xadjust::{self, AdjustCommand};
                let mode = c["_ADJUSTSEL ".len()..].trim().to_string();
                let keep = xadjust::keeps(&mode);
                let name = xadjust::command_name(&mode);
                let objects: Vec<(document::Handle, document::EntityType)> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .filter(|(h, e)| keep(e) && !self.tabs[i].scene.is_layer_locked(*h))
                    .map(|(h, e)| (h, e.clone()))
                    .collect();
                match AdjustCommand::for_objects(&objects) {
                    None => {}
                    Some(Err(message)) => {
                        self.command_line.push_error(crate::t!(message).as_ref());
                        self.start_adjust_selection(i, name, &mode);
                    }
                    Some(Ok(command)) => {
                        self.command_line.push_info(&command.prompt());
                        self.command_line.set_step_options(command.options());
                        self.tabs[i].active_cmd = Some(Box::new(command));
                    }
                }
                // Repeating runs the command, not this step.
                return Some(self.finish_dispatch(name));
            }
            // `_ADJUSTAPPLY <BRIGHTNESS|CONTRAST|FADE|MONOCHROME> <value> <handles…>`
            // writes the value to every listed image or underlay, one undo step.
            c if c.starts_with("_ADJUSTAPPLY ") => {
                let mut parts = c.split_whitespace().skip(1);
                let prop = parts.next().unwrap_or("").to_string();
                let value: u8 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let handles: Vec<document::Handle> = parts
                    .filter_map(|h| u64::from_str_radix(h, 16).ok())
                    .map(document::Handle::new)
                    .collect();
                self.push_undo_snapshot(i, "ADJUST");
                let mut changed = Vec::new();
                for h in &handles {
                    let done = match self.tabs[i].scene.session.document.get_entity_mut(*h) {
                        Some(document::EntityType::RasterImage(img)) => match prop.as_str() {
                            "BRIGHTNESS" => {
                                img.brightness = value;
                                true
                            }
                            "CONTRAST" => {
                                img.contrast = value;
                                true
                            }
                            "FADE" => {
                                img.fade = value;
                                true
                            }
                            _ => false,
                        },
                        Some(document::EntityType::Underlay(u)) => match prop.as_str() {
                            "CONTRAST" => {
                                u.set_contrast(value);
                                true
                            }
                            "FADE" => {
                                u.set_fade(value);
                                true
                            }
                            "MONOCHROME" => {
                                u.set_monochrome(value != 0);
                                true
                            }
                            _ => false,
                        },
                        _ => false,
                    };
                    if done {
                        self.tabs[i].scene.reseed_derived_caches(*h);
                        changed.push((*h, crate::scene::ChangeKind::Modified));
                    }
                }
                if !changed.is_empty() {
                    self.tabs[i].scene.bump_entities(&changed);
                    self.tabs[i].dirty = true;
                }
                // The command used the set up; nothing stays chosen.
                self.tabs[i].scene.session.deselect_all();
                self.refresh_properties();
            }

            // ANNOSCALE / CANNOSCALE <ratio> — set the current annotation scale
            // (e.g. 1:50, 2:1, or a plain factor). Drives annotative-object size
            // in model space and is written to the drawing header.
            "ANNOALLVISIBLE" => {
                use crate::command::ValuePromptCommand;
                let c =
                    ValuePromptCommand::new("ANNOALLVISIBLE", "ANNOALLVISIBLE  new value [0/1]:");
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("ANNOALLVISIBLE ") => {
                let value = cmd.split_whitespace().nth(1).unwrap_or("");
                match value {
                    "0" | "OFF" | "FALSE" => {
                        self.tabs[i].scene.set_annotation_all_visible(false);
                        self.tabs[i].dirty = true;
                    }
                    "1" | "ON" | "TRUE" => {
                        self.tabs[i].scene.set_annotation_all_visible(true);
                        self.tabs[i].dirty = true;
                    }
                    _ => self
                        .command_line
                        .push_error(crate::t!("ANNOALLVISIBLE: enter 0 or 1.").as_ref()),
                }
            }
            "ANNOAUTOSCALE" => {
                use crate::command::ValuePromptCommand;
                let c =
                    ValuePromptCommand::new("ANNOAUTOSCALE", "ANNOAUTOSCALE  new value [-4..4]:");
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("ANNOAUTOSCALE ") => {
                let value = cmd.split_whitespace().nth(1).unwrap_or("");
                match value.parse::<i8>() {
                    Ok(mode @ -4..=4) => self.annotation_auto_scale = mode,
                    _ => self.command_line.push_error(
                        crate::t!("ANNOAUTOSCALE: enter an integer from -4 through 4.").as_ref(),
                    ),
                }
            }
            "ANNOUPDATE" => {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(handle, _)| *handle)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let command = SelectObjectsCommand::with_keyword(
                        "ANNOUPDATE",
                        "ANNOUPDATE",
                        "Select annotation objects or [ALL]:",
                        "ALL",
                        "ALL",
                        || crate::command::CmdResult::Dispatch("ANNOUPDATE ALL".to_string()),
                    );
                    self.command_line.push_info(&command.prompt());
                    self.command_line.set_step_options(command.options());
                    self.tabs[i].active_cmd = Some(Box::new(command));
                    return Some(Task::none());
                }
                self.apply_annoupdate(i, handles);
                return Some(Task::none());
            }
            cmd if cmd.eq_ignore_ascii_case("ANNOUPDATE ALL")
                || cmd.eq_ignore_ascii_case("ANNOUPDATE A") =>
            {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .session.document
                    .entities()
                    .filter(|entity| {
                        crate::scene::annotative::is_annotative(
                            &self.tabs[i].scene.session.document,
                            entity,
                        )
                    })
                    .map(|entity| entity.common().handle)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    self.command_line.push_output(
                        crate::t!("ANNOUPDATE: no annotative objects in this drawing.").as_ref(),
                    );
                    return Some(Task::none());
                }
                self.apply_annoupdate(i, handles);
                return Some(Task::none());
            }
            cmd if cmd.starts_with("ANNOSCALE ") || cmd.starts_with("CANNOSCALE ") => {
                let arg = cmd
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if arg.is_empty() {
                    let name = self.tabs[i]
                        .scene
                        .session.document
                        .header
                        .current_annotation_scale
                        .clone();
                    self.command_line
                        .push_output(crate::tf!("Current annotation scale: {name}").as_ref());
                    return Some(Task::none());
                }
                let previous = self.tabs[i].scene.displayed_annotation_scale_handle();
                match self.tabs[i].scene.set_annotation_scale_named(&arg) {
                    Some(handle) => {
                        if self.annotation_auto_scale > 0 {
                            self.tabs[i].scene.add_annotation_scale_to_objects(
                                handle,
                                previous,
                                self.annotation_auto_scale as u8,
                            );
                        }
                        self.tabs[i].dirty = true;
                        self.command_line
                            .push_output(crate::tf!("Annotation scale: {arg}").as_ref());
                    }
                    None => self.command_line.push_error(
                        crate::t!("Usage: ANNOSCALE <ratio>  e.g. 1:50, 2:1, or a factor").as_ref(),
                    ),
                }
            }

            // SCALELISTEDIT — list / add / delete the drawing's annotation scales.
            //   SCALELISTEDIT              prompt (Add / Delete)
            //   SCALELISTEDIT LIST         every scale with ratio and in-use count
            //   SCALELISTEDIT ADD 1:50     add (name is a paper:drawing ratio)
            //   SCALELISTEDIT ADD Site 1:50  add under a name of its own
            //   SCALELISTEDIT DELETE 1:50  remove (not current and not in use)
            //   SCALELISTEDIT DELETE FORCE 1:50  remove and drop its contexts
            "SCALELISTEDIT" | "-SCALELISTEDIT" => {
                use crate::command::KeywordCommand;
                let c = KeywordCommand::new(
                    "SCALELISTEDIT",
                    "SCALELISTEDIT  [Add / Delete / List]:",
                    vec![
                        (
                            "Add",
                            "ADD",
                            Some("SCALELISTEDIT ADD  new scale ratio (e.g. 1:50):"),
                        ),
                        (
                            "Delete",
                            "DELETE",
                            Some("SCALELISTEDIT DELETE  scale ratio to remove:"),
                        ),
                        ("List", "LIST", None),
                    ],
                );
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("SCALELISTEDIT ") || cmd.starts_with("-SCALELISTEDIT ") => {
                let rest = cmd
                    .trim_start_matches('-')
                    .trim_start_matches("SCALELISTEDIT")
                    .trim();
                let mut parts = rest.splitn(2, char::is_whitespace);
                let sub = parts.next().unwrap_or("").to_uppercase();
                let arg = parts.next().unwrap_or("").trim();
                match sub.as_str() {
                    "ADD" => {
                        // The ratio is the last word; words before it name
                        // the scale. A ratio alone names the scale itself.
                        let (arg, ratio) = match arg.rsplit_once(char::is_whitespace) {
                            Some((name, ratio)) => (name.trim(), ratio),
                            None => (arg, arg),
                        };
                        match ratio.split_once(':') {
                            Some((p, d)) => {
                                match (p.trim().parse::<f64>(), d.trim().parse::<f64>()) {
                                    (Ok(paper), Ok(drawing)) if paper > 0.0 && drawing > 0.0 => {
                                        self.push_undo_snapshot(i, "SCALELISTEDIT");
                                        if self.tabs[i].scene.add_scale(arg, paper, drawing) {
                                            self.tabs[i].dirty = true;
                                            self.command_line.push_output(
                                                crate::tf!("Added annotation scale {arg}.")
                                                    .as_ref(),
                                            );
                                        } else {
                                            self.command_line.push_info(
                                                crate::tf!("Scale {arg} already exists.").as_ref(),
                                            );
                                        }
                                    }
                                    _ => self.command_line.push_error(
                                        crate::t!("SCALELISTEDIT ADD: use a ratio like 1:50.")
                                            .as_ref(),
                                    ),
                                }
                            }
                            None => self.command_line.push_error(
                                crate::t!("SCALELISTEDIT ADD: use a ratio like 1:50.").as_ref(),
                            ),
                        }
                    }
                    "DELETE" | "REMOVE" => {
                        let current = self.tabs[i]
                            .scene
                            .session.document
                            .header
                            .current_annotation_scale
                            .clone();
                        let (force, name) = match arg
                            .split_once(char::is_whitespace)
                            .map(|(first, rest)| (first, rest.trim()))
                        {
                            Some((first, rest)) if first.eq_ignore_ascii_case("FORCE") => {
                                (true, rest)
                            }
                            _ => (false, arg),
                        };
                        if name.is_empty() {
                            self.command_line.push_info(
                                crate::t!("Usage: SCALELISTEDIT DELETE [FORCE] <name>").as_ref(),
                            );
                        } else if name.eq_ignore_ascii_case(&current) {
                            self.command_line.push_error(
                                crate::tf!("Cannot delete the current annotation scale ({name}).")
                                    .as_ref(),
                            );
                        } else {
                            let in_use = self.tabs[i].scene.scale_in_use_count(name);
                            if in_use > 0 && !force {
                                self.command_line.push_error(
                                    crate::tf!(
                                        "Cannot delete {name}: {in_use} annotative object(s) use it. Use SCALELISTEDIT DELETE FORCE {name} to remove it anyway."
                                    )
                                    .as_ref(),
                                );
                            } else {
                                self.push_undo_snapshot(i, "SCALELISTEDIT");
                                if self.tabs[i].scene.remove_scale(name) {
                                    self.tabs[i].dirty = true;
                                    self.command_line.push_output(
                                        crate::tf!("Removed annotation scale {name}.").as_ref(),
                                    );
                                } else {
                                    self.command_line.push_info(
                                        crate::tf!("No annotation scale named {name}.").as_ref(),
                                    );
                                }
                            }
                        }
                    }
                    "LIST" | "?" | "" => self.print_scale_list(i),
                    _ => self.command_line.push_error(
                        crate::t!("SCALELISTEDIT: use LIST, ADD <ratio> or DELETE <ratio>.")
                            .as_ref(),
                    ),
                }
            }

            // OBJECTSCALE — open the Annotation Object Scale dialog for the
            // selected object (add / remove its per-object scale representations).
            // Reachable now that the immediate "add current scale" quick action
            // moved to the explicit `OBJECTSCALE ADD` keyword above.
            "OBJECTSCALE" => {
                return Some(Task::done(Message::AnnoObject(AnnoObjectMsg::ScaleOpen)));
            }

            // Reset every alternate scale representation to the position of
            // the representation visible at the current annotation scale.
            "ANNORESET" => {
                let handles: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(handle, _)| *handle)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    let command = crate::modules::annotate::annotation_scale::AnnotationScaleSelectionCommand::new(
                        "ANNORESET",
                        "ANNORESET",
                    );
                    self.command_line
                        .push_info(&crate::command::CadCommand::prompt(&command));
                    self.tabs[i].active_cmd = Some(Box::new(command));
                    return Some(Task::none());
                }
                let scale = self.tabs[i].scene.creation_annotation_scale_handle();
                let candidates: Vec<_> = handles
                    .into_iter()
                    .filter(|handle| {
                        crate::scene::annotative::object_scale_memberships(
                            &self.tabs[i].scene.session.document,
                            *handle,
                        )
                        .len()
                            > 1
                    })
                    .collect();
                if candidates.is_empty() {
                    self.command_line.push_info(
                        crate::t!(
                            "ANNORESET: no selected object has alternate scale representations."
                        )
                        .as_ref(),
                    );
                    return Some(Task::none());
                }
                self.push_undo_snapshot(i, "ANNORESET");
                let mut changed = Vec::new();
                for handle in candidates {
                    if crate::scene::annotative::reset_annotation_context_positions(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        scale,
                    ) {
                        changed.push(handle);
                    }
                }
                if !changed.is_empty() {
                    let changes: Vec<_> = changed
                        .iter()
                        .copied()
                        .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                        .collect();
                    self.tabs[i].scene.bump_entities(&changes);
                    self.tabs[i].dirty = true;
                }
                self.command_line.push_output(
                    crate::tf!(
                        "ANNORESET: synchronized {} object(s) from the current scale.",
                        changed.len()
                    )
                    .as_ref(),
                );
                return Some(Task::none());
            }

            // DATALINK <path.csv> — create a persistent linked table.
            "DATALINK" => {
                self.open_data_link_manager(false);
            }
            cmd if cmd.starts_with("DATALINK ") => {
                let path = cmd.trim_start_matches("DATALINK").trim();
                if path.is_empty() {
                    self.command_line
                        .push_info(crate::t!("Usage: DATALINK <path-to-.csv>").as_ref());
                    return Some(Task::none());
                }
                // Web: nothing is behind a typed path — pick the .csv through
                // the browser, read its bytes at pick time, and register them
                // in the picked-source registry; the same table-insert path
                // then runs from `DataLinkCsvPicked`.
                #[cfg(target_arch = "wasm32")]
                {
                    // Say the typed argument is superseded — a silent
                    // redirect looks like the input was lost.
                    if !path.trim().is_empty() {
                        self.command_line.push_info(
                            crate::t!(
                                "The browser cannot open a typed path; pick the file instead."
                            )
                            .as_ref(),
                        );
                    }
                    return Some(Task::perform(
                        crate::io::pick_datalink_csv_web(),
                        |v0| Message::DataLink(DataLinkMsg::CsvPicked(v0)),
                    ));
                }
                #[cfg(not(target_arch = "wasm32"))]
                return Some(self.read_data_link_csv(i, cmd, path));
            }

            "DATALINKUPDATE" => {
                let names =
                    crate::app::annotation_data::data_link_entries(&self.tabs[i].scene.session.document)
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                let command =
                    crate::modules::annotate::data_link::DataLinkUpdateCommand::new(names);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            // DATALINKUPDATE _RUN <U|W> <ALL|SEL|NAME name> — the end of the
            // interactive command: update the chosen linked tables from their
            // sources, or write them back.
            cmd if cmd.starts_with("DATALINKUPDATE _RUN") => {
                let args = cmd.trim_start_matches("DATALINKUPDATE _RUN").trim();
                if args == "NONE" {
                    self.command_line.push_output(
                        crate::t!("No data links exist in the current drawing.").as_ref(),
                    );
                    self.command_line.push_output(
                        crate::t!("To create a data link, use the DATALINK command.").as_ref(),
                    );
                    return Some(Task::none());
                }
                let write = args.starts_with('W');
                let scope = args.get(2..).unwrap_or("").trim();
                let document = &self.tabs[i].scene.session.document;
                use super::extraction_eval::{LinkUpdate, LinkedCellRange};
                let wanted_link = scope.strip_prefix("NAME ").and_then(|name| {
                    crate::app::annotation_data::data_link_entries(document)
                        .into_iter()
                        .find(|(known, _)| known.eq_ignore_ascii_case(name.trim()))
                        .map(|(_, handle)| handle)
                });
                let selected: Vec<document::Handle> = if scope == "SEL" {
                    self.tabs[i]
                        .scene
                        .selected_entities()
                        .into_iter()
                        .map(|(handle, _)| handle)
                        .collect()
                } else {
                    Vec::new()
                };
                let mut jobs = Vec::new();
                for entity in document.entities() {
                    let document::EntityType::Table(table) = entity else {
                        continue;
                    };
                    let handle = table.common.handle;
                    if scope == "SEL" && !selected.contains(&handle) {
                        continue;
                    }
                    let anchors = table.rows.iter().enumerate().flat_map(|(row, entry)| {
                        entry
                            .cells
                            .iter()
                            .enumerate()
                            .filter_map(move |(column, cell)| {
                                let link = cell.data_link_handle?;
                                Some((
                                    link,
                                    LinkedCellRange {
                                        row,
                                        column,
                                        rows: cell.data_link_rows.max(1) as usize,
                                        columns: cell.data_link_columns.max(1) as usize,
                                    },
                                ))
                            })
                    });
                    let limit = if write { 1 } else { usize::MAX };
                    jobs.extend(anchors.take(limit).filter_map(|(link, range)| {
                        (matches!(scope, "ALL" | "SEL") || Some(link) == wanted_link)
                            .then_some((handle, link, range))
                    }));
                }
                self.command_line
                    .push_output(crate::tf!("{} object(s) found.", jobs.len()).as_ref());
                if write {
                    let mut refused = 0usize;
                    let mut written = 0usize;
                    for (table_handle, link_handle, _) in &jobs {
                        let document = &self.tabs[i].scene.session.document;
                        if !crate::app::annotation_data::data_link_allows_write(
                            document,
                            *link_handle,
                        ) {
                            refused += 1;
                            continue;
                        }
                        let Some(document::EntityType::Table(table)) =
                            document.get_entity(*table_handle)
                        else {
                            continue;
                        };
                        let csv = table_to_csv(table);
                        match crate::app::annotation_data::data_link_write_path(
                            document,
                            *link_handle,
                        )
                        .and_then(|path| {
                            std::fs::write(path, csv).map_err(|error| error.to_string())
                        }) {
                            Ok(()) => written += 1,
                            Err(error) => self.command_line.push_error(&error),
                        }
                    }
                    if refused > 0 {
                        self.command_line.push_output(
                            crate::tf!(
                                "{} data link(s) do not allow their data to be written out.",
                                refused
                            )
                            .as_ref(),
                        );
                    }
                    self.command_line.push_output(
                        crate::tf!("{} data link(s) written out successfully.", written).as_ref(),
                    );
                    return Some(Task::none());
                }
                let mut updates = Vec::new();
                let mut failed = 0usize;
                for (table_handle, link_handle, range) in jobs {
                    let document = &self.tabs[i].scene.session.document;
                    // An extraction table is refreshed by running its saved
                    // extraction again, under its title row.
                    let (read, range) = match crate::app::annotation_data::extraction_table_rows(
                        document,
                        self.tabs[i].current_path.as_deref(),
                        table_handle,
                        link_handle,
                    ) {
                        Some(rows) => (rows, None),
                        None => (
                            crate::app::annotation_data::read_data_link(document, link_handle),
                            Some(range),
                        ),
                    };
                    match read {
                        Ok(rows) if !rows.is_empty() => {
                            updates.push(LinkUpdate {
                                table: table_handle,
                                link: link_handle,
                                rows,
                                range,
                            });
                        }
                        _ => failed += 1,
                    }
                }
                let updated = self.apply_link_updates(i, updates);
                if failed > 0 {
                    self.command_line.push_output(
                        crate::tf!("{} object(s) could not be updated.", failed).as_ref(),
                    );
                }
                self.command_line.push_output(
                    crate::tf!("{} object(s) updated successfully.", updated).as_ref(),
                );
            }

            cmd if cmd.starts_with("LANDXMLIMPORT ") => {
                let path = cmd.trim_start_matches("LANDXMLIMPORT").trim();
                if path.is_empty() {
                    self.command_line.push_info(
                        crate::t!(
                            "Usage: LANDXMLIMPORT <path-to-.xml>  (imports CgPoint survey points)"
                        )
                        .as_ref(),
                    );
                    return Some(Task::none());
                }
                return Some(self.read_landxml(i, path));
            }

            "ULAYERS" => self.open_underlay_layers_dialog(i),
            crate::ui::points_menu::OPEN_COMMAND => self.palettes.points_menu.open = !self.palettes.points_menu.open,
            "CREATEPOINTGROUP" => self.open_point_group_window(),
            "CREATEPOINTSFROMCORRIDOR" => self.start_corridor_points(),
            "CREATESURFACE" => self.open_create_surface(crate::ui::window::surface_dialogs::Purpose::Create),
            "CREATEDETACHEDGRADINGSURF" => self.start_detached_grading_surface(),
            "CORRIDOREXTRACTSURFACES" => self.start_corridor_extract(),
            "CREATECROPSURFACE" => self.start_crop_surface(),
            cmd if cmd.starts_with(crate::modules::civil::surface_pick::CROP_AREA_PICKED) => {
                self.crop_area_picked(&cmd[crate::modules::civil::surface_pick::CROP_AREA_PICKED.len()..]);
            }
            cmd if cmd.starts_with(crate::modules::civil::point_pick::CORRIDOR_PICKED) => {
                if let Ok(h) = u64::from_str_radix(cmd[crate::modules::civil::point_pick::CORRIDOR_PICKED.len()..].trim(), 16) {
                    self.open_corridor_points(document::Handle::new(h));
                }
            }
            cmd if cmd.starts_with(crate::modules::civil::point_pick::CORRIDOR_RANGE_PICKED) => {
                self.corridor_range_picked(&cmd[crate::modules::civil::point_pick::CORRIDOR_RANGE_PICKED.len()..]);
            }
            "CREATEBLOCKSFROMPOINTS" => self.open_point_blocks(),
            cmd if cmd.starts_with(crate::modules::civil::point_pick::WINDOW_PICKED) => {
                self.point_blocks_window(&cmd[crate::modules::civil::point_pick::WINDOW_PICKED.len()..]);
            }
            "REPLACELEGACYPOINTBLOCKS" => self.start_legacy_points(),
            super::point_tools::LEGACY_GATHERED => self.legacy_points_gathered(),
            crate::modules::civil::point_convert::GATHERED => {
                let points: Vec<(document::Handle, glam::DVec3)> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .filter_map(|(h, e)| match e {
                        document::EntityType::Point(p) => Some((h, glam::DVec3::new(p.location.x, p.location.y, p.location.z))),
                        _ => None,
                    })
                    .collect();
                self.tabs[i].scene.session.deselect_all();
                self.refresh_properties();
                self.refresh_selected_grips();
                // Enter on nothing ends the command.
                if !points.is_empty() {
                    let c = crate::modules::civil::point_convert::DescribePointsCommand::new(points);
                    self.command_line.push_info(&c.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(c));
                }
            }
            super::point_tools::PICK_INCLUDE => self.point_group_picked(false),
            super::point_tools::PICK_EXCLUDE => self.point_group_picked(true),
            "CREATEPOINTMANUAL" | "CREATEPOINTNORTHINGEASTING" | "CREATEPOINTBEARING" | "CREATEPOINTAZIMUTH" | "CREATEPOINTANGLE" | "CREATEPOINTDEFLECTION" => {
                use crate::modules::civil::point_manual::{CreatePointManualCommand, Mode};
                let mode = match cmd {
                    "CREATEPOINTNORTHINGEASTING" => Mode::NorthingEasting,
                    "CREATEPOINTBEARING" => Mode::Bearing,
                    "CREATEPOINTAZIMUTH" => Mode::Azimuth,
                    "CREATEPOINTANGLE" => Mode::Angle,
                    "CREATEPOINTDEFLECTION" => Mode::Deflection,
                    _ => Mode::Manual,
                };
                let c = CreatePointManualCommand::with_mode(mode);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            // Needs the drawing's coordinate system (refused without one).
            "CREATEPTGEODETICDIR" => match crate::io::crs::document_crs(&self.tabs[i].scene.session.document) {
                Ok(Some(crs)) if !crs.is_geographic() => {
                    use crate::modules::civil::point_geodetic::{GeodeticDirectCommand, LocalGrid};
                    // A transformation the drawing settings switch off leaves
                    // the drawing coordinates as grid coordinates.
                    let document = &self.tabs[i].scene.session.document;
                    let applied = document::classes::civil::transformation_applied(document) != Some(false);
                    let transform = crate::io::crs::model_space_geo_data(document).filter(|_| applied).and_then(LocalGrid::of);
                    let c = GeodeticDirectCommand::new(crs, transform);
                    self.command_line.push_info(&c.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(c));
                }
                _ => self.command_line.push_error(&crate::t!("Coordinate transformations must be enabled for this command.")),
            },
            cmd if crate::modules::civil::point_object::Kind::of(cmd).is_some() => {
                let kind = crate::modules::civil::point_object::Kind::of(cmd).unwrap();
                let c = crate::modules::civil::point_object::ObjectPointCommand::new(kind);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            // Import from File reads the station/offset file first.
            "CREATEPOINTIMPORTFROMFILE" => {
                return Some(Task::perform(
                    async {
                        let handle = crate::sys::file_dialog()
                            .set_title(crate::t!("Import Alignment Station and Offset File").as_ref())
                            .add_filter(crate::t!("Text/Template/Extract File (*.txt)").as_ref(), &["txt"])
                            .pick_file()
                            .await?;
                        Some(String::from_utf8_lossy(&handle.read().await).into_owned())
                    },
                    |v0| Message::FileImport(FileImportMsg::AlignmentPointFilePicked(v0)),
                ));
            }
            cmd if crate::modules::civil::point_slope::Kind::of(cmd).is_some() => {
                let kind = crate::modules::civil::point_slope::Kind::of(cmd).unwrap();
                let c = crate::modules::civil::point_slope::SlopePointCommand::new(kind, &self.tabs[i].scene.session.document);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if crate::modules::civil::point_surface::Kind::of(cmd).is_some() => {
                let kind = crate::modules::civil::point_surface::Kind::of(cmd).unwrap();
                let c = crate::modules::civil::point_surface::SurfacePointCommand::new(kind, &self.tabs[i].scene.session.document);
                if let Some(line) = c.intro() {
                    self.command_line.push_output(&line);
                }
                if c.ends_at_once() {
                    return Some(Task::none());
                }
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if crate::modules::civil::point_alignment::Kind::of(cmd).is_some() => {
                let kind = crate::modules::civil::point_alignment::Kind::of(cmd).unwrap();
                let c = crate::modules::civil::point_alignment::AlignmentPointCommand::new(kind);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if crate::modules::civil::point_interp::Kind::of(cmd).is_some() => {
                let kind = crate::modules::civil::point_interp::Kind::of(cmd).unwrap();
                let c = crate::modules::civil::point_interp::InterpolatePointCommand::new(kind, &self.tabs[i].scene.session.document);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if crate::modules::civil::point_intersect::Kind::of(cmd).is_some() => {
                let kind = crate::modules::civil::point_intersect::Kind::of(cmd).unwrap();
                let c = crate::modules::civil::point_intersect::IntersectionPointCommand::new(kind);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if crate::ui::points_menu::is_pending(cmd) || crate::modules::civil::SURFACES_PENDING.contains(&cmd) => {
                self.command_line
                    .push_info(crate::tf!("{cmd}: not yet implemented.").as_ref());
            }
            "RECAP" | "SYNCPVIEWPORTS" => {
                self.command_line
                    .push_info(crate::tf!("{cmd}: not yet implemented.").as_ref());
            }

            _ => return None,
        }
        Some(self.finish_dispatch(cmd))
    }

    /// DATALINK with a typed path: reads the file off the UI thread; the
    /// table's placement starts when the read ends
    /// ([`Self::finish_data_link_csv_read`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_data_link_csv(
        &mut self,
        i: usize,
        cmd: &str,
        path: &str,
    ) -> Task<Message> {
        self.read_data_link_csv_with(i, cmd, path, read_data_link_file)
    }

    /// [`Self::read_data_link_csv`] with the reader given, so a test can
    /// give one that panics.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_data_link_csv_with(
        &mut self,
        i: usize,
        cmd: &str,
        path: &str,
        reader: fn(&str) -> Result<DataLinkCsv, String>,
    ) -> Task<Message> {
        let read = DataLinkRead {
            tab_id: self.tabs[i].id,
            generation: self.tabs[i].document_generation,
            cmd: cmd.to_string(),
            path: path.to_string(),
        };
        let worker_path = read.path.clone();
        self.command_line.push_info(&format!("Reading {path}…"));
        crate::app::update::background_task(
            "DATALINK",
            move || reader(&worker_path),
            move |result| Message::DataLink(DataLinkMsg::CsvRead(Box::new(read), result)),
        )
    }

    /// Starts the placement of a table read by DATALINK. A result for a
    /// drawing that was closed, replaced or cleared is dropped; so is one
    /// for a drawing that is not the current one now, or that started a
    /// different command during the read (the placement is a command of
    /// the current drawing).
    pub(in crate::app) fn finish_data_link_csv_read(
        &mut self,
        read: &DataLinkRead,
        result: Result<DataLinkCsv, String>,
    ) -> Task<Message> {
        let Some(i) = self.import_target(read.tab_id, read.generation) else {
            return Task::none();
        };
        let csv = match result {
            Ok(csv) => csv,
            Err(e) => {
                let path = &read.path;
                self.command_line
                    .push_error(crate::tf!("DATALINK: cannot read \"{path}\": {e}").as_ref());
                return Task::none();
            }
        };
        if i != self.active_tab {
            self.command_line.push_error(
                "DATALINK cancelled: a different drawing became current while the file was read.",
            );
            return Task::none();
        }
        if self.tabs[i].active_cmd.is_some() {
            self.command_line.push_error(
                "DATALINK cancelled: a different command started while the file was read.",
            );
            return Task::none();
        }
        self.place_data_link_table(&csv.text, &csv.link_path);
        self.finish_dispatch(&read.cmd)
    }

    /// Build the linked table from CSV text and start the placement command —
    /// the shared tail of the native typed-path `DATALINK` read and the web
    /// picker's `DataLinkCsvPicked` (which registers the picked bytes in the
    /// picked-source registry first so the link re-reads in-session).
    pub(in crate::app) fn place_data_link_table(&mut self, csv_text: &str, link_path: &str) {
        let i = self.active_tab;
        let rows_data = parse_csv_table(csv_text);
        let nrows = rows_data.len();
        let ncols = rows_data.iter().map(|r| r.len()).max().unwrap_or(0);
        if nrows == 0 || ncols == 0 {
            self.command_line
                .push_error(crate::t!("DATALINK: the CSV file is empty.").as_ref());
            return;
        }
        use document::entities::TableBuilder;
        use document::types::Vector3;
        let mut table = TableBuilder::new(nrows, ncols)
            .at(Vector3::new(0.0, 0.0, 0.0))
            .row_height(0.5)
            .column_width(2.0)
            .build();
        for (r, row) in rows_data.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                table.set_cell_text(r, c, cell);
            }
        }
        let doc = &self.tabs[i].scene.session.document;
        let current_style = doc.header.current_table_style_name.clone();
        table.table_style_handle = doc
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                document::objects::ObjectType::TableStyle(style)
                    if style.name.eq_ignore_ascii_case(&current_style) =>
                {
                    Some(*handle)
                }
                _ => None,
            });
        let command =
            crate::modules::annotate::data_link::DataLinkPlaceCommand::new(table, link_path);
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// Print the scale list with each ratio's factor and how many annotative
    /// objects depend on it, marking the current scale. Shared by the command
    /// form and `SCALELISTEDIT LIST`.
    fn print_scale_list(&mut self, i: usize) {
        let current = self.tabs[i]
            .scene
            .session.document
            .header
            .current_annotation_scale
            .clone();
        let rows = self.tabs[i].scene.scale_list();
        if rows.is_empty() {
            self.command_line
                .push_info(crate::t!("No annotation scales defined.").as_ref());
            return;
        }
        self.command_line
            .push_output(crate::tf!("Annotation scales ({}):", rows.len()).as_ref());
        for (name, _inverse, factor) in rows {
            let in_use = self.tabs[i].scene.scale_in_use_count(&name);
            let marker = if name.eq_ignore_ascii_case(&current) {
                "  (current)"
            } else {
                ""
            };
            self.command_line.push_output(&format!(
                "  {name}  factor={factor:.6}  in use: {in_use}{marker}"
            ));
        }
    }

    /// Re-solve the selected annotative objects for the current scale. Shared
    /// by the pick flow and `ANNOUPDATE ALL`; reports how many changed and
    /// how many were not annotative, as the reference application does.
    fn apply_annoupdate(&mut self, i: usize, handles: Vec<document::Handle>) {
        let scale = self.tabs[i].scene.creation_annotation_scale_handle();
        let paper_to_model = self.tabs[i].scene.creation_annotation_multiplier();
        let mut updated = 0usize;
        let mut skipped = 0usize;
        let mut changed = Vec::new();
        for handle in &handles {
            if crate::scene::annotative::update_entity_from_annotation_style(
                &mut self.tabs[i].scene.session.document,
                *handle,
                scale,
                paper_to_model,
            ) {
                updated += 1;
                changed.push((*handle, crate::scene::ChangeKind::Modified));
            } else {
                skipped += 1;
            }
        }
        if !changed.is_empty() {
            self.push_undo_snapshot(i, "ANNOUPDATE");
            self.tabs[i].scene.bump_entities(&changed);
            self.tabs[i].dirty = true;
        }
        if skipped > 0 {
            self.command_line.push_output(
                crate::tf!(
                    "ANNOUPDATE: updated {updated} object(s); {skipped} not annotative and left unchanged."
                )
                .as_ref(),
            );
        } else {
            self.command_line
                .push_output(crate::tf!("ANNOUPDATE: updated {updated} object(s).").as_ref());
        }
    }
}

impl OpenCADStudio {
    /// LANDXMLIMPORT: reads and parses the file off the UI thread; the
    /// points are placed when the read ends ([`Self::finish_landxml_import`]).
    pub(in crate::app) fn read_landxml(&mut self, i: usize, path: &str) -> Task<Message> {
        self.read_landxml_with(i, path, read_landxml_points)
    }

    /// [`Self::read_landxml`] with the reader given, so a test can give one
    /// that panics.
    pub(in crate::app) fn read_landxml_with(
        &mut self,
        i: usize,
        path: &str,
        reader: fn(&str) -> Result<Vec<[f64; 3]>, String>,
    ) -> Task<Message> {
        let tab_id = self.tabs[i].id;
        let generation = self.tabs[i].document_generation;
        let path = path.to_string();
        let worker_path = path.clone();
        self.command_line.push_info(&format!("Reading {path}…"));
        crate::app::update::background_task(
            "LANDXMLIMPORT",
            move || reader(&worker_path),
            move |result| Message::FileImport(FileImportMsg::LandXmlImportFinished(tab_id, generation, path, result)),
        )
    }

    /// Places the points of a finished LANDXMLIMPORT read, as one undo
    /// step. A result for a drawing that was closed, replaced or cleared is
    /// dropped.
    pub(in crate::app) fn finish_landxml_import(
        &mut self,
        tab_id: u64,
        generation: u64,
        path: &str,
        result: Result<Vec<[f64; 3]>, String>,
    ) {
        let Some(i) = self.import_target(tab_id, generation) else {
            return;
        };
        let pts = match result {
            Ok(pts) => pts,
            Err(e) => {
                self.command_line
                    .push_error(crate::tf!("LANDXMLIMPORT: cannot read \"{path}\": {e}").as_ref());
                return;
            }
        };
        if pts.is_empty() {
            self.command_line
                .push_info(crate::t!("LANDXMLIMPORT: no <CgPoint> survey points found.").as_ref());
            return;
        }
        self.push_undo_snapshot(i, "LANDXMLIMPORT");
        for [x, y, z] in &pts {
            let mut p = document::entities::Point::new();
            p.location = document::types::Vector3::new(*x, *y, *z);
            self.tabs[i]
                .scene
                .add_entity_clone(document::EntityType::Point(p));
        }
        self.tabs[i].dirty = true;
        self.command_line.push_output(
            crate::tf!(
                "LANDXMLIMPORT: imported {} survey point(s). Use ZOOM EXTENTS to view.",
                pts.len()
            )
            .as_ref(),
        );
    }
}

/// The LANDXMLIMPORT reader: the file's `<CgPoint>` survey points, or why
/// the file cannot be read.
fn read_landxml_points(path: &str) -> Result<Vec<[f64; 3]>, String> {
    std::fs::read_to_string(path)
        .map(|xml| parse_landxml_cgpoints(&xml))
        .map_err(|e| e.to_string())
}

// Scan LandXML text for <CgPoint> survey points. Each element's text content is
// "northing easting elevation"; returned as [easting, northing, elevation] so it
// maps to a Point at (X=easting, Y=northing, Z=elevation). Tolerant manual scan
// (no XML dependency); handles the standard text-content form.
// (landxml cgpoint scan)
fn parse_landxml_cgpoints(xml: &str) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(open) = rest.find("<CgPoint") {
        let after = &rest[open + "<CgPoint".len()..];
        // Skip the container element "<CgPoints>".
        if !matches!(
            after.chars().next(),
            Some(' ') | Some('>') | Some('\t') | Some('\n') | Some('\r')
        ) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let Some(close) = body.find("</CgPoint>") else {
            break;
        };
        let text = &body[..close];
        let nums: Vec<f64> = text
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if nums.len() >= 3 {
            out.push([nums[1], nums[0], nums[2]]);
        }
        rest = &body[close + "</CgPoint>".len()..];
    }
    out
}

/// The DATALINK reader: the file's text and the path to store, or why the
/// file cannot be read.
#[cfg(not(target_arch = "wasm32"))]
fn read_data_link_file(path: &str) -> Result<DataLinkCsv, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let link_path = std::fs::canonicalize(path)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string());
    Ok(DataLinkCsv { text, link_path })
}

pub(crate) fn parse_csv_table(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                if field.ends_with('\r') {
                    field.pop();
                }
                row.push(std::mem::take(&mut field));
                if row.iter().any(|value| !value.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            _ => field.push(ch),
        }
    }
    if field.ends_with('\r') {
        field.pop();
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|value| !value.is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Replaces a linked table's cells with the rows read from its link, growing
/// or shrinking the grid to fit, and locks every cell to the link.
pub(crate) fn apply_link_rows(
    table: &mut document::entities::Table,
    link_handle: document::Handle,
    rows: &[Vec<String>],
    first_linked_row: usize,
) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    while table.row_count() < rows.len() {
        // A new row repeats the row above it (height, cell formats); its
        // texts are written below.
        match table.rows.last().cloned() {
            Some(row) => table.rows.push(row),
            None => {
                table.add_row();
            }
        }
    }
    while table.row_count() > rows.len() {
        table.remove_row(table.row_count() - 1);
    }
    while table.column_count() < columns {
        let width = table
            .columns
            .last()
            .map(|column| column.width)
            .unwrap_or(2.0);
        table.add_column(width);
    }
    while table.column_count() > columns {
        table.remove_column(table.column_count() - 1);
    }
    for (row, values) in rows.iter().enumerate() {
        for column in 0..columns {
            if let Some(cell) = table.cell_mut(row, column) {
                cell.set_text(values.get(column).map(String::as_str).unwrap_or(""));
            }
        }
    }
    crate::modules::annotate::data_link::link_cells(table, link_handle, first_linked_row);
}

pub(crate) fn table_to_csv(table: &document::entities::Table) -> String {
    fn escape(value: &str) -> String {
        if value.contains([',', '"', '\r', '\n']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    }
    table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| escape(cell.text_value()))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

impl OpenCADStudio {
    /// The ADJUST family's object prompt, keeping only the kinds `mode`
    /// takes (see `xadjust::keeps`).
    fn start_adjust_selection(&mut self, i: usize, name: &str, mode: &str) {
        use crate::command::CadCommand;
        use crate::modules::insert::xadjust;
        self.tabs[i].scene.session.deselect_all();
        self.refresh_properties();
        let command = crate::modules::draw::select::SelectObjectsCommand::filtered(
            name,
            &format!("_ADJUSTSEL {mode}"),
            xadjust::select_prompt(mode),
            xadjust::keeps(mode),
        );
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// The Image Adjust dialog for the chosen images, starting from the
    /// first one's values; nothing opens without an image.
    fn open_image_adjust(&mut self, i: usize) {
        let keep = crate::modules::insert::xadjust::keeps("I");
        let scene = &self.tabs[i].scene;
        let images: Vec<(document::Handle, document::EntityType)> = scene
            .selected_entities()
            .into_iter()
            .filter(|(h, e)| keep(e) && !scene.is_layer_locked(*h))
            .map(|(h, e)| (h, e.clone()))
            .collect();
        let Some((_, document::EntityType::RasterImage(first))) = images.first() else {
            return;
        };
        let canvas = scene.view_state.bg_color;
        let state = crate::ui::window::pdf_dialogs::ImageAdjustState::new(
            images.iter().map(|(h, _)| *h).collect(),
            &first.file_path,
            [first.brightness, first.contrast, first.fade],
            [0, 1, 2].map(|k| (canvas[k].clamp(0.0, 1.0) * 255.0).round() as u8),
        );
        self.dialogs.image_adjust = Some(state);
        self.active_modal = Some(crate::app::ModalKind::ImageAdjust);
    }

    pub(in crate::app) fn update_image_adjust(
        &mut self,
        message: crate::ui::window::pdf_dialogs::PdfDialogMsg,
    ) -> Task<Message> {
        use crate::ui::window::pdf_dialogs::{PdfDialogMsg as M, IMAGE_ADJUST_DEFAULTS};
        let i = self.active_tab;
        let Some(state) = self.dialogs.image_adjust.as_mut() else {
            return Task::none();
        };
        match message {
            M::IaValue(row, value) => state.set(row as usize, value),
            M::IaStep(row, dir) => {
                let k = row as usize;
                state.set(k, state.values[k].saturating_add_signed(dir.signum()));
            }
            // A box takes whole numbers 0–100 only; anything else is not
            // typed in. An emptied box keeps the value until a number comes.
            M::IaText(row, typed) => {
                let k = row as usize;
                let typed = typed.trim().to_string();
                if typed.is_empty() {
                    state.texts[k] = typed;
                } else if let Some(value) = typed
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v <= 100 && typed.chars().all(|c| c.is_ascii_digit()))
                {
                    state.set(k, value);
                }
            }
            M::IaReset => state.set_all(IMAGE_ADJUST_DEFAULTS),
            M::IaApply => {
                let Some(state) = self.dialogs.image_adjust.take() else {
                    return Task::none();
                };
                self.close_active_modal();
                let [brightness, contrast, fade] = state.values;
                self.push_undo_snapshot(i, "IMAGEADJUST");
                let mut changed = Vec::new();
                for h in &state.handles {
                    if let Some(document::EntityType::RasterImage(img)) =
                        self.tabs[i].scene.session.document.get_entity_mut(*h)
                    {
                        img.brightness = brightness;
                        img.contrast = contrast;
                        img.fade = fade;
                        self.tabs[i].scene.reseed_derived_caches(*h);
                        changed.push((*h, crate::scene::ChangeKind::Modified));
                    }
                }
                if !changed.is_empty() {
                    self.tabs[i].scene.bump_entities(&changed);
                    self.tabs[i].dirty = true;
                }
                self.tabs[i].scene.session.deselect_all();
                self.refresh_properties();
            }
            _ => {}
        }
        Task::none()
    }
}

inventory::submit!(crate::command::CommandStart {
    names: &["UCSICON"],
    start: || {
        use crate::command::KeywordCommand;
        Box::new(KeywordCommand::new(
            "UCSICON",
            "UCSICON  [On / Off / NoOrigin / Origin]:",
            vec![
                ("On", "ON", None),
                ("Off", "OFF", None),
                ("NoOrigin", "NOORIGIN", None),
                ("Origin", "ORIGIN", None),
            ],
        ))
    },
});

inventory::submit!(crate::command::CommandStart {
    names: &["ANNOSCALE", "CANNOSCALE"],
    start: || {
        use crate::command::ValuePromptCommand;
        Box::new(ValuePromptCommand::new(
            "ANNOSCALE",
            "ANNOSCALE  new annotation scale  (e.g. 1:50, 2:1, or a factor):",
        ))
    },
});

/// Interactive pan: left-drag pans the view until Esc. The only pan
/// path when there is no middle mouse button (trackpad / web).
fn start_pan(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].pan_mode = true;
    app.clear_navigation_hover(i);
    app.command_line.push_output(
        crate::t!("PAN: drag with the left mouse button. Press Esc to exit.").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PAN"],
    start: start_pan,
});

/// ── NAVVCUBE — toggle ViewCube visibility ────────────────────────────
fn start_navvcube(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Panels(PanelsMsg::ToggleViewCube)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["NAVVCUBE"],
    start: start_navvcube,
});

/// ── PROPERTIES — toggle Properties panel visibility ──────────────────
fn start_properties(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Panels(PanelsMsg::ToggleProperties)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PROPERTIES", "PROPS"],
    start: start_properties,
});

/// ── GRAPHICATTRIBUTES — toggle Graphic Attributes palette ───────────
fn start_graphicattributes(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Panels(PanelsMsg::ToggleGraphicAttributes)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["GRAPHICATTRIBUTES"],
    start: start_graphicattributes,
});

/// ── FILETAB — toggle file/document tabs ──────────────────────────────
fn start_filetab(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Panels(PanelsMsg::ToggleFileTabs)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["FILETAB"],
    start: start_filetab,
});

/// ── LAYOUTTAB — toggle layout/paper-space tabs ───────────────────────
fn start_layouttab(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Panels(PanelsMsg::ToggleLayoutTabs)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["LAYOUTTAB"],
    start: start_layouttab,
});

/// ── REDRAW / REGEN ──────────────────────────────────────────────
/// REDRAW — force a full re-rasterize of the current viewport next
/// frame, WITHOUT touching the DB (never bumps geometry_epoch /
/// block_epoch, never pushes undo). Scope: Active. This arm does not
/// itself clear previews or cancel commands (the normal non-transparent
/// dispatch teardown, commands/mod.rs:90-96, governs that separately);
/// it only queues a per-viewport cache invalidation.
fn start_redraw(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::ViewportRefreshScope;
    app.tabs[i]
        .scene
        .request_refresh(ViewportRefreshScope::Active);
    app.command_line
        .push_output(crate::t!("REDRAW: viewport refreshed.").as_ref());
    return Some(Task::none());
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["REDRAW"],
    start: start_redraw,
});

/// REDRAWALL — force re-rasterize of every generated viewport.
fn start_redrawall(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::ViewportRefreshScope;
    app.tabs[i]
        .scene
        .request_refresh(ViewportRefreshScope::All);
    app.command_line
        .push_output(crate::t!("REDRAWALL: viewports refreshed.").as_ref());
    return Some(Task::none());
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["REDRAWALL"],
    start: start_redrawall,
});

/// Rebuild tessellation caches without modifying the document.
fn start_regen(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    // A regen is a field evaluation event (FIELDEVAL bit 16).
    app.tabs[i].scene.update_fields(16, None);
    app.tabs[i].scene.populate_meshes_from_document();
    app.command_line
        .push_output(crate::t!("REGEN: regenerated model.").as_ref());
    return Some(Task::none());
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["REGEN", "REGENALL"],
    start: start_regen,
});

/// ── Drafting aids — same toggles the status-bar pills drive, also
/// reachable by name from the command line. ─────────────────────────
/// GRID — show / hide the reference grid.
fn start_grid(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleGrid)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["GRID"],
    start: start_grid,
});

/// SNAP — toggle cursor snapping to the grid.
fn start_snap(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleGridSnap)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["SNAP"],
    start: start_snap,
});

/// POLAR — toggle polar tracking.
fn start_polar(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::StatusBar(StatusBarMsg::TogglePolar)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["POLAR"],
    start: start_polar,
});

/// DSETTINGS / OSNAP — open the drafting-settings popup, which is OCS's
/// settings surface (the persisted DYN/ORTHO/POLAR/OSNAP prefs).
fn start_dsettings(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleSnapPopup)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["DSETTINGS"],
    start: start_dsettings,
});

/// OSNAP opens it on the Object Snap tab.
fn start_osnap(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleSnapPopup)).chain(Task::done(
        Message::Drafting(DraftingMsg::SettingsTabChanged(
            crate::ui::window::drafting_settings::DraftingSettingsTab::ObjectSnap,
        )),
    )));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["OSNAP"],
    start: start_osnap,
});

/// UNITS — length and angle formats, plus the insertion unit. The
/// status-bar button covers the length format alone; everything else
/// about how this drawing writes numbers is here.
fn start_units(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::DrawingUnits(DrawingUnitsMsg::OpenDrawingUnits)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["UNITS", "DDUNITS"],
    start: start_units,
});

/// ── INTERFACESETTINGS — the Interface Settings popover ──────────────
fn start_interfacesettings(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(app.on_interface(crate::ui::interface_settings::InterfaceMsg::Open));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["INTERFACESETTINGS"],
    start: start_interfacesettings,
});

/// ── QUICKPROPERTIES — toggle the floating quick-properties readout ───
fn start_quickproperties(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleQuickProperties)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["QUICKPROPERTIES"],
    start: start_quickproperties,
});

fn start_bparameters(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let id = crate::ui::dock::PanelId::ParametersManager;
    let open = cmd == "BPARAMETERS" && !app.dock_panel_visible(id);
    return Some(app.dock_set_open(id, open));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["BPARAMETERS", "BPARAMETERSCLOSE"],
    start: start_bparameters,
});

fn start_bauthorpalette(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let id = crate::ui::dock::PanelId::AuthoringPalettes;
    let open = cmd == "BAUTHORPALETTE" && !app.dock_panel_visible(id);
    return Some(app.dock_set_open(id, open));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["BAUTHORPALETTE", "BAUTHORPALETTECLOSE"],
    start: start_bauthorpalette,
});

/// ── TOOLPALETTES / TOOLPALETTESCLOSE — dockable Tool Palettes panel ──
fn start_toolpalettes(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let open = cmd == "TOOLPALETTES";
    return Some(app.set_tool_palettes_open(open));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["TOOLPALETTES", "TOOLPALETTESCLOSE"],
    start: start_toolpalettes,
});

/// ── EXTRUDE ────────────────────────────────────────────────────
fn start_extrude(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::insert::solid3d_cmds::ExtrudeCommand;
    // A preselection becomes the complete source set; otherwise
    // the interactive command gathers any number of profiles.
    let selected: Vec<_> = app.tabs[i].scene.selected_entities().into_iter().collect();
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let ucs = app.tabs[i].ucs_xform().working_plane();
    if !selected.is_empty() {
        let mut cmd = ExtrudeCommand::new_named(cmd, color);
        cmd.set_working_plane(ucs);
        let anchor = selected
            .iter()
            .find_map(|(_, entity)| crate::entities::curve::entity_curve(entity))
            .map(|curve| glam::DVec3::from_array(curve.plane.origin))
            .unwrap_or(glam::DVec3::ZERO);
        let direction = selected
            .iter()
            .find_map(|(_, entity)| {
                crate::scene::model::sweep_model::extrusion_axis(
                    entity,
                    ucs.z.to_array(),
                )
            })
            .map(glam::DVec3::from_array);
        cmd.set_preselection(
            selected
                .iter()
                .map(|(handle, entity)| (*handle, (*entity).clone()))
                .collect(),
            anchor,
            direction,
        );
        app.command_line.push_info(&cmd.wire_density_line(
            crate::entities::solid3d::clamp_header_isolines(
                app.tabs[i].scene.session.document.header.isolines,
            ),
        ));
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let mut cmd = ExtrudeCommand::new_named(cmd, color);
        cmd.set_working_plane(ucs);
        app.command_line.push_info(&cmd.wire_density_line(
            crate::entities::solid3d::clamp_header_isolines(
                app.tabs[i].scene.session.document.header.isolines,
            ),
        ));
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["EXTRUDE"],
    start: start_extrude,
});

fn start_thicken(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::ThickenCommand;
    let selected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| (handle, entity.clone()))
        .collect();
    let command = ThickenCommand::new(selected);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["THICKEN"],
    start: start_thicken,
});

fn start_presspull(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::PresspullCommand;
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let mut command = PresspullCommand::new(color);
    command.set_isolines(crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    ));
    command.set_preselection(app.presspull_preselection());
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PRESSPULL"],
    start: start_presspull,
});

/// ── REVOLVE ────────────────────────────────────────────────────
fn start_revolve(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::RevolveCommand;
    let selected: Vec<_> = app.tabs[i].scene.selected_entities().into_iter().collect();
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let isolines = crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    );
    let mut cmd = RevolveCommand::new(color, isolines);
    if !selected.is_empty() {
        cmd.set_preselection(
            selected
                .iter()
                .map(|(handle, entity)| (*handle, (*entity).clone()))
                .collect(),
        );
    }
    app.command_line.push_info(&cmd.wire_density_line(
        crate::entities::solid3d::clamp_header_isolines(
            app.tabs[i].scene.session.document.header.isolines,
        ),
    ));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["REVOLVE"],
    start: start_revolve,
});

/// ── SWEEP ──────────────────────────────────────────────────────
fn start_sweep(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::SweepCommand;
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let isolines = crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    );
    let mut cmd = SweepCommand::new(color, isolines);
    cmd.set_parameters(app.tabs[i].scene.named_parameters().clone());
    let selected = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter_map(|handle| {
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .cloned()
                .map(|entity| (handle, entity))
        })
        .collect::<Vec<_>>();
    if !selected.is_empty() {
        cmd.set_preselection(selected);
    }
    app.command_line.push_info(&cmd.wire_density_line(
        crate::entities::solid3d::clamp_header_isolines(
            app.tabs[i].scene.session.document.header.isolines,
        ),
    ));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["SWEEP"],
    start: start_sweep,
});

/// ── LOFT ───────────────────────────────────────────────────────
fn start_loft(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::LoftCommand;
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let isolines = crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    );
    let selected = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter_map(|handle| {
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .cloned()
                .map(|entity| (handle, entity))
        })
        .collect();
    let available = app.tabs[i]
        .scene
        .session.document
        .entities()
        .map(|entity| (entity.common().handle, entity.clone()))
        .collect();
    let cmd = LoftCommand::new(
        color,
        isolines,
        crate::command::ExtrudeMode::Solid,
        selected,
        available,
    );
    app.command_line
        .push_info(&cmd.wire_density_line(isolines));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["LOFT"],
    start: start_loft,
});

/// ── OBJ import ───────────────────────────────────────────────
fn start_importobj(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::ModelExchange(ModelExchangeMsg::ObjImport)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["IMPORTOBJ", "OBJIMPORT"],
    start: start_importobj,
});

/// ── STL export ────────────────────────────────────────────────
fn start_stlout(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::ModelExchange(ModelExchangeMsg::StlExport)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["STLOUT", "EXPORTSTL"],
    start: start_stlout,
});

/// FBXEXPORT — export 3D meshes to FBX for visualisation tools
fn start_fbxexport(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::ModelExchange(ModelExchangeMsg::FbxExport)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["FBXEXPORT", "EXPORTFBX"],
    start: start_fbxexport,
});

/// ── Plot Style Editor GUI ─────────────────────────────────────
fn start_plotstylepanel(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Plot(PlotMsg::StylePanelOpen)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PLOTSTYLEPANEL", "PLOTSTYLEEDITOR", "STYLESMANAGER"],
    start: start_plotstylepanel,
});

/// ── Plot / Page Setup ──────────────────────────────────────────
/// PLOT / PRINT open the full plot dialog (printer, paper, scale,
/// options); EXPORT / EXPORTPDF stay a direct PDF export.
fn start_plot(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // DXEVAL: the plot command compares extraction tables
    // before its dialog opens; -PLOT does not.
    if let Some(task) = app.evaluate_extraction_tables(
        i,
        super::extraction_eval::EVENT_PLOT,
        Some(Message::Command(cmd.to_string())),
    ) {
        return Some(task);
    }
    return Some(Task::done(Message::Plot(PlotMsg::DialogOpen)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PLOT", "PRINT"],
    start: start_plot,
});

/// PNGOUT / JPGOUT / BMPOUT / TIFOUT — the selected objects as an
/// image file.
fn start_pngout(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let select = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&select.prompt());
        app.tabs[i].active_cmd = Some(Box::new(select));
    } else {
        return Some(app.raster_out(cmd, &handles));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PNGOUT", "JPGOUT", "BMPOUT", "TIFOUT"],
    start: start_pngout,
});

/// EXPORTSVG — the same direct export, but the save dialog
/// proposes the SVG device's defaults (`stem.svg`).
fn start_exportsvg(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.plot_ui.plot_dialog.to_file = true;
    app.plot_ui.plot_dialog.file_svg = true;
    app.plot_ui.plot_dialog.file_dwf = false;
    app.plot_ui.plot_dialog.file_image = false;
    return Some(Task::done(Message::Plot(PlotMsg::Export)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["EXPORTSVG"],
    start: start_exportsvg,
});

fn start_pagesetup(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    return Some(Task::done(Message::Plot(PlotMsg::DialogOpen)));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["PAGESETUP"],
    start: start_pagesetup,
});

/// IMAGEADJUST: chosen images (pickfirst first), then the dialog.
fn start_imageadjust(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let keep = crate::modules::insert::xadjust::keeps("I");
    let chosen: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, e)| keep(e))
        .map(|(h, _)| h)
        .collect();
    if chosen.is_empty() {
        app.tabs[i].scene.session.deselect_all();
        app.refresh_properties();
        let command = crate::modules::draw::select::SelectObjectsCommand::filtered(
            "IMAGEADJUST",
            "_IMAGEADJUSTSEL",
            crate::modules::insert::xadjust::select_prompt("I"),
            keep,
        );
        use crate::command::CadCommand;
        app.command_line.push_info(&command.prompt());
        app.command_line.set_step_options(command.options());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        app.tabs[i]
            .scene
            .replace_selection(chosen.into_iter().collect());
        return Some(app.dispatch_command("_IMAGEADJUSTSEL"));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["IMAGEADJUST"],
    start: start_imageadjust,
});

fn start_imageadjustsel(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.open_image_adjust(i);
    return Some(app.finish_dispatch("IMAGEADJUST"));
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["_IMAGEADJUSTSEL"],
    start: start_imageadjustsel,
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    fn fresh_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    fn active_vport_icon_bits(app: &OpenCADStudio) -> Vec<(bool, bool)> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .vports
            .iter()
            .filter(|v| v.name.trim_start_matches('*').eq_ignore_ascii_case("active"))
            .map(|v| (v.ucsicon_lower, v.ucsicon_origin))
            .collect()
    }

    // The drawing's `*Active` VPORT is the source of truth for the icon:
    // opening a drawing adopts its on / at-origin bits.
    #[test]
    fn opening_a_drawing_adopts_the_ucs_icon_bits_of_its_active_vport() {
        let mut app = fresh_app();
        let i = app.active_tab;
        for (on, origin) in [(true, false), (false, true), (true, true)] {
            for v in app.tabs[i].scene.session.document.vports.iter_mut() {
                if v.name.trim_start_matches('*').eq_ignore_ascii_case("active") {
                    v.ucsicon_lower = on;
                    v.ucsicon_origin = origin;
                }
            }
            app.prefs.show_ucs_icon = !on;
            app.prefs.ucs_icon_at_origin = !origin;
            app.adopt_view_display(i);
            assert_eq!(app.prefs.show_ucs_icon, on);
            assert_eq!(app.prefs.ucs_icon_at_origin, origin);
            assert_eq!(app.ribbon.show_ucs_icon, on);
        }
    }

    // UCSICON and the ribbon button write the new state into `*Active`, so a
    // save keeps what the user set.
    #[test]
    fn ucsicon_command_and_ribbon_toggle_write_the_active_vport() {
        let mut app = fresh_app();
        assert_eq!(active_vport_icon_bits(&app), vec![(true, true)]);
        let _ = app.dispatch_ribbon_command("UCSICON NOORIGIN");
        assert_eq!(active_vport_icon_bits(&app), vec![(true, false)]);
        let _ = app.dispatch_ribbon_command("UCSICON ORIGIN");
        assert_eq!(active_vport_icon_bits(&app), vec![(true, true)]);
        let _ = app.dispatch_ribbon_command("UCSICON OFF");
        assert_eq!(active_vport_icon_bits(&app), vec![(false, true)]);
        let _ = app.dispatch_ribbon_command("UCSICON TOGGLE");
        assert_eq!(active_vport_icon_bits(&app), vec![(true, true)]);
    }

    // Every new paper-space viewport shows its UCS icon, at the origin.
    #[test]
    fn new_paper_space_viewports_show_the_ucs_icon_at_the_origin() {
        use crate::modules::layout::mview::MviewCommand;
        use glam::DVec3;
        let vp = MviewCommand::viewport_from_corners(DVec3::ZERO, DVec3::new(10.0, 5.0, 0.0))
            .expect("viewport");
        assert!(vp.status.ucs_icon_visible);
        assert!(vp.status.ucs_icon_at_origin);

        let mut app = fresh_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.add_layout("Sheet").unwrap();
        // The viewport a new layout opens with is OCS's own.
        app.tabs[i].scene.set_current_layout("Sheet".into());
        app.tabs[i].scene.add_layout_default_viewport("Sheet");
        let content = app.tabs[i].scene.layout_content_viewports();
        assert!(!content.is_empty());
        for h in content.iter() {
            match app.tabs[i].scene.session.document.get_entity(*h) {
                Some(document::EntityType::Viewport(v)) => {
                    assert!(v.status.ucs_icon_visible && v.status.ucs_icon_at_origin)
                }
                _ => panic!("content viewport missing"),
            }
        }
    }

    // The UCS Icon ribbon button flips the icon on each click (and its
    // highlight follows) instead of opening the UCSICON prompt.
    #[test]
    fn the_ucs_icon_ribbon_button_toggles_the_icon() {
        use crate::modules::{CadModule, ModuleEvent, RibbonItem};
        let mut app = fresh_app();
        let i = app.active_tab;
        let view = crate::modules::view::ViewModule;
        let event = view
            .ribbon_groups()
            .iter()
            .flat_map(|g| g.tools.iter())
            .find_map(|item| match item {
                RibbonItem::LargeTool(t) if t.id == "UCSICON" => Some(t.event.clone()),
                _ => None,
            })
            .expect("a UCSICON tool in the View ribbon");
        let ModuleEvent::Command(cmd) = event else {
            panic!("the UCSICON button runs a command");
        };
        let before = app.prefs.show_ucs_icon;
        let _ = app.dispatch_ribbon_command(&cmd);
        assert_eq!(app.prefs.show_ucs_icon, !before);
        assert_eq!(app.ribbon.show_ucs_icon, !before);
        assert!(app.tabs[i].active_cmd.is_none(), "no prompt is left open");
        let _ = app.dispatch_ribbon_command(&cmd);
        assert_eq!(app.prefs.show_ucs_icon, before);
        assert_eq!(app.ribbon.show_ucs_icon, before);
    }

    #[test]
    fn redraw_requests_and_leaves_geometry_untouched() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let geom_before = app.tabs[i].scene.epochs.geometry_epoch;
        let block_before = app.tabs[i].scene.epochs.block_epoch;
        let _ = app.run_command_line("REDRAW");
        assert!(
            app.tabs[i].scene.refresh_pending_any(),
            "REDRAW must leave a pending force request"
        );
        assert_eq!(
            app.tabs[i].scene.epochs.geometry_epoch, geom_before,
            "REDRAW must not regen"
        );
        assert_eq!(
            app.tabs[i].scene.epochs.block_epoch, block_before,
            "REDRAW must not regen blocks"
        );
    }

    #[test]
    fn aliases_route_like_full_verbs() {
        let mut full = fresh_app();
        let mut short = fresh_app();
        let _ = full.run_command_line("REDRAW");
        let _ = short.run_command_line("R");
        let i = full.active_tab;
        assert!(
            short.tabs[i].scene.refresh_pending_any(),
            "'R' must trigger REDRAW"
        );
        assert_eq!(
            short.tabs[i].scene.refresh_pending_any(),
            full.tabs[i].scene.refresh_pending_any(),
            "'R' and 'REDRAW' must leave the same refresh state"
        );
    }

    #[test]
    fn redrawall_marks_all_tiles() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let _ = app.run_command_line("REDRAWALL");
        assert!(
            app.tabs[i].scene.refresh_pending_any(),
            "REDRAWALL must leave a force request"
        );
    }

    #[test]
    fn regen_rebuilds_but_does_not_dirty_document() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let geom_before = app.tabs[i].scene.epochs.geometry_epoch;
        let block_before = app.tabs[i].scene.epochs.block_epoch;
        app.tabs[i].dirty = false;
        let _ = app.run_command_line("REGEN");
        assert_ne!(
            app.tabs[i].scene.epochs.geometry_epoch, geom_before,
            "REGEN must regenerate geometry"
        );
        assert_ne!(
            app.tabs[i].scene.epochs.block_epoch, block_before,
            "REGEN must regenerate block epoch"
        );
        assert!(
            !app.tabs[i].dirty,
            "REGEN must NOT mark the document as modified (no DB change)"
        );
        let _ = app.run_command_line("REGENALL");
        assert!(
            !app.tabs[i].dirty,
            "REGENALL must not dirty the document either"
        );
    }

    #[test]
    fn regen_rebuilds_the_mesh_map_rather_than_only_bumping_the_epoch() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let stale = document::Handle::new(0xDEAD);
        app.tabs[i].scene.models.meshes.insert(stale, stale_mesh());
        let epoch_before = app.tabs[i].scene.epochs.geometry_epoch;

        let _ = app.run_command_line("REGEN");

        assert!(
            !app.tabs[i].scene.models.meshes.contains_key(&stale),
            "REGEN left a stale mesh",
        );
        assert_ne!(
            app.tabs[i].scene.epochs.geometry_epoch, epoch_before,
            "REGEN did not bump the geometry epoch",
        );
    }

    #[test]
    fn the_isolines_slider_rebuilds_once_on_release_and_not_while_dragging() {
        use crate::app::Message;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let seed = |app: &mut OpenCADStudio, i: usize| {
            let stale = document::Handle::new(0xBEEF);
            app.tabs[i].scene.models.meshes.insert(stale, stale_mesh());
            stale
        };
        let stale = seed(&mut app, i);

        for value in [4i16, 3, 2, 1, 0] {
            let _ = app.update(Message::Options(crate::ui::window::options::OptionsMsg::IsolinesChanged(value)));
        }
        assert!(
            app.tabs[i].scene.models.meshes.contains_key(&stale),
            "the drag itself must not rebuild the meshes",
        );
        assert_eq!(app.tabs[i].scene.session.document.header.isolines, 0);

        let _ = app.update(Message::Options(crate::ui::window::options::OptionsMsg::IsolinesReleased));
        assert!(
            !app.tabs[i].scene.models.meshes.contains_key(&stale),
            "releasing after a change rebuilds them",
        );

        let stale = seed(&mut app, i);
        let _ = app.update(Message::Options(crate::ui::window::options::OptionsMsg::IsolinesChanged(0)));
        let _ = app.update(Message::Options(crate::ui::window::options::OptionsMsg::IsolinesReleased));
        assert!(
            app.tabs[i].scene.models.meshes.contains_key(&stale),
            "releasing without a change must rebuild nothing",
        );
    }

    fn stale_mesh() -> crate::scene::model::mesh_model::MeshLodSet {
        crate::scene::model::mesh_model::MeshLodSet {
            lods: Vec::new(),
            triangle_bvhs: Default::default(),
            effective_layer: None,
            material: None,
            face_materials: Default::default(),
            visual_style: None,
            complete: true,
            edge_verts: Vec::new(),
            edge_verts_low: Vec::new(),
            edge_vert_colors: Vec::new(),
            curved_gens: Vec::new(),
            metrics: Default::default(),
            world_aabb: [0.0; 4],
            z_aabb: [0.0; 2],
            instance_source: None,
            instance_transform: None,
            instance_handle: None,
            instance_color: None,
            edge_color: None,
            instance_aabb: None,
            cached_interaction_aabb: Default::default(),
            display_lods: Default::default(),
        }
    }
}

#[cfg(test)]
mod datalink_read_tests {
    use crate::app::OpenCADStudio;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A CSV file with a header row and two rows, written under `name`.
    fn csv_file(name: &str) -> String {
        let path =
            std::env::temp_dir().join(format!("ocs-datalink-{name}-{}.csv", std::process::id()));
        std::fs::write(&path, "NAME,QTY\nBolt,12\nNut,30\n").expect("write the CSV file");
        path.to_string_lossy().replace('\\', "/")
    }

    fn command_name(app: &OpenCADStudio, i: usize) -> Option<&'static str> {
        app.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.name())
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|entry| entry.text.clone())
            .unwrap_or_default()
    }

    /// The placement starts only when the read ends.
    #[test]
    fn the_placement_starts_only_when_the_read_ends() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("placed");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        assert_eq!(command_name(&app, i), None, "no placement during the read");
        assert_eq!(last_line(&app), format!("ⓘ Reading {path}…"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), Some("DATALINK"));
        assert_eq!(
            app.tabs[i].last_cmd.as_deref(),
            Some(format!("DATALINK {path}").as_str())
        );
        let _ = std::fs::remove_file(path);
    }

    /// A file that cannot be read gives the error when the read ends.
    #[test]
    fn a_missing_file_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.dispatch_command("DATALINK /no/such/table.csv");
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), None);
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("DATALINK: cannot read \"/no/such/table.csv\"")));
    }

    /// A reader that panics gives an error, and no placement starts.
    #[test]
    fn a_reader_panic_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.read_data_link_csv_with(i, "DATALINK panics.csv", "panics.csv", |_| {
            panic!("a reader bug")
        });
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DATALINK failed: a reader bug")
        );
        assert_eq!(command_name(&app, i), None);
    }

    /// A command started during the read stays; the table is not placed.
    #[test]
    fn a_command_started_during_the_read_stays() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("other-command");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        let _ = app.dispatch_command("LINE");
        let started = command_name(&app, i);
        assert!(
            started.is_some_and(|name| name != "DATALINK"),
            "{started:?}"
        );
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), started);
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DATALINK cancelled: a different command started while the file was read.")
        );
        let _ = std::fs::remove_file(path);
    }

    /// When a different drawing became current during the read, neither
    /// drawing starts the placement.
    #[test]
    fn a_drawing_made_current_during_the_read_gets_no_placement() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("other-drawing");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        app.push_test_document();
        app.active_tab = app.tabs.len() - 1;
        let j = app.active_tab;
        assert_ne!(i, j);
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), None);
        assert_eq!(command_name(&app, j), None);
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DATALINK cancelled: a different drawing became current while the file was read.")
        );
        let _ = std::fs::remove_file(path);
    }

    /// A result for a drawing that was replaced during the read is
    /// dropped.
    #[test]
    fn a_read_for_a_replaced_drawing_is_dropped() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("replaced");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        app.tabs[i].document_generation += 1;
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), None);
        assert!(app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.contains("was replaced or cleared")));
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod printers_command_tests {
    use crate::app::OpenCADStudio;

    #[test]
    fn printers_reports_the_default_and_the_list() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let before = app.command_line.history.len();
        let _ = app.run_command_line("PRINTERS");
        let lines: Vec<String> = app.command_line.history[before..]
            .iter()
            .map(|line| line.text.clone())
            .collect();
        // One line for the default printer, at least one for the list (a
        // count and names, "none", or the system's error).
        assert!(lines.len() >= 2, "{lines:?}");
    }
}

#[cfg(test)]
mod landxml_read_tests {
    use crate::app::OpenCADStudio;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A LandXML file with two survey points, written under `name`.
    fn survey_file(name: &str) -> String {
        let path =
            std::env::temp_dir().join(format!("ocs-landxml-{name}-{}.xml", std::process::id()));
        std::fs::write(
            &path,
            "<LandXML><CgPoints>\
             <CgPoint name=\"1\">100 200 3</CgPoint>\
             <CgPoint name=\"2\">110 210 4</CgPoint>\
             </CgPoints></LandXML>",
        )
        .expect("write the survey file");
        path.to_string_lossy().into_owned()
    }

    fn points(app: &OpenCADStudio, i: usize) -> Vec<[f64; 3]> {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Point(p) => Some([p.location.x, p.location.y, p.location.z]),
                _ => None,
            })
            .collect()
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|entry| entry.text.clone())
            .unwrap_or_default()
    }

    /// The command places nothing itself: the points come when the read
    /// ends, as one undo step.
    #[test]
    fn the_points_are_placed_only_when_the_read_ends() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = survey_file("placed");
        app.finish_all_pending_history();
        let undo = app.tabs[i].history.undo_stack.len();
        let task = app.dispatch_command(&format!("LANDXMLIMPORT {path}"));
        assert!(points(&app, i).is_empty(), "nothing during the read");
        assert_eq!(last_line(&app), format!("ⓘ Reading {path}…"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            points(&app, i),
            vec![[200.0, 100.0, 3.0], [210.0, 110.0, 4.0]]
        );
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
        let _ = std::fs::remove_file(path);
    }

    /// A file that cannot be read gives the error when the read ends.
    #[test]
    fn a_missing_file_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.dispatch_command("LANDXMLIMPORT /no/such/survey.xml");
        app.drive_headless_task(task).expect("the read task");
        assert!(points(&app, i).is_empty());
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("LANDXMLIMPORT: cannot read \"/no/such/survey.xml\"")));
    }

    /// A reader that panics gives an error, and nothing is placed.
    #[test]
    fn a_reader_panic_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.read_landxml_with(i, "panics.xml", |_| panic!("a reader bug"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("LANDXMLIMPORT failed: a reader bug")
        );
        assert!(points(&app, i).is_empty());
    }

    /// A result for a drawing that was replaced during the read is
    /// dropped.
    #[test]
    fn a_read_for_a_replaced_drawing_is_dropped() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = survey_file("replaced");
        let task = app.read_landxml(i, &path);
        app.tabs[i].document_generation += 1;
        app.drive_headless_task(task).expect("the read task");
        assert!(points(&app, i).is_empty());
        assert!(app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.contains("was replaced or cleared")));
        let _ = std::fs::remove_file(path);
    }
}

inventory::submit!(crate::command::CommandStart {
    names: &["LANDXMLIMPORT"],
    start: || Box::new(crate::command::ValuePromptCommand::new("LANDXMLIMPORT", "LANDXMLIMPORT  path to the .xml file:")),
});

inventory::submit!(crate::command::CommandStart {
    names: &["CONVERTCADPOINTS"],
    start: || Box::new(crate::modules::civil::point_convert::selection()),
});
