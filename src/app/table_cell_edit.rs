//! Table editing owns an MText draft and a read-only picture preview.
use super::{Message, OpenCADStudio};
use crate::command::CadCommand;
use document::{EntityType, Handle};
use glam::DVec3;
use iced::Task;
use crate::command::result::DocumentEdit;

pub(crate) struct TableCellEditor {
    pub tab_id: u64,
    pub handle: Handle,
    pub row: usize,
    pub column: usize,
    pub original: String,
    pub pending_move: Option<(isize, isize, bool)>,
    pub picture: crate::entities::table::CellPicture,
}

/// Affine screen frame shared by text drawing, caret placement and picking.
#[derive(Clone, Copy, Debug)]
pub(in crate::app) struct CellCanvas {
    pub origin: iced::Point,
    pub x: iced::Vector,
    pub y: iced::Vector,
    pub corners: [iced::Point; 4],
    pub height: f32,
    /// Opaque fill of a table cell's box; the text editor picks its own.
    pub fill: Option<iced::Color>,
}

impl CellCanvas {
    pub fn project(&self, x: f32, y: f32) -> iced::Point {
        self.origin + self.x * x + self.y * y
    }

    pub fn unproject(&self, p: iced::Point) -> (f32, f32) {
        let p = p - self.origin;
        let det = self.x.x * self.y.y - self.x.y * self.y.x;
        (
            (p.x * self.y.y - p.y * self.y.x) / det,
            (self.x.x * p.y - self.x.y * p.x) / det,
        )
    }

    /// Make room for a text (laid out between `bottom` and `top`, turned by
    /// `rotation`) taller than the cell: it starts at the cell's top edge and
    /// the box grows downwards with it, over what is drawn below. The table
    /// itself changes only when the edit ends. A text that fits stays where
    /// the cell's alignment puts it; one turned against the cell does too.
    pub fn grow_down(&mut self, (bottom, top): (f32, f32), margin: f32, rotation: f32) {
        let (sin, cos) = rotation.sin_cos();
        let local = self.corners.map(|corner| {
            let (x, y) = self.unproject(corner);
            (x * cos + y * sin, y * cos - x * sin)
        });
        let width = (local[1].0 - local[0].0).abs();
        let height = (local[3].1 - local[0].1).abs();
        let needed = top - bottom + 2.0 * margin;
        let level = (local[1].1 - local[0].1).abs() <= 1e-3 * width;
        if !level || !needed.is_finite() || needed <= height {
            return;
        }
        let down = self.x * sin - self.y * cos;
        // The edge the text reads from: the first one, unless the rows run up.
        let (upper, lower) = if local[0].1 >= local[3].1 {
            ([0, 1], [3, 2])
        } else {
            ([3, 2], [0, 1])
        };
        for (from, to) in upper.into_iter().zip(lower) {
            self.corners[to] = self.corners[from] + down * needed;
        }
        self.origin += down * (top - (local[upper[0]].1 - margin));
    }

    pub fn contains(&self, p: iced::Point) -> bool {
        let mut sign = 0.0_f32;
        for n in 0..4 {
            let a = self.corners[n];
            let b = self.corners[(n + 1) % 4];
            let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            if cross.abs() > 0.01 {
                if sign != 0.0 && cross.signum() != sign {
                    return false;
                }
                sign = cross.signum();
            }
        }
        true
    }
}

/// The typing box's fill: the drawing's background moved a little towards
/// slate, so the box stands out on a dark model and on a white sheet, and the
/// text keeps the colours it was given for that background.
fn box_fill(bg: [f32; 4]) -> iced::Color {
    let mix = |bg: f32, slate: f32| bg + (slate - bg) * 0.2;
    iced::Color::from_rgb(mix(bg[0], 0.5), mix(bg[1], 0.6), mix(bg[2], 0.75))
}

impl OpenCADStudio {
    pub(in crate::app) fn open_table_cell_editor(
        &mut self,
        handle: Handle,
        row: usize,
        column: usize,
    ) -> bool {
        if self.table_edit_ui.table_cell_editor.is_some() && !self.commit_table_cell_editor() {
            return false;
        }
        let i = self.active_tab;
        if self.tabs[i].scene.is_layer_locked(handle) {
            return false;
        }
        let scene = &self.tabs[i].scene;
        let Some(EntityType::Table(table)) = scene.session.document.get_entity(handle) else {
            return false;
        };
        let (row, column, _, _) =
            crate::entities::table::widen_to_merged(table, (row, column, row, column));
        let Some(cell) = table.cell(row, column) else {
            return false;
        };
        use document::entities::table::CellStateFlags as F;
        if cell
            .state
            .intersects(F::CONTENT_LOCKED | F::CONTENT_READ_ONLY)
        {
            return false;
        }
        let Some(picture) =
            crate::entities::table::cell_picture(&scene.session.document, table, row, column)
        else {
            return false;
        };
        // A formula cell opens with its formula, like the reference does;
        // the value stays on screen everywhere else.
        let formula =
            crate::entities::table::cell_formula_text(&scene.session.document, table, row, column)
                .or_else(|| {
                    crate::entities::table::cell_formula_shown(
                        &scene.session.document,
                        table,
                        row,
                        column,
                    )
                });
        let initial = formula
            .clone()
            .unwrap_or_else(|| picture.text.value.clone());
        // The fields inside a shown formula, as char ranges of `initial`.
        let operands: Vec<_> = crate::entities::table::cell_formula_operands(
            &scene.session.document,
            table,
            row,
            column,
        )
        .into_iter()
        .map(|op| {
            let at = |b: usize| initial.get(..b).map_or(0, |s| s.chars().count());
            (Some(at(op.range.start)..at(op.range.end)), op)
        })
        .collect();
        let p = picture.text.insertion_point;
        let pos = DVec3::new(p.x, p.y, p.z);
        let template = picture.text.clone();
        self.tabs[i].active_cmd = None;
        self.command_line.input.clear();
        self.open_mtext_editor(pos, None, &initial, template.height, Some(template));
        // The table is an existing field host; committing is routed below.
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.editing = Some(handle);
            // A cell lies in its table, not in the working plane.
            ed.axes = [DVec3::X, DVec3::Y];
            if formula.is_some() {
                ed.cell_operands = operands;
                ed.cell_operands_text = ed.content.text();
            }
        }
        // A formula is edited as text and stored again as a formula field
        // on commit, not through the field host.
        if formula.is_none() {
            self.mtext_table_cell_fields(handle, row, column);
        }
        self.table_edit_ui.table_cell_editor = Some(TableCellEditor {
            tab_id: self.tabs[i].id,
            handle,
            row,
            column,
            original: initial,
            pending_move: None,
            picture,
        });
        let scene = &mut self.tabs[i].scene;
        scene.select_table_cells(crate::scene::TableCellSelection {
            table: handle,
            anchor: (row, column),
            end: (row, column),
        });
        self.tabs[i].snap_result = None;
        self.snap_ui.snap_dwell = None;
        // The editor opened as an ordinary MTEXT; now it wraps as its cell.
        self.rebuild_mtext_preview();
        self.refresh_table_cell_picture();
        true
    }

    pub(in crate::app) fn refresh_table_cell_picture(&mut self) {
        let Some(cell) = self.table_edit_ui.table_cell_editor.as_ref() else {
            return;
        };
        let i = self.active_tab;
        let scene = &mut self.tabs[i].scene;
        let Some(entity) = scene.session.document.get_entity(cell.handle) else {
            return;
        };
        let preview = if let Some(name) = cell.picture.block_name.as_deref() {
            let excluded = cell.picture.members.iter().copied().collect();
            let cache = crate::scene::cache::block_cache::BlockCache::build_for_block_excluding(
                &scene.session.document,
                name,
                crate::scene::cache::block_cache::BlockBuild {
                    bg_color: scene.current_bg(),
                    display_options: scene.display_settings.display_options,
                    ..crate::scene::cache::block_cache::BlockBuild::new(&Default::default())
                },
                &excluded,
            );
            crate::scene::tessellate_entity(
                &scene.session.document,
                &Default::default(),
                None,
                scene.current_bg(),
                1.0,
                None,
                entity,
                Some(&cache),
                None,
                None,
                None,
                &Default::default(),
                scene.display_settings.display_options,
            )
        } else if let EntityType::Table(table) = entity {
            let mut table = (**table).clone();
            if let Some(cell) = table.cell_mut(cell.row, cell.column) {
                cell.contents.clear();
            }
            crate::entities::table::tessellate_table(
                &table,
                &scene.session.document,
                false,
                crate::app::mtext_editor::preview_ink(scene.current_bg()),
                1.0,
                1.0,
                scene.display_settings.display_options.field_display,
            )
        } else {
            Vec::new()
        };
        scene.set_command_preview_hidden(&[cell.handle]);
        scene.table_edit.table_cell_editing = Some(cell.handle);
        scene.set_preview_wires(preview);
    }

    /// Alt+Enter (or Shift+Enter) in a cell editor starts a new line in the
    /// cell; plain Enter keeps writing the cell and moving down. `true` when
    /// the key was taken.
    pub(in crate::app) fn table_cell_line_break(&mut self, key: &str) -> bool {
        if !matches!(key, "ALT+ENTER" | "SHIFT+ENTER")
            || self.table_edit_ui.table_cell_editor.is_none()
            || self.mtext_editor.is_none()
        {
            return false;
        }
        self.mtext_type("\n");
        true
    }

    pub(in crate::app) fn close_table_cell_editor(&mut self) {
        let Some(cell) = self.table_edit_ui.table_cell_editor.take() else {
            return;
        };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == cell.tab_id) {
            tab.scene.set_command_preview_hidden(&[]);
            tab.scene.table_edit.table_cell_editing = None;
            tab.scene.set_preview_wires(Vec::new());
            tab.snap_result = None;
        }
        self.close_mtext_editor();
    }

    pub(in crate::app) fn commit_table_cell_editor(&mut self) -> bool {
        let (Some(cell), Some(ed)) = (self.table_edit_ui.table_cell_editor.as_ref(), self.mtext_editor.as_ref())
        else {
            return false;
        };
        let Some(i) = self.tabs.iter().position(|t| t.id == cell.tab_id) else {
            self.close_table_cell_editor();
            return true;
        };
        let (handle, row, column) = (cell.handle, cell.row, cell.column);
        if ed.draft_error().is_some() || self.tabs[i].scene.is_layer_locked(handle) {
            return false;
        }
        let value = ed.build_mtext().value;
        // A colour over a whole formula becomes the cell's text colour (the
        // edit command splits it off), so the checks see the formula.
        let checked = crate::entities::table::whole_text_formula_color(&value)
            .map_or(value.as_str(), |(formula, _)| formula)
            .to_string();
        let fields = ed.field_host.clone();
        if value == cell.original && !fields.as_ref().is_some_and(|f| f.has_changes()) {
            self.close_table_cell_editor();
            return true;
        }
        let Some(EntityType::Table(table)) = self.tabs[i].scene.session.document.get_entity(handle) else {
            self.close_table_cell_editor();
            return true;
        };
        if !self.table_edit_ui.table_cell_entry_typed
            && fields.is_none()
            && !crate::entities::table::typed_text_fits(
                &self.tabs[i].scene.session.document,
                table,
                row,
                column,
                &checked,
            )
        {
            self.ask_table_editor_value_type(handle, row, column, value);
            return false;
        }
        let mut command = crate::modules::annotate::table_cmd::TableCellEditCommand::new(
            handle, table, row, column,
        );
        if std::mem::take(&mut self.table_edit_ui.table_cell_entry_typed) {
            let (data_type, unit_type, picture) =
                crate::entities::table::entered_value_type(&checked);
            command = command.with_value_type(data_type, unit_type, &picture);
        }
        let Some(crate::command::CmdResult::Edit(DocumentEdit::ReplaceMany(mut replacements, _))) =
            command.on_text_input(&value)
        else {
            return false;
        };
        let Some((_, mut entities)) = replacements.pop() else {
            return false;
        };
        let Some(entity) = entities.pop() else {
            return false;
        };
        self.push_undo_snapshot(i, "TABLE CELL");
        self.close_table_cell_editor();
        if let Some(fields) = fields {
            if let Some(target) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                *target = entity;
            }
            fields.save_table_cell(
                &mut self.tabs[i].scene.session.document,
                handle,
                row,
                column,
                &value,
            );
            if let Some(EntityType::Table(table)) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                table.block_record_handle = None;
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        } else {
            let document = &mut self.tabs[i].scene.session.document;
            // An edited formula keeps the number format the old one had.
            let format = match document.get_entity(handle) {
                Some(EntityType::Table(table)) => {
                    crate::entities::table::cell_formula_format(document, table, row, column)
                        .or_else(|| {
                            crate::entities::table::cell_formula_shown_format(
                                document, table, row, column,
                            )
                        })
                }
                _ => None,
            };
            if let Some(target) = document.get_entity_mut(handle) {
                *target = entity;
            }
            // The typed text replaced any old formula field: drop its objects,
            // then a typed formula is stored as a formula field.
            document.prune_table_fields(handle);
            crate::entities::table::typed_formula_to_field_with_format(
                document,
                handle,
                row,
                column,
                format.as_deref(),
            );
            if let Some(EntityType::Table(table)) = document.get_entity_mut(handle) {
                table.block_record_handle = None;
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        }
        self.tabs[i].dirty = true;
        self.finish_pending_history(i);
        self.refresh_properties();
        true
    }

    /// Ctrl+V over selected cells: one value goes into every selected cell;
    /// a tab- and line-separated block fills from the top-left one.
    ///
    /// Cells copied in the program come back as they were copied, as long
    /// as the clipboard still holds their text.
    pub(in crate::app) fn paste_into_table_cells(&mut self, text: &str) {
        let i = self.active_tab;
        let Some(sel) = self.tabs[i].scene.session.selection_set.table_cells else {
            return;
        };
        let hash = Self::clipboard_text_hash(text);
        if self.copied.table_cells.as_ref().is_some_and(|copied| copied.hash == hash) {
            self.paste_copied_table_cells();
            return;
        }
        let handle = sel.table;
        if self.tabs[i].scene.is_layer_locked(handle) {
            return;
        }
        let rows = crate::modules::draw::clipboard::pastespec::text_cells(text);
        let (top, left) = (sel.anchor.0.min(sel.end.0), sel.anchor.1.min(sel.end.1));
        let (bottom, right) = (sel.anchor.0.max(sel.end.0), sel.anchor.1.max(sel.end.1));
        let targets: Vec<(usize, usize, &str)> = match rows.as_slice() {
            [] => return,
            [only] if only.len() == 1 => (top..=bottom)
                .flat_map(|row| (left..=right).map(move |column| (row, column, only[0].as_str())))
                .collect(),
            _ => rows
                .iter()
                .enumerate()
                .flat_map(|(r, values)| {
                    values
                        .iter()
                        .enumerate()
                        .map(move |(c, value)| (top + r, left + c, value.as_str()))
                })
                .collect(),
        };
        let mut changed = false;
        for (row, column, value) in targets {
            let document = &self.tabs[i].scene.session.document;
            let Some(EntityType::Table(table)) = document.get_entity(handle) else {
                break;
            };
            use document::entities::table::CellStateFlags as F;
            // A merged range is written through its top-left cell only.
            let (r, c, _, _) =
                crate::entities::table::widen_to_merged(table, (row, column, row, column));
            if (r, c) != (row, column)
                || table.cell(row, column).is_none_or(|cell| {
                    cell.state.intersects(F::CONTENT_LOCKED | F::CONTENT_READ_ONLY)
                })
            {
                continue;
            }
            let mut command = crate::modules::annotate::table_cmd::TableCellEditCommand::new(
                handle, table, row, column,
            );
            let Some(crate::command::CmdResult::Edit(DocumentEdit::ReplaceMany(mut replacements, _))) =
                command.on_text_input(value)
            else {
                continue;
            };
            let Some(entity) = replacements.pop().and_then(|(_, mut entities)| entities.pop())
            else {
                continue;
            };
            if !changed {
                self.push_undo_snapshot(i, "TABLE CELL");
                changed = true;
            }
            let document = &mut self.tabs[i].scene.session.document;
            if let Some(target) = document.get_entity_mut(handle) {
                *target = entity;
            }
            document.prune_table_fields(handle);
            crate::entities::table::typed_formula_to_field(document, handle, row, column);
        }
        if !changed {
            return;
        }
        if let Some(EntityType::Table(table)) = self.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            table.block_record_handle = None;
        }
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
        self.finish_pending_history(i);
        self.refresh_properties();
    }

    pub(in crate::app) fn table_editor_step(
        &mut self,
        dr: isize,
        dc: isize,
        tab: bool,
    ) -> Task<Message> {
        let Some(cell) = self.table_edit_ui.table_cell_editor.as_mut() else {
            return Task::none();
        };
        let (handle, row, column) = (cell.handle, cell.row, cell.column);
        cell.pending_move = Some((dr, dc, tab));
        if !self.commit_table_cell_editor() {
            return Task::none();
        }
        let i = self.active_tab;
        let Some(EntityType::Table(table)) = self.tabs[i].scene.session.document.get_entity(handle) else {
            return Task::none();
        };
        let columns = table.column_count();
        let rows = table.row_count();
        let span = crate::entities::table::widen_to_merged(table, (row, column, row, column));
        let mut next = if tab {
            (row * columns + column)
                .checked_add_signed(dc)
                .map(|n| (n / columns, n % columns))
        } else {
            Some((
                if dr > 0 {
                    span.2 + 1
                } else {
                    row.saturating_add_signed(dr)
                },
                if dc > 0 {
                    span.3 + 1
                } else {
                    column.saturating_add_signed(dc)
                },
            ))
        };
        // Linear navigation skips merged followers and content-locked cells.
        if tab {
            while let Some((r, c)) = next.filter(|(r, _)| *r < rows) {
                let owner = crate::entities::table::widen_to_merged(table, (r, c, r, c));
                use document::entities::table::CellStateFlags as F;
                if (owner.0, owner.1) == (r, c)
                    && table.cell(r, c).is_some_and(|cell| {
                        !cell
                            .state
                            .intersects(F::CONTENT_LOCKED | F::CONTENT_READ_ONLY)
                    })
                {
                    break;
                }
                next = (r * columns + c)
                    .checked_add_signed(dc)
                    .map(|n| (n / columns, n % columns));
            }
        }
        if tab && dc < 0 && next.is_none() {
            next = Some((row, column));
        }
        if tab && dc > 0 && next.is_some_and(|(r, _)| r >= rows) {
            let mut extended = (**table).clone();
            let Some(mut added) = extended.rows.last().cloned() else {
                return Task::none();
            };
            for cell in &mut added.cells {
                cell.contents.clear();
            }
            extended.rows.push(added);
            extended.block_record_handle = None;
            self.push_undo_snapshot(i, "TABLE INSERT ROW");
            self.tabs[i]
                .scene
                .update_entity(EntityType::Table(Box::new(extended)));
            self.finish_pending_history(i);
            self.tabs[i].dirty = true;
            self.open_table_cell_editor(handle, rows, 0);
            return self.unfocus_widgets();
        }
        if let Some((r, c)) = next.filter(|(r, c)| *r < rows && *c < columns) {
            self.open_table_cell_editor(handle, r, c);
        }
        self.unfocus_widgets()
    }

    pub(in crate::app) fn table_cell_canvas(&self) -> Option<CellCanvas> {
        let cell = self.table_edit_ui.table_cell_editor.as_ref()?;
        let ed = self.mtext_editor.as_ref()?;
        let tab = &self.tabs[self.active_tab];
        if tab.id != cell.tab_id || tab.active_cmd.is_some() {
            return None;
        }
        let size = tab.scene.selection.borrow().view.vp_size;
        let (camera, bounds) = tab.scene.viewport_edit_frame(size).unwrap_or_else(|| {
            (
                tab.scene.view_state.camera.borrow().clone(),
                tab.scene.active_model_tile_bounds(size.0, size.1),
            )
        });
        let project = |p| {
            camera
                .project(p, bounds)
                .map(|p| iced::Point::new(p.x + bounds.x, p.y + bounds.y))
        };
        let world = |x, y| {
            let p = cell.picture.text.insertion_point;
            let p =
                cell.picture
                    .transform
                    .apply(document::types::Vector3::new(p.x + x, p.y + y, p.z));
            DVec3::new(p.x, p.y, p.z)
        };
        let origin = project(world(0.0, 0.0))?;
        let x = project(world(1.0, 0.0))? - origin;
        let y = project(world(0.0, 1.0))? - origin;
        if (x.x * y.y - x.y * y.x).abs() < 1e-8 {
            return None;
        }
        let corners = cell.picture.corners.map(project);
        let mut canvas = CellCanvas {
            origin,
            x,
            y,
            height: ed.height_value() as f32,
            corners: [corners[0]?, corners[1]?, corners[2]?, corners[3]?],
            fill: Some(box_fill(tab.scene.current_bg())),
        };
        // The caret's place on an empty last line has a box too.
        let text = ed
            .glyph_boxes
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), b| (lo.min(b.ymin), hi.max(b.ymax)));
        if text.0 <= text.1 {
            canvas.grow_down(
                text,
                cell.picture.margin as f32,
                ed.rotation_input_value().unwrap_or(0.0) as f32,
            );
        }
        Some(canvas)
    }

    pub(in crate::app) fn table_editor_click(&mut self, point: iced::Point) -> Task<Message> {
        let Some(cell) = self.table_edit_ui.table_cell_editor.as_ref() else {
            return Task::none();
        };
        let handle = cell.handle;
        let i = self.active_tab;
        let scene = &self.tabs[i].scene;
        let size = scene.selection.borrow().view.vp_size;
        let (camera, bounds) = scene.viewport_edit_frame(size).unwrap_or_else(|| {
            (
                scene.view_state.camera.borrow().clone(),
                scene.active_model_tile_bounds(size.0, size.1),
            )
        });
        let world = camera.pick_on_target_plane(point, bounds);
        let next = match scene.session.document.get_entity(handle) {
            Some(EntityType::Table(table)) => {
                let style =
                    table
                        .table_style_handle
                        .and_then(|h| match scene.session.document.objects.get(&h) {
                            Some(document::objects::ObjectType::TableStyle(s)) => Some(&**s),
                            _ => None,
                        });
                crate::modules::annotate::table_cmd::table_cell_at(table, style, world)
            }
            _ => None,
        };
        if self.commit_table_cell_editor() {
            if let Some(hit) = next.filter(|hit| !hit.locked) {
                self.open_table_cell_editor(handle, hit.row, hit.column);
                return self.unfocus_widgets();
            }
        }
        Task::none()
    }
}
