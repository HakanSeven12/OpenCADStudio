//! CUTFILLMAP: the cut/fill map of two surfaces. The difference is a TIN
//! volume surface (TO minus FROM) that stays in the drawing with the map's
//! name; its colours are its elevation analysis, and the contour lines,
//! labels and legend are drawn beside it. Run again with the same name the
//! map is made anew in place of the old one, as one undo step.
//!
//! Bare, the command opens its panel; with options
//! (`crate::modules::civil::cutfill_map`) it runs as typed.

use document::classes::aec::civil as c3d;
use document::types::Color;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::entities::civil as cv;
use crate::modules::civil::cutfill::alignment::Alignment;
use crate::modules::civil::cutfill::count::{count_grid, count_road};
use crate::modules::civil::cutfill_map::{self as map, fingerprint, is_boundary, parse, BoundaryPickCommand, Measured, Request, APP, NAME, PICKED};
use crate::modules::civil::point_alignment::RoadLine;
use crate::ui::window::cutfill_map::{CutFillMsg, State};

/// The XDATA record's first value: the difference surface itself.
const SURFACE: &str = "SURFACE";
/// An object drawn for a map.
const PART: &str = "PART";

/// The surface style the maps' surfaces share.
const STYLE: &str = "Cut and fill map";

/// What an object's XDATA says of a map: whether it is the surface, and the
/// map's name.
fn tag(entity: &EntityType) -> Option<(bool, &str)> {
    let record = entity.common().extended_data.records().iter().find(|r| r.application_name == APP)?;
    match record.values.as_slice() {
        [XDataValue::String(kind), XDataValue::String(name), ..] => Some((kind == SURFACE, name)),
        _ => None,
    }
}

/// The objects of map `name`: the surface, and what was drawn for it.
fn objects_of(doc: &document::Document, name: &str) -> Vec<Handle> {
    doc.entities().filter(|e| tag(e).is_some_and(|(_, n)| n.eq_ignore_ascii_case(name))).map(|e| e.common().handle).collect()
}

/// The maps whose sources have changed (or gone) since they were made.
pub(in crate::app) fn outdated(doc: &document::Document) -> Vec<String> {
    let surfaces = super::surfaces::surfaces(doc);
    let now = |name: &str| surfaces.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, h)| cv::engine_tin(doc, Handle::new(*h))).map(|t| fingerprint(&t));
    doc.entities()
        .filter_map(|e| {
            let record = e.common().extended_data.records().iter().find(|r| r.application_name == APP)?;
            match record.values.as_slice() {
                [XDataValue::String(kind), XDataValue::String(name), XDataValue::String(from), XDataValue::String(from_was), XDataValue::String(to), XDataValue::String(to_was)] if kind == SURFACE => {
                    let same = now(from).as_ref() == Some(from_was) && now(to).as_ref() == Some(to_was);
                    (!same).then(|| name.clone())
                }
                _ => None,
            }
        })
        .collect()
}

fn surface_named(doc: &document::Document, name: &str) -> Result<Handle, String> {
    super::surfaces::surfaces(doc)
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, h)| Handle::new(h))
        .ok_or_else(|| crate::tf!("no surface named \"{}\".", name).into_owned())
}

/// The two surfaces of `request` and their difference.
pub(in crate::app) fn measure(doc: &document::Document, request: &Request) -> Result<Measured, String> {
    map::measure(doc, request, surface_named(doc, &request.from)?, surface_named(doc, &request.to)?)
}

/// The alignment `request` places its labels along.
fn road_line(doc: &document::Document, request: &Request) -> Result<Option<RoadLine>, String> {
    let Some(road) = &request.road else { return Ok(None) };
    super::conform_surface::alignments(doc)
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&road.alignment))
        .and_then(|(_, h)| RoadLine::of(doc.get_entity(h)?))
        .map(Some)
        .ok_or_else(|| crate::tf!("no alignment named \"{}\".", road.alignment).into_owned())
}

/// How many labels `request` would give on `measured`.
pub(in crate::app) fn label_count(doc: &document::Document, request: &Request, measured: &Measured) -> Result<usize, String> {
    let message = |e: crate::modules::civil::cutfill::Error| e.message().to_string();
    if let Some((east, north)) = request.grid {
        let settings = crate::modules::civil::cutfill::labels::GridSettings { spacing_east: east, spacing_north: north, rotation_deg: request.rotation, origin_east: 0.0, origin_north: 0.0, boundary: None };
        return Ok(count_grid(&measured.difference, &settings).map_err(message)?.labels);
    }
    let (Some(road), Some(line)) = (&request.road, road_line(doc, request)?) else { return Ok(0) };
    let settings = crate::modules::civil::cutfill::labels::RoadSettings {
        chainage_spacing: road.spacing,
        chainage_start: road.start.unwrap_or(f64::MIN),
        chainage_end: road.end.unwrap_or(f64::MAX),
        offsets: road.offsets.clone(),
        boundary: None,
    };
    Ok(count_road(&measured.difference, &line, &settings).map_err(message)?.labels)
}

impl OpenCADStudio {
    /// Makes the map `request` asks for, as one undo step, and says what was
    /// made and measured.
    pub(in crate::app) fn make_cutfill_map(&mut self, i: usize, request: &Request) -> Result<Vec<String>, String> {
        let doc = &self.tabs[i].scene.session.document;
        let name = request.map_name();
        let old = objects_of(doc, &name);
        let taken = super::surfaces::surfaces(doc).into_iter().any(|(n, h)| n.eq_ignore_ascii_case(&name) && !old.contains(&Handle::new(h)));
        if taken {
            return Err(crate::tf!("a surface named \"{}\" already exists.", name).into_owned());
        }
        if [&request.from, &request.to].iter().any(|s| s.eq_ignore_ascii_case(&name)) {
            return Err(crate::t!("The map cannot be made from itself.").into_owned());
        }
        let (from, to) = (surface_named(doc, &request.from)?, surface_named(doc, &request.to)?);
        let measured = measure(doc, request)?;
        let bands = map::bands(request, measured.range, measured.difference.unit)?;
        let line = road_line(doc, request)?;
        let shown = |ch: f64| line.as_ref().map_or(ch, |l| l.shown(ch));
        let height = request.height.unwrap_or(doc.header.text_height);
        if height.is_nan() || height <= 0.0 {
            return Err(crate::t!("Give the text height (HEIGHT).").into_owned());
        }
        let drawn = map::draw(request, &measured, &bands, line.as_ref().map(|l| l as &dyn Alignment), &shown, height)?;
        let ranges = map::colour_ranges(request, &measured, &bands);
        let prints = (fingerprint(&measured.initial), fingerprint(&measured.final_surface));

        self.push_undo_snapshot(i, NAME);
        let made = self.add_difference_surface(i, request, &name, from, to);
        let surface = match made {
            Ok(h) => h,
            Err(e) => {
                self.discard_last_undo_entry(i);
                return Err(e);
            }
        };
        self.tabs[i].scene.erase_entities(&old);
        let doc = &mut self.tabs[i].scene.session.document;
        let coloured = cv::set_elevation_ranges(doc, surface, &ranges).map_err(|e| e.to_string());
        let text = |s: &str| XDataValue::String(s.to_string());
        ocs_model::entities::dispatch::set_entity_xdata(doc, surface, APP, Some(vec![text(SURFACE), text(&name), text(&request.from), text(&prints.0), text(&request.to), text(&prints.1)]));

        for layer in [map::LAYER_ZERO, map::LAYER_CONTOURS, map::LAYER_LABELS, map::LAYER_LEGEND] {
            if self.tabs[i].scene.session.document.layers.get(layer).is_none() && drawn.entities.iter().any(|(l, _)| *l == layer) {
                self.ensure_layer(i, layer);
                // The zero line is the one to see: its own colour and weight.
                if layer == map::LAYER_ZERO {
                    if let Some(made) = self.tabs[i].scene.session.document.layers.get_mut(layer) {
                        made.color = Color::Index(6);
                        made.line_weight = document::types::LineWeight::Value(50);
                    }
                    self.sync_layer_panel(i);
                }
            }
        }
        // The zero lines are named strings, so they can be set out by name.
        let tag = Some(self.prefs.mc_name_tag.trim()).filter(|t| t.to_ascii_lowercase().ends_with("name")).unwrap_or("StringName").to_string();
        let doc = &mut self.tabs[i].scene.session.document;
        let named = drawn.entities.iter().filter(|(l, e)| *l == map::LAYER_ZERO && matches!(e, EntityType::Polyline3D(_))).count();
        let registered = doc.app_ids.get(&tag).is_some() || {
            let mut app = document::tables::AppId::new(&tag);
            app.handle = doc.allocate_handle();
            doc.app_ids.add(app).is_ok()
        };
        let mut number = 0;
        let entities: Vec<EntityType> = drawn
            .entities
            .into_iter()
            .map(|(layer, mut e)| {
                e.common_mut().layer = layer.to_string();
                if registered && layer == map::LAYER_ZERO && matches!(e, EntityType::Polyline3D(_)) {
                    number += 1;
                    let string = if named == 1 { format!("{name} zero") } else { format!("{name} zero {number}") };
                    let mut record = ExtendedDataRecord::new(&tag);
                    record.add_value(XDataValue::String(string));
                    e.common_mut().extended_data.add_record(record);
                }
                e
            })
            .collect();
        for h in self.tabs[i].scene.add_entities(entities) {
            ocs_model::entities::dispatch::set_entity_xdata(&mut self.tabs[i].scene.session.document, h, APP, Some(vec![text(PART), text(&name)]));
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();

        let t = drawn.quantities.totals;
        let mut said = vec![crate::tf!(
            "Cut/fill map \"{}\": cut {} over {}, fill {} over {}, net {} (m3 and m2); {} labels.",
            name,
            format!("{:.3}", t.cut_volume),
            format!("{:.1}", t.cut_area),
            format!("{:.3}", t.fill_volume),
            format!("{:.1}", t.fill_area),
            format!("{:+.3}", t.net()),
            drawn.labels
        )
        .into_owned()];
        if drawn.flat_areas > 0 {
            said.push(crate::tf!("{} area(s) lie exactly at zero; they are outlined, not lined.", drawn.flat_areas).into_owned());
        }
        if drawn.crossed_over > 0 {
            said.push(crate::tf!("{} label(s) left out on the inside of a tight curve.", drawn.crossed_over).into_owned());
        }
        if drawn.overlapping > 0 {
            said.push(crate::tf!("{} label(s) overlap another: use a smaller text height or a wider spacing.", drawn.overlapping).into_owned());
        }
        // No label stands on a part of the alignment that is not drawn.
        if let Ok(Some(line)) = road_line(&self.tabs[i].scene.session.document, request) {
            said.extend(line.notes(&|s| format!("{s:.3}")));
        }
        if let Err(e) = coloured {
            said.push(crate::tf!("The surface could not be coloured: {}.", e).into_owned());
        }
        if let (Some(file), Some(table)) = (&request.csv, &drawn.table) {
            match std::fs::write(file, table) {
                Ok(()) => said.push(crate::tf!("Table saved: {}", file).into_owned()),
                Err(e) => said.push(crate::tf!("unable to save the report {}: {}", file, e).into_owned()),
            }
        }
        Ok(said)
    }

    /// The map's volume surface, with the style the maps share.
    fn add_difference_surface(&mut self, i: usize, request: &Request, name: &str, from: Handle, to: Handle) -> Result<Handle, String> {
        let refusal = |e: document::error::DxfError| match e {
            document::error::DxfError::Parse(m) => m,
            e => e.to_string(),
        };
        let doc = &mut self.tabs[i].scene.session.document;
        let styles = cv::surface_style_choices(doc);
        let ours = styles.iter().find(|(n, _)| n == STYLE).map(|(_, h)| *h);
        let props = c3d::SurfaceProperties { name: name.to_string(), description: format!("{} - {}", request.to, request.from), style: ours, layer: None };
        let surface = match request.boundary {
            Some(h) => {
                let limit = c3d::VolumeBoundary { boundary_type: c3d::TinBoundaryType::Outer, lines: vec![h], mid_ordinate: 0.01, name: "Boundary".into() };
                c3d::add_tin_volume_surface_bounded(doc, &props, from, to, (1.0, 1.0), &[limit]).map_err(refusal)?
            }
            None => c3d::add_tin_volume_surface(doc, &props, from, to, (1.0, 1.0)).map_err(refusal)?,
        };
        // A style of the maps' own, so that no other surface changes with it:
        // the colours and the outline, without triangles and contours.
        if ours.is_none() {
            if let Some(base) = c3d::surface_style(doc, surface) {
                let (user, now) = (super::parcels::user_name(), super::parcels::now_secs());
                let style = c3d::duplicate_style(doc, base, STYLE, &user, now).map_err(refusal)?;
                c3d::set_surface_style_shown(doc, style, &[(1, false), (2, true), (3, false), (4, false), (cv::SURFACE_ELEVATIONS, true)], &user, now).map_err(refusal)?;
                c3d::set_surface_style(doc, surface, style).map_err(refusal)?;
            }
        }
        Ok(surface)
    }

    /// Opens the panel, with the selected surfaces and boundary filled in.
    fn open_cutfill_map(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let surfaces: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|s| s.0).collect();
        if surfaces.len() < 2 {
            self.command_line.push_error(&crate::tf!("{}: the drawing needs two surfaces.", NAME));
            return;
        }
        let set = &self.tabs[i].scene.session.selection_set.selected;
        let chosen: Vec<String> = super::surfaces::surfaces(doc).into_iter().filter(|(_, h)| set.contains(&Handle::new(*h))).map(|s| s.0).collect();
        let boundary = set.iter().find(|h| doc.get_entity(**h).is_some_and(is_boundary)).map(|h| h.value());
        let alignments = super::conform_surface::alignments(doc).into_iter().map(|a| a.0).collect();
        let metres_per_unit = cv::metres_per_unit(doc);
        let mut state = State { surfaces, alignments, boundary, metres_per_unit, height: crate::entities::common::format_length(doc.header.text_height), ..State::default() };
        state.from = chosen.first().cloned();
        state.to = chosen.get(1).cloned();
        for name in outdated(doc) {
            self.command_line.push_info(&crate::tf!("{}: \"{}\" was made from surfaces that have changed since.", NAME, name));
        }
        self.dialogs.cutfill_map_dialog = Some(state);
        self.refresh_cutfill_count();
        self.active_modal = Some(crate::app::ModalKind::CutFillMap);
    }

    /// The panel's live count of labels. The difference is worked out again
    /// only when the surfaces or the boundary change.
    fn refresh_cutfill_count(&mut self) {
        let i = self.active_tab;
        let Some(state) = &mut self.dialogs.cutfill_map_dialog else { return };
        let doc = &self.tabs[i].scene.session.document;
        state.count = None;
        let Ok(request) = state.request() else { return };
        if request.grid.is_none() && request.road.is_none() {
            return;
        }
        let key = (request.from.clone(), request.to.clone(), request.boundary);
        if state.measured.as_ref().is_none_or(|(k, _)| *k != key) {
            state.measured = measure(doc, &request).ok().map(|m| (key, std::sync::Arc::new(m)));
        }
        state.count = state.measured.as_ref().map(|(_, m)| label_count(doc, &request, m));
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_cutfill_map(&mut self, msg: CutFillMsg) -> Task<Message> {
        if matches!(msg, CutFillMsg::Apply) {
            let Some(state) = &self.dialogs.cutfill_map_dialog else { return Task::none() };
            let done = state.request().and_then(|r| self.make_cutfill_map(self.active_tab, &r));
            match &done {
                Ok(lines) => lines.iter().for_each(|l| self.command_line.push_info(l)),
                Err(e) => self.command_line.push_error(&format!("{NAME}: {e}")),
            }
            if let Some(state) = &mut self.dialogs.cutfill_map_dialog {
                state.measured = None;
                state.said = Some(done.map(|l| l.join(" ")));
            }
            self.refresh_cutfill_count();
            return Task::none();
        }
        if matches!(msg, CutFillMsg::PickBoundary) && self.dialogs.cutfill_map_dialog.is_some() {
            // The panel steps aside and comes back with what was picked.
            let i = self.active_tab;
            self.active_modal = None;
            self.tabs[i].scene.session.deselect_all();
            let command = BoundaryPickCommand::default();
            self.command_line.push_info(&crate::command::CadCommand::prompt(&command));
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Task::none();
        }
        if let Some(state) = &mut self.dialogs.cutfill_map_dialog {
            state.update(msg);
        }
        self.refresh_cutfill_count();
        Task::none()
    }
}

impl OpenCADStudio {
    fn cutfill_boundary_picked(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.session.deselect_all();
        let Some(state) = &mut self.dialogs.cutfill_map_dialog else { return };
        if let Ok(h) = u64::from_str_radix(args.trim(), 16) {
            state.boundary = Some(h);
        }
        self.refresh_cutfill_count();
        self.active_modal = Some(crate::app::ModalKind::CutFillMap);
    }
}

fn start_cutfill_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.cutfill_boundary_picked(&command_text[PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_cutfill_picked,
});

fn start_cutfill_map(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_cutfill_map(i);
        return Some(Task::none());
    }
    match parse(command_text).and_then(|request| app.make_cutfill_map(i, &request)) {
        Ok(lines) => lines.iter().for_each(|l| app.command_line.push_info(l)),
        Err(e) => app.command_line.push_error(&format!("{NAME}: {e}")),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_cutfill_map,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["CUTFILLMAP"]
});

#[cfg(test)]
#[path = "cutfill_map_tests.rs"]
mod tests;
