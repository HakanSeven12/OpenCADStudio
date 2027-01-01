//! `MEASURELENGTH` (`MEASUREGEOM` › Length): the total length of picked parts
//! and objects, with a list beside the drawing that takes them out again
//! (#6463). Nothing in the drawing changes.
//!
//! Every pick and every click in the list is one step on [`LengthState`];
//! after it the command, its highlights and the list are made anew from it.

use super::*;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::scene::model::wire_model::WireModel;
use crate::scene::sub_select::{nearest_part, part_count, part_is_arc, part_length, segment_index_points, PartPick};
use document::{Document, EntityType, Handle};
use glam::DVec3;
use ocs_plugin_api::dialog::DialogControl;
use std::collections::BTreeSet;

const NAME: &str = "MEASURELENGTH";

/// What of an object counts.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    Whole,
    Segments(BTreeSet<usize>),
}

#[derive(Default)]
pub(in crate::app) struct LengthState {
    /// Picks take the whole object, not the segment under the cursor.
    whole: bool,
    entries: Vec<(Handle, Part)>,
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

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for LengthCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }

    fn entity_pick_part(&self) -> Option<PartPick> {
        (!self.whole).then_some(PartPick::Segment)
    }
}

impl crate::command::PreviewExtras for LengthCommand {
    fn persistent_preview_wires(&self) -> Vec<WireModel> {
        self.halos.clone()
    }
}

impl OpenCADStudio {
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
            let lines = rows
                .iter()
                .enumerate()
                .map(|(index, row)| (format!("L{}  {}", index + 1, row.title), self.dialogs.measure_list.length(row.length)))
                .collect();
            let total = self.length_total(&rows);
            let whole = self.dialogs.total_length.whole;
            let mode = DialogControl::Choice {
                id: "mode".into(),
                label: crate::t!("Pick").into_owned(),
                options: vec![crate::t!("Segments").into_owned(), crate::t!("Whole objects").into_owned()],
                default_index: usize::from(whole),
            };
            self.show_measure_list(crate::t!("Total Length").into_owned(), Some(mode), lines, total);
        }
    }

    fn length_total(&self, rows: &[Row]) -> String {
        let total = self.dialogs.measure_list.length(rows.iter().map(|row| row.length).sum());
        let count = rows.len();
        crate::tf!("Total of {count} item(s): {total}").into_owned()
    }

    pub(super) fn length_step(&mut self, i: usize, line: &str) -> Task<Message> {
        let mut words = line.split_whitespace();
        let what = words.next().unwrap_or("");
        if !self.measures_in_list(i, NAME) {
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
            "copy" => {
                let total = state.rows(document).iter().map(|row| row.length).sum();
                return iced::clipboard::write(self.dialogs.measure_list.length(total)).discard();
            }
            "remove" => {
                let row = words.next().and_then(|word| word.parse::<usize>().ok());
                let rows = state.rows(document);
                if let Some(row) = row.and_then(|row| rows.get(row)) {
                    state.remove(row);
                }
            }
            "select" => {
                self.dialogs.measure_list.selecting = true;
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
                    .map(|(index, row)| format!("L{}  {}  {}", index + 1, row.title, self.dialogs.measure_list.length(row.length)))
                    .collect();
                let total = self.length_total(&rows);
                for line in lines {
                    self.command_line.push_output(&line);
                }
                self.command_line.push_output(&total);
                self.close_measure_list();
                self.refresh_active_cmd_preview(i);
                return self.finish_dispatch(NAME);
            }
            "cancel" => {
                self.command_line.push_info(crate::t!("*Cancel*").as_ref());
                self.close_measure_list();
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

fn start_measure_length(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let picked = app.tabs[i].scene.selected_handles_in_order();
    if !(app.measures_in_list(i, NAME) && app.dialogs.measure_list.selecting) {
        app.start_measure_list(i, NAME);
    }
    app.dialogs.measure_list.selecting = false;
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
        let list = &mut app.dialogs.measure_list;
        list.set_units(0, Some(2));
        assert!(list.length(120.0).starts_with("0.120") && list.length(120.0).ends_with(" m"));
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
        assert!(app.measure_list_lost_its_command() || app.tool_form().is_none());
    }

    /// Every counted segment stays highlighted while the pointer moves, and
    /// the one under it in another colour (#6502).
    #[test]
    fn counted_segments_stay_highlighted() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.snapper.snap_enabled = false;
        app.snapper.grid_snap_on = false;
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.run_command_line("RECTANG 4000,0 6000,3000");
        let _ = app.automation_op(r#"{"op":"run","cmd":"ZOOM W 0,-1500 8000,4500"}"#);
        let hover = |app: &mut OpenCADStudio, x: f64, y: f64| {
            let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
            let at = app.tabs[i].scene.view_state.camera.borrow().project(DVec3::new(x, y, 0.0), bounds).expect("in view");
            let _ = app.on_viewport_move(iced::Point::new(at.x, at.y));
        };
        // The heights of the highlighted level edges, and how many others.
        let lit = |app: &OpenCADStudio, color: [f32; 4]| {
            let wires = app.tabs[i].scene.previews.preview_wires.iter().filter(|wire| wire.is_halo() && wire.color == color);
            let ends = wires.map(|wire| (wire.points[0], *wire.points.last().unwrap()));
            let mut edges: Vec<(i64, bool)> = ends.map(|(a, b)| (a[1].round() as i64, a[1] == b[1])).collect();
            edges.sort();
            edges
        };
        let picked = WireModel::SELECTED;
        let _ = app.run_command_line("MEASURELENGTH");
        for y in [0.0, 3000.0] {
            hover(&mut app, 5000.0, y);
            let _ = app.on_viewport_left_press();
            let _ = app.on_viewport_left_release();
        }
        assert_eq!(app.dialogs.total_length.rows(&app.tabs[i].scene.session.document).len(), 2);
        for drag_mode in [2, 0] {
            app.tabs[i].scene.session.document.header.drag_mode = drag_mode;
            hover(&mut app, 1000.0, 1000.0);
            assert_eq!(lit(&app, picked), [(0, true), (3000, true)]);
            app.refresh_active_cmd_preview(i);
            assert_eq!(lit(&app, picked), [(0, true), (3000, true)], "drag mode {drag_mode}");
        }
        // A pan keeps them too.
        let _ = app.update(Message::Viewport(crate::ui::messages::ViewportMsg::MiddlePress));
        assert_eq!(app.tabs[i].scene.shown_rubber_band().1.len(), 2);
        let _ = app.update(Message::Viewport(crate::ui::messages::ViewportMsg::MiddleRelease));
        hover(&mut app, 6000.0, 1500.0);
        assert_eq!(lit(&app, picked), [(0, true), (3000, true)]);
        assert_eq!(lit(&app, WireModel::hover()).len(), 1, "the edge under the pointer");
        let _ = app.length_step(i, "remove 0");
        hover(&mut app, 1000.0, 1000.0);
        assert_eq!(lit(&app, picked), [(3000, true)]);
        for end in [StepInput::Enter, StepInput::Escape] {
            let _ = app.feed_command(end);
            assert!(app.tabs[i].active_cmd.is_none() && app.tabs[i].scene.previews.preview_wires.is_empty());
            assert!(app.tabs[i].scene.highlights.hover_highlight.is_none());
            let _ = app.run_command_line("MEASURELENGTH");
            hover(&mut app, 5000.0, 0.0);
            let _ = app.on_viewport_left_press();
            let _ = app.on_viewport_left_release();
            assert_eq!(lit(&app, picked).len(), 1);
        }
        let _ = app.on_plugin_dialog_cancel();
        assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
    }
}
