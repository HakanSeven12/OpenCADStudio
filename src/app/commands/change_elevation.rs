//! CHANGEELEVATION carried out: what `crate::modules::civil::change_elevation`
//! planned for each object is applied as one undo step, and the report is
//! written as text with a CSV beside it. Bare, the command opens its window.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use document::classes::aec::civil as c3d;
use document::entities::EntityCommon;
use document::{EntityType, Handle};
use iced::Task;
use ocs_survey::conform::{self, signed, Align, Column, Report};

use super::conform_surface::{safe, today, units};
use crate::app::{Message, OpenCADStudio};
use crate::entities::transform::EntityTransform;
use crate::modules::civil::change_elevation::{building, parse, prepare, Prepared, Change, Item, Request, Row, Status, Way, NAME, TOLERANCE};
use crate::scene::ChangeKind;
use crate::ui::window::change_elevation::{ChangeElevationMsg, Running, State};

/// From this many objects the window works them out in the background.
pub(in crate::app) const BACKGROUND_FROM: usize = 500;

/// What the work found: the changed objects, or why there are none.
type Worked = Result<Vec<Item>, String>;

/// The work to run off the UI thread.
type Work = Box<dyn FnOnce() + Send>;

/// A window's Apply being worked out in the background. Nothing is written
/// until it is all worked out, so dropping it leaves the drawing alone.
pub(crate) struct Job {
    id: u64,
    /// The drawing it was started on.
    tab: u64,
    epoch: u64,
    request: Request,
    stop: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Worked>>>,
    percent: Arc<AtomicU16>,
}

/// Objects whose shape a plain move of their fields keeps whole, so many of
/// them can be written back in one pass.
fn simple(entity: &EntityType) -> bool {
    use EntityType as E;
    match entity {
        E::Insert(i) => i.attributes.iter().all(|a| a.common.xdictionary_handle.is_none()),
        E::Point(_) | E::Text(_) | E::MText(_) | E::Line(_) | E::LwPolyline(_) | E::Polyline2D(_) | E::Polyline3D(_) | E::Arc(_) | E::Circle(_) => true,
        _ => false,
    }
}

fn up(dz: f64) -> EntityTransform {
    EntityTransform::Translate(glam::DVec3::new(0.0, 0.0, dz))
}

/// The lowest, highest and mean of `values`, none when there are none.
fn summary(values: &[f64]) -> Vec<(&'static str, f64)> {
    if values.is_empty() {
        return Vec::new();
    }
    let lowest = values.iter().copied().fold(f64::INFINITY, f64::min);
    let highest = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    vec![("lowest", lowest), ("highest", highest), ("mean", mean)]
}

impl OpenCADStudio {
    /// Carries out `request` on its objects, or the selected ones.
    pub(in crate::app) fn change_elevation(&mut self, i: usize, request: &Request) -> Result<(), String> {
        let prepared = self.change_elevation_prepare(i, request)?;
        let items = prepared.run(&AtomicUsize::new(0), &AtomicBool::new(false))?;
        self.change_elevation_finish(i, request, &items)
    }

    /// Copies out what working out `request` needs.
    fn change_elevation_prepare(&mut self, i: usize, request: &Request) -> Result<Prepared, String> {
        let handles = match request.objects.is_empty() {
            false => request.objects.clone(),
            true => {
                let mut selected: Vec<Handle> = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
                selected.sort_by_key(|h| h.value());
                selected
            }
        };
        if handles.is_empty() {
            return Err(crate::t!("no objects selected.").into_owned());
        }
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        if let Some(layer) = &request.copy {
            if doc.layers.get(layer).is_some_and(|l| l.is_locked()) {
                return Err(crate::tf!("layer \"{}\" is locked.", layer).into_owned());
            }
        }
        let prepared = prepare(doc, &handles, &request.way, &|h| scene.is_layer_locked(h))?;
        if let Way::Surface { surface, .. } = &request.way {
            let built = building(doc, surface, &handles);
            if built > 0 {
                self.command_line.push_info(&crate::tf!("Warning: {} of the objects build this surface; it changes when it is rebuilt.", built));
            }
        }
        Ok(prepared)
    }

    /// Saves the report and changes the drawing.
    fn change_elevation_finish(&mut self, i: usize, request: &Request, items: &[Item]) -> Result<(), String> {
        // Written first: a report that cannot be saved stops the change.
        let file = match (&request.file, request.report_only) {
            (Some(file), _) => Some(file.clone()),
            (None, true) => Some(self.elevation_report_file(i).ok_or_else(|| crate::t!("save the drawing first, or give the report's file (FILE \"<report.txt>\").").into_owned())?),
            (None, false) => None,
        };
        if let Some(file) = &file {
            let report = self.elevation_report(i, request, items);
            let text = std::path::PathBuf::from(file);
            let csv = text.with_extension("csv");
            std::fs::write(&text, conform::text(&report))
                .and_then(|()| std::fs::write(&csv, conform::csv(&report)))
                .map_err(|e| crate::tf!("unable to save the report {}: {}", text.display(), e).into_owned())?;
            self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text.display(), csv.display()));
        }
        let mut failed = Vec::new();
        if !request.report_only {
            self.apply_elevations(i, items, request.copy.as_deref(), &mut failed);
        }
        self.elevation_summary(request, items, &failed);
        Ok(())
    }

    /// The window's Apply on tab `i`. A few objects are done here; many
    /// start a job, returning its number and the work to run off the UI
    /// thread.
    pub(in crate::app) fn elevation_apply(&mut self, i: usize, request: Request) -> Result<Option<(u64, Work)>, String> {
        if self.dialogs.change_elevation_job.is_some() {
            return Ok(None);
        }
        let selected = self.tabs[i].scene.session.selection_set.selected.len();
        if request.objects.len().max(selected) < BACKGROUND_FROM {
            self.change_elevation(i, &request)?;
            self.active_modal = None;
            return Ok(None);
        }
        let prepared = self.change_elevation_prepare(i, &request)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let total = prepared.total();
        let done = Arc::new(AtomicUsize::new(0));
        let job = Job {
            id,
            tab: self.tabs[i].id,
            epoch: self.tabs[i].scene.epochs.document_epoch(),
            request,
            stop: Arc::default(),
            result: Arc::default(),
            percent: Arc::default(),
        };
        let (stop, result, percent, counted) = (job.stop.clone(), job.result.clone(), job.percent.clone(), done.clone());
        self.dialogs.change_elevation_job = Some(job);
        if let Some(state) = &mut self.dialogs.change_elevation_dialog {
            state.running = Some(Running { done, total, started: iced::time::Instant::now(), writing: false, long_write: false });
        }
        let work = move || {
            // The status bar's percent follows the count.
            let working = AtomicBool::new(true);
            let found = std::thread::scope(|scope| {
                scope.spawn(|| {
                    while working.load(Ordering::Relaxed) {
                        percent.store((counted.load(Ordering::Relaxed) * 100 / total.max(1)) as u16, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                });
                let found = prepared.run(&counted, &stop);
                working.store(false, Ordering::Relaxed);
                found
            });
            *result.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
        };
        Ok(Some((id, Box::new(work))))
    }

    /// Stops the background job, if any: nothing of it has been written.
    pub(in crate::app) fn change_elevation_cancel(&mut self) {
        let Some(job) = self.dialogs.change_elevation_job.take() else { return };
        job.stop.store(true, Ordering::Relaxed);
        if let Some(state) = &mut self.dialogs.change_elevation_dialog {
            state.running = None;
        }
        self.command_line.push_info(&crate::tf!("{}: cancelled, nothing changed.", NAME));
    }

    /// The job `id` has worked everything out: write it into its drawing.
    fn change_elevation_write(&mut self, id: u64) {
        let Some(job) = self.dialogs.change_elevation_job.take_if(|job| job.id == id) else { return };
        if let Some(state) = &mut self.dialogs.change_elevation_dialog {
            state.running = None;
        }
        let found = job.result.lock().unwrap_or_else(|p| p.into_inner()).take();
        let done = match (self.tabs.iter().position(|tab| tab.id == job.tab), found) {
            (None, _) => Err(crate::t!("the drawing was closed; nothing changed.").into_owned()),
            // Worked out from the drawing as it was: not written over edits.
            (Some(i), Some(_)) if self.tabs[i].scene.epochs.document_epoch() != job.epoch => Err(crate::t!("the drawing changed while it was being worked out; nothing changed.").into_owned()),
            (Some(i), Some(found)) => found.and_then(|items| self.change_elevation_finish(i, &job.request, &items)),
            (Some(_), None) => Err(crate::t!("the work stopped; nothing changed.").into_owned()),
        };
        let window = self.active_modal == Some(crate::app::ModalKind::ChangeElevation);
        match done {
            Ok(()) if window => self.active_modal = None,
            Ok(()) => {}
            Err(e) => {
                self.command_line.push_error(&format!("{NAME}: {e}"));
                if let Some(state) = &mut self.dialogs.change_elevation_dialog {
                    state.error = Some(e);
                }
            }
        }
    }

    /// Changes the drawing: one undo step, none when nothing changes. What
    /// could not be written goes to `failed`.
    fn apply_elevations(&mut self, i: usize, items: &[Item], copy: Option<&str>, failed: &mut Vec<String>) {
        if items.iter().all(|item| matches!(item.change, Change::None)) {
            return;
        }
        self.push_undo_snapshot(i, NAME);
        if let Some(layer) = copy {
            self.tabs[i].scene.ensure_layer(layer);
        }
        let layer_handle = copy.and_then(|l| self.tabs[i].scene.session.document.layers.get(l)).map(|l| l.handle);
        let on_layer = |entity: &mut EntityType| {
            let Some(layer) = copy else { return };
            let old = entity.common().layer.clone();
            // The parts with a layer of their own go along: attributes on
            // the object's layer, and vertices, which must share it.
            let put = |common: &mut EntityCommon| (common.layer, common.layer_handle) = (layer.to_string(), layer_handle);
            match entity {
                EntityType::Insert(insert) => insert.attributes.iter_mut().filter(|a| a.common.layer == old).for_each(|a| put(&mut a.common)),
                EntityType::Polyline3D(p) => p.vertices.iter_mut().for_each(|v| v.layer = layer.to_string()),
                EntityType::PolygonMesh(m) => m.vertices.iter_mut().for_each(|v| put(&mut v.common)),
                EntityType::PolyfaceMesh(m) => {
                    m.vertices.iter_mut().for_each(|v| put(&mut v.common));
                    m.faces.iter_mut().filter(|f| f.common.layer == old).for_each(|f| put(&mut f.common));
                }
                _ => {}
            }
            let common = entity.common_mut();
            (common.layer, common.layer_handle) = (layer.to_string(), layer_handle);
        };
        let mut written = Vec::new();
        let mut new_points = Vec::new();
        let mut moved_points = Vec::new();
        let mut features = false;
        for item in items {
            let h = item.handle;
            let scene = &mut self.tabs[i].scene;
            let Some(entity) = scene.session.document.get_entity(h).cloned() else { continue };
            match &item.change {
                Change::None => {}
                Change::Move(dz) if simple(&entity) => {
                    let mut moved = entity;
                    crate::entities::dispatch::apply_transform(&mut moved, &up(*dz));
                    match copy {
                        None => written.push(moved),
                        Some(_) => {
                            on_layer(&mut moved);
                            scene.add_entity_clone(moved);
                        }
                    }
                }
                Change::Move(dz) => match copy {
                    None => scene.transform_entities(&[h], &up(*dz)),
                    Some(_) => {
                        for new in scene.copy_entities(&[h], &up(*dz)) {
                            let Some(mut made) = scene.session.document.get_entity(new).cloned() else { continue };
                            on_layer(&mut made);
                            written.push(made);
                        }
                    }
                },
                Change::Replace(new) => {
                    let mut new = (**new).clone();
                    match copy {
                        None => {
                            // New vertices and a new kind need handles of
                            // their own; the object keeps its handle.
                            let points = |e: &EntityType| match e {
                                EntityType::Polyline3D(p) => p.vertices.len(),
                                _ => 0,
                            };
                            if std::mem::discriminant(&new) != std::mem::discriminant(&entity) || points(&new) != points(&entity) {
                                let owner = new.common().handle;
                                crate::scene::Scene::reset_clone_subhandles(&mut scene.session.document, &mut new);
                                new.common_mut().handle = owner;
                            }
                            written.push(new);
                        }
                        Some(_) => {
                            on_layer(&mut new);
                            scene.add_entity_clone(new);
                        }
                    }
                }
                Change::Feature(vertices) => {
                    let doc = &mut scene.session.document;
                    let done = match copy {
                        None => crate::scene::grading::set_line_vertices(doc, h, vertices),
                        // A site of its own: beside the original it would
                        // cross it.
                        Some(layer) => {
                            let name = |base: &str| crate::app::civil::next_name(doc, "AECC_FEATURE_LINE", base);
                            let line = if item.name.is_empty() { name("Feature Line") } else { name(&format!("{} copy", item.name)) };
                            let site = crate::app::civil::next_name(doc, "AECC_PARCEL", "Site");
                            c3d::add_site(doc, &site, "")
                                .and_then(|s| c3d::add_feature_line_vertices(doc, s, &line, vertices, Some(layer)))
                                .map(|new| scene.bump_entities(&[(new, ChangeKind::Added)]))
                                .map_err(|e| e.to_string())
                        }
                    };
                    match done {
                        Ok(()) => features = true,
                        Err(e) => failed.push(format!("{h} ({e})")),
                    }
                }
                Change::Cogo(p) => match copy {
                    None => moved_points.push((h, p.position)),
                    Some(_) => new_points.push((h, p)),
                },
            }
        }
        let scene = &mut self.tabs[i].scene;
        // In one pass: one by one rewrites the point database each time.
        if !moved_points.is_empty() {
            match c3d::set_cogo_point_positions(&mut scene.session.document, &moved_points) {
                Ok(()) => {
                    let changes: Vec<_> = moved_points.iter().map(|(h, _)| (*h, ChangeKind::Modified)).collect();
                    scene.bump_entities(&changes);
                }
                Err(e) => failed.push(e.to_string()),
            }
        }
        let asked = written.len();
        let done = scene.update_entities(written);
        if done < asked {
            failed.push(crate::tf!("{} object(s) refused the change", asked - done).into_owned());
        }
        if !new_points.is_empty() {
            let new: Vec<_> = new_points.iter().map(|(_, p)| (None, p.position, p.description.as_deref())).collect();
            match c3d::create::add_cogo_points(&mut scene.session.document, &new, copy) {
                Ok(made) => {
                    let changes: Vec<_> = made.iter().map(|h| (*h, ChangeKind::Added)).collect();
                    scene.bump_entities(&changes);
                }
                Err(e) => failed.push(e.to_string()),
            }
        }
        if features {
            scene.bump_geometry();
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// The command line's account: how many changed, and what was left and
    /// why.
    fn elevation_summary(&mut self, request: &Request, items: &[Item], failed: &[String]) {
        let count = |status: Status| items.iter().filter(|i| i.status == status).count();
        let (changed, partly, off) = (count(Status::Changed), count(Status::Partly), count(Status::Off));
        let text = match request.report_only {
            true => crate::tf!("{}: report only, nothing changed: {} over the surface or changeable, {} partly, {} off the surface.", NAME, changed, partly, off),
            false => crate::tf!("{}: {} object(s) changed, {} partly over the surface, {} off the surface.", NAME, changed, partly, off),
        };
        self.command_line.push_info(&text);
        let mut skipped: Vec<(&str, usize)> = Vec::new();
        for why in items.iter().filter_map(|i| match i.status {
            Status::Skipped(why) => Some(why.text()),
            _ => None,
        }) {
            match skipped.iter_mut().find(|s| s.0 == why) {
                Some(s) => s.1 += 1,
                None => skipped.push((why, 1)),
            }
        }
        for (why, n) in skipped {
            self.command_line.push_info(&crate::tf!("{}: {} skipped: {}.", NAME, n, crate::t!(why)));
        }
        if !failed.is_empty() {
            self.command_line.push_error(&crate::tf!("{}: not changed: {}.", NAME, failed.iter().take(20).cloned().collect::<Vec<_>>().join(", ")));
        }
    }

    /// The default report: beside the drawing, `<drawing> elevation
    /// report.txt`; none before the drawing is first saved.
    fn elevation_report_file(&self, i: usize) -> Option<String> {
        let path = self.tabs[i].current_path.as_deref()?;
        let stem = path.file_stem()?.to_string_lossy().into_owned();
        Some(path.with_file_name(format!("{} elevation report.txt", safe(&stem))).to_string_lossy().into_owned())
    }

    fn elevation_report(&self, i: usize, request: &Request, items: &[Item]) -> Report {
        let doc = &self.tabs[i].scene.session.document;
        let decimals = doc.header.linear_unit_precision.clamp(3, 8) as usize;
        let (_, unit) = units(doc.header.insertion_units);
        let fixed = |v: f64| format!("{v:.decimals$}");
        let level = |v: Option<f64>| v.map(fixed).unwrap_or_default();
        let drawing = self.tabs[i]
            .current_path
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[i].tab_title.clone());
        let mut header = vec![("Date".to_string(), today()), ("Drawing".to_string(), drawing), ("Units".to_string(), unit.to_string())];
        // The columns after Level, whether they are compared, and what the
        // difference means.
        let (other, compared) = match &request.way {
            Way::Surface { surface, height, .. } => {
                header.push(("Surface".to_string(), surface.clone()));
                header.push(("Height".to_string(), signed(*height, decimals)));
                let to = if *height == 0.0 { "the surface" } else { "the surface plus the height" };
                header.push(("Difference".to_string(), format!("object level minus {to}: plus is above, minus is below")));
                (if *height == 0.0 { "Surface level" } else { "Surface + height" }, true)
            }
            Way::Level(z) => {
                header.push(("Level".to_string(), fixed(*z)));
                header.push(("Difference".to_string(), "object level minus the level: plus is above, minus is below".to_string()));
                ("Typed level", true)
            }
            Way::Raise(by) => {
                header.push(("Raise by".to_string(), signed(*by, decimals)));
                ("New level", false)
            }
        };
        if !request.report_only {
            header.push(("Change".to_string(), if request.copy.is_some() { "made on copies; levels below are before it" } else { "made; levels below are before it" }.to_string()));
        }
        let column = |heading: &str, align| Column { heading: heading.to_string(), align };
        let mut columns = vec![
            column("Kind", Align::Left),
            column("Name", Align::Left),
            column("Layer", Align::Left),
            column("Vertex", Align::Left),
            column("E", Align::Right),
            column("N", Align::Right),
            column("Level", Align::Right),
            column(other, Align::Right),
        ];
        if compared {
            columns.push(column("Difference", Align::Right));
        }
        columns.push(column("Note", Align::Left));

        let mut rows = Vec::new();
        let mut all = Vec::new();
        // Differences smaller than the last decimal are one difference.
        let close = 0.5 / 10f64.powi(decimals as i32);
        for item in items {
            let name = match doc.get_entity(item.handle).and_then(|e| super::string_name::of(&e.common().extended_data)) {
                Some(string) => string.to_string(),
                None if item.name.is_empty() => format!("handle {:X}", item.handle.value()),
                None => item.name.clone(),
            };
            let line = |vertex: String, cells: [String; 5], note: &str| {
                let [e, n, now, to, difference] = cells;
                let mut row = vec![item.kind.to_string(), name.clone(), item.layer.clone(), vertex, e, n, now, to];
                if compared {
                    row.push(difference);
                }
                row.push(note.to_string());
                row
            };
            let note = match item.status {
                Status::Skipped(why) => why.text(),
                Status::Off => "off the surface",
                Status::Partly => "partly on the surface",
                Status::Changed => "",
            };
            if item.rows.is_empty() {
                rows.push(line(String::new(), Default::default(), note));
                continue;
            }
            let difference_of = |r: &Row| r.level.zip(r.other).map(|(a, b)| a - b);
            let listed: Vec<&Row> = item.rows.iter().filter(|r| request.crossings || !r.crossing).collect();
            let vertices = item.rows.iter().filter(|r| !r.crossing).count();
            let mut own = Vec::new();
            let mut number = 0;
            for r in &listed {
                let difference = difference_of(r);
                own.extend(difference);
                let vertex = match r.crossing {
                    true => "crossing".to_string(),
                    false => {
                        number += 1;
                        if vertices > 1 { number.to_string() } else { String::new() }
                    }
                };
                let cells = [r.at.map(|p| fixed(p[0])).unwrap_or_default(), r.at.map(|p| fixed(p[1])).unwrap_or_default(), level(r.level), level(r.other), difference.map(|d| signed(d, decimals)).unwrap_or_default()];
                let note = match (r.other, item.status) {
                    (None, Status::Changed | Status::Partly) => "off the surface",
                    _ => note,
                };
                rows.push(line(vertex, cells, note));
            }
            if compared && listed.len() > 1 {
                for (what, v) in summary(&own) {
                    rows.push(line(what.to_string(), [String::new(), String::new(), String::new(), String::new(), signed(v, decimals)], ""));
                }
            }
            // A crossing left out must not hide the worst difference.
            let listed_worst = own.iter().fold(0.0_f64, |m, d| m.max(d.abs()));
            let worst = item.rows.iter().filter(|r| r.crossing && !request.crossings).filter_map(|r| Some((r.at?, difference_of(r)?))).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
            if let Some((at, d)) = worst.filter(|(_, d)| d.abs() > listed_worst + close) {
                rows.push(line("greatest".to_string(), [fixed(at[0]), fixed(at[1]), String::new(), String::new(), signed(d, decimals)], "at a crossing"));
            }
            all.extend(own);
        }
        let count = |status: Status| items.iter().filter(|i| i.status == status).count();
        let skipped = items.iter().filter(|i| matches!(i.status, Status::Skipped(_))).count();
        let mut notes = vec![format!("{} object(s): {} on the surface or changeable, {} partly, {} off the surface, {} skipped.", items.len(), count(Status::Changed), count(Status::Partly), count(Status::Off), skipped)];
        if compared && !all.is_empty() {
            let found: Vec<String> = summary(&all).into_iter().map(|(what, v)| format!("{what} {}", signed(v, decimals))).collect();
            notes.push(format!("Difference over {} point(s): {}.", all.len(), found.join(", ")));
        }
        Report { title: "Change Elevation".to_string(), header, columns, rows, statistics: Vec::new(), notes, breaks: Vec::new() }
    }

    /// Opens the window on the selected objects.
    fn open_change_elevation(&mut self, i: usize) {
        // A job that runs keeps its window.
        if self.dialogs.change_elevation_job.is_some() {
            self.active_modal = Some(crate::app::ModalKind::ChangeElevation);
            return;
        }
        let mut handles: Vec<Handle> = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        handles.sort_by_key(|h| h.value());
        let doc = &self.tabs[i].scene.session.document;
        let mut surfaces: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|(n, _)| n).collect();
        surfaces.dedup();
        let building = surfaces.iter().map(|s| building(doc, s, &handles)).collect();
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        layers.sort_by_key(|n| n.to_lowercase());
        let kept = self.dialogs.change_elevation_dialog.take().unwrap_or_else(|| State { height: "0.000".to_string(), vertices: true, tolerance: TOLERANCE.to_string(), ..State::default() });
        let surface = kept.surface.filter(|s| surfaces.contains(s)).or_else(|| (surfaces.len() == 1).then(|| surfaces[0].clone()));
        let layer = self.tabs[i].active_layer.clone();
        let file = self.elevation_report_file(i).unwrap_or_default();
        // The ticks are off again each time.
        self.dialogs.change_elevation_dialog = Some(State { objects: handles.len(), surfaces, building, surface, layers, layer, copy: false, report_only: false, save_report: false, crossings: false, file, error: None, running: None, ..kept });
        self.active_modal = Some(crate::app::ModalKind::ChangeElevation);
    }

    /// A field or button of the window, or a step of its job.
    pub(in crate::app) fn update_change_elevation(&mut self, msg: ChangeElevationMsg) -> Task<Message> {
        use ChangeElevationMsg as M;
        let i = self.active_tab;
        match msg {
            M::Cancel => self.change_elevation_cancel(),
            M::Planned(id) => {
                if let Some(job) = self.dialogs.change_elevation_job.as_ref().filter(|job| job.id == id) {
                    // Tens of thousands of COGO points take a second to
                    // write, so a job with many of them says so at once.
                    let cogo = job.result.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|found| found.as_ref().ok()).map_or(0, |items| items.iter().filter(|i| matches!(i.change, Change::Cogo(_))).count());
                    if let Some(running) = self.dialogs.change_elevation_dialog.as_mut().and_then(|s| s.running.as_mut()) {
                        running.writing = true;
                        running.long_write = cogo >= 200;
                    }
                    // A moment, so that the window shows it is writing.
                    return crate::app::update::background_task(NAME, || std::thread::sleep(std::time::Duration::from_millis(60)), move |()| Message::ChangeElevation(M::Write(id)));
                }
            }
            M::Write(id) => self.change_elevation_write(id),
            M::Apply => {
                let Some(request) = self.dialogs.change_elevation_dialog.as_ref().and_then(State::request) else { return Task::none() };
                match self.elevation_apply(i, request) {
                    Ok(Some((id, work))) => {
                        let percent = self.dialogs.change_elevation_job.as_ref().map(|job| job.percent.clone());
                        return crate::app::update::background_task_with_progress(crate::t!("Change Elevation").into_owned(), percent, work, move |()| Message::ChangeElevation(M::Planned(id)));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        self.command_line.push_error(&format!("{NAME}: {e}"));
                        if let Some(state) = &mut self.dialogs.change_elevation_dialog {
                            state.error = Some(e);
                        }
                    }
                }
            }
            field => {
                if let Some(state) = &mut self.dialogs.change_elevation_dialog {
                    // What a running job was asked stays as shown.
                    if state.running.is_none() {
                        state.update(field);
                    }
                }
            }
        }
        Task::none()
    }
}

fn start_change_elevation(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        // Without a selection, ask for the objects first.
        if app.tabs[i].scene.selected_entities().is_empty() {
            use crate::command::CadCommand;
            let cmd = crate::modules::draw::select::SelectObjectsCommand::new(NAME);
            app.command_line.push_info(&cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(cmd));
            return Some(Task::none());
        }
        app.open_change_elevation(i);
        return Some(app.finish_dispatch(command_text));
    }
    if let Err(e) = parse(command_text).and_then(|request| app.change_elevation(i, &request)) {
        app.command_line.push_error(&format!("{NAME}: {e}"));
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_change_elevation,
});

#[cfg(test)]
#[path = "change_elevation_tests.rs"]
mod tests;
