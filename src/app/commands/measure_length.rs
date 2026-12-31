//! `MEASURELENGTH` (`MEASUREGEOM` › Length): the total length of picked parts
//! and objects, with a list beside the drawing that takes them out again
//! (#6463). Nothing in the drawing changes.
//!
//! Every pick and every click in the list is one step on [`LengthState`];
//! after it the command, its highlights and the list are made anew from it.

use super::*;
use crate::app::tool_form::{FormRead, ToolForm};
use crate::app::ModalKind;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::scene::model::wire_model::WireModel;
use crate::scene::sub_select::{nearest_part, part_count, part_is_arc, part_length, segment_index_points};
use document::{Document, EntityType, Handle};
use glam::DVec3;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogEvent, DialogRow, HorizontalAlign};
use std::collections::BTreeSet;

const NAME: &str = "MEASURELENGTH";

/// The units a length can be read and shown in, with their size in metres.
const UNITS: [(&str, i16, f64); 8] = [
    ("mm", 4, 0.001),
    ("cm", 5, 0.01),
    ("m", 6, 1.0),
    ("km", 7, 1000.0),
    ("in", 1, 0.0254),
    ("ft", 2, 0.3048),
    ("yd", 10, 0.9144),
    ("mi", 3, 1609.344),
];

/// What of an object counts.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    Whole,
    Segments(BTreeSet<usize>),
}

#[derive(Default)]
pub(in crate::app) struct LengthState {
    tab: Option<u64>,
    /// Picks take the whole object, not the segment under the cursor.
    whole: bool,
    entries: Vec<(Handle, Part)>,
    /// The unit of the drawing and the one to show, as places in [`UNITS`]:
    /// the drawing's own format without a second one.
    from: usize,
    to: Option<usize>,
    /// Decimals of a converted length: those of the drawing (LUPREC).
    places: usize,
    /// "Select objects" runs for the list.
    selecting: bool,
}

/// A line of the list.
struct Row {
    entry: usize,
    segment: Option<usize>,
    title: String,
    length: f64,
}

fn whole_length(entity: &EntityType) -> Option<f64> {
    let count = part_count(entity);
    let length = if count > 0 {
        (0..count).filter_map(|index| part_length(entity, index)).sum()
    } else {
        crate::entities::curve::entity_curve(entity)?.curve.length()
    };
    (length.is_finite() && length > 0.0).then_some(length)
}

impl LengthState {
    /// A pick on `entity`: what was not counted is, and what was is not.
    fn pick(&mut self, entity: &EntityType, point: DVec3) {
        let handle = entity.common().handle;
        let count = part_count(entity);
        let place = self.entries.iter().position(|(known, _)| *known == handle);
        let part = nearest_part(entity, point).filter(|_| !self.whole && count > 1);
        let next = match (part, place.map(|place| &self.entries[place].1)) {
            (None, Some(Part::Whole)) => None,
            (None, _) => Some(Part::Whole),
            (Some(index), None) => Some(Part::Segments([index].into())),
            (Some(index), Some(known)) => {
                let mut parts = match known {
                    Part::Whole => (0..count).collect(),
                    Part::Segments(parts) => parts.clone(),
                };
                if !parts.remove(&index) {
                    parts.insert(index);
                }
                match parts.len() {
                    0 => None,
                    all if all == count => Some(Part::Whole),
                    _ => Some(Part::Segments(parts)),
                }
            }
        };
        match (place, next) {
            (Some(place), Some(next)) => self.entries[place].1 = next,
            (Some(place), None) => {
                self.entries.remove(place);
            }
            (None, Some(next)) => self.entries.push((handle, next)),
            (None, None) => {}
        }
    }

    fn add_whole(&mut self, handle: Handle) {
        match self.entries.iter_mut().find(|(known, _)| *known == handle) {
            Some((_, part)) => *part = Part::Whole,
            None => self.entries.push((handle, Part::Whole)),
        }
    }

    fn rows(&self, document: &Document) -> Vec<Row> {
        let mut rows = Vec::new();
        for (entry, (handle, part)) in self.entries.iter().enumerate() {
            let Some(entity) = document.get_entity(*handle) else { continue };
            let name = crate::i18n::translate(crate::entities::traits::entity_type_name(entity)).into_owned();
            match part {
                Part::Whole => {
                    rows.extend(whole_length(entity).map(|length| Row { entry, segment: None, title: name, length }));
                }
                Part::Segments(parts) => rows.extend(parts.iter().filter_map(|&index| {
                    let kind = if part_is_arc(entity, index) { crate::t!("arc") } else { crate::t!("line") };
                    let number = index + 1;
                    let title = crate::tf!("{name}, segment {number} ({kind})").into_owned();
                    Some(Row { entry, segment: Some(index), title, length: part_length(entity, index)? })
                })),
            }
        }
        rows
    }

    /// Take the line at `row` out of the count.
    fn remove(&mut self, row: &Row) {
        let whole = match (&mut self.entries[row.entry].1, row.segment) {
            (Part::Segments(parts), Some(index)) => {
                parts.remove(&index);
                parts.is_empty()
            }
            _ => true,
        };
        if whole {
            self.entries.remove(row.entry);
        }
    }

    fn text(&self, length: f64) -> String {
        match self.to {
            // Rounded for the eye only: the sum is of the full lengths.
            Some(to) => {
                let places = self.places.clamp(3, 8);
                format!("{:.places$} {}", length * UNITS[self.from].2 / UNITS[to].2, UNITS[to].0)
            }
            None => crate::entities::prompt_values::length(length),
        }
    }

    fn halos(&self, document: &Document) -> Vec<WireModel> {
        let ring = |handle: &Handle, points| WireModel::halo(&handle.value().to_string(), points, WireModel::SELECTED);
        self.entries
            .iter()
            .filter_map(|(handle, part)| Some((handle, part, document.get_entity(*handle)?)))
            .flat_map(|(handle, part, entity)| match part {
                Part::Whole => crate::command::entity_halo(entity, WireModel::SELECTED).into_iter().collect::<Vec<_>>(),
                Part::Segments(parts) => parts
                    .iter()
                    .filter_map(|&index| Some(ring(handle, segment_index_points(entity, index)?)))
                    .collect(),
            })
            .collect()
    }
}

struct LengthCommand {
    whole: bool,
    counted: usize,
    halos: Vec<WireModel>,
}

fn step(line: impl std::fmt::Display) -> CmdResult {
    CmdResult::Dispatch(format!("MEASURELENGTHSTEP {line}"))
}

impl CadCommand for LengthCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        if self.whole {
            crate::t!("MEASURELENGTH  Pick an object to add it or take it out:").into_owned()
        } else {
            crate::t!("MEASURELENGTH  Pick a segment to add it or take it out:").into_owned()
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let mut options = vec![
            if self.whole { CmdOption::new("Segments", "S") } else { CmdOption::new("Whole objects", "W") },
            CmdOption::new("Add selection", "A"),
        ];
        if self.counted > 0 {
            options.push(CmdOption::new("Clear", "C"));
        }
        options
    }

    fn input_kind(&self) -> InputKind {
        InputKind::SingleToken
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
        Some(match word.as_str() {
            "S" | "SEGMENTS" => step("segments"),
            "W" | "WHOLE" => step("whole"),
            "A" | "ADD" => step("select"),
            "C" | "CLEAR" => step("clear"),
            _ => return None,
        })
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        step(format!("pick {:X} {} {} {}", handle.value(), pt.x, pt.y, pt.z))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        step("done")
    }

    fn on_escape(&mut self) -> CmdResult {
        step("cancel")
    }

    fn on_preview_wires(&mut self, _pt: DVec3) -> Vec<WireModel> {
        self.halos.clone()
    }
}

impl OpenCADStudio {
    /// Whether the list of MEASURELENGTH stands beside its running command.
    pub(in crate::app) fn measures_length(&self, i: usize) -> bool {
        self.dialogs.total_length.tab == Some(self.tabs[i].id)
    }

    /// The list outlived its command: another one took its place.
    pub(in crate::app) fn length_list_lost_its_command(&self) -> bool {
        let state = &self.dialogs.total_length;
        let Some(tab) = state.tab else { return false };
        let runs = |command: &Option<Box<dyn CadCommand>>| {
            command.as_ref().is_some_and(|command| command.name() == NAME || state.selecting)
        };
        !self.tabs.iter().any(|t| t.id == tab && (runs(&t.active_cmd) || runs(&t.suspended_cmd)))
    }

    /// The command, its highlights and the list as the state has them.
    fn show_length(&mut self, i: usize) {
        let document = &self.tabs[i].scene.session.document;
        let state = &self.dialogs.total_length;
        let rows = state.rows(document);
        let command = LengthCommand { whole: state.whole, counted: rows.len(), halos: state.halos(document) };
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.refresh_active_cmd_preview(i);
        if !self.lifecycle.headless {
            self.show_length_list(rows);
        }
    }

    fn length_total(&self, rows: &[Row]) -> String {
        let total = self.dialogs.total_length.text(rows.iter().map(|row| row.length).sum());
        let count = rows.len();
        crate::tf!("Total of {count} item(s): {total}").into_owned()
    }

    fn show_length_list(&mut self, rows: Vec<Row>) {
        let state = &self.dialogs.total_length;
        // The window keeps the size it opens with: there is room for a few
        // rows from the start, and more of them scroll.
        const ROOM: usize = 6;
        let list = (0..rows.len().max(ROOM))
            .map(|index| {
                let row = rows.get(index);
                DialogControl::ListRow {
                    id: format!("row{index}"),
                    title: row.map_or(" ".into(), |row| format!("L{}  {}", index + 1, row.title)),
                    detail: None,
                    detail_style: Default::default(),
                    mark: None,
                    note: row.map(|row| state.text(row.length)),
                    button: row.map(|_| "×".into()),
                    icon: None,
                    tree: Default::default(),
                    heads_group: false,
                }
            })
            .collect();
        let units: Vec<String> = UNITS.iter().map(|(name, ..)| name.to_string()).collect();
        let shown = std::iter::once(crate::t!("As in the drawing").into_owned()).chain(units.iter().cloned()).collect();
        let choice = |id: &str, label: &str, options: Vec<String>, default_index: usize| DialogControl::Choice {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            options,
            default_index,
        };
        let button = |id: &str, label: &str| DialogControl::Button {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            action: None,
            align_h: None,
            width: None,
        };
        let mode = vec![crate::t!("Segments").into_owned(), crate::t!("Whole objects").into_owned()];
        let mut def = DialogDef::new(crate::t!("Total Length"))
            .with_control(choice("mode", "Pick", mode, usize::from(state.whole)))
            .with_control(DialogControl::Scroll { controls: list, max_height: 140.0 })
            .with_control(DialogControl::Label {
                id: "total".into(),
                text: self.length_total(&rows),
                align_h: Some(HorizontalAlign::Right),
            })
            .with_row(DialogRow::new(vec![
                choice("from", "Drawing unit", units, state.from),
                choice("to", "Show in", shown, state.to.map_or(0, |to| to + 1)),
            ]))
            .with_row(DialogRow::new(vec![button("copy", "Copy Total"), button("clear", "Clear")]));
        if state.to.is_none() {
            def.disabled = vec!["from".into()];
        }
        def.disabled.extend((rows.len()..ROOM).map(|index| format!("row{index}")));
        if rows.is_empty() {
            def.disabled.extend(["copy".to_string(), "clear".to_string()]);
        }
        def.submit_label = crate::t!("Done").into_owned();
        def.cancel_label = crate::t!("Cancel").into_owned();
        def.width = Some(430.0);
        if self.dialogs.length_list && self.tool_form().is_some() {
            self.replace_plugin_dialog(def);
        } else {
            self.dialogs.length_list = true;
            self.open_tool_form(
                def,
                ToolForm { event: length_event, accept: |app, _| app.update(Message::Command("MEASURELENGTHSTEP done".into())) },
            );
        }
    }

    /// The list goes with its command.
    pub(in crate::app) fn close_length_list(&mut self) {
        let had = std::mem::take(&mut self.dialogs.length_list);
        self.dialogs.total_length = LengthState::default();
        if had && self.tool_form().is_some() && self.focus_dialog(ModalKind::PluginDialog) {
            self.close_active_modal();
            self.tool_ui.tool_windows.retain(|tool| tool.kind != ModalKind::PluginDialog);
        }
    }

    fn length_step(&mut self, i: usize, line: &str) -> Task<Message> {
        let mut words = line.split_whitespace();
        let what = words.next().unwrap_or("");
        if !self.measures_length(i) {
            return Task::none();
        }
        let state = &mut self.dialogs.total_length;
        let document = &self.tabs[i].scene.session.document;
        match what {
            "pick" => {
                let handle = words.next().and_then(|hex| u64::from_str_radix(hex, 16).ok()).map(Handle::new);
                let at: Vec<f64> = words.filter_map(|word| word.parse().ok()).collect();
                match (handle.and_then(|handle| document.get_entity(handle)), at.as_slice()) {
                    (Some(entity), [x, y, z]) if whole_length(entity).is_some() => state.pick(entity, DVec3::new(*x, *y, *z)),
                    _ => self
                        .command_line
                        .push_error(crate::t!("This object has no length. Pick a line, an arc, a polyline or another curve.").as_ref()),
                }
            }
            "segments" => state.whole = false,
            "whole" => state.whole = true,
            "clear" => state.entries.clear(),
            "remove" => {
                let row = words.next().and_then(|word| word.parse::<usize>().ok());
                let rows = state.rows(document);
                if let Some(row) = row.and_then(|row| rows.get(row)) {
                    state.remove(row);
                }
            }
            "select" => {
                state.selecting = true;
                let command = crate::modules::draw::select::SelectObjectsCommand::new("MEASURELENGTH");
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                return Task::none();
            }
            "done" => {
                let rows = state.rows(document);
                let lines: Vec<String> = rows
                    .iter()
                    .enumerate()
                    .map(|(index, row)| format!("L{}  {}  {}", index + 1, row.title, state.text(row.length)))
                    .collect();
                let total = self.length_total(&rows);
                for line in lines {
                    self.command_line.push_output(&line);
                }
                self.command_line.push_output(&total);
                self.close_length_list();
                self.refresh_active_cmd_preview(i);
                return self.finish_dispatch(NAME);
            }
            "cancel" => {
                self.command_line.push_info(crate::t!("*Cancel*").as_ref());
                self.close_length_list();
                return self.finish_dispatch(NAME);
            }
            _ => {}
        }
        if self.lifecycle.headless {
            let total = self.length_total(&self.dialogs.total_length.rows(&self.tabs[i].scene.session.document));
            self.command_line.push_output(&total);
        }
        self.show_length(i);
        Task::none()
    }
}

fn length_event(app: &mut OpenCADStudio, event: &DialogEvent) -> Task<Message> {
    let i = app.active_tab;
    if !app.measures_length(i) {
        return Task::none();
    }
    let values = &event.current_values;
    let line = match event.control_id.as_str() {
        "mode" if values.index("mode") == 1 => "whole".to_string(),
        "mode" => "segments".into(),
        "clear" => "clear".into(),
        "from" | "to" => {
            let state = &mut app.dialogs.total_length;
            state.from = values.index("from").min(UNITS.len() - 1);
            state.to = values.index("to").checked_sub(1).filter(|to| *to < UNITS.len());
            "units".into()
        }
        "copy" => {
            let state = &app.dialogs.total_length;
            let rows = state.rows(&app.tabs[i].scene.session.document);
            return iced::clipboard::write(state.text(rows.iter().map(|row| row.length).sum())).discard();
        }
        id => match id.strip_prefix("row") {
            Some(row) if event.action == "button" => format!("remove {row}"),
            _ => return Task::none(),
        },
    };
    app.length_step(i, &line)
}

fn start_measure_length(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let picked = app.tabs[i].scene.selected_handles_in_order();
    if !(app.measures_length(i) && app.dialogs.total_length.selecting) {
        app.close_length_list();
        let header = &app.tabs[i].scene.session.document.header;
        let (units, places) = (header.insertion_units, header.linear_unit_precision.max(0) as usize);
        app.dialogs.total_length = LengthState {
            tab: Some(app.tabs[i].id),
            places,
            from: UNITS.iter().position(|(_, code, _)| *code == units).unwrap_or(0),
            ..Default::default()
        };
    }
    app.dialogs.total_length.selecting = false;
    let document = &app.tabs[i].scene.session.document;
    let known: Vec<Handle> = picked
        .iter()
        .copied()
        .filter(|handle| document.get_entity(*handle).and_then(whole_length).is_some())
        .collect();
    let left = picked.len() - known.len();
    if left > 0 {
        app.command_line.push_warning(crate::tf!("{left} selected object(s) without a length were left out.").as_ref());
    }
    for handle in known {
        app.dialogs.total_length.add_whole(handle);
    }
    app.tabs[i].scene.session.deselect_all();
    app.show_length(i);
    Some(app.finish_dispatch(command_text))
}

fn start_length_step(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest).to_string();
    Some(app.length_step(i, &rest))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["MEASURELENGTH"], start_measure_length));
inventory::submit!(crate::app::commands::AppCommandStart::internal(&["MEASURELENGTHSTEP"], start_length_step));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "MEASURELENGTHSTEP ", start: start_length_step });

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::StepInput;

    /// The example of #6463: two segments of a polyline, one taken out, the
    /// whole polyline, and nothing in the undo history.
    #[test]
    fn picked_segments_and_objects_add_up() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("PLINE 0,0 30,0 30,40 80,40 ");
        let _ = app.run_command_line("CIRCLE 200,0 10");
        app.finish_all_pending_history();
        let depth = app.tabs[i].history.undo_stack.len();
        let handles: Vec<Handle> = app.tabs[i].scene.session.document.entities().map(|e| e.common().handle).collect();
        let [line, circle] = [handles[0], handles[1]];
        let total = |app: &OpenCADStudio| {
            let rows = app.dialogs.total_length.rows(&app.tabs[i].scene.session.document);
            (rows.len(), (rows.iter().map(|row| row.length).sum::<f64>() * 1e6).round() / 1e6)
        };
        let _ = app.run_command_line("MEASURELENGTH");
        let pick = |app: &mut OpenCADStudio, handle, x: f64, y: f64| {
            let _ = app.feed_command(StepInput::EntityPick(handle, DVec3::new(x, y, 0.0)));
        };
        pick(&mut app, line, 15.0, 0.0);
        pick(&mut app, line, 60.0, 40.0);
        assert_eq!(total(&app), (2, 80.0));
        let _ = app.length_step(i, "remove 0");
        assert_eq!(total(&app), (1, 50.0));
        let _ = app.feed_active_cmd("W");
        pick(&mut app, line, 60.0, 40.0);
        assert_eq!(total(&app), (1, 120.0));
        pick(&mut app, circle, 210.0, 0.0);
        assert_eq!(total(&app), (2, ((120.0 + 20.0 * std::f64::consts::PI) * 1e6).round() / 1e6));
        pick(&mut app, circle, 210.0, 0.0);
        // One segment out of a whole polyline leaves the others.
        let _ = app.feed_active_cmd("S");
        pick(&mut app, line, 30.0, 20.0);
        assert_eq!(total(&app), (2, 80.0));
        let state = &mut app.dialogs.total_length;
        (state.from, state.to) = (0, Some(2));
        assert_eq!(state.text(120.0), format!("{:.*} m", state.places.clamp(3, 8), 0.12));
        assert!(app.tool_form().is_some(), "the list");
        assert!(app.tabs[i].active_cmd.is_some());
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.tabs[i].active_cmd.is_none() && app.tool_form().is_none());
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        // Cancel in the list ends the command too.
        let _ = app.run_command_line("MEASURELENGTH");
        let _ = app.on_plugin_dialog_cancel();
        assert!(app.tabs[i].active_cmd.is_none() && app.tool_form().is_none());
        // Another command takes the list along.
        let _ = app.run_command_line("MEASURELENGTH");
        let _ = app.update(Message::Command("LINE".into()));
        assert!(app.length_list_lost_its_command() || app.tool_form().is_none());
    }
}
