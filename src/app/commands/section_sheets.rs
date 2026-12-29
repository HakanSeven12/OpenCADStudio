//! SECTIONSHEETS carried out: the sections are cut along the alignment,
//! drawn in cells and laid out on sheets, and each sheet becomes a layout
//! `<set> 01`, `<set> 02` .., all as one undo step. A rebuild takes the
//! place of what the set drew before (never what the user added on a
//! sheet), numbers every sheet again, and removes the set's layouts it no
//! longer needs if nothing else is on them. The settings are kept on the
//! set's own objects, so REBUILD makes it again after the surfaces change.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use document::objects::ObjectType;
use document::xdata::XDataValue;
use document::{EntityType, Handle};
use iced::Task;

use super::conform_surface::today;
use crate::app::{Message, OpenCADStudio};
use super::section_volumes::Prepared;
use crate::modules::civil::quick_profile::object_points;
use crate::modules::civil::quick_profile_bodies::{self as bodies, BodySource, IfcSource};
use crate::modules::civil::section_sheets::{self as ss, entities, layout_name, parse, title_block, Command, Request, APP, MOST_SHEETS, NAME};
use crate::modules::civil::sections::sheet::cell::{build_with, Extras};
use crate::modules::civil::sections::sheet::layout::{layout, Sheets};
use crate::modules::civil::sections::sheet::marks::{clip, pipe_across, strings_across, Pipe, Said, StringLine};
use crate::modules::civil::sections::sheet::{notes_at, Spec, StringText};
use crate::ui::window::section_sheets::{Running, SectionSheetsMsg, State, SurfaceRow};

/// How close two ends of a body's cut must be to be joined: a tenth of a
/// millimetre.
const JOIN_METRES: f64 = 1e-4;

/// What the sheets take from the drawing besides the sections, copied out
/// so they can be worked out off the window's thread.
pub(crate) struct Inputs {
    strings: Vec<StringLine>,
    pipes: Vec<Pipe>,
    ifcs: Vec<IfcSource>,
    solids: Vec<BodySource>,
    tol: f64,
    /// Metres in a drawing unit: 1, but a foot in a drawing in feet.
    metres: f64,
    /// What was found worth saying while they were taken.
    said: Vec<String>,
}

/// A set being worked out in the background (bodies are cut: that can
/// take a while).
pub(crate) struct Job {
    id: u64,
    /// The drawing it was started on, and its state then.
    tab: u64,
    epoch: u64,
    request: Request,
    stop: Arc<AtomicBool>,
    percent: Arc<std::sync::atomic::AtomicU16>,
    result: Arc<Mutex<Option<Result<Sheets, String>>>>,
}

/// How a run began.
pub(crate) enum Begun {
    /// Worked out and written at once.
    Written,
    /// To be worked out off the window's thread: job `id`, and the work.
    Background(u64, Box<dyn FnOnce() + Send>),
}

/// What a line is called: a feature line's or survey figure's name, else
/// its layer's (said); and its description: its own, else its layer's.
fn string_name(doc: &document::Document, e: &EntityType) -> (String, bool, Option<String>) {
    let layer = e.common().layer.clone();
    let layer_description = doc.layers.get(&layer).map(|l| l.description.clone()).filter(|d| !d.trim().is_empty());
    let a = match e {
        EntityType::Extended(_) => super::conform_surface::civil(e, "AECC_FEATURE_LINE").or_else(|| super::conform_surface::civil(e, "AECC_SVFIGURE")),
        _ => None,
    };
    let (own, description) = match a {
        Some(a) if a.dxf_name == "AECC_FEATURE_LINE" => a.feature_line_name().map(|(n, d)| (n, Some(d))).unwrap_or_default(),
        Some(a) => (a.survey_figure().map(|f| f.name).unwrap_or_default(), None),
        None => (String::new(), None),
    };
    let description = description.filter(|d| !d.trim().is_empty()).or(layer_description);
    if own.trim().is_empty() { (layer, true, description) } else { (own, false, description) }
}

/// A line as a string of `surface`.
fn string_of(doc: &document::Document, e: &EntityType, surface: &str, by_layer: &mut usize) -> Option<StringLine> {
    let points = object_points(doc, e)?;
    let (name, layered, description) = string_name(doc, e);
    *by_layer += usize::from(layered);
    let flat = !matches!(e, EntityType::Polyline3D(_) | EntityType::Extended(_)) && points.iter().all(|p| p[2] == 0.0);
    Some(StringLine { surface: surface.to_string(), name, description, points, flat })
}

fn on_layers(e: &EntityType, layers: &[String]) -> bool {
    layers.iter().any(|l| l.eq_ignore_ascii_case(&e.common().layer))
}

/// The lines of model space on `layers` that have points.
fn lines_on<'a>(doc: &'a document::Document, layers: &'a [String]) -> impl Iterator<Item = &'a EntityType> + 'a {
    doc.model_space_entities().filter(move |e| on_layers(e, layers) && !matches!(e, EntityType::Insert(_)))
}

/// Works out the sheets: the sections, then what crosses each, then the
/// cells on sheets. Stops, with nothing, when `stop` is set.
fn work_out(prepared: &Prepared, inputs: &Inputs, request: &Request, date: &str, stop: &AtomicBool, done: &AtomicUsize) -> Result<Sheets, String> {
    let stopped = || crate::t!("the work stopped; nothing changed.").into_owned();
    let results = prepared.work.run(&prepared.line, &AtomicUsize::new(0), stop)?;
    let shown: Vec<f64> = results.sections.iter().map(|s| prepared.line.shown(s.chainage)).collect();
    let (notes, mut said) = notes_at(&shown, &request.notes, request.spec.decimals);
    let mut cells = Vec::with_capacity(results.sections.len());
    // The sections are in drawing units, the scale is per metre.
    let drawn = Spec { scale: request.spec.scale / inputs.metres, ..request.spec.clone() };
    for (k, section) in results.sections.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let mut extras = Extras { note: notes[k].clone(), ..Extras::default() };
        if request.spec.strings.is_some() {
            extras.strings = strings_across(section, &inputs.strings);
        }
        extras.pipes = inputs.pipes.iter().filter_map(|p| pipe_across(section, p)).collect();
        if request.bodies && !(inputs.ifcs.is_empty() && inputs.solids.is_empty()) {
            let cut = bodies::cut(&inputs.ifcs, &inputs.solids, &section.ends, inputs.tol, stop).ok_or_else(stopped)?;
            for b in cut.bodies {
                let outlines: Vec<(Vec<[f64; 2]>, bool)> = b
                    .rings
                    .iter()
                    .flat_map(|r| {
                        let points: Vec<[f64; 2]> = r.points.iter().map(|p| [p[0] - section.left, p[1]]).collect();
                        clip(&points, r.closed, -section.left, section.right).into_iter().map(move |p| (p, r.closed))
                    })
                    .collect();
                if !outlines.is_empty() {
                    extras.bodies.push((b.label, outlines));
                }
            }
            said.extend(cut.unread.into_iter().map(|u| crate::tf!("IFC file not read: {}", u).into_owned()));
        }
        cells.push(build_with(section, shown[k], &drawn, &extras));
        done.store(k + 1, Ordering::Relaxed);
    }
    let mut sheets = layout(&cells, &request.spec, &request.title, date, request.block.is_none())?;
    if sheets.sheets.len() > MOST_SHEETS {
        return Err(crate::tf!("{} sheets are too many (at most {}): use a longer interval or a smaller scale.", sheets.sheets.len(), MOST_SHEETS).into_owned());
    }
    let mut all: Vec<String> = inputs.said.iter().cloned().chain(said).chain(std::mem::take(&mut sheets.notes)).collect();
    let mut seen = std::collections::HashSet::new();
    all.retain(|n| seen.insert(n.clone()));
    sheets.notes = all;
    Ok(sheets)
}

/// Marks the record that keeps the set's command line.
const LINE: &str = "LINE";
/// XDATA strings are at most 255 characters.
const CHUNK: usize = 240;

fn set_of(e: &EntityType) -> Option<(String, Vec<String>)> {
    let record = e.common().extended_data.records().iter().find(|r| r.application_name == APP)?;
    let strings: Vec<String> = record.values.iter().filter_map(|v| if let XDataValue::String(s) = v { Some(s.clone()) } else { None }).collect();
    let (name, rest) = strings.split_first()?;
    Some((name.clone(), rest.to_vec()))
}

/// The set's objects already in the drawing.
fn objects_of(doc: &document::Document, set: &str) -> Vec<Handle> {
    doc.entities().filter(|e| set_of(e).is_some_and(|(n, _)| n.eq_ignore_ascii_case(set))).map(|e| e.common().handle).collect()
}

/// The command line the set was made with.
fn kept_line(doc: &document::Document, set: &str) -> Option<String> {
    doc.entities().find_map(|e| {
        let (name, rest) = set_of(e)?;
        (name.eq_ignore_ascii_case(set) && rest.first().map(String::as_str) == Some(LINE)).then(|| rest[1..].concat())
    })
}

/// The paper layouts named as sheets of `set`: `<set> <digits>`.
fn layouts_of(doc: &document::Document, set: &str) -> Vec<(String, Handle)> {
    let prefix = format!("{} ", set.to_lowercase());
    doc.objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) => {
                let lower = l.name.to_lowercase();
                let digits = lower.strip_prefix(&prefix)?;
                (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then(|| (l.name.clone(), l.block_record))
            }
            _ => None,
        })
        .collect()
}

fn block_record_of(doc: &document::Document, layout: &str) -> Option<Handle> {
    doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(layout) => Some(l.block_record),
        _ => None,
    })
}

impl OpenCADStudio {
    /// The strings, pipes, services and bodies `request` asks for, copied
    /// out of drawing `i`.
    fn section_sheets_inputs(&self, i: usize, request: &Request) -> Inputs {
        let doc = &self.tabs[i].scene.session.document;
        let mut said = Vec::new();
        let mut strings = Vec::new();
        let mut by_layer = 0;
        for style in request.spec.styles.iter().filter(|s| s.has_strings()) {
            if style.strings {
                let surface = super::surfaces::surfaces(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(&style.name));
                let definitions = surface.and_then(|(_, h)| doc.get_entity(Handle::new(h))).and_then(|e| super::conform_surface::civil(e, "AECC_TIN_SURFACE")).and_then(|a| a.tin_definitions()).map(|(d, _)| d).unwrap_or_default();
                let mut any = false;
                for d in &definitions {
                    use document::classes::aec::civil::TinOperation as Op;
                    let lines = match &d.operation {
                        Op::Breaklines(_, lines) | Op::WallBreaklines { lines, .. } => lines,
                        _ => continue,
                    };
                    any = true;
                    let label = d.texts.first().filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| style.name.clone());
                    let there: Vec<&EntityType> = d.sources.iter().filter_map(|h| doc.get_entity(Handle::new(*h))).collect();
                    let found: Vec<StringLine> = there.iter().filter_map(|e| string_of(doc, e, &style.name, &mut by_layer)).collect();
                    if !found.is_empty() && there.len() < d.sources.len() {
                        said.push(crate::tf!("Surface {}: {} of the lines of its breaklines \"{}\" are no longer in the drawing.", style.name, d.sources.len() - there.len(), label).into_owned());
                    }
                    if found.is_empty() {
                        // Its lines are gone from the drawing: those it keeps, by its name.
                        let kept: Vec<StringLine> = lines.polylines.iter().filter(|l| l.len() >= 2).map(|l| StringLine { surface: style.name.clone(), name: label.clone(), description: None, points: l.iter().map(|p| [p.x, p.y, p.z]).collect(), flat: false }).collect();
                        if !d.sources.is_empty() || !kept.is_empty() {
                            said.push(crate::tf!("Surface {}: the lines of its breaklines \"{}\" are not in the drawing; {} line(s) it keeps are used, named \"{}\".", style.name, label, kept.len(), label).into_owned());
                        }
                        strings.extend(kept);
                    } else {
                        strings.extend(found);
                    }
                }
                if !any {
                    said.push(crate::tf!("Surface {} has no breaklines in its definition: pick the layers of its strings.", style.name).into_owned());
                }
            }
            if !style.string_layers.is_empty() {
                let found: Vec<StringLine> = lines_on(doc, &style.string_layers).filter_map(|e| string_of(doc, e, &style.name, &mut by_layer)).collect();
                if found.is_empty() {
                    said.push(crate::tf!("Surface {}: no lines on layer(s) {}.", style.name, style.string_layers.join(", ")).into_owned());
                }
                strings.extend(found);
            }
        }
        if by_layer > 0 {
            said.push(crate::tf!("{} string(s) have no name of their own: they are named by their layer.", by_layer).into_owned());
        }
        if request.spec.strings.as_ref().is_some_and(|s| s.text == StringText::Description) {
            let mut bare: Vec<&str> = strings.iter().filter(|s| s.description.is_none()).map(|s| s.name.as_str()).collect();
            bare.sort_unstable();
            bare.dedup();
            if !bare.is_empty() {
                said.push(crate::tf!("No description, so the name is written, for: {}.", bare.join(", ")).into_owned());
            }
        }
        let mut pipes = Vec::new();
        if request.pipes {
            let mut unread = 0;
            for e in doc.model_space_entities() {
                let Some(a) = super::conform_surface::civil(e, "AECC_PIPE") else { continue };
                match ocs_model::entities::civil::pipe_cut_data(a, doc) {
                    Some((p, q, inner, outer)) => {
                        let name = a.network_part_name().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| e.common().layer.clone());
                        // Its text gives the invert where the inside is known.
                        let said = if inner.is_some() { Said::Invert } else { Said::Centre };
                        pipes.push(Pipe { name, a: p, b: q, inner, outer, said });
                    }
                    None => unread += 1,
                }
            }
            if unread > 0 {
                said.push(crate::tf!("{} pipe(s) whose ends do not read are left out.", unread).into_owned());
            }
        }
        for service in &request.services {
            let r = service.diameter / 2.0;
            // From the level the line gives to the centre.
            let up = match service.level {
                Said::Top => -r,
                Said::Centre => 0.0,
                Said::Invert => r,
            };
            let mut flat = 0;
            let mut found = 0;
            for e in lines_on(doc, &service.layers) {
                let mut none = 0;
                let Some(line) = string_of(doc, e, "", &mut none) else { continue };
                if line.flat {
                    flat += 1;
                    continue;
                }
                found += 1;
                for w in line.points.windows(2) {
                    let lift = |p: [f64; 3]| [p[0], p[1], p[2] + up];
                    pipes.push(Pipe { name: line.name.clone(), a: lift(w[0]), b: lift(w[1]), inner: None, outer: Some(service.diameter), said: service.level });
                }
            }
            if flat > 0 {
                said.push(crate::tf!("{} line(s) on layer(s) {} have no level: as services they are left out.", flat, service.layers.join(", ")).into_owned());
            }
            if found == 0 && flat == 0 {
                said.push(crate::tf!("No service lines on layer(s) {}.", service.layers.join(", ")).into_owned());
            }
        }
        let (ifcs, solids) = if request.bodies { self.quick_profile_body_sources(i) } else { (Vec::new(), Vec::new()) };
        let tol = JOIN_METRES / crate::entities::civil::metres_per_unit(doc);
        // A road drawing is in metres or in feet; other units are left as they are.
        let metres = if matches!(doc.header.insertion_units, 2 | 21) { crate::entities::civil::metres_per_unit(doc) } else { 1.0 };
        Inputs { strings, pipes, ifcs, solids, tol, metres, said }
    }

    /// Checks what `request` names before anything is worked out.
    fn section_sheets_check(&self, i: usize, request: &Request) -> Result<(), String> {
        let set = request.set_name();
        crate::app::symbol_names::validated_symbol_name(&layout_name(&set, 1, 1), "a layout name").map_err(|e| e.to_string())?;
        if let Some(block) = &request.block {
            if !self.tabs[i].scene.session.document.block_records.iter().any(|r| r.name.eq_ignore_ascii_case(block)) {
                return Err(crate::tf!("no block named \"{}\" for the title block: insert it into the drawing once, then run again.", block).into_owned());
            }
        }
        Ok(())
    }

    /// Makes the sheets of `request`, or makes them again: at once, or in
    /// the background when bodies are cut (the task to run then).
    fn section_sheets_start(&mut self, i: usize, request: &Request) -> Result<Task<Message>, String> {
        match self.section_sheets_begin(i, request)? {
            Begun::Written => Ok(Task::none()),
            Begun::Background(id, work) => {
                let percent = self.dialogs.section_sheets_job.as_ref().map(|j| j.percent.clone());
                Ok(crate::app::update::background_task_with_progress(crate::t!("Section Sheets").into_owned(), percent, work, move |()| Message::SectionSheets(SectionSheetsMsg::Done(id))))
            }
        }
    }

    /// Begins a run: written at once, or the work to run off the window's
    /// thread.
    fn section_sheets_begin(&mut self, i: usize, request: &Request) -> Result<Begun, String> {
        if self.dialogs.section_sheets_job.is_some() {
            return Err(crate::tf!("a set is being worked out: wait for it, or stop it with {} CANCEL.", NAME).into_owned());
        }
        self.section_sheets_check(i, request)?;
        let prepared = self.sections_prepare(i, &request.stations, &request.surfaces())?;
        let inputs = self.section_sheets_inputs(i, request);
        let date = today();
        if !request.bodies {
            let sheets = work_out(&prepared, &inputs, request, &date, &AtomicBool::new(false), &AtomicUsize::new(0))?;
            self.section_sheets_write(i, request, &sheets)?;
            return Ok(Begun::Written);
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let total = prepared.work.stations.len();
        let done = Arc::new(AtomicUsize::new(0));
        let job = Job { id, tab: self.tabs[i].id, epoch: self.tabs[i].scene.epochs.geometry_epoch, request: request.clone(), stop: Arc::default(), percent: Arc::default(), result: Arc::default() };
        let (stop, result, counted, shown) = (job.stop.clone(), job.result.clone(), done.clone(), job.percent.clone());
        self.dialogs.section_sheets_job = Some(job);
        if let Some(state) = &mut self.dialogs.section_sheets_dialog {
            state.running = Some(Running { done: done.clone(), total });
        }
        self.command_line.push_info(&crate::tf!("{}: {} section(s) are being worked out with the IFC objects and bodies; {} CANCEL stops it.", NAME, total, NAME));
        let request = request.clone();
        let work = move || {
            let working = AtomicBool::new(true);
            let found = std::thread::scope(|scope| {
                scope.spawn(|| {
                    while working.load(Ordering::Relaxed) {
                        shown.store((counted.load(Ordering::Relaxed) * 100 / total.max(1)) as u16, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                });
                let found = work_out(&prepared, &inputs, &request, &date, &stop, &counted);
                working.store(false, Ordering::Relaxed);
                found
            });
            *result.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
        };
        Ok(Begun::Background(id, Box::new(work)))
    }

    /// The background job `id` has finished: its sheets are written.
    fn section_sheets_done(&mut self, id: u64) -> Result<bool, String> {
        let Some(job) = self.dialogs.section_sheets_job.take_if(|job| job.id == id) else { return Ok(false) };
        if let Some(state) = &mut self.dialogs.section_sheets_dialog {
            state.running = None;
        }
        let found = job.result.lock().unwrap_or_else(|p| p.into_inner()).take();
        let i = self.tabs.iter().position(|t| t.id == job.tab).ok_or_else(|| crate::t!("the drawing was closed; nothing changed.").into_owned())?;
        let sheets = found.ok_or_else(|| crate::t!("the work stopped; nothing changed.").into_owned())??;
        if self.tabs[i].scene.epochs.geometry_epoch != job.epoch {
            return Err(crate::t!("the drawing changed while the sheets were worked out; nothing changed: run it again.").into_owned());
        }
        self.section_sheets_write(i, &job.request, &sheets)?;
        Ok(true)
    }

    /// Stops the set being worked out; nothing of it is written.
    pub(in crate::app) fn section_sheets_cancel(&mut self) {
        let Some(job) = self.dialogs.section_sheets_job.take() else {
            self.command_line.push_info(&crate::tf!("{}: nothing is being worked out.", NAME));
            return;
        };
        job.stop.store(true, Ordering::Relaxed);
        if let Some(state) = &mut self.dialogs.section_sheets_dialog {
            state.running = None;
        }
        self.command_line.push_info(&crate::tf!("{}: cancelled, nothing changed.", NAME));
    }

    /// Gives layout `name` a page of `paper` millimetres, plotted 1:1.
    fn section_sheets_page(&mut self, i: usize, name: &str, paper: [f64; 2]) {
        use document::objects::{PlotRotation, ScaledType};
        let plot_style = self.plot_style_panel.active_plot_style.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        for object in self.tabs[i].scene.session.document.objects.values_mut() {
            let ObjectType::Layout(layout) = object else { continue };
            if layout.name != name {
                continue;
            }
            crate::scene::apply_default_page_setup(layout, &plot_style);
            let [w, h] = paper;
            // The paper as the device holds it, turned a quarter for landscape.
            if w >= h {
                (layout.paper_width, layout.paper_height) = (h, w);
                layout.plot_rotation = PlotRotation::Degrees90.to_code();
            } else {
                (layout.paper_width, layout.paper_height) = (w, h);
                layout.plot_rotation = PlotRotation::None.to_code();
            }
            layout.paper_size = String::new();
            layout.plot_scale_type = ScaledType::OneToOne.to_code();
            layout.min_limits = (0.0, 0.0);
            layout.max_limits = (w, h);
            layout.min_extents = (0.0, 0.0, 0.0);
            layout.max_extents = (w, h, 0.0);
            layout.raw_plot_settings_codes = None;
            break;
        }
        self.tabs[i].scene.ensure_sheet_viewport(name);
        self.tabs[i].scene.invalidate_display_plot_style();
    }

    /// Writes `sheets`, made from `request`, into drawing `i` as one undo
    /// step, in place of what the set drew before.
    fn section_sheets_write(&mut self, i: usize, request: &Request, sheets: &Sheets) -> Result<(), String> {
        let set = request.set_name();
        let last = sheets.sheets.last().map_or(1, |s| s.number);
        let names: Vec<String> = sheets.sheets.iter().map(|s| layout_name(&set, s.number, last)).collect();
        let mut before = layouts_of(&self.tabs[i].scene.session.document, &set);
        let old = objects_of(&self.tabs[i].scene.session.document, &set);
        // Only a layout this set drew on is its sheet; one of the user's that
        // happens to be called "<set> 01" is never drawn on or removed.
        let doc = &self.tabs[i].scene.session.document;
        let drawn_on: std::collections::HashSet<Handle> = old.iter().filter_map(|h| doc.get_entity(*h)).map(|e| e.common().owner_handle).collect();
        before.retain(|(_, owner)| drawn_on.contains(owner));
        let filled = self.tabs[i].scene.layouts_with_content();
        if let Some(name) = names.iter().find(|n| filled.iter().any(|f| f.eq_ignore_ascii_case(n)) && block_record_of(doc, n).is_some_and(|owner| !drawn_on.contains(&owner))) {
            return Err(crate::tf!("layout \"{}\" is in the drawing already and is not a sheet of this set: rename it, or give the set another NAME.", name).into_owned());
        }
        self.push_undo_snapshot(i, NAME);
        self.tabs[i].scene.erase_entities(&old);
        for layer in [ss::LAYER_FRAME, ss::LAYER_LINES, ss::LAYER_TABLE, ss::LAYER_TEXT] {
            self.ensure_layer(i, layer);
        }
        let line = request.line();
        let mut note_tag = false;
        for (k, (sheet, name)) in sheets.sheets.iter().zip(&names).enumerate() {
            if block_record_of(&self.tabs[i].scene.session.document, name).is_none() {
                self.tabs[i].scene.add_layout(name).map_err(|e| crate::tf!("unable to add layout \"{}\": {}", name, e).into_owned())?;
                // Our sheet holds the sections itself: no viewport onto the model.
                self.tabs[i].scene.layout_setup.unopened_layouts.remove(name);
            }
            self.section_sheets_page(i, name, request.spec.paper);
            let owner = block_record_of(&self.tabs[i].scene.session.document, name).ok_or_else(|| crate::tf!("unable to add layout \"{}\"", name).into_owned())?;
            let mut made = entities(sheet);
            if let Some(block) = &request.block {
                let mut insert = title_block(block, request.spec.margin);
                let doc = &self.tabs[i].scene.session.document;
                insert.attributes = ocs_session::attributes::attributes_from_definitions(doc, &insert, |d| sheet.fields.iter().find(|(tag, _)| tag.eq_ignore_ascii_case(&d.tag)).map(|(_, v)| v.clone()));
                note_tag |= insert.attributes.iter().any(|a| a.tag.eq_ignore_ascii_case("NOTE"));
                made.push(EntityType::Insert(Box::new(insert)));
            }
            for e in &mut made {
                e.common_mut().owner_handle = owner;
            }
            let handles = self.tabs[i].scene.add_entities(made);
            for (n, h) in handles.iter().enumerate() {
                let mut values = vec![XDataValue::String(set.clone())];
                // The first object of the first sheet keeps the settings.
                if k == 0 && n == 0 {
                    values.push(XDataValue::String(LINE.into()));
                    let chars: Vec<char> = line.chars().collect();
                    values.extend(chars.chunks(CHUNK).map(|c| XDataValue::String(c.iter().collect())));
                }
                ocs_model::entities::dispatch::set_entity_xdata(&mut self.tabs[i].scene.session.document, *h, APP, Some(values));
                if matches!(self.tabs[i].scene.session.document.get_entity(*h), Some(EntityType::Insert(_))) {
                    crate::scene::Scene::adopt_attributes(&mut self.tabs[i].scene.session.document, *h);
                }
            }
        }
        // The set's layouts it no longer needs: removed when nothing but
        // their sheet is on them, kept and said otherwise (a viewport of the
        // user's is something too).
        let mut kept = Vec::new();
        let filled = self.tabs[i].scene.layouts_with_content();
        for (name, _) in before.into_iter().filter(|(n, _)| !names.iter().any(|m| m.eq_ignore_ascii_case(n))) {
            if filled.contains(&name) {
                kept.push(name);
            } else {
                self.tabs[i].scene.delete_layout(&name);
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        for note in &sheets.notes {
            self.command_line.push_info(&format!("{NAME}: {note}"));
        }
        if !kept.is_empty() {
            self.command_line.push_info(&crate::tf!("{}: no longer a sheet of the set, kept because something else is on it: {}.", NAME, kept.join(", ")));
        }
        if let Some(block) = request.block.as_ref().filter(|_| !note_tag && !request.spec.note.trim().is_empty()) {
            self.command_line.push_info(&crate::tf!("{}: title block \"{}\" has no NOTE attribute: the note is not shown.", NAME, block));
        }
        let (first, last_name) = (names.first().cloned().unwrap_or_default(), names.last().cloned().unwrap_or_default());
        let sections: usize = sheets.sheets.iter().map(|s| s.chainages.len()).sum();
        self.command_line.push_info(&crate::tf!("{}: \"{}\": {} section(s) on {} sheet(s), layouts {} to {}.", NAME, set, sections, names.len(), first, last_name));
        Ok(())
    }

    /// Makes set `set` again with the settings it was made with.
    fn section_sheets_rebuild(&mut self, i: usize, set: &str) -> Result<Task<Message>, String> {
        let line = kept_line(&self.tabs[i].scene.session.document, set).ok_or_else(|| crate::tf!("no set of sheets named \"{}\" in this drawing.", set).into_owned())?;
        match parse(&line)? {
            Command::Make(request) => self.section_sheets_start(i, &request),
            _ => Err(crate::tf!("no set of sheets named \"{}\" in this drawing.", set).into_owned()),
        }
    }

    /// Opens the panel with the drawing's alignments, surfaces, groups,
    /// blocks and sets; what was typed before stays.
    fn open_section_sheets(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let mut surfaces: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|(n, _)| n).collect();
        surfaces.extend(crate::entities::corridor::unplaced_surfaces(doc).into_iter().map(|(n, _)| n));
        surfaces.dedup();
        let alignments: Vec<String> = super::conform_surface::alignments(doc).into_iter().map(|(n, _)| n).collect();
        let groups: Vec<String> = super::section_volumes::groups(doc).into_iter().map(|g| g.0).collect();
        let mut blocks: Vec<String> = doc.block_records.iter().map(|r| r.name.clone()).filter(|n| !n.starts_with('*')).collect();
        blocks.sort();
        let sets = self.section_sheet_sets(i);
        let kept = self.dialogs.section_sheets_dialog.take().unwrap_or_else(|| State { rows: vec![SurfaceRow { drawn: true, row: true, ..SurfaceRow::default() }], first: "1".into(), ..State::default() });
        let alignment = kept.alignment.clone().filter(|a| alignments.contains(a)).or_else(|| (alignments.len() == 1).then(|| alignments[0].clone()));
        let set = kept.set.clone().filter(|s| sets.contains(s));
        self.dialogs.section_sheets_dialog = Some(State { alignments, alignment, surfaces, groups, blocks, sets, set, error: None, ..kept });
        self.active_modal = Some(crate::app::ModalKind::SectionSheets);
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_section_sheets(&mut self, msg: SectionSheetsMsg) -> Task<Message> {
        use SectionSheetsMsg as M;
        let i = self.active_tab;
        let mut task = Task::none();
        // A run going on: only Cancel, its end, and folding.
        let running = self.dialogs.section_sheets_job.is_some();
        if running && !matches!(msg, M::Cancel | M::Done(_) | M::Fold(_)) {
            return Task::none();
        }
        let mut started = |app: &mut OpenCADStudio, t: Result<Task<Message>, String>| {
            t.map(|t| {
                task = t;
                // Worked out at once: done. In the background: the panel shows it.
                app.dialogs.section_sheets_job.is_none()
            })
        };
        let outcome = match msg {
            M::Cancel => {
                self.section_sheets_cancel();
                Ok(false)
            }
            M::Done(id) => self.section_sheets_done(id),
            M::Make => match self.dialogs.section_sheets_dialog.as_ref().map(State::request) {
                Some(Ok(request)) => {
                    let t = self.section_sheets_start(i, &request);
                    started(self, t)
                }
                Some(Err(e)) => Err(e),
                None => Ok(false),
            },
            M::Rebuild => match self.dialogs.section_sheets_dialog.as_ref().and_then(|s| s.set.clone()) {
                Some(set) => {
                    let t = self.section_sheets_rebuild(i, &set);
                    started(self, t)
                }
                None => Ok(false),
            },
            M::Load => {
                let set = self.dialogs.section_sheets_dialog.as_ref().and_then(|s| s.set.clone());
                let line = set.and_then(|set| kept_line(&self.tabs[i].scene.session.document, &set));
                match line.map(|l| parse(&l)) {
                    Some(Ok(Command::Make(request))) => {
                        if let Some(state) = &mut self.dialogs.section_sheets_dialog {
                            state.load(&request);
                        }
                        Ok(false)
                    }
                    Some(Err(e)) => Err(e),
                    _ => Ok(false),
                }
            }
            field => {
                if let Some(state) = &mut self.dialogs.section_sheets_dialog {
                    state.update(field);
                }
                Ok(false)
            }
        };
        match outcome {
            Ok(true) => {
                if self.active_modal == Some(crate::app::ModalKind::SectionSheets) {
                    self.active_modal = None;
                }
            }
            Ok(false) => {}
            Err(e) => {
                self.command_line.push_error(&format!("{NAME}: {e}"));
                if let Some(state) = &mut self.dialogs.section_sheets_dialog {
                    state.error = Some(e);
                }
            }
        }
        task
    }

    /// The sets of sheets in drawing `i`, by name.
    pub(in crate::app) fn section_sheet_sets(&self, i: usize) -> Vec<String> {
        let doc = &self.tabs[i].scene.session.document;
        let mut out: Vec<String> = doc.entities().filter_map(|e| set_of(e).filter(|(_, rest)| rest.first().map(String::as_str) == Some(LINE)).map(|(n, _)| n)).collect();
        out.sort();
        out.dedup();
        out
    }
}

fn start_section_sheets(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_section_sheets(i);
        return Some(app.finish_dispatch(command_text));
    }
    let outcome = parse(command_text).and_then(|command| match command {
        Command::Make(request) => app.section_sheets_start(i, &request),
        Command::Rebuild(set) => app.section_sheets_rebuild(i, &set),
        Command::Cancel => {
            app.section_sheets_cancel();
            Ok(Task::none())
        }
    });
    match outcome {
        Ok(task) => Some(task),
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            Some(Task::none())
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_section_sheets,
});

#[cfg(test)]
#[path = "section_sheets_tests.rs"]
mod tests;
