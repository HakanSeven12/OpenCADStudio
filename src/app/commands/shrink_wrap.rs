//! SHRINKWRAP: closed lines around the selected objects, or in the empty
//! spaces between them (`ocs_geom::geom2d::shrink_wrap`). The objects stay
//! as they are. Every line it draws carries a name, the way imported survey
//! strings do (`string_name`).
//!
//! Bare, the command opens its panel; with options
//! (`crate::modules::draw::draw::shrink_wrap`) it runs as typed.

use document::entities::{LwPolyline, LwVertex, Polyline3D};
use document::types::{Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{EntityType, Handle};
use iced::Task;
use ocs_geom::geom2d::shrink_wrap::{WrapMode, WrapPath, Wrapped};

use super::string_name;
use crate::modules::annotate::text_edit::is_text;
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::modules::draw::draw::shrink_wrap::{outline_points, parse, paths, wrap, Pick, Request, WrapPickCommand, NAME, PICKED};
use crate::scene::model::wire_model::WireModel;
use crate::ui::window::shrink_wrap::{ShrinkWrapMsg, State};

/// The preview's colour.
const COLOR: [f32; 4] = [1.0, 0.75, 0.1, 1.0];

/// The application a name is kept under where nothing says another.
const NAME_TAG: &str = "StringName";

/// The most names the report lists.
const LISTED: usize = 10;

/// The base of the names given where the user gives none.
fn default_base(mode: &WrapMode) -> String {
    if *mode == WrapMode::Outside { crate::t!("Outline") } else { crate::t!("Hole") }.into_owned()
}

/// `count` names after `base`, numbered on from those the drawing has.
fn numbered(doc: &document::Document, base: &str, count: usize) -> Vec<String> {
    let taken: std::collections::HashSet<String> = doc.entities().filter_map(|e| string_name::of(&e.common().extended_data)).map(str::to_lowercase).collect();
    (1..).map(|n| format!("{base} {n}")).filter(|n| !taken.contains(&n.to_lowercase())).take(count).collect()
}

/// The points of a drawn wire, a path for each unbroken run.
fn wire_paths(wire: &WireModel) -> Vec<WrapPath> {
    let mut runs = vec![Vec::new()];
    for (k, high) in wire.points.iter().enumerate() {
        let low = wire.points_low.get(k).unwrap_or([0.0; 3]);
        let p: [f64; 3] = std::array::from_fn(|c| f64::from(high[c]) + f64::from(low[c]));
        if p.iter().all(|v| v.is_finite()) {
            if let Some(run) = runs.last_mut() {
                run.push(p);
            }
        } else {
            runs.push(Vec::new());
        }
    }
    runs.into_iter().filter(|r| !r.is_empty()).map(|points| WrapPath { points, arcs: Vec::new() }).collect()
}

/// The box around the letters of a drawn text, along its own direction.
fn text_box(wire: &WireModel) -> Option<WrapPath> {
    // Four corners a letter, the first two along its foot.
    let at: Vec<[f64; 3]> = wire.text_verts.iter().map(|v| std::array::from_fn(|c| f64::from(v.pos[c]) + f64::from(v.pos_low[c]))).collect();
    let (o, end) = (*at.first()?, *at.get(1)?);
    let long = (end[0] - o[0]).hypot(end[1] - o[1]);
    let (cos, sin) = if long > 0.0 { ((end[0] - o[0]) / long, (end[1] - o[1]) / long) } else { (1.0, 0.0) };
    let (mut low, mut high) = ([0.0_f64; 2], [0.0_f64; 2]);
    for p in &at {
        let (dx, dy) = (p[0] - o[0], p[1] - o[1]);
        for (c, v) in [dx * cos + dy * sin, dy * cos - dx * sin].into_iter().enumerate() {
            (low[c], high[c]) = (low[c].min(v), high[c].max(v));
        }
    }
    let corner = |x: f64, y: f64| [o[0] + x * cos - y * sin, o[1] + x * sin + y * cos, o[2]];
    let ([x0, y0], [x1, y1]) = (low, high);
    Some(WrapPath { points: vec![corner(x0, y0), corner(x1, y0), corner(x1, y1), corner(x0, y1), corner(x0, y0)], arcs: Vec::new() })
}

impl OpenCADStudio {
    /// The lines and points of the objects of `request`, how many of them
    /// have none, and how many are texts left out.
    fn shrink_wrap_paths(&self, i: usize, request: &Request) -> (Vec<WrapPath>, usize, usize) {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let (mut found, mut without, mut texts) = (Vec::new(), 0, 0);
        for h in &request.objects {
            let Some(entity) = doc.get_entity(*h) else { continue };
            if !request.texts && is_text(entity) {
                texts += 1;
                continue;
            }
            let lines = if let Some(lines) = paths(doc, entity) {
                lines
            } else {
                // Anything else as it is drawn, a text by the box around it.
                let wires = scene.wires_for_entities(std::slice::from_ref(entity));
                wires.iter().flat_map(|w| wire_paths(w).into_iter().chain(text_box(w).filter(|_| request.texts))).collect()
            };
            if lines.is_empty() {
                without += 1;
            }
            found.extend(lines);
        }
        (found, without, texts)
    }

    /// Works `request` out, and says what it draws. An error when nothing.
    fn shrink_wrapped(&self, i: usize, request: &Request) -> Result<(Wrapped, String), String> {
        let (lines, without, texts) = self.shrink_wrap_paths(i, request);
        let texts = (texts > 0).then(|| crate::tf!("{} text(s) left out.", texts).into_owned());
        let wrapped = wrap(&lines, request).map_err(|e| texts.iter().fold(e, |e, t| format!("{e} {t}")))?;
        if wrapped.outlines.is_empty() {
            return Err(match &request.mode {
                WrapMode::Outside => crate::t!("the objects enclose nothing at this gap: make it larger.").into_owned(),
                _ if wrapped.small > 0 => crate::tf!("{} space(s) found, all below the smallest area.", wrapped.small).into_owned(),
                _ => crate::t!("no closed space found at this gap: make it larger.").into_owned(),
            });
        }
        let area: f64 = wrapped.outlines.iter().map(|o| o.area).sum();
        let mut said = vec![crate::tf!("{} line(s), area {}.", wrapped.outlines.len(), crate::entities::common::format_area(area)).into_owned()];
        if !wrapped.left_out.is_empty() {
            said.push(crate::tf!("{} line(s) or point(s) stay outside: the gap does not reach them.", wrapped.left_out.len()).into_owned());
        }
        if wrapped.small > 0 {
            said.push(crate::tf!("{} space(s) below the smallest area left.", wrapped.small).into_owned());
        }
        if without > 0 {
            said.push(crate::tf!("{} object(s) have no lines.", without).into_owned());
        }
        said.extend(texts);
        Ok((wrapped, said.join(" ")))
    }

    /// Draws what `request` asks for, as one undo step, and says what was
    /// drawn.
    fn shrink_wrap_draw(&mut self, i: usize, request: &Request) -> Result<String, String> {
        let layer = request.layer.clone().unwrap_or_else(|| self.tabs[i].active_layer.clone());
        let doc = &self.tabs[i].scene.session.document;
        if doc.layers.get(&layer).is_none() {
            return Err(crate::tf!("no layer named \"{}\".", layer).into_owned());
        }
        let (wrapped, said) = self.shrink_wrapped(i, request)?;
        let count = wrapped.outlines.len();
        let names = match request.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) if count == 1 => vec![name.to_string()],
            Some(name) => numbered(doc, name, count),
            None => numbered(doc, &default_base(&request.mode), count),
        };
        // Named the way the objects are, else the way MCEXPORT names lines.
        let tag = request
            .objects
            .iter()
            .find_map(|h| string_name::record(&doc.get_entity(*h)?.common().extended_data))
            .map(|r| r.0)
            .or_else(|| Some(self.prefs.mc_name_tag.trim()).filter(|tag| tag.to_ascii_lowercase().ends_with("name")))
            .unwrap_or(NAME_TAG)
            .to_string();
        self.push_undo_snapshot(i, NAME);
        let doc = &mut self.tabs[i].scene.session.document;
        if doc.app_ids.get(&tag).is_none() {
            let mut app = document::tables::AppId::new(&tag);
            app.handle = doc.allocate_handle();
            if let Err(e) = doc.app_ids.add(app) {
                self.discard_last_undo_entry(i);
                return Err(e.to_string());
            }
        }
        for (outline, name) in wrapped.outlines.iter().zip(&names) {
            let mut entity = if request.heights {
                let mut line = Polyline3D::from_points(outline_points(outline).into_iter().map(|[x, y, z]| Vector3::new(x, y, z)).collect());
                line.close();
                EntityType::Polyline3D(Box::new(line))
            } else {
                let mut line = LwPolyline::new();
                line.is_closed = true;
                for ([x, y, _], bulge) in &outline.corners {
                    let mut v = LwVertex::new(Vector2::new(*x, *y));
                    v.bulge = *bulge;
                    line.vertices.push(v);
                }
                EntityType::LwPolyline(line)
            };
            let common = entity.common_mut();
            common.layer = layer.clone();
            let mut record = ExtendedDataRecord::new(&tag);
            record.add_value(XDataValue::String(name.clone()));
            common.extended_data.add_record(record);
            let _ = self.commit_entity_handle_preserve_layer(entity);
        }
        self.tabs[i].dirty = true;
        let mut shown = names.iter().take(LISTED).map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
        if names.len() > LISTED {
            shown.push_str(&format!(", ... (+{})", names.len() - LISTED));
        }
        Ok(format!("{said} {}", crate::tf!("Drawn as {}.", shown)))
    }

    /// Opens the panel with what is selected; with nothing selected, the
    /// objects are asked for first.
    fn open_shrink_wrap(&mut self, i: usize) {
        let session = &self.tabs[i].scene.session;
        let mut objects: Vec<u64> = session.selection_set.selected.iter().map(|h| h.value()).collect();
        objects.sort_unstable();
        let mut layers: Vec<String> = session.document.layers.iter().map(|l| l.name.clone()).collect();
        layers.sort_by_key(|n| n.to_lowercase());
        let pick = objects.is_empty();
        self.dialogs.shrink_wrap_dialog = Some(State { objects, gap: "1".into(), layers, layer: self.tabs[i].active_layer.clone(), ..State::default() });
        if pick {
            self.shrink_wrap_pick(i, Pick::Objects);
        } else {
            // The selection's glow would hide the preview.
            self.tabs[i].scene.session.deselect_all();
            self.active_modal = Some(ModalKind::ShrinkWrap);
            self.shrink_wrap_preview(i);
        }
    }

    /// The panel steps aside and comes back with what was picked.
    fn shrink_wrap_pick(&mut self, i: usize, pick: Pick) {
        use crate::command::CadCommand;
        self.active_modal = None;
        self.tabs[i].scene.session.deselect_all();
        let c = WrapPickCommand::new(pick);
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// Draws the lines the panel would make over the drawing.
    fn shrink_wrap_preview(&mut self, i: usize) {
        let Some(request) = self.dialogs.shrink_wrap_dialog.as_ref().map(State::request) else { return };
        let found = request.map(|r| self.shrink_wrapped(i, &r));
        let mut wires = Vec::new();
        if let Some(Ok((wrapped, _))) = &found {
            for outline in &wrapped.outlines {
                let mut points = outline_points(outline);
                points.extend(points.first().copied());
                let mut wire = WireModel::solid_f64("shrink_wrap".into(), points, COLOR, false);
                wire.set_fixed_screen_width(3.0);
                wires.push(wire);
            }
        }
        self.tabs[i].scene.set_preview_wires(wires);
        let Some(state) = &mut self.dialogs.shrink_wrap_dialog else { return };
        let base = default_base(if state.holes { &WrapMode::Holes } else { &WrapMode::Outside });
        state.default_name = numbered(&self.tabs[i].scene.session.document, &base, 1).remove(0);
        state.ready = matches!(found, Some(Ok(_)));
        state.found = found.map(|f| f.map(|f| f.1));
    }

    /// The panel was closed: the preview goes with it.
    pub(in crate::app) fn shrink_wrap_closed(&mut self) {
        self.dialogs.shrink_wrap_dialog = None;
        let i = self.active_tab;
        self.tabs[i].scene.clear_preview_wire();
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_shrink_wrap(&mut self, msg: ShrinkWrapMsg) -> Task<Message> {
        let i = self.active_tab;
        match msg {
            ShrinkWrapMsg::PickObjects => self.shrink_wrap_pick(i, Pick::Objects),
            ShrinkWrapMsg::PickInside => self.shrink_wrap_pick(i, Pick::Points),
            ShrinkWrapMsg::Apply => {
                let Some(request) = self.dialogs.shrink_wrap_dialog.as_ref().and_then(State::request) else { return Task::none() };
                let drawn = self.shrink_wrap_draw(i, &request);
                match &drawn {
                    Ok(message) => self.command_line.push_info(message),
                    Err(e) => self.command_line.push_error(&format!("{NAME}: {e}")),
                }
                self.tabs[i].scene.clear_preview_wire();
                if let Some(state) = &mut self.dialogs.shrink_wrap_dialog {
                    if drawn.is_ok() {
                        state.name.clear();
                        state.inside.clear();
                    }
                    // Drawn once: a change or a new pick makes it ready again.
                    state.ready = false;
                    state.found = Some(drawn);
                }
            }
            msg => {
                // Neither changes the lines.
                let same = matches!(msg, ShrinkWrapMsg::Name(_) | ShrinkWrapMsg::Layer(_));
                let Some(state) = &mut self.dialogs.shrink_wrap_dialog else { return Task::none() };
                state.update(msg);
                if !same || !state.ready {
                    self.shrink_wrap_preview(i);
                }
            }
        }
        Task::none()
    }

    fn shrink_wrap_picked(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.session.deselect_all();
        let Some(state) = &mut self.dialogs.shrink_wrap_dialog else { return };
        let mut words = args.split_whitespace();
        match words.next() {
            // Enter with nothing picked keeps the objects, and fills every
            // space again.
            Some("OBJECTS") => {
                let objects: Vec<u64> = words.filter_map(|w| u64::from_str_radix(w, 16).ok()).collect();
                if !objects.is_empty() {
                    state.objects = objects;
                }
            }
            Some("POINTS") => {
                state.inside = words.filter_map(|w| w.split_once(',')).filter_map(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?])).collect();
            }
            _ => {}
        }
        self.active_modal = Some(ModalKind::ShrinkWrap);
        self.shrink_wrap_preview(i);
    }
}

fn start_shrink_wrap_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.shrink_wrap_picked(&command_text[PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_shrink_wrap_picked,
});

fn start_shrink_wrap(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_shrink_wrap(i);
        return Some(Task::none());
    }
    let drawn = parse(command_text).and_then(|mut request| {
        let session = &app.tabs[i].scene.session;
        if request.objects.is_empty() {
            request.objects = session.selection_set.selected.iter().copied().collect();
        }
        if let Some(h) = request.objects.iter().find(|h| session.document.get_entity(**h).is_none()) {
            return Err(crate::tf!("no object with the handle {}.", format!("{:X}", h.value())).into_owned());
        }
        if request.objects.is_empty() {
            return Err(crate::t!("select the objects first, or name them with OBJECT.").into_owned());
        }
        app.shrink_wrap_draw(i, &request)
    });
    match drawn {
        Ok(message) => app.command_line.push_info(&message),
        Err(e) => app.command_line.push_error(&format!("{NAME}: {e}")),
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_shrink_wrap,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["SHRINKWRAP"]
});

#[cfg(test)]
#[path = "shrink_wrap_tests.rs"]
mod tests;
