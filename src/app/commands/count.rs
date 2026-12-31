//! COUNT and its family: count mode (COUNT, COUNTAREA, COUNTCLOSE), the
//! Count palette (COUNTLIST, COUNTLISTCLOSE), count fields (COUNTFIELD,
//! UPDATEFIELD), count tables (COUNTTABLE) and the COUNT* variables.

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::annotate::count_cmd::{CountCommand, CountTableCommand, UpdateFieldCommand};
use crate::modules::annotate::field_cmd::FieldPlaceCommand;
use crate::ui::window::count_palette::{
    aci_rgba, CountMode, CountMsg, CountTarget, RowAction, AREA_LAYER,
};
use document::count::{area_json, block_json, single_json, CountKey};
use document::{EntityType, Handle};
use iced::Task;

/// The variables this family answers for.
pub(super) const COUNT_SYSVARS: &[&str] = &[
    "COUNTNUMBER",
    "COUNTSERVICE",
    "COUNTPALETTESTATE",
    "COUNTCOLOR",
    "COUNTERRORCOLOR",
];

fn hex(h: Handle) -> String {
    format!("{:X}", h.value())
}

fn parse_handle(s: &str) -> Option<Handle> {
    u64::from_str_radix(s.trim(), 16).ok().map(Handle::new)
}

fn parse_xy(s: &str) -> Option<[f64; 2]> {
    let (x, y) = s.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

/// A field referring to `boundary` keeps the count area's polyline.
fn boundary_in_use(doc: &document::Document, boundary: Handle) -> bool {
    let needle = format!("\"boundaryObjectHandle\":\"{}\"", hex(boundary));
    doc.fields.values().any(|f| f.code.contains(&needle))
}

/// The corners of the area counted, and its boundary object with whether
/// COUNT drew it.
type CountArea = (Option<Vec<[f64; 2]>>, Option<(Handle, bool)>);

impl OpenCADStudio {
    pub(super) fn dispatch_count(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let cmd = cmd.trim();
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        let verb = verb.to_ascii_uppercase();
        let rest = rest.trim();
        if verb == "SETVAR" {
            let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let name = name.to_ascii_uppercase();
            if !COUNT_SYSVARS.contains(&name.as_str()) {
                return None;
            }
            self.count_sysvar(i, &name, Some(value.trim()).filter(|v| !v.is_empty()));
            return Some(Task::none());
        }
        if COUNT_SYSVARS.contains(&verb.as_str()) {
            self.count_sysvar(i, &verb, Some(rest).filter(|v| !v.is_empty()));
            return Some(Task::none());
        }
        None
    }

    /// COUNT, and `COUNT C` (Count Selection).
    fn start_count(&mut self, i: usize, rest: &str) -> Task<Message> {
        let preselected = self.tabs[i].scene.selected_handles_in_order();
        let current = rest.trim_start_matches('_').eq_ignore_ascii_case("C");
        if current && !preselected.is_empty() {
            // Count Selection: the selection is the target.
            let found = preselected.len();
            self.command_line.push_output(&crate::tf!("{found} found"));
            let handles: Vec<String> = preselected.iter().map(|h| hex(*h)).collect();
            self.tabs[i].scene.session.deselect_all();
            return self.dispatch_command(&format!("_COUNTRUN C T {}", handles.join(",")));
        }
        // Plain COUNT asks for its targets itself.
        self.tabs[i].scene.session.deselect_all();
        let command = if current {
            CountCommand::with_area("C")
        } else {
            CountCommand::new(false)
        };
        self.start_count_command(i, Box::new(command))
    }

    /// COUNTTABLE.
    fn start_count_table(&mut self, i: usize) -> Task<Message> {
        let doc = &self.tabs[i].scene.session.document;
        let mut blocks = Vec::new();
        let mut others = [0usize; 3];
        for br in doc.block_records.iter() {
            let upper = br.name.to_ascii_uppercase();
            if upper == "*MODEL_SPACE" || upper.starts_with("*PAPER_SPACE") {
                continue;
            }
            if br.flags.is_xref || br.flags.is_xref_overlay {
                others[0] += 1;
            } else if br.name.contains('|') {
                others[1] += 1;
            } else if br.name.starts_with('*') {
                others[2] += 1;
            } else {
                blocks.push(br.name.clone());
            }
        }
        blocks.sort_by_key(|b| b.to_ascii_uppercase());
        self.start_count_command(i, Box::new(CountTableCommand::new(blocks, others)))
    }

    /// `_COUNTAREASET <area>`: the area the count is limited to.
    fn set_count_area(&mut self, i: usize, rest: &str) {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if let Some((area, boundary)) = self.resolve_count_area(i, &tokens) {
            let mut mode = self.tabs[i].count.take().unwrap_or_default();
            if mode.boundary != boundary {
                self.drop_count_boundary(i, mode.boundary);
            }
            mode.area = area;
            mode.boundary = boundary;
            mode.cursor = None;
            self.tabs[i].count = Some(mode);
            self.apply_count_display(i);
            self.command_line
                .push_output(&crate::t!("count area is active."));
        }
    }

    /// `_COUNTTABLEPLACE <x,y,z> <names>`: the table at the point picked.
    fn count_table_picked(&mut self, i: usize, rest: &str) {
        let (point, names) = rest.split_once(' ').unwrap_or((rest, ""));
        let p: Vec<f64> = point.split(',').filter_map(|v| v.parse().ok()).collect();
        if p.len() == 3 {
            let names: Vec<String> = names
                .split('|')
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect();
            self.place_count_table(i, [p[0], p[1], p[2]], names);
        }
    }

    pub(in crate::app) fn start_count_command(
        &mut self,
        i: usize,
        command: Box<dyn CadCommand>,
    ) -> Task<Message> {
        self.reset_command_start_state(i);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(command);
        self.push_ucs_to_cmd(i);
        self.sync_dyn_fields();
        self.focus_cmd_input()
    }

    /// COUNTNUMBER / COUNTPALETTESTATE are read-only; COUNTSERVICE,
    /// COUNTCOLOR and COUNTERRORCOLOR take a value (asked for when none is
    /// given).
    fn count_sysvar(&mut self, i: usize, name: &str, value: Option<&str>) {
        let read_only = match name {
            "COUNTNUMBER" => Some(
                self.tabs[i]
                    .count
                    .as_ref()
                    .filter(|m| m.target.is_some())
                    .map(|m| m.count(&self.tabs[i].scene.session.document))
                    .unwrap_or(0),
            ),
            "COUNTPALETTESTATE" => Some(self.palettes.count_palette.show as usize),
            _ => None,
        };
        if let Some(v) = read_only {
            self.command_line
                .push_output(&crate::tf!("{name} = {v} (read only)"));
            return;
        }
        let (current, min, max) = match name {
            "COUNTSERVICE" => (self.palettes.count_palette.service as i32, 0, 1),
            "COUNTCOLOR" => (self.palettes.count_palette.color as i32, 1, 255),
            _ => (self.palettes.count_palette.error_color as i32, 1, 255),
        };
        let ask = |app: &mut Self| {
            app.command_line
                .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
            app.pending.pending_setvar = Some(name.to_string());
        };
        let Some(value) = value else {
            ask(self);
            return;
        };
        match value.parse::<i32>() {
            Ok(n) if (min..=max).contains(&n) => {
                match name {
                    "COUNTSERVICE" => self.palettes.count_palette.service = n == 1,
                    "COUNTCOLOR" => self.palettes.count_palette.color = n as i16,
                    _ => self.palettes.count_palette.error_color = n as i16,
                }
                self.persist_settings_if_changed();
                self.apply_count_display(i);
            }
            _ => {
                self.command_line.push_rejection(&if max == 1 {
                    crate::t!("Requires 0 or 1 only.")
                } else {
                    crate::tf!("Requires an integer between {min} and {max}.")
                });
                ask(self);
            }
        }
    }

    /// Open or close the Count palette (docked on the right, expanded).
    pub(in crate::app) fn set_count_palette(&mut self, open: bool) {
        let id = crate::ui::dock::PanelId::Count;
        self.palettes.count_palette.show = open;
        self.ribbon.set_count_palette(open);
        if open {
            self.dock_open_at_default(id);
        } else {
            self.dock_unpeek(id);
        }
    }

    /// Recolour the drawing for count mode: counted references, duplicates,
    /// the rest faded (nothing changes without a target).
    pub(in crate::app) fn apply_count_display(&mut self, i: usize) {
        let computed = self.tabs[i]
            .count
            .as_ref()
            .map(|m| m.compute(&self.tabs[i].scene.session.document));
        if let (Some(mode), Some(c)) = (self.tabs[i].count.as_mut(), computed) {
            mode.cache = Some(c);
        }
        let display = self.tabs[i]
            .count
            .as_ref()
            .filter(|m| m.target.is_some())
            .map(|m| {
                let r = m.result(&self.tabs[i].scene.session.document);
                crate::scene::CountDisplay {
                    counted: r.counted.iter().copied().collect(),
                    errors: r.errors.iter().chain(&r.overlapped).copied().collect(),
                    color: aci_rgba(self.palettes.count_palette.color),
                    error_color: aci_rgba(self.palettes.count_palette.error_color),
                }
            });
        self.tabs[i].scene.set_count_display(display);
        let epoch = self.tabs[i].scene.epochs.geometry_epoch;
        if let Some(mode) = self.tabs[i].count.as_mut() {
            mode.epoch = epoch;
        }
    }

    /// After the drawing changes, count mode colours its references again.
    pub(in crate::app) fn refresh_count_if_stale(&mut self) {
        let i = self.active_tab;
        let Some(mode) = self.tabs[i]
            .count
            .as_ref()
            .filter(|m| m.epoch != self.tabs[i].scene.epochs.geometry_epoch)
        else {
            return;
        };
        if let Some((h, _)) = mode.boundary {
            match self.tabs[i].scene.session.document.get_entity(h) {
                // The boundary is gone (erased, undone): ask, or do what was
                // chosen for good.
                None => {
                    if self.dialog_open(crate::app::ModalKind::CountInvalidArea) {
                        return;
                    }
                    match self.palettes.count_palette.invalid_choice {
                        1 => self.count_invalid_undo(i),
                        2 => self.count_invalid_continue(i),
                        _ => {
                            self.palettes.count_palette.invalid_always = false;
                            self.active_modal = Some(crate::app::ModalKind::CountInvalidArea);
                        }
                    }
                    return;
                }
                // An edited boundary moves the area with it.
                Some(EntityType::LwPolyline(pl)) => {
                    let ring: Vec<[f64; 2]> = pl
                        .vertices
                        .iter()
                        .map(|v| [v.location.x, v.location.y])
                        .collect();
                    if let Some(mode) = self.tabs[i].count.as_mut() {
                        mode.area = Some(ring);
                    }
                }
                Some(_) => {}
            }
        }
        self.apply_count_display(i);
    }

    /// Invalid Area › Undo (also ✕ and Cancel): the change that took the
    /// boundary away is reverted — redone when an undo took it, undone
    /// otherwise. When that does not bring the boundary back, the history
    /// step is put back and the area is dropped as with Continue.
    fn count_invalid_undo(&mut self, i: usize) {
        let Some((boundary, _)) = self.tabs[i].count.as_ref().and_then(|m| m.boundary) else {
            return;
        };
        // An open step (the edit that just erased the boundary) goes on the
        // undo stack first; after that, something to redo means the last
        // history step was an undo.
        self.finish_pending_history(i);
        let redo = !self.tabs[i].history.redo_stack.is_empty();
        if redo || !self.tabs[i].history.undo_stack.is_empty() {
            if redo {
                self.redo_active_tab();
            } else {
                self.undo_active_tab();
            }
            if self.tabs[i].scene.session.document.get_entity(boundary).is_some() {
                self.apply_count_display(i);
                return;
            }
            if redo {
                self.undo_active_tab();
            } else {
                self.redo_active_tab();
            }
        }
        self.count_invalid_continue(i);
    }

    /// Invalid Area › Continue: the area goes, the count covers all of model space.
    fn count_invalid_continue(&mut self, i: usize) {
        if let Some(mode) = self.tabs[i].count.as_mut() {
            mode.area = None;
            mode.boundary = None;
        }
        self.apply_count_display(i);
    }

    fn close_invalid_area(&mut self, choice: u8) {
        if self.focus_dialog(crate::app::ModalKind::CountInvalidArea) {
            self.close_active_modal();
        }
        if self.palettes.count_palette.invalid_always {
            self.palettes.count_palette.invalid_choice = choice;
            self.persist_settings_if_changed();
        }
    }

    /// COUNTCLOSE: leave count mode; the area polyline count mode drew goes
    /// unless a field counts in it.
    pub(in crate::app) fn close_count(&mut self, i: usize) {
        if let Some(mode) = self.tabs[i].count.take() {
            self.drop_count_boundary(i, mode.boundary);
        }
        self.tabs[i].scene.set_count_display(None);
    }

    fn drop_count_boundary(&mut self, i: usize, boundary: Option<(Handle, bool)>) {
        if let Some((h, true)) = boundary {
            let doc = &self.tabs[i].scene.session.document;
            if doc.get_entity(h).is_some() && !boundary_in_use(doc, h) {
                // Count mode removes its own polyline (the area layer is
                // locked) outside the history: an open step must not take the
                // removal in, or undoing it would bring back an orphan area.
                self.finish_pending_history(i);
                self.tabs[i].scene.rollback_new_entities(&[h]);
                self.tabs[i].dirty = true;
            }
        }
    }

    /// The count area of `C`, `E`, `K`, `R a b`, `P a b c …` or `O h`, and
    /// its boundary polyline (rectangles and polygons are drawn on the
    /// `0-CountArea` layer). `None` when the area cannot be had.
    fn resolve_count_area(
        &mut self,
        i: usize,
        tokens: &[&str],
    ) -> Option<CountArea> {
        let kind = tokens.first().copied().unwrap_or("E");
        let points = || {
            tokens[1..]
                .iter()
                .map_while(|t| parse_xy(t))
                .collect::<Vec<_>>()
        };
        match kind {
            "E" => Some((None, None)),
            "K" => {
                let mode = self.tabs[i].count.as_ref();
                Some((
                    mode.and_then(|m| m.area.clone()),
                    mode.and_then(|m| m.boundary),
                ))
            }
            // Current area counts all of model space (the view and an area
            // in use take no part).
            "C" => Some((None, None)),
            "R" => {
                let p = points();
                let (a, b) = (p.first()?, p.get(1)?);
                let ring = vec![[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]];
                let h = self.draw_count_area(i, &ring)?;
                Some((Some(ring), Some((h, true))))
            }
            "P" => {
                let ring = points();
                (ring.len() >= 3).then_some(())?;
                let h = self.draw_count_area(i, &ring)?;
                Some((Some(ring), Some((h, true))))
            }
            "O" => {
                let h = parse_handle(tokens.get(1)?)?;
                let ring = document::count::boundary_polygon(&self.tabs[i].scene.session.document, h)?;
                Some((Some(ring), Some((h, false))))
            }
            _ => None,
        }
    }

    /// A closed polyline on `0-CountArea` (locked, colour 152, not plotted,
    /// Continuous), whatever the current layer.
    fn draw_count_area(&mut self, i: usize, ring: &[[f64; 2]]) -> Option<Handle> {
        self.push_undo_snapshot(i, "COUNT");
        let doc = &mut self.tabs[i].scene.session.document;
        if !doc.layers.contains(AREA_LAYER) {
            let mut layer = document::tables::Layer::new(AREA_LAYER);
            layer.handle = doc.allocate_handle();
            layer.color = document::types::Color::from_index(152);
            layer.is_plottable = false;
            layer.flags.locked = true;
            layer.line_type = "Continuous".into();
            let _ = doc.layers.add(layer);
        }
        let mut pl = document::entities::LwPolyline::new();
        pl.vertices = ring
            .iter()
            .map(|p| document::entities::LwVertex::new(document::types::Vector2::new(p[0], p[1])))
            .collect();
        pl.is_closed = true;
        pl.common.layer = AREA_LAYER.into();
        let h = self.commit_entity_handle_preserve_layer(EntityType::LwPolyline(pl));
        self.tabs[i].dirty = true;
        h
    }

    /// `_COUNTRUN <area> L` opens the palette; `_COUNTRUN <area> T <handles>`
    /// counts the targets and enters count mode.
    fn count_run(&mut self, i: usize, rest: &str) {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let split = tokens
            .iter()
            .position(|t| *t == "L" || *t == "T")
            .unwrap_or(tokens.len());
        let (area_tokens, tail) = tokens.split_at(split);
        let targets: Vec<Handle> = match tail {
            ["T", handles, ..] => handles
                .split(',')
                .filter_map(parse_handle)
                .filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some())
                .collect(),
            _ => Vec::new(),
        };
        // List all blocks: the palette, counting in the area when one was drawn.
        if targets.is_empty() {
            self.set_count_palette(true);
            if matches!(area_tokens.first(), Some(&"C") | Some(&"E") | None) {
                return;
            }
        }
        let Some((area, boundary)) = self.resolve_count_area(i, area_tokens) else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        let blocks: Vec<&str> = targets
            .iter()
            .filter_map(|h| match doc.get_entity(*h) {
                Some(EntityType::Insert(ins)) => Some(ins.block_name.as_str()),
                _ => None,
            })
            .collect();
        let target = match blocks.first() {
            Some(first)
                if blocks.len() == targets.len()
                    && blocks.iter().all(|b| b.eq_ignore_ascii_case(first)) =>
            {
                let name = doc
                    .block_records
                    .get(first)
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| first.to_string());
                Some(CountTarget::Block {
                    name,
                    reference: targets.first().copied(),
                    matching: [false; 3],
                    picked: true,
                })
            }
            None if targets.is_empty() => None,
            _ => Some(CountTarget::Group(targets.clone())),
        };
        // The picked targets do not stay selected.
        self.tabs[i].scene.session.deselect_all();
        self.refresh_properties();
        if let Some(old) = self.tabs[i].count.take().filter(|o| o.boundary != boundary) {
            self.drop_count_boundary(i, old.boundary);
        }
        let mode = CountMode {
            area,
            boundary,
            target,
            ..CountMode::default()
        };
        if let Some(name) = mode.target_name() {
            let n = mode.count(&self.tabs[i].scene.session.document);
            self.command_line
                .push_output(&crate::tf!("{name} ...... {n}"));
        }
        self.tabs[i].count = Some(mode);
        self.apply_count_display(i);
    }

    /// The field COUNTFIELD places for the current count: the picked
    /// reference (`single`), or the block with the match options (in the
    /// area's polyline when there is one).
    fn count_field_code(&self, i: usize) -> Option<String> {
        let mode = self.tabs[i].count.as_ref()?;
        match mode.target.as_ref()? {
            CountTarget::Group(handles) => Some(format!("\\AcCount {}", single_json(handles))),
            CountTarget::Block {
                reference: Some(r),
                matching: [false, false, false],
                picked: true,
                ..
            } if mode.boundary.is_none() => Some(format!("\\AcCount {}", single_json(&[*r]))),
            CountTarget::Block { name, .. } => {
                let instances = mode.instances(&self.tabs[i].scene.session.document);
                Some(self.block_field_code(i, name, &mode.key(&instances)))
            }
        }
    }

    /// `\AcCount` of a block and key, `\AcCount2` inside count mode's area polyline.
    fn block_field_code(&self, i: usize, name: &str, key: &CountKey) -> String {
        match self.tabs[i].count.as_ref().and_then(|m| m.boundary) {
            Some((boundary, _)) => format!("\\AcCount2 {}", area_json(name, key, boundary)),
            None => format!("\\AcCount {}", block_json(name, key)),
        }
    }

    /// Place a count field as multi-line text (`Specify start point or [Height/Justify]:`).
    pub(in crate::app) fn start_count_field(&mut self, i: usize, code: String) -> Task<Message> {
        let doc = &self.tabs[i].scene.session.document;
        let value = crate::entities::field::evaluate(doc, &code, &[], None)
            .unwrap_or_else(|| "####".into());
        let defaults = crate::scene::creation_style::current_text_defaults(doc);
        self.command_line.push_output(&crate::tf!(
            "MTEXT Current text style:  \"{}\"  Text height:  {}",
            defaults.style_name,
            crate::entities::prompt_values::length(defaults.height)
        ));
        let command = FieldPlaceCommand::new(
            value,
            (code, Vec::new()),
            defaults.style_name,
            defaults.height,
        )
        .named("MTEXT");
        self.start_count_command(i, Box::new(command))
    }

    /// UPDATEFIELD: every field the objects host is evaluated again and its
    /// text written back, whatever FIELDEVAL says. A block reference brings
    /// its attributes and the texts of its block definition; a table, the
    /// cell texts of its drawing (its `*T` block).
    fn update_fields(&mut self, i: usize, handles: &[Handle]) {
        // Every run is an undo step, as in the reference, even with nothing
        // selected, no field found or no value changed.
        self.push_undo_mark(i, "UPDATEFIELD");
        if handles.is_empty() {
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let mut hosts = handles.to_vec();
        for h in handles {
            let record = match doc.get_entity(*h) {
                Some(EntityType::Insert(insert)) => {
                    hosts.extend(insert.attributes.iter().map(|a| a.common.handle));
                    doc.block_records.get(&insert.block_name)
                }
                Some(EntityType::Table(t)) => t
                    .block_record_handle
                    .and_then(|r| doc.block_records.iter().find(|b| b.handle == r))
                    .or_else(|| {
                        doc.block_records
                            .get(&t.block_name)
                            .filter(|_| !t.block_name.is_empty())
                    }),
                _ => None,
            };
            if let Some(record) = record {
                hosts.extend(record.entity_handles.iter().copied());
            }
        }
        let attributes: Vec<&document::entities::EntityCommon> = handles
            .iter()
            .filter_map(|h| match doc.get_entity(*h) {
                Some(EntityType::Insert(insert)) => {
                    Some(insert.attributes.iter().map(|a| &a.common))
                }
                _ => None,
            })
            .flatten()
            .collect();
        let hosting = hosts.iter().any(|h| match doc.get_entity(*h) {
            Some(entity) => crate::entities::field::hosts_field(doc, entity),
            None => attributes.iter().any(|common| {
                common.handle == *h && crate::entities::field::common_hosts_field(doc, common)
            }),
        });
        if !hosting {
            self.command_line
                .push_output(&crate::tf!("{found} field(s) found.", found = 0));
            self.command_line
                .push_output(&crate::tf!("{updated} field(s) updated.", updated = 0));
            return;
        }
        // The reference counts fields, not the texts holding them, and
        // reports every field it evaluated as updated, changed or not.
        let (changed, found) = self.tabs[i].scene.update_fields(32, Some(&hosts));
        if changed > 0 {
            self.tabs[i].dirty = true;
        }
        self.command_line
            .push_output(&crate::tf!("{found} field(s) found."));
        self.command_line
            .push_output(&crate::tf!("{updated} field(s) updated.", updated = found));
    }

    /// A count table at `point`: `Item` | `Count`, one row per block (all
    /// counted blocks when `names` is empty), sorted by name; the counts are
    /// fields.
    fn place_count_table(&mut self, i: usize, point: [f64; 3], names: Vec<String>) {
        let doc = &self.tabs[i].scene.session.document;
        let area = self.tabs[i].count.as_ref().and_then(|m| m.area.clone());
        let instances = document::count::block_instances(doc, area.as_deref());
        let mut names: Vec<String> = if names.is_empty() {
            document::count::block_counts(&instances)
                .into_iter()
                .map(|c| c.name)
                .collect()
        } else {
            names
                .iter()
                .map(|n| {
                    doc.block_records
                        .get(n)
                        .map(|b| b.name.clone())
                        .unwrap_or_else(|| n.clone())
                })
                .collect()
        };
        names.sort_by_key(|n| n.to_ascii_uppercase());
        names.dedup_by_key(|n| n.to_ascii_uppercase());
        // The grid follows the current table style's text: rows as the
        // TABLE command sizes them, columns scaled from the 0.18 default.
        let mut table =
            crate::app::annotation_data::styled_grid_table(doc, point, names.len(), &[3.6, 1.08]);
        table.set_cell_text(0, 0, "Item");
        table.set_cell_text(0, 1, "Count");
        for (r, name) in names.iter().enumerate() {
            table.set_cell_text(r + 1, 0, name);
            if let Some(cell) = table.cell_mut(r + 1, 1) {
                // The count comes from the field; the cell keeps no text.
                let mut content = document::entities::table::CellContent::text("");
                content.value.flags = 1;
                cell.contents = vec![content];
                cell.cell_type = document::entities::table::CellType::Text;
            }
        }
        crate::app::annotation_data::finish_grid_cells(&mut table);
        let codes: Vec<String> = names
            .iter()
            .map(|n| self.block_field_code(i, n, &CountKey::default()))
            .collect();
        self.push_undo_snapshot(i, "COUNTTABLE");
        let Some(handle) = self.commit_entity_handle(EntityType::Table(Box::new(table))) else {
            return;
        };
        // The table's graphics block holds one MTEXT per cell; each count
        // cell's MTEXT owns its field, which the cell refers to.
        let doc = &mut self.tabs[i].scene.session.document;
        let fields = codes
            .iter()
            .enumerate()
            .map(|(r, code)| {
                let value = crate::entities::field::evaluate(doc, code, &[], None)
                    .unwrap_or_else(|| "####".into());
                (
                    r + 1,
                    1,
                    r"%<\_FldIdx 0>%".to_string(),
                    vec![document::fields::NewField::new(code.clone(), value)],
                )
            })
            .collect();
        doc.build_table_block(handle, fields);
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
    }

    /// Zoom to a counted object (← / →, an error of the report).
    fn zoom_to_insert(&mut self, i: usize, h: Handle) {
        let doc = &self.tabs[i].scene.session.document;
        let Some(entity) = doc.get_entity(h) else {
            return;
        };
        let outline = document::count::entity_outline(doc, entity);
        if outline.is_empty() {
            return;
        }
        let (mut lo, mut hi) = (glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN));
        for c in outline.iter().flat_map(document::count::Piece::points) {
            let p = glam::DVec3::new(c.x, c.y, c.z);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let pad = (hi - lo) * 1.5;
        self.handle_zoom_to_window(lo - pad, hi + pad);
    }

    fn open_count_target(&mut self, i: usize, name: String, key: CountKey) {
        let mut mode = self.tabs[i].count.take().unwrap_or_default();
        let instances = mode.instances(&self.tabs[i].scene.session.document);
        let reference = instances
            .iter()
            .find(|inst| {
                inst.duplicate_of.is_none()
                    && inst.name.eq_ignore_ascii_case(&name)
                    && key.matches(inst)
            })
            .map(|inst| inst.handle);
        mode.target = Some(CountTarget::Block {
            name,
            reference,
            matching: [
                key.layer.is_some(),
                key.scale.is_some(),
                key.mirror_state.is_some(),
            ],
            picked: false,
        });
        mode.cursor = None;
        self.tabs[i].count = Some(mode);
        self.apply_count_display(i);
    }

    /// The Field dialog's Show Count Instances: count mode on what the
    /// expression counts.
    pub(in crate::app) fn show_count_instances(&mut self, i: usize, json: &str) {
        match document::count::parse_query(json) {
            Some(document::count::CountQuery::Block {
                name,
                key,
                boundary,
            }) => {
                if let Some(b) = boundary {
                    if let Some(ring) =
                        document::count::boundary_polygon(&self.tabs[i].scene.session.document, b)
                    {
                        let mut mode = self.tabs[i].count.take().unwrap_or_default();
                        if mode.boundary.map(|(h, _)| h) != Some(b) {
                            self.drop_count_boundary(i, mode.boundary);
                            mode.boundary = Some((b, false));
                        }
                        mode.area = Some(ring);
                        self.tabs[i].count = Some(mode);
                    }
                }
                self.open_count_target(i, name, key);
            }
            Some(document::count::CountQuery::Single(handles)) if !handles.is_empty() => {
                let hexes: Vec<String> = handles.iter().map(|h| hex(*h)).collect();
                let area = if self.tabs[i].count.is_some() {
                    "K"
                } else {
                    "E"
                };
                self.count_run(i, &format!("{area} T {}", hexes.join(",")));
            }
            _ => {}
        }
    }

    pub(in crate::app) fn on_count(&mut self, m: CountMsg) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].is_start {
            return Task::none();
        }
        match m {
            CountMsg::Search(s) => self.palettes.count_palette.search = s,
            CountMsg::Sort(by_count) => {
                if self.palettes.count_palette.by_count == by_count {
                    self.palettes.count_palette.descending = !self.palettes.count_palette.descending;
                } else {
                    self.palettes.count_palette.by_count = by_count;
                    self.palettes.count_palette.descending = false;
                }
            }
            CountMsg::Open(name, key) | CountMsg::Menu(name, key, RowAction::Review) => {
                if self.palettes.count_palette.table.is_none() {
                    self.open_count_target(i, name, key);
                }
            }
            CountMsg::Menu(name, key, RowAction::Field) => {
                let code = self.block_field_code(i, &name, &key);
                return self.start_count_field(i, code);
            }
            CountMsg::Menu(name, _, RowAction::Expand(k)) => {
                let upper = name.to_ascii_uppercase();
                let list = &mut self.palettes.count_palette.expanded;
                match list.iter_mut().find(|(n, _)| *n == upper) {
                    Some((_, e)) => e[k] = !e[k],
                    None => {
                        let mut e = [false; 3];
                        e[k] = true;
                        list.push((upper, e));
                    }
                }
            }
            CountMsg::CreateTable => self.palettes.count_palette.table = Some(Vec::new()),
            CountMsg::TableCheck(name, on) => {
                if let Some(checked) = self.palettes.count_palette.table.as_mut() {
                    let upper = name.to_ascii_uppercase();
                    checked.retain(|n| *n != upper);
                    if on {
                        checked.push(upper);
                    }
                }
            }
            CountMsg::TableAll(on) => {
                let names: Vec<String> = if on {
                    let area = self.tabs[i].count.as_ref().and_then(|m| m.area.clone());
                    let instances = document::count::block_instances(
                        &self.tabs[i].scene.session.document,
                        area.as_deref(),
                    );
                    crate::ui::window::count_palette::rows(&instances, &self.palettes.count_palette)
                        .into_iter()
                        .map(|r| r.name.to_ascii_uppercase())
                        .collect()
                } else {
                    Vec::new()
                };
                self.palettes.count_palette.table = Some(names);
            }
            CountMsg::TableCancel => self.palettes.count_palette.table = None,
            CountMsg::TableInsert => {
                let names = self.palettes.count_palette.table.take().unwrap_or_default();
                if names.is_empty() {
                    return Task::none();
                }
                return self.start_count_command(i, Box::new(CountTableCommand::placing(names)));
            }
            CountMsg::Back | CountMsg::Close => self.close_count(i),
            CountMsg::Match(k, on) => {
                if let Some(CountMode {
                    target: Some(CountTarget::Block { matching, .. }),
                    ..
                }) = self.tabs[i].count.as_mut()
                {
                    matching[k] = on;
                }
                self.apply_count_display(i);
            }
            CountMsg::ToggleDetails => {
                self.palettes.count_palette.details_closed = !self.palettes.count_palette.details_closed
            }
            CountMsg::ToggleErrors => {
                self.palettes.count_palette.errors_closed = !self.palettes.count_palette.errors_closed
            }
            CountMsg::ShowError(h) => self.zoom_to_insert(i, h),
            CountMsg::Prev | CountMsg::Next => {
                let Some(mode) = self.tabs[i].count.as_ref() else {
                    return Task::none();
                };
                let result = mode.result(&self.tabs[i].scene.session.document);
                let n = result.counted.len();
                if n == 0 {
                    return Task::none();
                }
                let next = match (mode.cursor, matches!(m, CountMsg::Next)) {
                    (None, true) => 0,
                    (None, false) => n - 1,
                    (Some(c), true) => (c + 1) % n,
                    (Some(c), false) => (c + n - 1) % n,
                };
                let target = result.counted[next];
                if let Some(mode) = self.tabs[i].count.as_mut() {
                    mode.cursor = Some(next);
                }
                self.zoom_to_insert(i, target);
            }
            CountMsg::Area => return self.dispatch_command("COUNTAREA"),
            CountMsg::Select => {
                self.tabs[i].scene.session.deselect_all();
                let command = CountCommand::with_area(if self.tabs[i].count.is_some() {
                    "K"
                } else {
                    "C"
                });
                return self.start_count_command(i, Box::new(command));
            }
            CountMsg::Field => return self.dispatch_command("COUNTFIELD"),
            CountMsg::InvalidAlways(v) => self.palettes.count_palette.invalid_always = v,
            CountMsg::InvalidUndo => {
                self.close_invalid_area(1);
                self.count_invalid_undo(i);
            }
            CountMsg::InvalidContinue => {
                self.close_invalid_area(2);
                self.count_invalid_continue(i);
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod count_table_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    /// A drawing with three CHAIR and one DESK references.
    fn app() -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for name in ["CHAIR", "DESK"] {
            app.tabs[i].scene.define_block_raw(
                name,
                Vector3::ZERO,
                vec![EntityType::Line(Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(1.0, 0.0, 0.0),
                ))],
            );
        }
        for (k, name) in ["CHAIR", "CHAIR", "CHAIR", "DESK"].iter().enumerate() {
            let insert = Insert::new(*name, Vector3::new(k as f64 * 5.0, 0.0, 0.0));
            app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
        }
        (app, i)
    }

    fn count_table(app: &OpenCADStudio, i: usize) -> document::entities::Table {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|e| match e {
                EntityType::Table(t) => Some((**t).clone()),
                _ => None,
            })
            .expect("count table")
    }

    /// While a placed count table is dragged by a grip, the
    /// drag-start picture shows each cell text in its own cell. A grid made
    /// for 0.18 text under a 2.5 text style wrapped every text into one
    /// small box at the table's corner.
    #[test]
    fn count_table_grip_preview_keeps_texts_apart() {
        use crate::entities::traits::Grippable;
        use document::objects::{ObjectType, TableStyle};
        let (mut app, i) = app();
        app.snapper.snap_enabled = false;
        app.snapper.grid_snap_on = false;
        app.snapper.otrack_enabled = false;
        app.drafting_settings.ortho_mode = false;
        app.prefs.polar = false;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let doc = &mut app.tabs[i].scene.session.document;
        let style_handle = doc.allocate_handle();
        doc.header.current_table_style_name = "Standard".into();
        let mut style = TableStyle::standard();
        style.handle = style_handle;
        style.title_row_style.text_height = 3.5;
        style.header_row_style.text_height = 2.5;
        style.data_row_style.text_height = 2.5;
        style.vertical_margin = 1.0;
        doc.objects
            .insert(style_handle, ObjectType::TableStyle(Box::new(style)));
        app.place_count_table(i, [100.0, 0.0, 0.0], Vec::new());
        let table = count_table(&app, i);
        let handle = table.common.handle;
        let origin = table
            .grips()
            .into_iter()
            .find(|g| g.id == 1)
            .expect("width grip")
            .world;
        let cursor = app.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .project(
                origin + glam::DVec3::new(10.0, 0.0, 0.0),
                iced::Rectangle::with_size(iced::Size::new(800.0, 600.0)),
            )
            .unwrap();
        app.tabs[i].active_grip = Some(crate::scene::pick::grip::GripEdit::single(
            handle, 1, false, origin,
        ));
        let _ = app.on_viewport_move(iced::Point::new(cursor.x, cursor.y));
        // The faded drag-start picture: one box per cell text.
        let boxes: Vec<[f32; 4]> = app.tabs[i]
            .scene
            .previews.preview_wires
            .iter()
            .filter(|w| w.color[3] < 1.0 && !w.text_verts.is_empty())
            .map(|w| {
                w.text_verts.iter().fold(
                    [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
                    |b, v| {
                        [
                            b[0].min(v.pos[0]),
                            b[1].min(v.pos[1]),
                            b[2].max(v.pos[0]),
                            b[3].max(v.pos[1]),
                        ]
                    },
                )
            })
            .collect();
        assert_eq!(boxes.len(), 6, "six cell texts in the drag-start picture");
        for (a, x) in boxes.iter().enumerate() {
            for y in &boxes[a + 1..] {
                let overlap = x[0] < y[2] && y[0] < x[2] && x[1] < y[3] && y[1] < x[3];
                assert!(!overlap, "cell texts overlap: {x:?} {y:?} of {boxes:?}");
            }
        }
        assert!(app.cancel_active_grip_edit());
    }

    /// The count table takes the current table style and sizes
    /// its grid to that style's text, as TABLE does (a metric style's 2.5
    /// text in a grid made for 0.18 text overflowed every cell).
    #[test]
    fn count_table_grid_fits_the_current_table_style_text() {
        use document::objects::{ObjectType, TableStyle};
        let (mut app, i) = app();
        let doc = &mut app.tabs[i].scene.session.document;
        let handle = doc.allocate_handle();
        doc.header.current_table_style_name = "Metric".into();
        let mut style = TableStyle::standard();
        style.name = "Metric".into();
        style.handle = handle;
        style.title_row_style.text_height = 3.5;
        style.header_row_style.text_height = 2.5;
        style.data_row_style.text_height = 2.5;
        style.vertical_margin = 1.0;
        doc.objects.insert(handle, ObjectType::TableStyle(Box::new(style)));
        app.place_count_table(i, [100.0, 0.0, 0.0], Vec::new());
        let table = count_table(&app, i);
        assert_eq!(table.table_style_handle, Some(handle), "current table style");
        let text = crate::entities::table::data_text_height(&table, &app.tabs[i].scene.session.document);
        assert!((text - 2.5).abs() < 1e-9, "drawn with the style's text: {text}");
        for row in &table.rows {
            assert!(row.height >= 2.5 * 4.0 / 3.0 + 2.0, "row {} too low", row.height);
        }
        // The item column holds about twenty characters, the count column six.
        assert!(table.columns[0].width >= 20.0 * 2.5 - 1e-9, "{}", table.columns[0].width);
        assert!(table.columns[1].width >= 6.0 * 2.5 - 1e-9, "{}", table.columns[1].width);
    }

    /// The count field's settings line gives the text height in LUNITS.
    #[test]
    fn count_field_text_height_follows_lunits() {
        use crate::entities::common::{set_unit_context, unit_context, UnitContext};
        let (mut app, i) = app();
        let saved = unit_context();
        set_unit_context(UnitContext {
            lunits: 4,
            luprec: 2,
            ..saved
        });
        let height = crate::entities::prompt_values::length(
            crate::scene::creation_style::current_text_defaults(
                &app.tabs[i].scene.session.document,
            )
            .height,
        );
        let before = app.command_line.history.len();
        let _ = app.start_count_field(i, "\\AcCount {}".into());
        set_unit_context(saved);
        assert!(height.ends_with('"'), "{height}");
        let shown: Vec<_> = app.command_line.history[before..]
            .iter()
            .map(|entry| entry.text.as_str())
            .collect();
        let expected = format!("Text height:  {height}");
        assert!(
            shown.iter().any(|text| text.ends_with(&expected)),
            "{shown:?}"
        );
    }
}

// The COUNT* variables.
inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 350,
    dispatch: |app, cmd, i| app.dispatch_count(cmd, i),
});

inventory::submit!(super::AppCommandStart::new(&["COUNT"], |app, _, i| {
    Some(app.start_count(i, ""))
}));
inventory::submit!(super::AppCommandPrefix {
    prefix: "COUNT ",
    start: |app, cmd, i| Some(app.start_count(i, super::words_after_verb(cmd))),
});
inventory::submit!(super::AppCommandStart::new(&["COUNTAREA"], |app, _, i| {
    Some(app.start_count_command(i, Box::new(CountCommand::new(true))))
}));
inventory::submit!(super::AppCommandStart::new(&["COUNTCLOSE"], |app, _, i| {
    app.close_count(i);
    Some(Task::none())
}));
inventory::submit!(super::AppCommandStart::new(&["COUNTLIST"], |app, _, _| {
    app.float_on_first_open(crate::ui::dock::PanelId::Count);
    app.set_count_palette(true);
    Some(Task::none())
}));
inventory::submit!(super::AppCommandStart::new(&["COUNTLISTCLOSE"], |app, _, _| {
    app.set_count_palette(false);
    Some(Task::none())
}));
inventory::submit!(super::AppCommandMatch {
    matches: |cmd| super::is_step(cmd, &["_COUNTLISTTOGGLE"]),
    start: |app, _, _| {
        let open = !app.palettes.count_palette.show;
        app.set_count_palette(open);
        Some(Task::none())
    },
});
inventory::submit!(super::AppCommandStart::new(&["COUNTFIELD"], |app, _, i| {
    match app.count_field_code(i) {
        Some(code) => return Some(app.start_count_field(i, code)),
        None if app.tabs[i].count.is_some() => {}
        None => app.command_line.push_error(&crate::t!(
            "** COUNTFIELD command only available during Count. **"
        )),
    }
    Some(Task::none())
}));
inventory::submit!(super::AppCommandStart::new(&["COUNTTABLE"], |app, _, i| {
    Some(app.start_count_table(i))
}));
inventory::submit!(super::AppCommandStart::new(&["UPDATEFIELD"], |app, _, i| {
    let preselected = app.tabs[i].scene.selected_handles_in_order();
    if !preselected.is_empty() {
        app.update_fields(i, &preselected);
        return Some(Task::none());
    }
    Some(app.start_count_command(i, Box::new(UpdateFieldCommand::new())))
}));
// The steps the commands send back, each with its answers after it.
inventory::submit!(super::AppCommandPrefix {
    prefix: "_UPDATEFIELDRUN ",
    start: |app, cmd, i| {
        let handles: Vec<Handle> =
            super::words_after_verb(cmd).split(',').filter_map(parse_handle).collect();
        app.tabs[i].scene.session.deselect_all();
        app.update_fields(i, &handles);
        Some(Task::none())
    },
});
inventory::submit!(super::AppCommandPrefix {
    prefix: "_COUNTRUN ",
    start: |app, cmd, i| {
        app.count_run(i, super::words_after_verb(cmd));
        Some(Task::none())
    },
});
inventory::submit!(super::AppCommandPrefix {
    prefix: "_COUNTAREASET ",
    start: |app, cmd, i| {
        app.set_count_area(i, super::words_after_verb(cmd));
        Some(Task::none())
    },
});
inventory::submit!(super::AppCommandPrefix {
    prefix: "_COUNTTABLEPLACE ",
    start: |app, cmd, i| {
        app.count_table_picked(i, super::words_after_verb(cmd));
        Some(Task::none())
    },
});
