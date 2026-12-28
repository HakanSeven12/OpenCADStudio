//! POINTCLOUDCOMPARE in the application: the Compare Cloud with Surface pallet
//! measures a placed point cloud against a surface in the background and shows
//! its points in the colours of the cut/fill map. The drawing changes only
//! with Keep in drawing, which is one undo step.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use document::xdata::XDataValue;
use document::entities::ViewportRenderMode;
use document::{Document, EntityType, Handle};
use iced::Task;

use super::cloud_align::{cloud, plain};
use super::conform_surface::{safe, today};
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_compare::report::{write as write_report, Header};
use crate::modules::civil::cloud_compare::run::{run, Answer, Job, Painted};
use crate::modules::civil::cloud_compare::line::{self, Line};
use crate::modules::civil::cloud_compare::settings::{Field, Typed};
use crate::modules::civil::cloud_compare::{legend, APP, LAYER_LEGEND, NAME};
use crate::modules::civil::cutfill_map::fingerprint;
use crate::scene::model::point_cloud::{self, measured, CloudView};
use crate::scene::ChangeKind;
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::messages::RenderMenuMsg;
use crate::ui::window::cloud_align::listed;
use crate::ui::window::cloud_compare::{words, Classes, CloudCompareMsg, Running, Seen, Slot, Then, Work};

type Surface = (Handle, String);

fn surfaces_of(document: &Document) -> Vec<Surface> {
    super::surfaces::surfaces(document).into_iter().map(|(name, h)| (Handle::new(h), name)).collect()
}

/// The surface chosen as the drawing has it now: by its handle, or by its name
/// when it was made anew.
fn surface_now(document: &Document, chosen: &Surface) -> Option<Surface> {
    let all = surfaces_of(document);
    let same = all.iter().find(|s| s.0 == chosen.0).or_else(|| all.iter().find(|s| s.1 == chosen.1));
    same.cloned()
}

/// The surface a line names: its name, else its handle.
fn surface_said(document: &Document, said: &str) -> Option<Surface> {
    let all = surfaces_of(document);
    let handle = u64::from_str_radix(said, 16).ok().map(Handle::new);
    let named = all.iter().find(|s| s.1.eq_ignore_ascii_case(said)).or_else(|| all.iter().find(|s| Some(s.0) == handle));
    named.cloned()
}

fn view_of(document: &Document, handle: Handle) -> Option<CloudView> {
    let data = cloud(document, handle)?;
    CloudView::of(document, data, [255; 3], None, &point_cloud::hidden(data))
}

/// What the answer hangs on: the cloud's file, its place and what it shows,
/// the classes found for it when some were chosen (`by_class`), and the
/// triangles of the surface. Its colouring is not in it.
fn marks_of(document: &Document, work: &Work, surface: Handle, by_class: bool) -> String {
    let of_cloud = work.cloud.and_then(|handle| {
        let (data, view) = (cloud(document, handle)?, view_of(document, handle)?);
        let modified = std::fs::metadata(&view.source).and_then(|m| m.modified()).ok();
        let crops = data.show_cropping.then_some(&data.croppings);
        let classes = by_class.then(|| point_cloud::classes::found_generation(&view.source));
        Some(format!("{:?} {modified:?} {:?} {crops:?} {:?} {classes:?}", view.source, view.lie(), point_cloud::hidden(data)))
    });
    let of_surface = crate::entities::civil::engine_tin(document, surface).map(|tin| fingerprint(&tin));
    format!("{of_cloud:?} {of_surface:?}")
}

/// The legends the drawing keeps for a cloud.
fn legend_of(document: &Document, cloud: Handle) -> Vec<Handle> {
    let of_cloud = |e: &&EntityType| {
        let record = e.common().extended_data.get_record(APP);
        e.common().layer == LAYER_LEGEND && record.is_some_and(|r| matches!(r.values.first(), Some(XDataValue::Handle(h)) if *h == cloud))
    };
    document.entities().filter(of_cloud).map(|e| e.common().handle).collect()
}

/// The report proposed: beside the drawing, `<drawing> <cloud> to <surface>.txt`.
fn default_file(current: Option<&Path>, cloud: &str, surface: &str) -> PathBuf {
    let stem = current.and_then(Path::file_stem).map(|s| format!("{} ", safe(&s.to_string_lossy()))).unwrap_or_default();
    let name = format!("{stem}{} to {}.txt", safe(cloud), safe(surface));
    current.map_or_else(|| PathBuf::from(&name), |path| path.with_file_name(&name))
}

impl OpenCADStudio {
    fn cloud_compare_open(&mut self, i: usize, named: Option<Handle>) {
        self.cloud_compare_forget_replaced();
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.command_line.push_error(&crate::tr!("cloud-compare", "model-only"));
            return;
        }
        let document = &self.tabs[i].scene.session.document;
        let clouds = listed(document);
        if clouds.is_empty() {
            self.command_line.push_error(&crate::tr!("cloud-compare", "no-clouds"));
            return;
        }
        let tab = self.tabs[i].id;
        if !self.palettes.cloud_compare.work.as_ref().is_some_and(|work| work.tab == tab) {
            let work = Work::new(tab, self.tabs[i].document_generation, crate::entities::civil::metres_per_unit(document));
            let height = plain(document.header.text_height, 4);
            self.cloud_compare_drop();
            let pallet = &mut self.palettes.cloud_compare;
            pallet.typed.set(Field::TextHeight, height);
            pallet.work = Some(work);
        }
        let of_drawing = |h: Handle| clouds.iter().any(|c| c.handle == h);
        let selected = self.tabs[i].scene.selected_entities().into_iter().map(|(h, _)| h).find(|h| of_drawing(*h));
        let current = self.palettes.cloud_compare.work.as_ref().and_then(|work| work.cloud).filter(|h| of_drawing(*h));
        let only = (clouds.len() == 1).then(|| clouds[0].handle);
        if let Some(chosen) = named.filter(|h| of_drawing(*h)).or(selected).or(current).or(only) {
            self.cloud_compare_choose(i, chosen);
        }
        self.palettes.cloud_compare.show = true;
        self.dock_open_at_default(PanelId::CloudCompare);
    }

    /// Takes a cloud, with the settings the drawing keeps for it.
    fn cloud_compare_choose(&mut self, i: usize, chosen: Handle) {
        let document = &self.tabs[i].scene.session.document;
        let surfaces = surfaces_of(document);
        let pallet = &mut self.palettes.cloud_compare;
        let Some(work) = &mut pallet.work else { return };
        if work.cloud == Some(chosen) {
            return;
        }
        work.cloud = Some(chosen);
        work.forget_answer(None);
        if let Some((typed, surface)) = Typed::read(document, chosen) {
            pallet.typed = typed;
            work.surface = Some((surface, String::new()));
        }
        let now = work.surface.as_ref().and_then(|s| surface_now(document, s));
        work.surface = now.or_else(|| (surfaces.len() == 1).then(|| surfaces[0].clone()));
    }

    /// Drops the work when its drawing was closed or another one opened in its
    /// tab.
    fn cloud_compare_forget_replaced(&mut self) {
        let Some(work) = &self.palettes.cloud_compare.work else { return };
        let same = |tab: &crate::app::DocumentTab| tab.id == work.tab && tab.document_generation == work.generation;
        if !self.tabs.iter().any(same) {
            self.cloud_compare_drop();
        }
    }

    fn cloud_compare_drop(&mut self) {
        let Some(mut work) = self.palettes.cloud_compare.work.take() else { return };
        work.stop();
    }

    /// The pallet was closed. The colours stay until the cloud is moved, or
    /// shown in its own colours.
    pub(in crate::app) fn cloud_compare_closed(&mut self) {
        self.palettes.cloud_compare.show = false;
        self.cloud_compare_drop();
    }

    /// The cloud or the surface changed after the comparison. Looked at once
    /// for every state of the drawing.
    fn cloud_compare_outdated(&self, i: usize, work: &Work) -> bool {
        let Some(outcome) = &work.outcome else { return false };
        let epoch = self.tabs[i].scene.epochs.geometry_epoch;
        if let Some((at, changed)) = work.looked.get() {
            if at == epoch {
                return changed;
            }
        }
        let surface = outcome.distances.surface.0;
        let changed = marks_of(&self.tabs[i].scene.session.document, work, surface, outcome.only.is_some()) != work.marks;
        work.looked.set(Some((epoch, changed)));
        changed
    }

    /// The classes of the cloud chosen, counted once for every set of them.
    fn cloud_compare_classes(&self, i: usize, work: &Work) -> Option<Classes> {
        let document = &self.tabs[i].scene.session.document;
        let source = point_cloud::resolve_source(document, cloud(document, work.cloud?)?)?;
        let read = point_cloud::cached(&source)?;
        let Some(classes) = point_cloud::classes::of(&source, &read) else { return Some(Classes::default()) };
        let mut counted = work.counted.borrow_mut();
        if let Some((_, counts)) = counted.as_ref().filter(|(generation, _)| *generation == classes.generation) {
            return Some(Arc::clone(counts));
        }
        let mut counts = [0usize; 256];
        classes.values.iter().for_each(|c| counts[usize::from(*c)] += 1);
        let counts: Classes = Arc::new((0..=u8::MAX).zip(counts).filter(|(_, n)| *n > 0).collect());
        *counted = Some((classes.generation, Arc::clone(&counts)));
        Some(counts)
    }

    /// What the pallet shows of the drawing.
    pub(in crate::app) fn cloud_compare_seen(&self, i: usize) -> Seen {
        let document = &self.tabs[i].scene.session.document;
        let work = self.palettes.cloud_compare.work.as_ref().filter(|work| work.tab == self.tabs[i].id);
        let mut surfaces = surfaces_of(document);
        surfaces.sort_by(|a, b| a.1.cmp(&b.1));
        Seen {
            clouds: listed(document),
            surfaces,
            classes: work.and_then(|work| self.cloud_compare_classes(i, work)),
            outdated: work.is_some_and(|work| self.cloud_compare_outdated(i, work)),
            without_points: self.tabs[i].render_mode == ViewportRenderMode::Wireframe2D,
        }
    }

    /// Has the views draw the cloud anew, in every drawing that shows its file.
    fn cloud_compare_redraw(&mut self, source: &Path) {
        for tab in &mut self.tabs {
            let document = &tab.scene.session.document;
            let shows = |h: &Handle| cloud(document, *h).and_then(|data| point_cloud::resolve_source(document, data)).as_deref() == Some(source);
            let changed: Vec<_> = listed(document).into_iter().map(|c| c.handle).filter(shows).map(|h| (h, ChangeKind::Modified)).collect();
            if !changed.is_empty() {
                tab.scene.bump_entities(&changed);
            }
        }
    }

    /// The line of what is chosen and typed in the window.
    fn cloud_compare_line(&self, i: usize) -> Option<String> {
        let pallet = &self.palettes.cloud_compare;
        let work = pallet.work.as_ref()?;
        let document = &self.tabs[i].scene.session.document;
        let (handle, name) = work.surface.as_ref().and_then(|s| surface_now(document, s))?;
        // the name when it finds this surface, else the handle
        let finds = !name.contains('"') && surface_said(document, name.trim()).is_some_and(|s| s.0 == handle);
        let said = if finds { name } else { format!("{:X}", handle.value()) };
        Some(line::write(work.cloud?, &said, &pallet.typed, work.metres))
    }

    /// Compare in the window: the line it builds is said, so that it can be put
    /// in a script, and run.
    fn cloud_compare_from_window(&mut self, i: usize) -> Task<Message> {
        let pallet = &self.palettes.cloud_compare;
        let typed = &pallet.typed;
        let wrong = typed.measuring().is_err() || typed.colours().is_err();
        if wrong || pallet.work.as_ref().is_none_or(|work| work.running.is_some() || work.cloud.is_none()) {
            return Task::none();
        }
        let Some(line) = self.cloud_compare_line(i) else {
            self.cloud_compare_without(crate::tr!("cloud-compare", "empty-surface"), false);
            return Task::none();
        };
        self.command_line.push_info(&line);
        self.cloud_compare_do(i, &line, false).unwrap_or_else(|why| {
            self.cloud_compare_without(why, false);
            Task::none()
        })
    }

    /// Runs a line; `typed` when it did not come from the window.
    fn cloud_compare_do(&mut self, i: usize, text: &str, typed: bool) -> Result<Task<Message>, String> {
        self.cloud_compare_forget_replaced();
        if self.tabs[i].scene.session.current_layout != "Model" {
            return Err(crate::tr!("cloud-compare", "model-only"));
        }
        let document = &self.tabs[i].scene.session.document;
        let metres = crate::entities::civil::metres_per_unit(document);
        let Line { cloud: said, surface, typed: mut asked, keep, report } = line::read(text, metres)?;
        let clouds = listed(document);
        let chosen = match said {
            Some(said) => {
                let handle = u64::from_str_radix(&said, 16).ok().map(Handle::new);
                let named: Vec<Handle> = clouds.iter().filter(|c| c.name.eq_ignore_ascii_case(&said)).map(|c| c.handle).collect();
                match (clouds.iter().find(|c| Some(c.handle) == handle), &named[..]) {
                    (Some(c), _) => c.handle,
                    (None, [one]) => *one,
                    (None, []) => return Err(crate::tr!("cloud-compare", "no-such-cloud", name = said)),
                    (None, _) => return Err(crate::tr!("cloud-compare", "clouds-share", name = said)),
                }
            }
            None if clouds.len() == 1 => clouds[0].handle,
            None if clouds.is_empty() => return Err(crate::tr!("cloud-compare", "no-clouds")),
            None => return Err(crate::tr!("cloud-compare", "say-cloud")),
        };
        let all = surfaces_of(document);
        let surface = match surface {
            Some(said) => surface_said(document, &said).ok_or_else(|| crate::tr!("cloud-compare", "no-such-surface", name = said))?,
            None if all.len() == 1 => all[0].clone(),
            None if all.is_empty() => return Err(crate::tr!("cloud-compare", "no-surfaces")),
            None => return Err(crate::tr!("cloud-compare", "say-surface")),
        };
        if asked.get(Field::TextHeight).is_empty() {
            asked.set(Field::TextHeight, plain(document.header.text_height, 4));
        }
        let wrong = asked.measuring().err().or(asked.colours().err()).or_else(|| asked.text_height().err().filter(|_| keep));
        if let Some(wrong) = wrong {
            return Err(words::wrong_text(wrong));
        }
        let tab = self.tabs[i].id;
        let running = self.palettes.cloud_compare.work.as_ref().is_some_and(|work| work.running.is_some());
        if running {
            return Err(crate::tr!("cloud-compare", "still-running"));
        }
        if !self.palettes.cloud_compare.work.as_ref().is_some_and(|work| work.tab == tab) {
            let work = Work::new(tab, self.tabs[i].document_generation, metres);
            self.cloud_compare_drop();
            self.palettes.cloud_compare.work = Some(work);
        }
        let pallet = &mut self.palettes.cloud_compare;
        // the window keeps what is typed in it, its own unit and spaces included
        if typed {
            pallet.typed = asked;
        }
        if let Some(work) = &mut pallet.work {
            work.cloud = Some(chosen);
            work.surface = Some(surface);
        }
        let then = Then { typed, keep, report: report.map(PathBuf::from) };
        Ok(self.cloud_compare_run(i, then))
    }

    /// Says why there is no answer, also on the command line when a line asked.
    fn cloud_compare_without(&mut self, why: String, typed: bool) {
        if typed {
            self.command_line.push_error(&format!("{NAME}: {why}"));
        }
        if let Some(work) = &mut self.palettes.cloud_compare.work {
            work.forget_answer(Some(why));
        }
    }

    /// What a typed line asked for beside the colours, and the numbers.
    fn cloud_compare_then(&mut self, i: usize, then: Then) {
        let Some(work) = &self.palettes.cloud_compare.work else { return };
        let mut said = Vec::new();
        if let Some(outcome) = &work.outcome {
            let d = &outcome.distances;
            if let Some(painted) = work.painted.as_ref() {
                said.extend(d.numbers.as_ref().map_or_else(|| vec![crate::tr!("cloud-compare", "none-measured")], |n| words::number_lines(painted, n)));
                said.extend(words::left_lines(&d.left));
            }
            if outcome.left_out() > 0 {
                said.push(crate::tr!("cloud-compare", "left-class", count = words::count(outcome.left_out())));
            }
            if outcome.in_file > outcome.points as u64 {
                said.push(crate::tr!("cloud-compare", "thinned", read = words::count(outcome.points), whole = words::count(outcome.in_file as usize)));
            }
        }
        said.iter().for_each(|line| self.command_line.push_output(line));
        if then.keep {
            self.cloud_compare_keep(i);
        }
        if let Some(file) = then.report {
            self.cloud_compare_report(i, &file);
        }
    }

    /// A line is being worked on: a script waits for it.
    pub(in crate::app) fn cloud_compare_busy(&self) -> bool {
        let running = self.palettes.cloud_compare.work.as_ref().and_then(|work| work.running.as_ref());
        running.is_some_and(|running| running.then.typed)
    }

    /// Starts a run in the background.
    fn cloud_compare_run(&mut self, i: usize, then: Then) -> Task<Message> {
        let by_line = then.typed;
        let pallet = &self.palettes.cloud_compare;
        let Some(work) = pallet.work.as_ref().filter(|work| work.running.is_none()) else { return Task::none() };
        let document = &self.tabs[i].scene.session.document;
        let Some(handle) = work.cloud else { return Task::none() };
        let Some(view) = view_of(document, handle) else {
            self.cloud_compare_without(crate::tr!("cloud-align", "file-missing"), by_line);
            return Task::none();
        };
        let (Ok(options), Ok(_)) = (pallet.typed.measuring(), pallet.typed.colours()) else { return Task::none() };
        let surface = work.surface.as_ref().and_then(|s| surface_now(document, s));
        let Some((surface, tin)) = surface.and_then(|s| Some((s.clone(), crate::entities::civil::current_tin(document, s.0)?))) else {
            self.cloud_compare_without(crate::tr!("cloud-compare", "empty-surface"), by_line);
            return Task::none();
        };
        let marks = marks_of(document, work, surface.0, pallet.typed.classes.is_some());
        let job = Job { view, surface, tin, options, only: pallet.typed.classes.clone(), metres: work.metres };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (progress, answer) = (Arc::new(Progress::default()), Slot::default());
        let percent = Arc::clone(&progress.percent);
        let running = Running { id, progress: Arc::clone(&progress), answer: Arc::clone(&answer), then };
        if let Some(work) = &mut self.palettes.cloud_compare.work {
            work.forget_answer(None);
            work.marks = marks;
            work.running = Some(running);
        }
        let work = move || {
            let found = run(&job, &progress);
            *answer.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
        };
        let label = crate::t!("Compare Cloud with Surface").into_owned();
        crate::app::update::background_task_with_progress(label, Some(percent), work, move |()| Message::CloudCompare(CloudCompareMsg::Finished(id)))
    }

    /// The run `id` ended. An answer for a cloud or a surface that changed
    /// meanwhile is thrown away.
    fn cloud_compare_finished(&mut self, id: u64) {
        let Some(work) = self.palettes.cloud_compare.work.as_ref() else { return };
        let Some(running) = work.running.as_ref().filter(|running| running.id == id) else { return };
        let then = running.then.clone();
        let answer = running.answer.lock().unwrap_or_else(|p| p.into_inner()).take().flatten();
        let Some(i) = self.tabs.iter().position(|tab| tab.id == work.tab) else { return };
        let same = match &answer {
            Some(Answer::Done(o)) => marks_of(&self.tabs[i].scene.session.document, work, o.distances.surface.0, o.only.is_some()) == work.marks,
            _ => true,
        };
        let Some(work) = self.palettes.cloud_compare.work.as_mut() else { return };
        work.running = None;
        work.looked.set(None);
        let why = match &answer {
            _ if !same => crate::tr!("cloud-compare", "changed-meanwhile"),
            None => crate::tr!("cloud-align", "cancelled"),
            Some(Answer::Unread) => crate::tr!("cloud-compare", "unread"),
            Some(Answer::Empty) => crate::tr!("cloud-compare", "empty-cloud"),
            Some(Answer::NoneOfClass) => crate::tr!("cloud-compare", "none-of-class"),
            Some(Answer::NoSurface) => crate::tr!("cloud-compare", "empty-surface"),
            Some(Answer::Done(_)) => String::new(),
        };
        let Some(Answer::Done(outcome)) = answer.filter(|_| same) else {
            return self.cloud_compare_without(why, then.typed);
        };
        let Some(work) = self.palettes.cloud_compare.work.as_mut() else { return };
        work.outcome = Some(*outcome);
        self.cloud_compare_paint(i, then.typed);
        if then.typed {
            self.cloud_compare_then(i, then);
        }
    }

    /// Colours the points by their distances, as the settings say now.
    fn cloud_compare_paint(&mut self, i: usize, by_line: bool) {
        let document = &self.tabs[i].scene.session.document;
        let pallet = &mut self.palettes.cloud_compare;
        let Some(work) = pallet.work.as_mut() else { return };
        let Some((outcome, handle)) = work.outcome.as_ref().zip(work.cloud) else { return };
        let distances = &outcome.distances;
        let painted = match pallet.typed.colours().and_then(|request| Painted::of(distances, request)) {
            Ok(painted) => painted,
            Err(wrong) => {
                let why = words::wrong_text(wrong);
                work.said = Some(why.clone());
                if by_line {
                    self.command_line.push_error(&format!("{NAME}: {why}"));
                }
                return;
            }
        };
        let (values, palette) = painted.points(&distances.values);
        // over the colouring the cloud has now: choosing another one shows that
        let over = cloud(document, handle).map_or(1, |data| data.stylization_type);
        let source = outcome.view.source.clone();
        measured::set_colours(&source, outcome.view.lie(), values, palette, over);
        work.painted = Some(painted);
        work.said = None;
        self.cloud_compare_redraw(&source);
    }

    /// Keep in drawing: the legend beside the cloud, and the settings on
    /// the cloud, in one undo step.
    fn cloud_compare_keep(&mut self, i: usize) {
        let pallet = &self.palettes.cloud_compare;
        let Some(work) = &pallet.work else { return };
        let (Some(handle), Some(outcome), Some(painted), Ok(height)) = (work.cloud, &work.outcome, &work.painted, pallet.typed.text_height()) else { return };
        let distances = &outcome.distances;
        if self.cloud_compare_outdated(i, work) || pallet.changed() {
            return;
        }
        let document = &self.tabs[i].scene.session.document;
        let Some(data) = cloud(document, handle) else { return };
        let old = legend_of(document, handle);
        if let Some(locked) = old.iter().chain([&handle]).find(|h| self.tabs[i].scene.is_layer_locked(**h)) {
            let name = document.get_entity(*locked).map_or_else(String::new, |e| e.common().layer.clone());
            self.command_line.push_error(&crate::tr!("cloud-compare", "layer-locked", name = name));
            return;
        }
        let corners = document::entities::point_cloud_ex_corners(data);
        let right = corners.iter().map(|c| c.x).fold(f64::MIN, f64::max);
        let top = corners.iter().map(|c| c.y).fold(f64::MIN, f64::max);
        let mut entities = legend::draw(outcome, painted, &pallet.typed.names, [right + height * 2.0, top], height);
        entities.iter_mut().for_each(|e| e.common_mut().layer = LAYER_LEGEND.to_string());
        let (typed, surface) = (pallet.typed.clone(), distances.surface.0);

        self.push_undo_snapshot(i, NAME);
        self.ensure_layer(i, LAYER_LEGEND);
        self.tabs[i].scene.erase_entities(&old);
        let made = self.tabs[i].scene.add_entities(entities);
        let document = &mut self.tabs[i].scene.session.document;
        let tag = XDataValue::Handle(handle);
        for h in &made {
            crate::entities::dispatch::set_entity_xdata(document, *h, APP, Some(vec![tag.clone()]));
        }
        typed.write(surface, document, handle);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_entities(&[(handle, ChangeKind::Modified)]);
        self.refresh_properties();
        let said = crate::tr!("cloud-compare", "kept", layer = LAYER_LEGEND.to_string());
        self.command_line.push_output(&said);
        if let Some(work) = &mut self.palettes.cloud_compare.work {
            work.said = Some(said);
        }
    }

    /// Asks where the report goes.
    fn cloud_compare_ask_report(&self, i: usize) -> Task<Message> {
        let Some(outcome) = self.palettes.cloud_compare.work.as_ref().and_then(|work| work.outcome.as_ref()) else { return Task::none() };
        let surface = &outcome.distances.surface.1;
        let proposed = default_file(self.tabs[i].current_path.as_deref(), &outcome.view.name, surface);
        let ask = async move {
            let mut dialog = crate::sys::file_dialog()
                .set_title(crate::tr!("cloud-compare", "report-title"))
                .add_filter("TXT", &["txt"])
                .set_file_name(proposed.file_name().unwrap_or_default().to_string_lossy());
            if let Some(folder) = proposed.parent().filter(|p| p.is_dir()) {
                dialog = dialog.set_directory(folder);
            }
            dialog.save_file().await.map(|handle| crate::sys::handle_path(&handle))
        };
        Task::perform(ask, |file| Message::CloudCompare(CloudCompareMsg::ReportFile(file)))
    }

    /// Writes the report, and the same tables as CSV beside it.
    fn cloud_compare_report(&mut self, i: usize, file: &Path) {
        let Some(work) = self.palettes.cloud_compare.work.as_ref() else { return };
        let (Some(outcome), Some(painted)) = (&work.outcome, &work.painted) else { return };
        let current = self.tabs[i].current_path.as_deref().and_then(Path::file_name);
        let drawing = current.map_or_else(|| self.tabs[i].tab_title.clone(), |n| n.to_string_lossy().into_owned());
        let head = Header { date: today(), drawing, outdated: self.cloud_compare_outdated(i, work), names: self.palettes.cloud_compare.typed.names.clone() };
        let (text, table) = write_report(outcome, painted, &head);
        let csv = file.with_extension("csv");
        let file = if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) { file.with_extension("txt") } else { file.to_path_buf() };
        let said = match std::fs::write(&file, text).and_then(|()| std::fs::write(&csv, table)) {
            Ok(()) => {
                let said = crate::tr!("cloud-adjust", "report-saved", text = file.display().to_string(), table = csv.display().to_string());
                self.command_line.push_output(&said);
                said
            }
            Err(why) => {
                let said = crate::tr!("cloud-adjust", "report-failed", why = why.to_string());
                self.command_line.push_error(&said);
                said
            }
        };
        if let Some(work) = &mut self.palettes.cloud_compare.work {
            work.said = Some(said);
        }
    }

    /// Everything the pallet says.
    pub(in crate::app) fn on_cloud_compare(&mut self, message: CloudCompareMsg) -> Task<Message> {
        use CloudCompareMsg as M;
        self.cloud_compare_forget_replaced();
        let i = self.active_tab;
        match message {
            M::Close => return self.update(Message::Dock(DockMsg::Close(PanelId::CloudCompare))),
            M::Finished(id) => {
                self.cloud_compare_finished(id);
                return Task::none();
            }
            _ => {}
        }
        let tab = self.tabs[i].id;
        let present = match (&message, &self.palettes.cloud_compare.work) {
            (M::Class(_), Some(work)) if work.tab == tab => self.cloud_compare_classes(i, work).unwrap_or_default(),
            _ => Classes::default(),
        };
        let pallet = &mut self.palettes.cloud_compare;
        let Some(work) = pallet.work.as_mut().filter(|work| work.tab == tab) else { return Task::none() };
        match message {
            M::Class(class) => pallet.typed.tick(class, &present.iter().map(|c| c.0).collect::<Vec<_>>()),
            M::EveryClass => pallet.typed.classes = None,
            M::NoClass => pallet.typed.classes = Some(Default::default()),
            M::ClassName(class, name) => pallet.typed.name(class, &name),
            M::Compare => return self.cloud_compare_from_window(i),
            M::Cloud(handle) => self.cloud_compare_choose(i, handle),
            M::Surface(handle, name) => work.surface = Some((handle, name)),
            M::Cancel => {
                if work.stop() {
                    work.said = Some(crate::tr!("cloud-align", "cancelled"));
                }
            }
            M::OwnColours => {
                let source = work.cloud.and_then(|h| view_of(&self.tabs[i].scene.session.document, h)).map(|view| view.source);
                if let Some(source) = source {
                    measured::clear_colours(&source);
                    self.cloud_compare_redraw(&source);
                }
            }
            M::ShowPoints => return self.update(Message::RenderMenu(RenderMenuMsg::SetRenderMode(ViewportRenderMode::Wireframe3D))),
            M::Keep => self.cloud_compare_keep(i),
            M::SaveReport => return self.cloud_compare_ask_report(i),
            M::ReportFile(Some(file)) => self.cloud_compare_report(i, &file),
            M::Way(way) => pallet.typed.way = way,
            M::Field(field, value) => {
                pallet.typed.set(field, value);
                if field.of_colours() {
                    self.cloud_compare_paint(i, false);
                }
            }
            M::Millimetres(on) => {
                pallet.typed.show_in(on);
                self.cloud_compare_paint(i, false);
            }
            M::Scheme(scheme) => {
                pallet.typed.scheme = scheme;
                self.cloud_compare_paint(i, false);
            }
            M::Swap => {
                pallet.typed.swap = !pallet.typed.swap;
                self.cloud_compare_paint(i, false);
            }
            M::Close | M::Finished(_) | M::ReportFile(None) => {}
        }
        Task::none()
    }
}

fn start_pointcloudcompare(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.split_whitespace().skip(1);
    let (first, more) = (words.next(), words.next().is_some());
    // bare, or with only a cloud: the window
    let named = first.and_then(|word| u64::from_str_radix(word, 16).ok()).map(Handle::new);
    if first.is_none() || (named.is_some() && !more) {
        app.cloud_compare_open(i, named);
        return Some(app.finish_dispatch(command_text));
    }
    let work = match app.cloud_compare_do(i, command_text, true) {
        Ok(task) => task,
        Err(why) => {
            app.command_line.push_error(&format!("{NAME}: {why}"));
            Task::none()
        }
    };
    Some(Task::batch([work, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_pointcloudcompare,
});
