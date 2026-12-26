//! KEYNOTE: the drawing's keynote list, its tags and its legends.
//!
//! Alone it opens and closes the Keynotes palette. With an option it does one
//! step, which is also what the palette's buttons run: `PLACE key`,
//! `ADD key text`, `NOTUSED key`, `DELETE key`, `CONVERT`, `LEGEND`,
//! `UPDATE`, `IMPORT`, `EXPORT`. A key with spaces stands in quotes.

use document::entities::{MultiLeader, Table};
use document::{EntityType, Handle};
use iced::Task;
use ocs_session::keynotes::{self as notes, Keynote, Tag};

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::scene::ChangeKind;
use crate::ui::window::keynotes::{Edit, KeynotesMsg as Msg, SelectedTags};

/// The first word of `line` and what follows it; quotes keep spaces in it.
pub(super) fn first_word(line: &str) -> (&str, &str) {
    let line = line.trim();
    let (word, rest) = match line.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        Some(quoted) => quoted,
        None => line.split_once(char::is_whitespace).unwrap_or((line, "")),
    };
    (word, rest.trim())
}

fn start_keynote(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.set_keynotes_palette(!app.palettes.keynotes.show);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["KEYNOTE"], start_keynote));

fn start_keynote_step(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let (_, line) = first_word(command_text);
    let (step, rest) = first_word(line);
    app.tabs[i].active_cmd = None;
    match step.to_ascii_uppercase().as_str() {
        "PLACE" => app.place_keynote(i, first_word(rest).0),
        "ADD" => {
            let (key, text) = first_word(rest);
            app.save_keynote(i, None, key, text);
        }
        "NOTUSED" => app.withdraw_keynote(i, first_word(rest).0, false),
        "DELETE" => app.withdraw_keynote(i, first_word(rest).0, true),
        "CONVERT" => app.convert_leaders(i),
        "LEGEND" => {
            let command = crate::modules::annotate::keynote_cmd::KeynoteLegendCommand;
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
        }
        "LEGENDAT" => app.place_keynote_legend(i, rest),
        "UPDATE" => {
            app.push_undo_snapshot(i, "KEYNOTE");
            let (tags, legends) = app.apply_keynotes(i);
            app.command_line
                .push_output(crate::tf!("KEYNOTE: {tags} tag(s) and {legends} legend(s) updated.").as_ref());
        }
        "IMPORT" => return Some(app.on_keynotes(Msg::Import)),
        "EXPORT" => return Some(app.on_keynotes(Msg::Export)),
        _ => return None,
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "KEYNOTE ", start: start_keynote_step });

impl OpenCADStudio {
    pub(in crate::app) fn set_keynotes_palette(&mut self, open: bool) {
        let id = crate::ui::dock::PanelId::Keynotes;
        self.palettes.keynotes.show = open;
        if open {
            self.dock_open_at_default(id);
            self.refresh_keynotes_palette();
        } else {
            self.palettes.keynotes.edit = None;
            self.dock_unpeek(id);
        }
    }

    /// The open palette's rows and its band of selected tags, built again
    /// when the drawing or the selection changed.
    pub(in crate::app) fn refresh_keynotes_palette(&mut self) {
        if !self.palettes.keynotes.show {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let rows_key = (tab.id, tab.edit_revision, tab.scene.epochs.geometry_epoch);
        let selection = &tab.scene.session.selection_set;
        let tags_key = (rows_key.0, rows_key.1, rows_key.2, selection.membership_generation);
        let palette = &mut self.palettes.keynotes;
        if palette.rows_key != Some(rows_key) {
            if palette.rows_key.is_some_and(|old| old.0 != rows_key.0) {
                palette.edit = None;
            }
            let mut rows: Vec<(Keynote, usize)> = notes::list(doc).into_iter().map(|note| (note, 0)).collect();
            let at: rustc_hash::FxHashMap<String, usize> =
                rows.iter().enumerate().map(|(at, (note, _))| (note.key.to_ascii_lowercase(), at)).collect();
            if !rows.is_empty() {
                for tag in doc.entities().filter_map(|entity| notes::tag(entity.common())) {
                    if let Some(at) = at.get(&tag.key.to_ascii_lowercase()) {
                        rows[*at].1 += 1;
                    }
                }
            }
            palette.picked.take_if(|key| !at.contains_key(&key.to_ascii_lowercase()));
            palette.rows = rows;
            palette.rows_key = Some(rows_key);
        }
        if palette.tags_key != Some(tags_key) {
            let mut tags = selection.selected.iter().filter_map(|handle| notes::tag(doc.get_entity(*handle)?.common()));
            palette.tags = tags.next().map_or_else(SelectedTags::default, |first| SelectedTags {
                count: 1 + tags.count(),
                with_text: first.with_text,
                qualifier: first.qualifier,
            });
            palette.tags_key = Some(tags_key);
        }
    }

    fn keynote_unknown(&mut self, key: &str) {
        self.command_line.push_error(crate::tf!("KEYNOTE: no keynote '{key}'.").as_ref());
    }

    /// Start MULTILEADER with the text and the mark of the note `key`.
    fn place_keynote(&mut self, i: usize, key: &str) {
        let list = notes::list(&self.tabs[i].scene.session.document);
        let Some(note) = notes::find(&list, key) else {
            return self.keynote_unknown(key);
        };
        let tag = Tag { key: note.key.clone(), ..Tag::default() };
        let text = notes::tag_text(&list, &tag).unwrap_or_default();
        let mut mark = document::xdata::ExtendedDataRecord::new(notes::TAG_APP);
        for value in notes::tag_values(&tag) {
            mark.add_value(value);
        }
        self.tabs[i].scene.session.ensure_app_id(notes::TAG_APP);
        let command = super::dim::mleader_command(self, i).with_marked_text(text, mark);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// Write the note `key`: a new one, or the one that was `old`, whose tags
    /// take the new key. One undo step. False when the key is empty or taken.
    fn save_keynote(&mut self, i: usize, old: Option<&str>, key: &str, text: &str) -> bool {
        let (key, text) = (key.trim(), text.trim());
        let mut list = notes::list(&self.tabs[i].scene.session.document);
        let same = old.is_some_and(|old| old.eq_ignore_ascii_case(key));
        if key.is_empty() {
            return false;
        }
        if !same && notes::find(&list, key).is_some() {
            self.command_line.push_error(crate::tf!("KEYNOTE: {key} is already in the list.").as_ref());
            return false;
        }
        if let Some(old) = old {
            list.retain(|note| !note.key.eq_ignore_ascii_case(old));
        }
        notes::merge(&mut list, vec![Keynote { key: key.into(), text: text.into(), not_used: false }]);
        self.push_undo_snapshot(i, "KEYNOTE");
        if let Some(old) = old.filter(|old| *old != key) {
            self.edit_tags(i, |tag| {
                if tag.key.eq_ignore_ascii_case(old) {
                    tag.key = key.to_string();
                }
            }, None);
        }
        self.store_keynotes(i, &list);
        true
    }

    /// Take a note out of use: its key stays as `Not used`, so that the other
    /// keys keep their numbers. `delete` removes it for good, unless tags
    /// still show it.
    fn withdraw_keynote(&mut self, i: usize, key: &str, delete: bool) {
        let doc = &self.tabs[i].scene.session.document;
        let mut list = notes::list(doc);
        let Some(at) = list.iter().position(|note| note.key.eq_ignore_ascii_case(key)) else {
            return self.keynote_unknown(key);
        };
        let tags = doc.entities().filter_map(|entity| notes::tag(entity.common()));
        let count = tags.filter(|tag| tag.key.eq_ignore_ascii_case(key)).count();
        if delete && count == 0 {
            list.remove(at);
        } else {
            // The button takes a withdrawn note back into use.
            list[at].not_used = delete || !list[at].not_used;
            if delete {
                self.command_line.push_info(
                    crate::tf!("KEYNOTE: {key} is still on {count} tag(s), so it stays in the list as not used.").as_ref(),
                );
            }
        }
        self.push_undo_snapshot(i, "KEYNOTE");
        self.store_keynotes(i, &list);
    }

    fn store_keynotes(&mut self, i: usize, list: &[Keynote]) {
        notes::store(&mut self.tabs[i].scene.session.document, list);
        self.apply_keynotes(i);
        self.tabs[i].dirty = true;
        self.palettes.keynotes.rows_key = None;
    }

    /// Bring the text of every tag and the legends of the sheet on screen up
    /// to date with the list; how many of each changed. Within the caller's
    /// undo step.
    fn apply_keynotes(&mut self, i: usize) -> (usize, usize) {
        let scene = &mut self.tabs[i].scene;
        let doc = &mut scene.session.document;
        let list = notes::list(doc);
        let stale = notes::stale_tags(doc, &list);
        for (handle, text) in &stale {
            if let Some(EntityType::MultiLeader(leader)) = doc.get_entity_mut(*handle) {
                leader.set_text(text);
            }
        }
        let changes: Vec<_> = stale.iter().map(|(handle, _)| (*handle, ChangeKind::Modified)).collect();
        scene.bump_entities(&changes);
        let legends = self.stale_keynote_legends(i);
        let count = legends.len();
        for (handle, table) in legends {
            let scene = &mut self.tabs[i].scene;
            if let Some(entity) = scene.session.document.get_entity_mut(handle) {
                *entity = EntityType::Table(Box::new(table));
            }
            scene.session.document.build_table_block(handle, Vec::new());
            scene.bump_entities(&[(handle, ChangeKind::Modified)]);
        }
        if !stale.is_empty() || count > 0 {
            self.tabs[i].dirty = true;
        }
        (stale.len(), count)
    }

    /// The legends of a sheet follow its tags when the sheet opens: one undo
    /// step when something changed.
    pub(in crate::app) fn auto_update_keynote_legends(&mut self) {
        let i = self.active_tab;
        if self.tabs[i].is_start || self.stale_keynote_legends(i).is_empty() {
            return;
        }
        self.push_undo_snapshot(i, "KEYNOTE");
        self.apply_keynotes(i);
    }

    /// The notes a legend in the space on screen lists: those with a tag in
    /// that space or in one of its viewports, and the withdrawn ones.
    fn keynotes_shown(&self, i: usize) -> Vec<Keynote> {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let list = notes::list(doc);
        let tags_in = |block: Handle| {
            let handles = doc.block_records.iter().find(|record| record.handle == block);
            let handles = handles.map(|record| record.entity_handles.as_slice()).unwrap_or_default();
            handles.iter().filter_map(|handle| match doc.get_entity(*handle)? {
                EntityType::MultiLeader(leader) => Some((notes::tag(&leader.common)?.key.to_ascii_lowercase(), leader)),
                _ => None,
            })
        };
        let layer_shows = |leader: &MultiLeader, frozen: &[Handle]| {
            let layer = doc.layers.get(&leader.common.layer);
            !leader.common.invisible
                && layer.is_none_or(|layer| !layer.flags.off && !layer.flags.frozen && !frozen.contains(&layer.handle))
        };
        let here = scene.current_layout_block_handle();
        let mut used: rustc_hash::FxHashSet<String> =
            tags_in(here).filter(|(_, leader)| layer_shows(leader, &[])).map(|(key, _)| key).collect();
        for viewport in scene.layout_content_viewports().iter() {
            let (Some(frame), Some(EntityType::Viewport(vp))) = (scene.viewport_frame(*viewport), doc.get_entity(*viewport))
            else {
                continue;
            };
            for (key, leader) in tags_in(scene.model_space_block_handle()) {
                let at = leader.context.text_location;
                let paper = frame.model_to_paper(glam::DVec3::new(at.x, at.y, at.z));
                if layer_shows(leader, &vp.frozen_layers) && scene.viewport_displays_paper_point(*viewport, paper.truncate())
                {
                    used.insert(key);
                }
            }
        }
        list.into_iter().filter(|note| note.not_used || used.contains(&note.key.to_ascii_lowercase())).collect()
    }

    /// The legend table of the space on screen with its upper left corner at
    /// `at`.
    fn keynote_legend(&self, i: usize, at: [f64; 3]) -> Table {
        let shown = self.keynotes_shown(i);
        let doc = &self.tabs[i].scene.session.document;
        let mut table = crate::app::annotation_data::styled_grid_table(doc, at, shown.len(), &[1.44, 6.0]);
        table.set_cell_text(0, 0, crate::t!("Key").as_ref());
        table.set_cell_text(0, 1, crate::t!("Text").as_ref());
        for (row, note) in shown.iter().enumerate() {
            table.set_cell_text(row + 1, 0, &note.key);
            let unused = crate::t!("Not used");
            table.set_cell_text(row + 1, 1, if note.not_used { unused.as_ref() } else { &note.text });
        }
        crate::app::annotation_data::finish_grid_cells(&mut table);
        table
    }

    fn place_keynote_legend(&mut self, i: usize, at: &str) {
        let at: Vec<f64> = at.split(',').filter_map(|v| v.trim().parse().ok()).collect();
        let [x, y, z] = at[..] else { return };
        let table = self.keynote_legend(i, [x, y, z]);
        if table.rows.len() < 2 {
            self.command_line.push_error(crate::t!("KEYNOTE: no keynotes on this sheet.").as_ref());
            return;
        }
        self.push_undo_snapshot(i, "KEYNOTE");
        let Some(handle) = self.commit_entity_handle(EntityType::Table(Box::new(table))) else { return };
        crate::entities::dispatch::set_entity_xdata(
            &mut self.tabs[i].scene.session.document,
            handle,
            notes::LEGEND_APP,
            Some(vec![document::xdata::XDataValue::Integer16(1)]),
        );
    }

    /// The legends of the space on screen whose notes changed, as they should
    /// be: rows from the list, the rest (place, style, column widths) as the
    /// user left it.
    fn stale_keynote_legends(&self, i: usize) -> Vec<(Handle, Table)> {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let here = scene.current_layout_block_handle();
        let legends: Vec<&Table> = doc
            .block_records
            .iter()
            .filter(|record| record.handle == here)
            .flat_map(|record| &record.entity_handles)
            .filter_map(|handle| match doc.get_entity(*handle)? {
                EntityType::Table(table) if notes::is_legend(&table.common) => Some(&**table),
                _ => None,
            })
            .collect();
        if legends.is_empty() {
            return Vec::new();
        }
        let wanted = self.keynote_legend(i, [0.0; 3]);
        let texts = |table: &Table| -> Vec<[String; 2]> {
            let cell = |row, column| table.cell_text(row, column).unwrap_or_default().to_string();
            (1..table.rows.len()).map(|row| [cell(row, 0), cell(row, 1)]).collect()
        };
        let wanted_texts = texts(&wanted);
        legends
            .into_iter()
            .filter(|table| table.columns.len() == 2 && texts(table) != wanted_texts)
            .map(|table| {
                let mut new = table.clone();
                new.rows = wanted.rows.clone();
                // Rows both have keep their looks; the header stays as it is.
                for (row, old) in new.rows.iter_mut().zip(&table.rows) {
                    let cells = std::mem::take(&mut row.cells);
                    *row = old.clone();
                    if row.cells.len() != cells.len() {
                        row.cells = cells;
                        continue;
                    }
                    for (cell, new) in row.cells.iter_mut().zip(cells) {
                        cell.contents = new.contents;
                    }
                }
                if let (Some(row), Some(old)) = (new.rows.first_mut(), table.rows.first()) {
                    *row = old.clone();
                }
                (table.common.handle, new)
            })
            .collect()
    }

    /// Change the marks of the tags in `only`, or of every tag.
    fn edit_tags(&mut self, i: usize, change: impl Fn(&mut Tag), only: Option<&[Handle]>) {
        let doc = &mut self.tabs[i].scene.session.document;
        let changed: Vec<(Handle, Tag)> = doc
            .entities()
            .filter(|entity| only.is_none_or(|only| only.contains(&entity.common().handle)))
            .filter_map(|entity| {
                let old = notes::tag(entity.common())?;
                let mut tag = old.clone();
                change(&mut tag);
                (tag != old).then_some((entity.common().handle, tag))
            })
            .collect();
        for (handle, tag) in changed {
            crate::entities::dispatch::set_entity_xdata(doc, handle, notes::TAG_APP, Some(notes::tag_values(&tag)));
        }
    }

    /// One change of the selected tags: one undo step.
    fn edit_selected_tags(&mut self, change: impl Fn(&mut Tag)) {
        let i = self.active_tab;
        let selected = self.tabs[i].scene.selected_handles_in_order();
        self.push_undo_snapshot(i, "KEYNOTE");
        self.edit_tags(i, change, Some(&selected));
        self.apply_keynotes(i);
        self.palettes.keynotes.tags_key = None;
    }

    /// The selected multileaders become tags: a text the list has takes that
    /// note's key, another one goes into the list under the next number.
    fn convert_leaders(&mut self, i: usize) {
        let selected = self.tabs[i].scene.selected_handles_in_order();
        let doc = &self.tabs[i].scene.session.document;
        let mut list = notes::list(doc);
        let mut tags = Vec::new();
        for handle in selected {
            let Some(EntityType::MultiLeader(leader)) = doc.get_entity(handle) else { continue };
            let Some(text) = leader.text().filter(|_| notes::tag(&leader.common).is_none()) else { continue };
            let plain = crate::entities::table::strip_inline_format_codes(text);
            let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
            if words.is_empty() {
                continue;
            }
            let known = list.iter().find(|note| !note.not_used && note.text.eq_ignore_ascii_case(&words));
            let key = known.map(|note| note.key.clone()).unwrap_or_else(|| {
                let key = notes::next_number(&list);
                list.push(Keynote { key: key.clone(), text: words, not_used: false });
                key
            });
            tags.push((handle, Tag { key, ..Tag::default() }));
        }
        if tags.is_empty() {
            self.command_line.push_error(crate::t!("KEYNOTE: select one or more multileaders first.").as_ref());
            return;
        }
        self.push_undo_snapshot(i, "KEYNOTE");
        let count = tags.len();
        for (handle, tag) in tags {
            let doc = &mut self.tabs[i].scene.session.document;
            crate::entities::dispatch::set_entity_xdata(doc, handle, notes::TAG_APP, Some(notes::tag_values(&tag)));
        }
        self.store_keynotes(i, &list);
        self.command_line.push_output(crate::tf!("KEYNOTE: {count} leader(s) converted.").as_ref());
    }

    pub(in crate::app) fn on_keynotes(&mut self, message: Msg) -> Task<Message> {
        let i = self.active_tab;
        let picked = self.palettes.keynotes.picked.clone();
        match (message, picked) {
            (Msg::Search(text), _) => self.palettes.keynotes.search = text,
            (Msg::Pick(key), _) => self.palettes.keynotes.picked = Some(key),
            (Msg::Scrolled { offset, height }, _) => self.palettes.keynotes.scroll = (offset, height),
            (Msg::New, _) => {
                let key = notes::next_number(&notes::list(&self.tabs[i].scene.session.document));
                self.palettes.keynotes.edit = Some(Edit { key, ..Edit::default() });
            }
            (Msg::Edit, Some(key)) => {
                let list = notes::list(&self.tabs[i].scene.session.document);
                self.palettes.keynotes.edit = notes::find(&list, &key)
                    .map(|note| Edit { old: Some(note.key.clone()), key: note.key.clone(), text: note.text.clone() });
            }
            (Msg::EditKey(text), _) => {
                if let Some(edit) = &mut self.palettes.keynotes.edit {
                    edit.key = text;
                }
            }
            (Msg::EditText(text), _) => {
                if let Some(edit) = &mut self.palettes.keynotes.edit {
                    edit.text = text;
                }
            }
            (Msg::EditCancel, _) => self.palettes.keynotes.edit = None,
            (Msg::EditSubmit, _) => {
                if let Some(edit) = self.palettes.keynotes.edit.clone() {
                    if self.save_keynote(i, edit.old.as_deref(), &edit.key, &edit.text) {
                        self.palettes.keynotes.picked = Some(edit.key.trim().to_string());
                        self.palettes.keynotes.edit = None;
                    }
                }
            }
            // Not in Repeat or the recall: the user clicked a button.
            (Msg::Place, Some(key)) => return self.dispatch_unrecorded(&format!("KEYNOTE PLACE \"{key}\"")),
            (Msg::NotUsed, Some(key)) => return self.dispatch_unrecorded(&format!("KEYNOTE NOTUSED \"{key}\"")),
            (Msg::Delete, Some(key)) => return self.dispatch_unrecorded(&format!("KEYNOTE DELETE \"{key}\"")),
            (Msg::Legend, _) => return self.dispatch_unrecorded("KEYNOTE LEGEND"),
            (Msg::Convert, _) => return self.dispatch_unrecorded("KEYNOTE CONVERT"),
            (Msg::ShowText(on), _) => self.edit_selected_tags(|tag| tag.with_text = on),
            (Msg::Qualifier(text), _) => self.palettes.keynotes.tags.qualifier = text,
            (Msg::QualifierSubmit, _) => {
                let words = self.palettes.keynotes.tags.qualifier.trim().to_string();
                self.edit_selected_tags(|tag| tag.qualifier = words.clone());
            }
            (Msg::Import, _) => {
                return Task::perform(
                    async {
                        let file = crate::sys::file_dialog()
                            .set_title("KEYNOTE")
                            .add_filter(crate::t!("Tab-separated text").as_ref(), &["txt"])
                            .add_filter(crate::t!("All Files").as_ref(), &["*"])
                            .pick_file()
                            .await?;
                        Some(super::attout::decode(&file.read().await))
                    },
                    |text| Message::Keynotes(Msg::ImportPicked(text)),
                )
            }
            (Msg::ImportPicked(Some(text)), _) => self.import_keynotes(i, &text),
            (Msg::Export, _) => {
                let text = notes::to_text(&notes::list(&self.tabs[i].scene.session.document));
                return Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_title("KEYNOTE")
                            .set_file_name("keynotes.txt")
                            .add_filter(crate::t!("Tab-separated text").as_ref(), &["txt"])
                            .save_file()
                            .await
                            .map(|file| crate::sys::handle_path(&file));
                        (text, path)
                    },
                    |(text, path)| Message::Keynotes(Msg::ExportPicked(text, path)),
                );
            }
            (Msg::ExportPicked(text, Some(path)), _) => self.write_keynotes(&text, &path),
            (
                Msg::Edit | Msg::Place | Msg::NotUsed | Msg::Delete | Msg::ImportPicked(None) | Msg::ExportPicked(_, None),
                _,
            ) => {}
        }
        Task::none()
    }

    fn import_keynotes(&mut self, i: usize, text: &str) {
        let new = notes::from_text(text);
        if new.is_empty() {
            self.command_line.push_error(crate::t!("KEYNOTE: the file has no notes.").as_ref());
            return;
        }
        let count = new.len();
        let mut list = notes::list(&self.tabs[i].scene.session.document);
        notes::merge(&mut list, new);
        self.push_undo_snapshot(i, "KEYNOTE");
        self.store_keynotes(i, &list);
        self.command_line.push_output(crate::tf!("KEYNOTE: {count} note(s) imported.").as_ref());
    }

    fn write_keynotes(&mut self, text: &str, path: &std::path::Path) {
        let fname = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        #[cfg(target_arch = "wasm32")]
        let written: Result<(), String> = {
            crate::sys::download_bytes(&fname, text.as_bytes());
            Ok(())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let written = std::fs::write(path, text.as_bytes()).map_err(|error| error.to_string());
        let count = text.lines().count();
        match written {
            Ok(()) => self
                .command_line
                .push_output(crate::tf!("KEYNOTE: {count} note(s) written to \"{fname}\".").as_ref()),
            Err(e) => self.command_line.push_error(crate::tf!("KEYNOTE: write failed: {e}").as_ref()),
        }
    }
}
