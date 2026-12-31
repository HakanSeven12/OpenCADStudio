//! `BSEARCH`: finds the copies of a group of objects and puts block
//! references in their place (#6450). The search itself is
//! [`crate::scene::block_search`].

use super::*;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, MeasurementLabel, MeasurementReadout};
use crate::scene::block_search::{comparable, find_copies, Found, Options, Placement};
use crate::scene::model::wire_model::WireModel;
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};

/// What is found, while the user looks it through.
#[derive(Default)]
pub(in crate::app) struct SearchState {
    group: Vec<Handle>,
    options: Options,
    found: Vec<Found>,
}

struct Candidate {
    handles: Vec<Handle>,
    halos: Vec<WireModel>,
    center: DVec3,
    /// Half its width, for the place of its number.
    half: f64,
    taken: bool,
}

enum Step {
    Review,
    Tolerance,
    Name,
    Base { name: String },
}

struct ReviewCommand {
    step: Step,
    options: Options,
    found: Vec<Candidate>,
    blocks: Vec<String>,
    corner: DVec3,
}

impl ReviewCommand {
    fn taken(&self) -> usize {
        self.found.iter().filter(|copy| copy.taken).count()
    }

    fn toggle(&mut self, index: usize) -> CmdResult {
        // The first is the group that was picked.
        if index == 0 || index >= self.found.len() {
            return CmdResult::ReportError(crate::t!("There is no such copy.").into_owned());
        }
        self.found[index].taken = !self.found[index].taken;
        CmdResult::NeedPoint
    }

    fn again(&self, options: Options) -> CmdResult {
        let Options { scaled, mirrored, tolerance, properties } = options;
        CmdResult::Dispatch(format!("BSEARCHRUN {}", serde_json::json!([scaled, mirrored, tolerance, properties])))
    }

    fn finish(&self, name: &str, base: DVec3) -> CmdResult {
        let left: Vec<usize> = (0..self.found.len()).filter(|&index| !self.found[index].taken).collect();
        CmdResult::Dispatch(format!("BSEARCHAPPLY {}", serde_json::json!([name, [base.x, base.y], left])))
    }

    fn free_name(&self) -> String {
        (1..)
            .map(|n| format!("BLOCK{n}"))
            .find(|name| !self.blocks.iter().any(|known| known.eq_ignore_ascii_case(name)))
            .unwrap_or_default()
    }

    fn named(&mut self, name: &str) -> CmdResult {
        if name.is_empty() || name.starts_with('*') || name.contains(['<', '>', '/', '\\', '"', ':', ';', '?', '|', ',', '=', '`']) {
            return CmdResult::ReportError(crate::t!("Invalid block name.").into_owned());
        }
        if self.blocks.iter().any(|known| known.eq_ignore_ascii_case(name)) {
            // It has its base point already.
            return self.finish(name, DVec3::ZERO);
        }
        self.step = Step::Base { name: name.to_string() };
        CmdResult::NeedPoint
    }
}

impl CadCommand for ReviewCommand {
    fn name(&self) -> &'static str {
        "BSEARCH"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Review => {
                let (count, all) = (self.taken(), self.found.len());
                crate::tf!("BSEARCH  {count} of {all} found. Pick one, or enter its number, to leave it out or take it back. Enter makes the block:")
                    .into_owned()
            }
            Step::Tolerance => {
                let percent = self.options.tolerance * 100.0;
                crate::tf!("BSEARCH  Enter tolerance in percent of the size <{percent}>:").into_owned()
            }
            Step::Name => {
                let name = self.free_name();
                crate::tf!("BSEARCH  Enter name for the new block, or of an existing one <{name}>:").into_owned()
            }
            Step::Base { .. } => crate::t!("BSEARCH  Specify base point <lower left corner>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if !matches!(self.step, Step::Review) || self.taken() == 0 {
            return Vec::new();
        }
        vec![
            CmdOption::new(if self.options.scaled { "Scaled ON" } else { "Scaled OFF" }, "S"),
            CmdOption::new(if self.options.mirrored { "Mirrored ON" } else { "Mirrored OFF" }, "M"),
            CmdOption::new(if self.options.properties { "Properties ON" } else { "Properties OFF" }, "P"),
            CmdOption::new("Tolerance", "T"),
        ]
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Name => InputKind::FreeText,
            _ => InputKind::SingleToken,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Review)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self.found.iter().position(|copy| copy.handles.contains(&handle)) {
            Some(index) => self.toggle(index),
            None => CmdResult::NeedPoint,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            Step::Base { name } => self.finish(name, pt),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        match self.step {
            Step::Review => {
                let word = text.trim_start_matches('_').to_ascii_uppercase();
                let mut options = self.options;
                match word.as_bytes().first()? {
                    b'0'..=b'9' => return Some(self.toggle(word.parse::<usize>().ok()?.checked_sub(1)?)),
                    b'S' => options.scaled = !options.scaled,
                    b'M' => options.mirrored = !options.mirrored,
                    b'P' => options.properties = !options.properties,
                    b'T' => {
                        self.step = Step::Tolerance;
                        return Some(CmdResult::NeedPoint);
                    }
                    _ => return None,
                }
                Some(self.again(options))
            }
            Step::Tolerance => {
                let percent = text.trim_end_matches('%').parse::<f64>().ok().filter(|v| *v > 0.0 && *v <= 20.0);
                Some(match percent {
                    Some(percent) => self.again(Options { tolerance: percent / 100.0, ..self.options }),
                    None => CmdResult::ReportError(crate::t!("Enter a number above 0 and up to 20.").into_owned()),
                })
            }
            Step::Name => Some(self.named(text)),
            Step::Base { .. } => None,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match &self.step {
            Step::Review if self.taken() < 2 => {
                CmdResult::ReportError(crate::t!("Nothing to replace: only the picked objects are left.").into_owned())
            }
            Step::Review => {
                self.step = Step::Name;
                CmdResult::NeedPoint
            }
            Step::Tolerance => {
                self.step = Step::Review;
                CmdResult::NeedPoint
            }
            Step::Name => {
                let name = self.free_name();
                self.named(&name)
            }
            Step::Base { name } => self.finish(name, self.corner),
        }
    }

    fn on_preview_wires(&mut self, _pt: DVec3) -> Vec<WireModel> {
        self.found.iter().filter(|copy| copy.taken).flat_map(|copy| copy.halos.iter().cloned()).collect()
    }

    fn live_readout(&self) -> Option<&dyn MeasurementReadout> {
        Some(self)
    }
}

impl MeasurementReadout for ReviewCommand {
    fn has_measurement_readout(&self) -> bool {
        true
    }

    fn measurement_labels(&self) -> Vec<MeasurementLabel> {
        let across = |copy: &Candidate| DVec3::X * copy.half;
        self.found
            .iter()
            .enumerate()
            .filter(|(_, copy)| copy.taken)
            .map(|(index, copy)| MeasurementLabel {
                text: (index + 1).to_string(),
                line: [copy.center - across(copy), copy.center + across(copy)],
                away_from: None,
            })
            .collect()
    }

    fn hides_cursor_prompt(&self) -> bool {
        true
    }
}

fn bounds(document: &document::Document, handles: &[Handle]) -> (DVec3, DVec3) {
    crate::scene::bounds::entities_bounds(document, handles).map_or((DVec3::ZERO, DVec3::ZERO), |b| {
        (DVec3::new(b.min.x, b.min.y, 0.0), DVec3::new(b.max.x, b.max.y, 0.0))
    })
}

impl OpenCADStudio {
    /// Search for copies of the group and show them.
    fn run_block_search(&mut self, i: usize, options: Options) {
        let group = self.dialogs.block_search.group.clone();
        let scene = &self.tabs[i].scene;
        let candidates: Vec<Handle> = scene
            .visible_entities_for_edit(|entity| !matches!(entity, EntityType::Viewport(_)))
            .into_iter()
            .map(|(handle, _)| handle)
            .filter(|handle| !scene.is_layer_locked(*handle) || group.contains(handle))
            .collect();
        let document = &scene.session.document;
        let found = find_copies(document, &group, &candidates, &options);
        let command = ReviewCommand {
            step: Step::Review,
            options,
            corner: bounds(document, &group).0,
            blocks: document.block_records.iter().map(|record| record.name.clone()).collect(),
            found: found
                .iter()
                .map(|copy| {
                    let (lo, hi) = bounds(document, &copy.handles);
                    Candidate {
                        handles: copy.handles.clone(),
                        halos: copy
                            .handles
                            .iter()
                            .filter_map(|handle| crate::command::entity_halo(document.get_entity(*handle)?, WireModel::SELECTED))
                            .collect(),
                        center: (lo + hi) * 0.5,
                        half: ((hi.x - lo.x) * 0.5).max(1.0e-6),
                        taken: true,
                    }
                })
                .collect(),
        };
        let copies = found.len().saturating_sub(1);
        self.command_line.push_output(crate::tf!("BSEARCH: {copies} more of the picked group found").as_ref());
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.dialogs.block_search.options = options;
        self.dialogs.block_search.found = found;
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.refresh_active_cmd_preview(i);
    }

    /// The block in place of the picked group and its copies, one undo step.
    fn apply_block_search(&mut self, i: usize, name: &str, base: DVec2, left: &[usize]) -> Result<usize, String> {
        let state = std::mem::take(&mut self.dialogs.block_search);
        let taken: Vec<Found> = state
            .found
            .into_iter()
            .enumerate()
            .filter(|(index, _)| !left.contains(index))
            .map(|(_, found)| found)
            .collect();
        let Some(own) = taken.first().map(|found| found.handles.clone()) else {
            return Err(crate::t!("nothing to replace").into_owned());
        };
        let document = &self.tabs[i].scene.session.document;
        let existing = document.block_records.get(name).map(|record| (record.block_entity_handle, record.entity_handles.clone()));
        // Where the contents of the block lie seen from the picked group.
        let (inner, base) = match existing {
            Some((block, members)) => {
                let base = match document.get_entity(block) {
                    Some(EntityType::Block(block)) => DVec2::new(block.base_point.x, block.base_point.y),
                    _ => DVec2::ZERO,
                };
                let members: Vec<Handle> = members
                    .into_iter()
                    .filter(|handle| {
                        !matches!(document.get_entity(*handle), None | Some(EntityType::Block(_) | EntityType::BlockEnd(_)))
                    })
                    .collect();
                let options = Options { scaled: true, mirrored: true, properties: false, ..state.options };
                let same = find_copies(document, &members, &own, &options);
                match same.first().filter(|_| members.len() == own.len()) {
                    Some(same) => (same.placement, base),
                    None => return Err(crate::tf!("block {name} has another geometry").into_owned()),
                }
            }
            None => (Placement::HERE, base),
        };
        self.push_undo_snapshot(i, "BSEARCH");
        let layer = self.tabs[i].active_layer.clone();
        let scene = &mut self.tabs[i].scene;
        if scene.session.document.block_records.get(name).is_none() {
            use crate::scene::{BlockObjectMode, CreateBlockOptions};
            let shift = |by: DVec2| {
                document::types::Transform::from_translation(document::types::Vector3::new(by.x, by.y, 0.0))
            };
            scene.create_block_with_options(CreateBlockOptions {
                name: name.to_string(),
                handles: own,
                base_point: base.extend(0.0),
                world_to_block: shift(-base),
                block_to_world: shift(base),
                mode: BlockObjectMode::Retain,
                annotative: false,
                match_orientation: false,
                scale_uniformly: false,
                allow_exploding: true,
                unit: scene.session.document.header.insertion_units,
                description: String::new(),
                hyperlink_url: String::new(),
                hyperlink_desc: String::new(),
                redefine: false,
            })?;
        }
        let old: Vec<Handle> = taken.iter().flat_map(|found| found.handles.iter().copied()).collect();
        for found in &taken {
            let at = found.placement.after(&inner);
            let place = at.apply(base);
            let mut insert = document::entities::Insert::new(name, document::types::Vector3::new(place.x, place.y, 0.0));
            insert.rotation = at.angle.rem_euclid(std::f64::consts::TAU);
            insert.set_x_scale(at.size);
            insert.set_y_scale(if at.mirrored { -at.size } else { at.size });
            insert.set_z_scale(at.size);
            insert.common.layer = layer.clone();
            scene.add_entity(EntityType::Insert(Box::new(insert)));
        }
        scene.session.deselect_all();
        scene.erase_entities(&old);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        Ok(taken.len())
    }
}

fn start_block_search(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let picked = app.tabs[i].scene.selected_handles_in_order();
    if picked.is_empty() {
        let command = crate::modules::draw::select::SelectObjectsCommand::new("BSEARCH");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    let (known, others) = comparable(&app.tabs[i].scene.session.document, &picked);
    if others > 0 {
        app.command_line.push_error(
            crate::tf!("BSEARCH: {others} of the picked objects cannot be compared (dimensions, leaders, solids and the like). Pick the group without them.")
                .as_ref(),
        );
        return Some(app.finish_dispatch(command_text));
    }
    app.tabs[i].scene.session.deselect_all();
    app.dialogs.block_search = SearchState { group: known, ..Default::default() };
    app.run_block_search(i, Options::default());
    Some(app.finish_dispatch(command_text))
}

fn start_search_run(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // A step without its values has nothing to do.
    let values = command_text.split_once(' ').and_then(|(_, rest)| serde_json::from_str(rest).ok());
    let Some((scaled, mirrored, tolerance, properties)) = values else { return Some(Task::none()) };
    app.run_block_search(i, Options { scaled, mirrored, tolerance, properties });
    Some(Task::none())
}

fn start_search_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    type Values = (String, [f64; 2], Vec<usize>);
    let values = command_text.split_once(' ').and_then(|(_, rest)| serde_json::from_str::<Values>(rest).ok());
    let Some((name, base, left)) = values else { return Some(Task::none()) };
    match app.apply_block_search(i, &name, DVec2::from_array(base), &left) {
        Ok(count) => app
            .command_line
            .push_output(crate::tf!("BSEARCH: {count} reference(s) of block {name} in place of the objects").as_ref()),
        Err(error) => app.command_line.push_error(crate::tf!("BSEARCH: {error}").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["BSEARCH"], start_block_search));
inventory::submit!(crate::app::commands::AppCommandStart::internal(&["BSEARCHRUN"], start_search_run));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "BSEARCHRUN ", start: start_search_run });
inventory::submit!(crate::app::commands::AppCommandStart::internal(&["BSEARCHAPPLY"], start_search_apply));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "BSEARCHAPPLY ", start: start_search_apply });

#[cfg(test)]
mod tests {
    use super::*;

    /// Three loose chairs, one turned, one mirrored: three references in
    /// their place, which undo takes back in one step; a second run puts the
    /// block there is in place of another group.
    #[test]
    fn copies_become_references_of_one_block() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for line in [
            "LINE 0,0 4,0 ",
            "LINE 0,0 0,2 ",
            "CIRCLE 3,1 0.5",
            // Turned by 90 degrees about 20,0.
            "LINE 20,0 20,4 ",
            "LINE 20,0 18,0 ",
            "CIRCLE 19,3 0.5",
            // Mirrored.
            "LINE 0,30 -4,30 ",
            "LINE 0,30 0,32 ",
            "CIRCLE -3,31 0.5",
            "CIRCLE 50,50 0.5",
        ] {
            let _ = app.run_command_line(line);
        }
        let kinds = |app: &OpenCADStudio| {
            let document = &app.tabs[i].scene.session.document;
            let model = app.tabs[i].scene.model_space_block_handle();
            let count = |keep: fn(&EntityType) -> bool| {
                document.entities().filter(|entity| entity.common().owner_handle == model && keep(entity)).count()
            };
            (count(|e| matches!(e, EntityType::Insert(_))), count(|e| !matches!(e, EntityType::Insert(_))))
        };
        assert_eq!(kinds(&app), (0, 10));
        let boxes = |app: &OpenCADStudio| {
            let document = &app.tabs[i].scene.session.document;
            let model = app.tabs[i].scene.model_space_block_handle();
            let all: Vec<Handle> = document
                .entities()
                .filter(|entity| entity.common().owner_handle == model)
                .map(|entity| entity.common().handle)
                .collect();
            let b = crate::scene::bounds::entities_bounds(document, &all).unwrap();
            [b.min.x, b.min.y, b.max.x, b.max.y].map(|v| (v * 1000.0).round())
        };
        let before = boxes(&app);
        let depth = app.tabs[i].history.undo_stack.len();
        let first: Vec<Handle> = app.tabs[i].scene.session.document.entities().take(3).map(|e| e.common().handle).collect();
        app.tabs[i].scene.select_entities(&first);
        for line in ["BSEARCH", "", "CHAIR", "0,0"] {
            let _ = app.feed_script_line(line);
        }
        assert_eq!(kinds(&app), (3, 1), "{:?}", app.command_line.history.iter().map(|e| &e.text).collect::<Vec<_>>());
        assert_eq!(boxes(&app), before);
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        let _ = app.run_command_line("U");
        assert_eq!(kinds(&app), (0, 10));
    }
}
