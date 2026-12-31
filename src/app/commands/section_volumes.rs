//! SECTIONVOLUMES carried out: the sections are cut along the alignment,
//! the mass table of each pair of surfaces is worked out, and on writing
//! the section lines and the table go into the drawing as one undo step,
//! with the table as text and CSV beside it. A run with the same name takes
//! the place of the one before. Bare, the command opens its panel.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use document::xdata::XDataValue;
use document::{EntityType, Handle};
use iced::Task;
use ocs_survey::conform::{self, Report};

use super::conform_surface::{today, units};
use crate::app::{Message, OpenCADStudio};
use crate::entities::civil as cv;
use crate::modules::civil::point_alignment::RoadLine;
use crate::modules::civil::section_volumes::{self as sv, parse, Request, Stations, APP, MOST_SECTIONS, NAME};
use crate::modules::civil::sections::job::{Job as Work, Results};
use crate::modules::civil::sections::section::Surface;
use crate::modules::civil::sections::stations::{stations, StationSpec};
use crate::modules::civil::sections::table::table;
use crate::ui::window::section_volumes::{Running, SectionVolumesMsg, State};

/// What a run needs, copied out of the drawing so it can be worked out off
/// the window's thread.
pub(crate) struct Prepared {
    pub(crate) line: RoadLine,
    pub(crate) work: Work,
}

/// What the work was given, and what it found or why it found nothing.
type Worked = (Prepared, Result<Results, String>);

/// The work to run off the window's thread.
type OffThread = Box<dyn FnOnce() + Send>;

/// A run worked out in the background, then kept for Write.
pub(crate) struct Job {
    id: u64,
    /// The drawing it was started on, and its state then.
    tab: u64,
    epoch: u64,
    /// What the table depends on (the panel's key).
    key: String,
    stop: Arc<AtomicBool>,
    percent: Arc<AtomicU16>,
    result: Arc<Mutex<Option<Worked>>>,
    /// Worked out and shown, ready to write.
    finished: Option<(Prepared, Results)>,
}

/// The run's objects already in the drawing.
fn objects_of(doc: &document::Document, name: &str) -> Vec<Handle> {
    doc.entities()
        .filter(|e| {
            e.common().extended_data.records().iter().any(|r| r.application_name == APP && matches!(r.values.first(), Some(XDataValue::String(n)) if n.eq_ignore_ascii_case(name)))
        })
        .map(|e| e.common().handle)
        .collect()
}

/// The sample line groups of the drawing: name, alignment, stations and
/// widths.
pub(super) fn groups(doc: &document::Document) -> Vec<(String, u64, Vec<f64>, f64, f64)> {
    doc.entities()
        .filter_map(|e| {
            let EntityType::Extended(x) = e else { return None };
            let document::entities::ExtendedEntityData::Civil(a) = &x.data else { return None };
            if a.dxf_name != "AECC_SAMPLE_LINE_GROUP" {
                return None;
            }
            let lines = a.sample_lines()?;
            let decoded = a.decode();
            let name = decoded.strings.get(2).cloned().unwrap_or_default();
            let alignment = decoded.handles.iter().copied().find(|h| doc.get_entity(Handle::new(*h)).and_then(RoadLine::of).is_some()).unwrap_or(0);
            Some((name, alignment, lines.stations, lines.left, lines.right))
        })
        .collect()
}

impl OpenCADStudio {
    /// Copies out what `request` needs from drawing `i`.
    fn section_volumes_prepare(&self, i: usize, request: &Request) -> Result<Prepared, String> {
        self.sections_prepare(i, request, &request.surfaces())
    }

    /// Copies out what `request` needs from drawing `i`, cutting the
    /// surfaces `names` (SECTIONSHEETS draws surfaces no pair compares).
    pub(in crate::app) fn sections_prepare(&self, i: usize, request: &Request, names: &[String]) -> Result<Prepared, String> {
        let doc = &self.tabs[i].scene.session.document;
        let (_, alignment) = super::conform_surface::alignments(doc)
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&request.alignment))
            .ok_or_else(|| crate::tf!("no alignment named \"{}\".", request.alignment).into_owned())?;
        let line = doc.get_entity(alignment).and_then(RoadLine::of).ok_or_else(|| crate::tf!("no alignment named \"{}\".", request.alignment).into_owned())?;
        let chainage = |shown: f64| line.chainage_of(shown).ok_or_else(|| crate::tf!("Chainage {} is not on the alignment.", shown).into_owned());
        let extra = request.extra.iter().map(|c| chainage(*c)).collect::<Result<Vec<_>, _>>()?;
        let key_points = if request.key_points { line.key_chainages() } else { Vec::new() };
        let (found, left, right) = match &request.stations {
            Stations::Interval { interval, start, end } => {
                let range = match (start, end) {
                    (None, None) => None,
                    (s, e) => {
                        use crate::modules::civil::cutfill::alignment::Alignment;
                        Some((s.map(chainage).transpose()?.unwrap_or(line.start()), e.map(chainage).transpose()?.unwrap_or(line.end())))
                    }
                };
                let spec = StationSpec { interval: Some(*interval), range, key_points, extra, gap: request.gap };
                (stations(&line, &spec)?, request.left, request.right)
            }
            Stations::Group(group) => {
                let (_, owner, at, left, right) = groups(doc).into_iter().find(|g| g.0.eq_ignore_ascii_case(group)).ok_or_else(|| crate::tf!("no sample line group named \"{}\".", group).into_owned())?;
                if owner != alignment.value() {
                    return Err(crate::tf!("Sample line group \"{}\" is not on alignment \"{}\".", group, request.alignment).into_owned());
                }
                // The group's own stations, with key points and extras merged in.
                let spec = StationSpec { interval: None, range: None, key_points: [key_points, at].concat(), extra, gap: request.gap };
                (stations(&line, &spec)?, request.left.or(Some(left)), request.right.or(Some(right)))
            }
        };
        // A section on a part of the alignment that is not drawn cannot be
        // cut, and the volume across that part is not known: the stations
        // must keep to one side of it.
        let spans = line.undrawn_spans();
        let across = |a: f64, b: f64| spans.iter().any(|(from, to)| *from < b - 1e-9 && *to > a + 1e-9);
        if found.iter().any(|s| line.undrawn_at(s.chainage)) || found.windows(2).any(|w| across(w[0].chainage, w[1].chainage)) {
            let unit = units(doc.header.insertion_units).1;
            return Err(line.notes(&|s| format!("{s:.3}{unit}")).join(" "));
        }
        let (Some(left), Some(right)) = (left, right) else {
            return Err(crate::t!("Type the section widths left and right.").into_owned());
        };
        if found.len() > MOST_SECTIONS {
            return Err(crate::tf!("{} sections are too many (at most {}): use a longer interval.", found.len(), MOST_SECTIONS).into_owned());
        }
        let mut surfaces = Vec::new();
        for name in names.iter().cloned() {
            let placed = super::surfaces::surfaces(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(&name));
            let tin = match placed {
                Some((real, h)) => cv::engine_tin(doc, Handle::new(h)).ok_or_else(|| crate::tf!("Surface \"{}\" has no triangles.", real).into_owned())?,
                // One a corridor made here defines.
                None => {
                    let found = crate::entities::corridor::unplaced_surfaces(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(&name));
                    cv::engine_tin_of(&found.ok_or_else(|| crate::tf!("no surface named \"{}\".", name).into_owned())?.1)
                }
            };
            let cutter = tin.cutter().map_err(|e| e.0)?;
            // Named as the pairs name it, so the pairs find it.
            surfaces.push(Surface { name, cutter });
        }
        Ok(Prepared { line, work: Work { stations: found, left, right, surfaces, pairs: request.pairs.clone(), curve: request.curve } })
    }

    /// The mass table of every pair.
    fn section_volumes_reports(&self, i: usize, request: &Request, prepared: &Prepared, results: &Results) -> Vec<Report> {
        let doc = &self.tabs[i].scene.session.document;
        let (_, unit) = units(doc.header.insertion_units);
        let drawing = self.tabs[i].current_path.as_deref().and_then(std::path::Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.tabs[i].tab_title.clone());
        let stations = match &request.stations {
            Stations::Interval { interval, .. } => format!("every {interval}"),
            Stations::Group(group) => format!("sample line group {group}"),
        };
        let header = vec![
            ("Date".to_string(), today()),
            ("Drawing".to_string(), drawing),
            ("Units".to_string(), unit.to_string()),
            ("Alignment".to_string(), request.alignment.clone()),
            ("Stations".to_string(), format!("{stations}, {} section(s){}", results.sections.len(), if request.key_points { ", key points" } else { "" })),
            ("Widths".to_string(), format!("{} left, {} right", prepared.work.left, prepared.work.right)),
            ("Curve correction".to_string(), if request.curve { "yes" } else { "no" }.to_string()),
        ];
        (0..prepared.work.pairs.len()).map(|k| table(&prepared.work, results, k, &|c| prepared.line.shown(c), request.decimals, header.clone())).collect()
    }

    /// Says the totals, and with `write` puts the run into drawing `i` as one
    /// undo step and saves its CSV. Returns the reports as text.
    fn section_volumes_finish(&mut self, i: usize, request: &Request, prepared: &Prepared, results: &Results, write: bool) -> Result<String, String> {
        let reports = self.section_volumes_reports(i, request, prepared, results);
        let text = reports.iter().map(conform::text).collect::<Vec<_>>().join("\n");
        for (pair, steps) in prepared.work.pairs.iter().zip(&results.steps) {
            let (cut, fill) = steps.iter().fold((0.0, 0.0), |(c, f), s| (c + s.cut_total(), f + s.fill_total()));
            let d = request.decimals;
            self.command_line.push_info(&crate::tf!("{}: {} to {}: cut {} m3, fill {} m3, net {} m3 over {} section(s).", NAME, pair.base, pair.design, format!("{cut:.d$}"), format!("{fill:.d$}"), format!("{:+.d$}", fill - cut), results.sections.len()));
        }
        if !write {
            return Ok(text);
        }
        // Saved first: a file that cannot be written stops the run.
        if let Some(file) = &request.csv {
            let csv = reports.iter().map(conform::csv).collect::<Vec<_>>().join("\n");
            let path = std::path::PathBuf::from(file);
            std::fs::write(&path, csv)
                .and_then(|()| std::fs::write(path.with_extension("txt"), &text))
                .map_err(|e| crate::tf!("unable to save the report {}: {}", path.display(), e).into_owned())?;
            self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, path.display(), path.with_extension("txt").display()));
        }
        let name = request.run_name();
        let mut entities = sv::section_lines(&results.sections);
        if let Some((at, height)) = request.table {
            entities.extend(sv::table_texts(&reports, at, height));
        }
        let old = objects_of(&self.tabs[i].scene.session.document, &name);
        self.push_undo_snapshot(i, NAME);
        self.tabs[i].scene.erase_entities(&old);
        for layer in [sv::LAYER_LINES, sv::LAYER_TABLE] {
            if entities.iter().any(|e| e.common().layer == layer) {
                self.ensure_layer(i, layer);
            }
        }
        for h in self.tabs[i].scene.add_entities(entities) {
            ocs_model::entities::dispatch::set_entity_xdata(&mut self.tabs[i].scene.session.document, h, APP, Some(vec![XDataValue::String(name.clone())]));
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        self.command_line.push_info(&crate::tf!("{}: \"{}\" written: {} section line(s){}.", NAME, name, results.sections.len(), if request.table.is_some() { crate::t!(" and the table").into_owned() } else { String::new() }));
        Ok(text)
    }

    /// Stops the background work, if any; nothing of it was written.
    pub(in crate::app) fn section_volumes_cancel(&mut self) {
        let Some(job) = self.dialogs.section_volumes_job.take_if(|job| job.finished.is_none()) else { return };
        job.stop.store(true, Ordering::Relaxed);
        if let Some(state) = &mut self.dialogs.section_volumes_dialog {
            state.running = None;
        }
        self.command_line.push_info(&crate::tf!("{}: cancelled, nothing changed.", NAME));
    }

    /// The panel's Work out: starts the job, returning the work to run off the
    /// window's thread.
    fn section_volumes_start(&mut self, i: usize, request: &Request) -> Result<(u64, OffThread), String> {
        let prepared = self.section_volumes_prepare(i, request)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let total = prepared.work.stations.len();
        let done = Arc::new(AtomicUsize::new(0));
        let job = Job { id, tab: self.tabs[i].id, epoch: self.tabs[i].scene.epochs.document_epoch(), key: State::key(request), stop: Arc::default(), percent: Arc::default(), result: Arc::default(), finished: None };
        let (stop, result, percent, counted) = (job.stop.clone(), job.result.clone(), job.percent.clone(), done.clone());
        self.dialogs.section_volumes_job = Some(job);
        if let Some(state) = &mut self.dialogs.section_volumes_dialog {
            state.running = Some(Running { done, total, started: iced::time::Instant::now() });
        }
        let work = move || {
            let working = AtomicBool::new(true);
            let found = std::thread::scope(|scope| {
                scope.spawn(|| {
                    while working.load(Ordering::Relaxed) {
                        percent.store((counted.load(Ordering::Relaxed) * 100 / total.max(1)) as u16, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                });
                let found = prepared.work.run(&prepared.line, &counted, &stop);
                working.store(false, Ordering::Relaxed);
                found
            });
            *result.lock().unwrap_or_else(|p| p.into_inner()) = Some((prepared, found));
        };
        Ok((id, Box::new(work)))
    }

    /// The job `id` has finished: show its table.
    fn section_volumes_done(&mut self, id: u64) {
        let Some(job) = self.dialogs.section_volumes_job.as_mut().filter(|job| job.id == id && job.finished.is_none()) else { return };
        let found = job.result.lock().unwrap_or_else(|p| p.into_inner()).take();
        let tab = job.tab;
        if let Some(state) = &mut self.dialogs.section_volumes_dialog {
            state.running = None;
        }
        let outcome = match (self.tabs.iter().position(|t| t.id == tab), found) {
            (Some(i), Some((prepared, Ok(results)))) => {
                let request = self.dialogs.section_volumes_dialog.as_ref().and_then(|s| s.request().ok());
                match request {
                    Some(request) => self.section_volumes_finish(i, &request, &prepared, &results, false).map(|text| (text, prepared, results)),
                    None => Err(crate::t!("the panel changed while it was being worked out; work it out again.").into_owned()),
                }
            }
            (Some(_), Some((_, Err(e)))) => Err(e),
            (None, _) => Err(crate::t!("the drawing was closed; nothing changed.").into_owned()),
            (_, None) => Err(crate::t!("the work stopped; nothing changed.").into_owned()),
        };
        match outcome {
            Ok((text, prepared, results)) => {
                let key = self.dialogs.section_volumes_job.as_ref().map(|j| j.key.clone());
                if let Some(job) = self.dialogs.section_volumes_job.as_mut() {
                    job.finished = Some((prepared, results));
                }
                if let Some(state) = &mut self.dialogs.section_volumes_dialog {
                    state.report = Some(text);
                    state.worked = key;
                }
            }
            Err(e) => {
                self.dialogs.section_volumes_job = None;
                self.command_line.push_error(&format!("{NAME}: {e}"));
                if let Some(state) = &mut self.dialogs.section_volumes_dialog {
                    state.error = Some(e);
                }
            }
        }
    }

    /// The panel's Write: what was worked out and shown goes into the drawing.
    fn section_volumes_write(&mut self, i: usize) -> Result<(), String> {
        let request = self.dialogs.section_volumes_dialog.as_ref().ok_or("no panel")?.request()?;
        let job = self.dialogs.section_volumes_job.take().ok_or_else(|| crate::t!("Work it out first.").into_owned())?;
        let Some((prepared, results)) = job.finished else {
            return Err(crate::t!("Work it out first.").into_owned());
        };
        // Worked out on the drawing and the panel as they were: not written
        // over a change since.
        if job.tab != self.tabs[i].id || job.epoch != self.tabs[i].scene.epochs.document_epoch() || job.key != State::key(&request) {
            return Err(crate::t!("the drawing or the panel changed since it was worked out; work it out again.").into_owned());
        }
        self.section_volumes_finish(i, &request, &prepared, &results, true)?;
        self.active_modal = None;
        Ok(())
    }

    /// Runs a typed line straight through.
    fn section_volumes(&mut self, i: usize, request: &Request) -> Result<(), String> {
        let prepared = self.section_volumes_prepare(i, request)?;
        let results = prepared.work.run(&prepared.line, &AtomicUsize::new(0), &AtomicBool::new(false))?;
        let text = self.section_volumes_finish(i, request, &prepared, &results, !request.report_only)?;
        if request.report_only && request.csv.is_none() {
            self.command_line.push_info(&text);
        }
        Ok(())
    }

    fn open_section_volumes(&mut self, i: usize) {
        if self.dialogs.section_volumes_job.as_ref().is_some_and(|j| j.finished.is_none()) {
            self.active_modal = Some(crate::app::ModalKind::SectionVolumes);
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let mut surfaces: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|(n, _)| n).collect();
        surfaces.extend(crate::entities::corridor::unplaced_surfaces(doc).into_iter().map(|(n, _)| n));
        surfaces.dedup();
        let alignments: Vec<String> = super::conform_surface::alignments(doc).into_iter().map(|(n, _)| n).collect();
        let groups: Vec<String> = groups(doc).into_iter().map(|g| g.0).collect();
        let kept = self.dialogs.section_volumes_dialog.take().unwrap_or_else(|| State { pairs: vec![(None, None)], ..State::default() });
        let alignment = kept.alignment.clone().filter(|a| alignments.contains(a)).or_else(|| (alignments.len() == 1).then(|| alignments[0].clone()));
        let group = kept.group.clone().filter(|g| groups.contains(g));
        let pairs = kept.pairs.iter().map(|(b, d)| (b.clone().filter(|s| surfaces.contains(s)), d.clone().filter(|s| surfaces.contains(s)))).collect();
        self.dialogs.section_volumes_job = None;
        self.dialogs.section_volumes_dialog = Some(State { alignments, alignment, surfaces, pairs, groups, group, report: None, worked: None, error: None, running: None, ..kept });
        self.active_modal = Some(crate::app::ModalKind::SectionVolumes);
    }

    /// A field or button of the panel, or a step of its job.
    pub(in crate::app) fn update_section_volumes(&mut self, msg: SectionVolumesMsg) -> Task<Message> {
        use SectionVolumesMsg as M;
        let i = self.active_tab;
        let failed = |app: &mut OpenCADStudio, e: String| {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            if let Some(state) = &mut app.dialogs.section_volumes_dialog {
                state.error = Some(e);
            }
        };
        match msg {
            M::Cancel => self.section_volumes_cancel(),
            M::Done(id) => self.section_volumes_done(id),
            M::Write => {
                if let Err(e) = self.section_volumes_write(i) {
                    failed(self, e);
                }
            }
            M::WorkOut => {
                if self.dialogs.section_volumes_job.as_ref().is_some_and(|j| j.finished.is_none()) {
                    return Task::none();
                }
                let request = match self.dialogs.section_volumes_dialog.as_ref().map(State::request) {
                    Some(Ok(r)) => r,
                    Some(Err(e)) => {
                        failed(self, e);
                        return Task::none();
                    }
                    None => return Task::none(),
                };
                match self.section_volumes_start(i, &request) {
                    Ok((id, work)) => {
                        let percent = self.dialogs.section_volumes_job.as_ref().map(|job| job.percent.clone());
                        return crate::app::update::background_task_with_progress(crate::t!("Section Volumes").into_owned(), percent, work, move |()| Message::SectionVolumes(M::Done(id)));
                    }
                    Err(e) => failed(self, e),
                }
            }
            field => {
                if let Some(state) = &mut self.dialogs.section_volumes_dialog {
                    if state.running.is_none() {
                        state.update(field);
                    }
                }
            }
        }
        Task::none()
    }
}

fn start_section_volumes(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_section_volumes(i);
        return Some(app.finish_dispatch(command_text));
    }
    if let Err(e) = parse(command_text).and_then(|request| app.section_volumes(i, &request)) {
        app.command_line.push_error(&format!("{NAME}: {e}"));
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_section_volumes,
});

#[cfg(test)]
#[path = "section_volumes_tests.rs"]
mod tests;
