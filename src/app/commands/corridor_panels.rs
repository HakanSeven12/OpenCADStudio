//! EDITCORRIDORPROPERTIES and VIEWEDITCORRIDORSECTION: their panels opened
//! on a corridor of the drawing, and what the panels change written into it
//! as one undo step, with the corridor built again.

use std::sync::Arc;

use document::classes::aec::civil::{CorridorDefinition, TargetKind};
use document::{Document, Handle};
use iced::Task;

use super::surfaces::arch_entity;
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::entities::corridor_edit::{self as edit, Refusal};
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

fn why(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Unread => crate::t!("This corridor's definition cannot be read."),
        Refusal::Lossy => crate::t!("Rebuilding this corridor here would lose some of its sections: it is not changed."),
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
        state.show();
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
    fn write_corridor_definition(&mut self, i: usize, corridor: u64, now: &CorridorDefinition, label: &'static str) -> Result<(), String> {
        let handle = Handle::new(corridor);
        // A refusal comes before the undo step.
        let change = edit::change(&self.tabs[i].scene.session.document, handle, now).map_err(|r| why(&r))?;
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
                let done = state.request().and_then(|now| self.write_corridor_definition(i, handle, &now, PROPERTIES)).and_then(|()| self.corridor_properties_state(i, Some(handle)));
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
            field => state.update(field),
        }
        self.dialogs.corridor_properties_dialog = Some(state);
        Task::none()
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
        self.write_corridor_definition(i, corridor.1, &now, SECTION)?;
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
