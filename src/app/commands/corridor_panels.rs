//! EDITCORRIDORPROPERTIES and VIEWEDITCORRIDORSECTION: their panels opened
//! on a corridor of the drawing, and what the panels change written into it
//! as one undo step, with the corridor built again.

use std::sync::Arc;

use document::classes::aec::civil::{CorridorDefinition, TargetKind};
use document::{Document, Handle};
use iced::Task;

use super::surfaces::arch_entity;
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::entities::corridor_crossfall::{self as crossfall, Crossfall};
use crate::entities::corridor_edit::{self as edit, Refusal};
use crate::modules::civil::corridor_string_pick::{StringPickCommand, STRING_PICKED};
use crate::scene::ChangeKind;
use crate::ui::window::corridor_properties::{self as properties, CorridorPropertiesMsg, Named};
use crate::ui::window::corridor_section::{self as section, CorridorSectionMsg};

const PROPERTIES: &str = "EDITCORRIDORPROPERTIES";
const SECTION: &str = "VIEWEDITCORRIDORSECTION";

/// The objects of the class `dxf`, by name.
fn named(doc: &Document, dxf: &str) -> Vec<Named> {
    let found = doc.entities().filter_map(|e| arch_entity(e).filter(|a| a.dxf_name == dxf).map(|a| (a, e.common().handle)));
    found
        .map(|(a, h)| {
            let own = crate::entities::corridor::name(a);
            (own.unwrap_or_else(|| format!("{:X}", h.value())), h.value())
        })
        .collect()
}

/// What a string is called in the panel: its string name, its layer, or
/// its handle.
pub(in crate::app) fn string_name(doc: &Document, h: u64) -> String {
    let Some(e) = doc.get_entity(Handle::new(h)) else { return format!("{h:X}") };
    if let Some(name) = super::string_name::of(&e.common().extended_data) {
        return name.to_string();
    }
    if let Some(a) = arch_entity(e) {
        if let Some(name) = crate::entities::corridor::name(a) {
            return name;
        }
    }
    let layer = &e.common().layer;
    if layer.is_empty() { format!("{h:X}") } else { crate::tf!("{} (layer)", layer).into_owned() }
}

/// The panel's rules from the corridor's: each region by its place, as the
/// panel lists the regions in the definition's order.
fn panel_rules(definition: &CorridorDefinition, rules: &[Crossfall]) -> Vec<properties::Rule> {
    let there = |c: &&Crossfall| definition.baselines.get(c.baseline).is_some_and(|b| c.region < b.regions.len());
    rules.iter().filter(there).map(|c| properties::Rule { baseline: c.baseline, region: c.region, subassembly: c.subassembly, lines: c.lines.map(Some) }).collect()
}

/// What a gone line was known by, as the user is told.
pub(in crate::app) fn gone_name(gone: &crate::entities::corridor_gone::Gone) -> String {
    use crate::entities::corridor_crossfall::How;
    match &gone.name {
        Some(n) if n.how == How::Layer => crate::tf!("{} (layer)", n.text).into_owned(),
        Some(n) => n.text.clone(),
        None => crate::tf!("A line ({})", format!("{:X}", gone.handle)).into_owned(),
    }
}

/// What the user is told of the corridor `corridor` that keeps its last shape
/// because the lines `gone` are.
pub(in crate::app) fn gone_said(corridor: &str, gone: &[String]) -> std::borrow::Cow<'static, str> {
    match gone {
        [one] => crate::tf!("Corridor {} keeps the shape it was last built with: {}, a line it follows, is gone. Corridor Properties offers what can take its place.", corridor, one),
        _ => crate::tf!("Corridor {} keeps the shape it was last built with: lines it follows are gone ({}). Corridor Properties offers what can take their place.", corridor, gone.join(", ")),
    }
}

/// The lines gone of the corridor `handle` and what could take their place,
/// as the panel shows them.
fn gone_rows(doc: &Document, handle: Handle, state: &properties::State, known: &[(u64, crossfall::Named)]) -> Vec<properties::GoneRow> {
    use crate::entities::corridor_gone::{offers_known, Use};
    let place = |&(b, r, part, used): &(usize, usize, u64, Use)| {
        let region = state.now.baselines.get(b).and_then(|l| l.regions.get(r));
        let called = region.map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{}", r + 1));
        let slots = region.and_then(|x| state.slots.get(&x.assembly));
        let part = slots.and_then(|s| s.iter().find(|s| s.subassembly == part)).map_or_else(|| format!("{part:X}"), |s| s.part.clone());
        let what = match used {
            Use::Width => crate::t!("its width"),
            Use::Level => crate::t!("its level"),
            Use::Crossfall => crate::t!("its crossfall"),
        };
        crate::tf!("Region {}, {}: {}", called, part, what).into_owned()
    };
    offers_known(doc, handle, known)
        .into_iter()
        .map(|o| properties::GoneRow {
            handle: o.gone.handle,
            name: gone_name(&o.gone),
            place: o.gone.uses.iter().map(place).collect::<Vec<_>>().join("; "),
            levels: o.gone.uses.iter().any(|u| u.3 != Use::Width),
            candidates: o.candidates.iter().map(|c| (c.handle, told(doc, c.handle, c.length, c.start, c.reaches))).collect(),
            chosen: o.chosen,
            used: false,
        })
        .collect()
}

/// A line offered in the place of a gone one: its name, length and start,
/// and whether it reaches the region.
fn told(doc: &Document, line: u64, length: f64, start: [f64; 3], reaches: bool) -> String {
    let (name, length, e, n) = (string_name(doc, line), format!("{length:.3}"), format!("{:.3}", start[0]), format!("{:.3}", start[1]));
    if reaches {
        crate::tf!("{}: {} long, from E {} N {}", name, length, e, n).into_owned()
    } else {
        crate::tf!("{}: {} long, from E {} N {}; it does not reach the region", name, length, e, n).into_owned()
    }
}

/// A line picked for the gone one `gone` of the corridor `corridor`, as the
/// panel shows it: also whether it reaches the region.
fn told_picked(doc: &Document, corridor: u64, gone: u64, line: u64) -> Option<String> {
    let c = crate::entities::corridor_gone::picked(doc, Handle::new(corridor), gone, line)?;
    Some(told(doc, line, c.length, c.start, c.reaches))
}

/// The slope each rule of the shown region gives its strip at the region's
/// start, as the panel shows it.
fn start_slopes(doc: &Document, state: &mut properties::State) {
    state.start_slopes.clear();
    let Ok(now) = state.request() else { return };
    let (b, place) = state.region;
    let Some(r) = state.placed(b, place) else { return };
    for rule in state.rules.iter().filter(|c| (c.baseline, c.region) == (b, place)) {
        let [Some(first), Some(second)] = rule.lines else { continue };
        let said = match edit::crossfall_at_start(doc, &now, b, r, rule.subassembly, [first, second]) {
            Some(Ok(slope)) => crate::tf!("At the region's start the strings give {}.", percent(slope)).into_owned(),
            Some(Err(edit::NoSlope::Missing(l))) => {
                let called = state.string_names.get(&l).cloned().unwrap_or_else(|| string_name(doc, l));
                crate::tf!("At the region's start {} does not cross the section: the strip keeps its own slope there.", called).into_owned()
            }
            Some(Err(edit::NoSlope::Together)) => crate::t!("At the region's start the two strings are too near each other to give a slope.").into_owned(),
            None => continue,
        };
        state.start_slopes.insert(rule.subassembly, said);
    }
}

/// A slope as the corridor panels show one: in percent, falling negative.
fn percent(slope: f64) -> String {
    format!("{:+.2} %", slope * 100.0)
}

fn why(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Unread => crate::t!("This corridor's definition cannot be read."),
        Refusal::Lossy => crate::t!("Rebuilding this corridor here would lose some of its sections: it is not changed."),
        Refusal::RulesNotKnown => crate::t!("This corridor keeps its crossfall rules in a version this program does not know: they cannot be changed here."),
        Refusal::Writer(e) => return e.clone(),
    }
    .into_owned()
}

impl OpenCADStudio {
    /// The corridors of drawing `i`, and the one a panel opens on: `wanted`,
    /// one selected, or the first.
    fn corridors(&self, i: usize, wanted: Option<u64>) -> Result<(Vec<Named>, Named), String> {
        let scene = &self.tabs[i].scene;
        let all = named(&scene.session.document, "AECC_CORRIDOR");
        let selected = || scene.selected_handles_in_order().into_iter().find_map(|h| all.iter().find(|c| c.1 == h.value()));
        let one = wanted.and_then(|w| all.iter().find(|c| c.1 == w)).or_else(selected).or_else(|| all.first()).cloned();
        let one = one.ok_or_else(|| crate::t!("There are no corridors in the current drawing.").into_owned())?;
        Ok((all, one))
    }

    fn corridor_properties_state(&self, i: usize, wanted: Option<u64>) -> Result<properties::State, String> {
        let (corridors, corridor) = self.corridors(i, wanted)?;
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let handle = Handle::new(corridor.1);
        let was = edit::definition(doc, handle).ok_or_else(|| why(&Refusal::Unread))?;
        let assemblies = named(doc, "AECC_ASSEMBLY");
        let slots = assemblies.iter().map(|a| (a.1, edit::target_slots(doc, a.1))).collect();
        let selected = |follows: fn(&Document, &document::EntityType) -> bool| -> Vec<u64> {
            let all = scene.selected_handles_in_order().into_iter();
            all.filter(|h| doc.get_entity(*h).is_some_and(|e| follows(doc, e))).map(|h| h.value()).collect()
        };
        let mut state = properties::State {
            tab: self.tabs[i].id,
            corridors,
            corridor: Some(corridor),
            now: (*was).clone(),
            ranges: was.baselines.iter().map(|b| edit::range(doc, b.alignment)).collect(),
            was: Some(was),
            locked: edit::editable(doc, handle).err().as_ref().map(why),
            assemblies,
            surfaces: super::surfaces::surfaces(doc),
            slots,
            lines: selected(edit::is_line),
            levels: selected(edit::has_levels),
            ..properties::State::default()
        };
        let rules = crossfall::of_handle(doc, handle.value());
        state.rules = panel_rules(&state.now, &rules);
        state.rules_was = state.rules.clone();
        state.string_names = rules.iter().flat_map(|c| c.lines).map(|l| (l, string_name(doc, l))).collect();
        state.show();
        state.gone = gone_rows(doc, handle, &state, &scene.civil_follow.names);
        // A string that is gone is shown by the name kept of it.
        for row in &state.gone {
            if let Some(shown) = state.string_names.get_mut(&row.handle) {
                shown.clone_from(&row.name);
            }
        }
        start_slopes(doc, &mut state);
        Ok(state)
    }

    fn corridor_section_state(&self, i: usize, wanted: Option<u64>) -> Result<section::State, String> {
        let (corridors, corridor) = self.corridors(i, wanted)?;
        let doc = &self.tabs[i].scene.session.document;
        let handle = Handle::new(corridor.1);
        let definition = edit::definition(doc, handle);
        let regions = definition.iter().flat_map(|d| &d.baselines).flat_map(|b| &b.regions);
        let ground = regions.flat_map(|r| &r.targets).find(|t| t.kind == TargetKind::Surface).and_then(|t| t.objects.first().copied());
        let surfaces = super::surfaces::surfaces(doc);
        let (cuts, error) = match edit::cuts(doc, handle) {
            Ok(found) => (Some(Arc::new(found)), None),
            Err(e) => (None, Some(e)),
        };
        let mut state = section::State {
            tab: self.tabs[i].id,
            corridors,
            corridor: Some(corridor),
            cuts,
            ground: ground.and_then(|g| surfaces.iter().find(|s| s.1 == g).cloned()),
            surfaces,
            added: definition.iter().flat_map(|d| &d.baselines).map(|b| b.stations.iter().map(|s| s.0).collect()).collect(),
            locked: edit::editable(doc, handle).err().as_ref().map(why),
            error,
            ..section::State::default()
        };
        self.corridor_section_ground(i, &mut state);
        Ok(state)
    }

    /// Cuts the ground along the section shown.
    fn corridor_section_ground(&self, i: usize, state: &mut section::State) {
        let found = || {
            let (cuts, ground) = (state.cuts.as_ref()?, state.ground.as_ref()?);
            Some(cuts.ground(&self.tabs[i].scene.session.document, Handle::new(ground.1), state.shown()?, state.reach()))
        };
        state.ground_line = found().unwrap_or_default();
    }

    /// The drawing a panel was opened on: another can be shown by now.
    fn corridor_panel_tab(&self, tab: u64) -> Result<usize, String> {
        self.tabs.iter().position(|t| t.id == tab).ok_or_else(|| crate::t!("The drawing is no longer open.").into_owned())
    }

    /// Writes `now` into the corridor and builds it again.
    fn write_corridor_definition(&mut self, i: usize, corridor: u64, now: &CorridorDefinition, rules: Option<&[Crossfall]>, label: &'static str) -> Result<(), String> {
        let handle = Handle::new(corridor);
        // A refusal comes before the undo step.
        let change = edit::change(&self.tabs[i].scene.session.document, handle, now, rules).map_err(|r| why(&r))?;
        self.tabs[i].scene.watch_civil_followers();
        self.push_undo_snapshot(i, label);
        if let Err(r) = change.write(&mut self.tabs[i].scene.session.document) {
            self.discard_last_undo_entry(i);
            return Err(why(&r));
        }
        self.tabs[i].dirty = true;
        // Builds a corridor that was built or drawn again; one nothing has
        // built yet is built here.
        self.tabs[i].scene.bump_entities(&[(handle, ChangeKind::Modified)]);
        let session = &self.tabs[i].scene.session;
        let said = match crate::entities::corridor::rebuilt(&session.rebuilds, &session.document, handle) {
            Some(outcome) => self.rebuild_report(i, handle, &outcome),
            None => self.rebuild_corridors(i, &[handle])?,
        };
        self.command_line.push_output(&said);
        Ok(())
    }

    /// A field or button of the properties panel.
    pub(in crate::app) fn update_corridor_properties(&mut self, msg: CorridorPropertiesMsg) -> Task<Message> {
        let Some(mut state) = self.dialogs.corridor_properties_dialog.take() else { return Task::none() };
        let i = match self.corridor_panel_tab(state.tab) {
            Ok(i) => i,
            Err(e) => {
                state.error = Some(e);
                self.dialogs.corridor_properties_dialog = Some(state);
                return Task::none();
            }
        };
        match msg {
            CorridorPropertiesMsg::Corridor(c) => match self.corridor_properties_state(i, Some(c.1)) {
                Ok(new) => state = new,
                Err(e) => state.error = Some(e),
            },
            CorridorPropertiesMsg::Apply => {
                let handle = state.corridor.as_ref().map_or(0, |c| c.1);
                let request = state.request().and_then(|now| Ok((state.request_rules(&now)?, now)));
                let done = request.and_then(|(rules, now)| self.write_corridor_definition(i, handle, &now, Some(&rules), PROPERTIES)).and_then(|()| self.corridor_properties_state(i, Some(handle)));
                match done {
                    Ok(new) => {
                        // Regions are put in station order: the one shown stays.
                        let (b, name) = (state.region.0, state.fields.name.trim().to_string());
                        let at = new.now.baselines.get(b).and_then(|l| l.regions.iter().position(|r| r.name == name)).unwrap_or(0);
                        state = properties::State { region: (b, at), ..new };
                        state.show();
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            CorridorPropertiesMsg::GoneZoom(line) => {
                let _ = self.tabs[i].scene.zoom_to_entities(&[Handle::new(line)]);
            }
            CorridorPropertiesMsg::GonePick(gone) if state.locked.is_none() => {
                state.gone_picking = Some(gone);
                self.dialogs.corridor_properties_dialog = Some(state);
                self.active_modal = None;
                self.tabs[i].scene.session.deselect_all();
                let command = StringPickCommand::for_gone();
                self.command_line.push_info(&crate::command::CadCommand::prompt(&command));
                self.tabs[i].active_cmd = Some(Box::new(command));
                return Task::none();
            }
            CorridorPropertiesMsg::CrossfallPick(h, which) if state.locked.is_none() => {
                // The panel steps aside and comes back with what was picked.
                state.picking = Some((h, which));
                self.dialogs.corridor_properties_dialog = Some(state);
                self.active_modal = None;
                self.tabs[i].scene.session.deselect_all();
                let command = StringPickCommand::default();
                self.command_line.push_info(&crate::command::CadCommand::prompt(&command));
                self.tabs[i].active_cmd = Some(Box::new(command));
                return Task::none();
            }
            field => {
                use CorridorPropertiesMsg as M;
                // Building the region again for the check is kept to what
                // can change it: not every key typed in a field.
                let check = matches!(field, M::Region(..) | M::Assembly(_) | M::Split | M::Remove | M::Lines(_) | M::Clear(_) | M::Surface(..) | M::Farthest(..) | M::CrossfallClear(_) | M::GoneChoose(..) | M::GoneUse(..));
                state.update(field);
                if check {
                    start_slopes(&self.tabs[i].scene.session.document, &mut state);
                }
            }
        }
        self.dialogs.corridor_properties_dialog = Some(state);
        Task::none()
    }

    /// Takes the string a pick handed back into the properties panel.
    fn corridor_string_picked(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.session.deselect_all();
        let Some(mut state) = self.dialogs.corridor_properties_dialog.take() else { return };
        let picked = u64::from_str_radix(args.trim(), 16).ok();
        if let (Some(gone), Some(line), Ok(at)) = (state.gone_picking.take(), picked, self.corridor_panel_tab(state.tab)) {
            let doc = &self.tabs[at].scene.session.document;
            let levels = state.gone.iter().find(|r| r.handle == gone).is_some_and(|r| r.levels);
            let fits = doc.get_entity(Handle::new(line)).is_some_and(|e| if levels { edit::has_levels(doc, e) } else { edit::is_line(doc, e) });
            let corridor = state.corridor.as_ref().map_or(0, |c| c.1);
            match told_picked(doc, corridor, gone, line).filter(|_| fits) {
                Some(told) => state.choose_picked(gone, line, told),
                None if levels => state.error = Some(crate::t!("A line used for levels needs levels of its own: that object has none.").into_owned()),
                None => state.error = Some(crate::t!("That object is not a line a corridor can follow.").into_owned()),
            }
            start_slopes(doc, &mut state);
        } else if let (Some((h, which)), Some(line), Ok(at)) = (state.picking.take(), picked, self.corridor_panel_tab(state.tab)) {
            let doc = &self.tabs[at].scene.session.document;
            if doc.get_entity(Handle::new(line)).is_some_and(|e| edit::has_levels(doc, e)) {
                state.set_crossfall_string(h, which, line);
                state.string_names.insert(line, string_name(doc, line));
                start_slopes(doc, &mut state);
            } else {
                state.error = Some(crate::t!("A strip takes its crossfall from 3D polylines or feature lines: that object has no levels of its own.").into_owned());
            }
        }
        self.dialogs.corridor_properties_dialog = Some(state);
        self.active_modal = Some(ModalKind::CorridorProperties);
    }

    /// A field or button of the section panel.
    pub(in crate::app) fn update_corridor_section(&mut self, msg: CorridorSectionMsg) -> Task<Message> {
        use CorridorSectionMsg as M;
        let Some(mut state) = self.dialogs.corridor_section_dialog.take() else { return Task::none() };
        let i = match self.corridor_panel_tab(state.tab) {
            Ok(i) => i,
            Err(e) => {
                state.error = Some(e);
                self.dialogs.corridor_section_dialog = Some(state);
                return Task::none();
            }
        };
        state.error = None;
        let done = match msg {
            M::Corridor(c) => self.corridor_section_state(i, Some(c.1)).map(|new| state = new),
            M::Show(at) => {
                state.at = at.min(state.cuts.as_ref().map_or(0, |c| c.cuts.len().saturating_sub(1)));
                Ok(())
            }
            M::Station(v) => {
                state.station = v;
                Ok(())
            }
            M::Go => state.typed().map(|s| state.at = state.nearest(s).unwrap_or(state.at)),
            M::Ground(g) => {
                state.ground = Some(g);
                Ok(())
            }
            M::Add => state.typed().and_then(|s| self.change_corridor_station(i, &mut state, s, true)),
            M::Remove => {
                let at = state.shown().map(|c| c.station);
                at.map_or(Ok(()), |s| self.change_corridor_station(i, &mut state, s, false))
            }
        };
        if let Err(e) = done {
            state.error = Some(e);
        }
        self.corridor_section_ground(i, &mut state);
        self.dialogs.corridor_section_dialog = Some(state);
        Task::none()
    }

    /// Adds a section at `station` to the shown baseline, or takes it away.
    fn change_corridor_station(&mut self, i: usize, state: &mut section::State, station: f64, add: bool) -> Result<(), String> {
        let (Some(corridor), Some(line)) = (state.corridor.clone(), state.shown().map(|c| c.baseline)) else { return Ok(()) };
        let old = edit::definition(&self.tabs[i].scene.session.document, Handle::new(corridor.1)).ok_or_else(|| why(&Refusal::Unread))?;
        let mut now = (*old).clone();
        let own = now.baselines.get_mut(line).ok_or_else(|| why(&Refusal::Unread))?;
        if add && !own.regions.iter().any(|r| (r.start..=r.end).contains(&station)) {
            return Err(crate::tf!("Station {} is in no region of the corridor.", station).into_owned());
        }
        let before = own.stations.len();
        own.stations.retain(|s| (s.0 - station).abs() >= 1e-4);
        if add {
            if own.stations.len() != before {
                return Err(crate::tf!("Station {} was added already.", station).into_owned());
            }
            own.stations.push((station, String::new()));
            own.stations.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        self.write_corridor_definition(i, corridor.1, &now, None, SECTION)?;
        let (ground, typed, at) = (state.ground.take(), std::mem::take(&mut state.station), state.at);
        let new = self.corridor_section_state(i, Some(corridor.1))?;
        // On the same baseline.
        *state = section::State { at: at.min(new.cuts.as_ref().map_or(0, |c| c.cuts.len().saturating_sub(1))), ground: ground.or(new.ground.clone()), station: typed, ..new };
        state.at = state.nearest(station).unwrap_or(state.at);
        Ok(())
    }
}

fn start(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let section = command_text.trim().eq_ignore_ascii_case(SECTION);
    let opened = if section {
        app.corridor_section_state(i, None).map(|s| {
            app.dialogs.corridor_section_dialog = Some(s);
            ModalKind::CorridorSection
        })
    } else {
        app.corridor_properties_state(i, None).map(|s| {
            app.dialogs.corridor_properties_dialog = Some(s);
            ModalKind::CorridorProperties
        })
    };
    match opened {
        Ok(kind) => app.active_modal = Some(kind),
        Err(e) => app.command_line.push_error(&e),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(super::AppCommandStart::new(&["EDITCORRIDORPROPERTIES", "VIEWEDITCORRIDORSECTION"], start));

fn start_string_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.corridor_string_picked(&command_text[STRING_PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: STRING_PICKED,
    start: start_string_picked,
});
