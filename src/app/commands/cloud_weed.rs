//! POINTCLOUDWEED in the application: the Weed Point Cloud pallet writes a
//! copy of a placed cloud with a typed spacing in the background, and attaches
//! it at the same place, in one undo step. The file of the cloud is only read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use document::entities::ExtendedEntityData;
use document::objects::{ClassObjectData, ObjectType};
use document::{Document, EntityType, Handle};
use iced::Task;

use super::cloud_align::cloud;
use super::point_cloud::{ensure_definition, link_reactor, stored_path, unique_cloud_name};
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_weed::run::{run, Answer, Job, Outcome};
use crate::modules::civil::cloud_weed::NAME;
use crate::scene::model::point_cloud::{self, classes, CloudPoints, CloudView};
use crate::scene::ChangeKind;
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::window::cloud_align::listed;
use crate::ui::window::cloud_weed::{words, CloudWeedMsg, Original, Running, Seen, Slot, Told, Unfit, Work};
use crate::ui::window::pc_manager;

/// A file as typed, beside `source` when no folder was typed, as `.las`.
fn full_path(source: &Path, typed: &str) -> PathBuf {
    let typed = typed.trim().trim_matches('"');
    let path = source.parent().unwrap_or(Path::new("")).join(typed);
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    match ending.as_deref() {
        Some("las") => path,
        Some("laz") => path.with_extension("las"),
        // a dot in the name is no ending: "survey 12.5 mm"
        _ => PathBuf::from(format!("{}.las", path.display())),
    }
}

/// `<cloud> 40 mm.las` beside the cloud's file, with a number when there is one.
fn proposed(source: &Path, spacing: &str) -> PathBuf {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let numbers = std::iter::once(String::new()).chain((2..).map(|n| format!(" ({n})")));
    let mut names = numbers.map(|n| source.with_file_name(format!("{stem} {spacing}{n}.las")));
    names.find(|path| !path.exists()).unwrap_or_default()
}

fn unfit(document: &Document, handle: Handle) -> Option<Unfit> {
    match cloud(document, handle).and_then(|data| point_cloud::resolve_source(document, data)) {
        None => Some(Unfit::Missing),
        Some(source) => (!point_cloud::is_las(&source)).then_some(Unfit::NotLas),
    }
}

fn definition_of(document: &Document, handle: Handle) -> Option<&document::objects::PointCloudDefinition> {
    match document.objects.get(&handle)? {
        ObjectType::ClassObject(object) => match &object.data {
            ClassObjectData::PointCloudDefinitionEx(definition) => Some(definition),
            _ => None,
        },
        _ => None,
    }
}

/// The classes a cloud has, each with its number of points.
type ClassCounts = Arc<Vec<(u8, usize)>>;

/// How many points each class has; none for a cloud without classes.
fn count_classes(source: &Path, points: &CloudPoints) -> Option<(u64, ClassCounts)> {
    let found = classes::of(source, points)?;
    let mut counts = [0usize; 256];
    found.values.iter().for_each(|class| counts[usize::from(*class)] += 1);
    let counts = counts.iter().enumerate().filter(|(_, n)| **n > 0).map(|(class, n)| (class as u8, *n)).collect();
    Some((found.generation, Arc::new(counts)))
}

impl OpenCADStudio {
    fn cloud_weed_open(&mut self, i: usize, named: Option<Handle>) {
        self.cloud_weed_forget_replaced();
        let document = &self.tabs[i].scene.session.document;
        let clouds = listed(document);
        if clouds.is_empty() {
            self.command_line.push_error(&crate::tr!("cloud-weed", "no-clouds"));
            return;
        }
        let tab = self.tabs[i].id;
        if !self.palettes.cloud_weed.work.as_ref().is_some_and(|work| work.tab == tab) {
            let work = Work::new(tab, self.tabs[i].document_generation, crate::entities::civil::metres_per_unit(document));
            self.cloud_weed_drop();
            self.palettes.cloud_weed.work = Some(work);
        }
        let of_drawing = |h: Handle| clouds.iter().any(|c| c.handle == h);
        let selected = self.tabs[i].scene.selected_entities().into_iter().map(|(h, _)| h).find(|h| of_drawing(*h));
        let current = self.palettes.cloud_weed.work.as_ref().and_then(|work| work.cloud).filter(|h| of_drawing(*h));
        let only = (clouds.len() == 1).then(|| clouds[0].handle);
        if let Some(chosen) = named.filter(|h| of_drawing(*h)).or(selected).or(current).or(only) {
            self.cloud_weed_choose(i, chosen);
        }
        self.palettes.cloud_weed.show = true;
        self.dock_open_at_default(PanelId::CloudWeed);
    }

    fn cloud_weed_choose(&mut self, i: usize, chosen: Handle) {
        let Some(work) = &mut self.palettes.cloud_weed.work else { return };
        if work.cloud == Some(chosen) {
            return;
        }
        work.cloud = Some(chosen);
        work.to_typed = false;
        work.told = None;
        work.said = None;
        self.cloud_weed_propose(i);
    }

    /// The name of the new file follows the cloud and the spacing until it is
    /// typed; whether there is a file of that name is looked at again.
    fn cloud_weed_propose(&mut self, i: usize) {
        let document = &self.tabs[i].scene.session.document;
        let pallet = &mut self.palettes.cloud_weed;
        let Some(work) = &mut pallet.work else { return };
        let source = work.cloud.and_then(|h| point_cloud::resolve_source(document, cloud(document, h)?));
        let Some(source) = source else { return };
        if !work.to_typed {
            let of_copy = pallet.typed.every.then(|| crate::tr!("cloud-weed", "copy-name"));
            work.to = of_copy.or_else(|| pallet.typed.in_words()).map_or_else(String::new, |spacing| proposed(&source, &spacing).display().to_string());
        }
        work.exists = !work.to.trim().is_empty() && full_path(&source, &work.to).exists();
        work.write_over = false;
    }

    /// Drops the work when its drawing was closed or another one opened in its
    /// tab.
    fn cloud_weed_forget_replaced(&mut self) {
        let Some(work) = &self.palettes.cloud_weed.work else { return };
        let same = |tab: &crate::app::DocumentTab| tab.id == work.tab && tab.document_generation == work.generation;
        if !self.tabs.iter().any(same) {
            self.cloud_weed_drop();
        }
    }

    fn cloud_weed_drop(&mut self) {
        if let Some(mut work) = self.palettes.cloud_weed.work.take() {
            work.stop();
        }
    }

    /// The pallet was closed; what was running stops.
    pub(in crate::app) fn cloud_weed_closed(&mut self) {
        self.palettes.cloud_weed.show = false;
        self.cloud_weed_drop();
    }

    /// What the pallet shows of the drawing.
    pub(in crate::app) fn cloud_weed_seen(&self, i: usize) -> Seen {
        let document = &self.tabs[i].scene.session.document;
        let mut seen = Seen { clouds: listed(document), unfit: None, points: None, classes: Arc::default() };
        let work = self.palettes.cloud_weed.work.as_ref().filter(|work| work.tab == self.tabs[i].id);
        let Some((work, handle)) = work.and_then(|work| Some((work, work.cloud?))) else { return seen };
        seen.unfit = unfit(document, handle);
        let source = cloud(document, handle).and_then(|data| point_cloud::resolve_source(document, data));
        let Some((source, points)) = source.and_then(|source| Some((point_cloud::cached(&source)?, source))).map(|(p, s)| (s, p)) else { return seen };
        seen.points = Some(points.total);
        let generation = classes::of(&source, &points).map(|c| c.generation);
        let mut counted = work.counted.borrow_mut();
        if !counted.as_ref().is_some_and(|(of, at, _)| *of == source && Some(*at) == generation) {
            *counted = count_classes(&source, &points).map(|(at, counts)| (source, at, counts));
        }
        if let Some((_, _, counts)) = counted.as_ref() {
            seen.classes = Arc::clone(counts);
        }
        seen
    }

    fn cloud_weed_run(&mut self, i: usize) -> Task<Message> {
        // a file of that name may have come since it was looked for
        let pallet = &mut self.palettes.cloud_weed;
        let Some(work) = pallet.work.as_mut().filter(|work| work.running.is_none()) else { return Task::none() };
        let document = &self.tabs[i].scene.session.document;
        let Some(handle) = work.cloud.filter(|h| unfit(document, *h).is_none()) else { return Task::none() };
        let view = cloud(document, handle).and_then(|data| CloudView::of(document, data, [255; 3], None, &[]));
        let (Some(view), Ok(options)) = (view, pallet.typed.wanted()) else { return Task::none() };
        if work.to.trim().is_empty() {
            return Task::none();
        }
        let to = full_path(&view.source, &work.to);
        work.exists = to.exists();
        work.told = None;
        work.said = None;
        if work.exists && !work.write_over {
            return Task::none();
        }
        let job = Job { options, rules: pallet.typed.rules_used(), metres: work.metres, to, write_over: work.write_over, view };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (progress, answer) = (Arc::new(Progress::default()), Slot::default());
        let percent = Arc::clone(&progress.percent);
        work.running = Some(Running { id, progress: Arc::clone(&progress), answer: Arc::clone(&answer), cloud: handle, source: job.view.source.clone(), original: pallet.original });
        let background = move || {
            let found = run(&job, &progress);
            *answer.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
        };
        let label = crate::t!("Weed Point Cloud").into_owned();
        crate::app::update::background_task_with_progress(label, Some(percent), background, move |()| Message::CloudWeed(CloudWeedMsg::Finished(id)))
    }

    fn cloud_weed_finished(&mut self, id: u64) {
        let Some(work) = self.palettes.cloud_weed.work.as_mut() else { return };
        if !work.running.as_ref().is_some_and(|running| running.id == id) {
            return;
        }
        let Some(running) = work.running.take() else { return };
        let answer = running.answer.lock().unwrap_or_else(|p| p.into_inner()).take().flatten();
        let Some(i) = self.tabs.iter().position(|tab| tab.id == work.tab) else { return };
        let millimetres = self.palettes.cloud_weed.typed.millimetres;
        let (told, said) = match answer {
            None => (None, Some(crate::tr!("cloud-weed", "cancelled"))),
            Some(Answer::Nothing) => (None, Some(crate::tr!("cloud-weed", "nothing"))),
            Some(Answer::Failed(why)) => (None, Some(words::failed_text(&why))),
            Some(Answer::Done(outcome)) => {
                let mut told = words::told(&outcome, millimetres);
                let notes = self.cloud_weed_attach(i, &running, &outcome);
                told.warnings.extend(notes);
                (Some(told), None)
            }
        };
        for line in told.iter().flat_map(|t: &Told| t.lines.iter().chain(&t.warnings)).chain(&said) {
            self.command_line.push_output(line);
        }
        if let Some(work) = &mut self.palettes.cloud_weed.work {
            work.told = told;
            work.said = said;
        }
        self.cloud_weed_propose(i);
    }

    /// Attaches the new cloud where the weeded one is, and does with that one
    /// what was chosen: one undo step. Tells what could not be done.
    fn cloud_weed_attach(&mut self, i: usize, running: &Running, outcome: &Outcome) -> Vec<String> {
        let mut notes = Vec::new();
        let document = &self.tabs[i].scene.session.document;
        let original = document.get_entity(running.cloud);
        let same = cloud(document, running.cloud).and_then(|data| point_cloud::resolve_source(document, data)).as_ref() == Some(&running.source);
        let Some(mut entity) = original.filter(|_| same).cloned() else {
            return vec![crate::tr!("cloud-weed", "original-gone")];
        };
        let EntityType::Extended(extended) = &mut entity else { return notes };
        let ExtendedEntityData::PointCloudEx(data) = &mut extended.data else { return notes };
        let before = data.clone();
        // The path is kept the way that of the weeded cloud is.
        let later_already = self.tabs[i].xref_relative_on_save.contains(&relative_key(before.definition_handle));
        let relative = later_already || definition_of(document, before.definition_handle).is_some_and(|d| Path::new(&d.source_filename).is_relative());
        let (stored, relative_later) = stored_path(&point_cloud::OfDrawing::of(document), &outcome.to, relative, self.tabs[i].current_path.as_deref());
        let locked = self.tabs[i].scene.is_layer_locked(running.cloud);

        self.push_undo_snapshot(i, NAME);
        let document = &mut self.tabs[i].scene.session.document;
        let stem = outcome.to.file_stem().unwrap_or_default().to_string_lossy();
        let name = unique_cloud_name(document, &stem);
        let (definition, low, high) = ensure_definition(document, &stored, &name, &outcome.cloud);
        // A file written over has another number of points than it had.
        if let Some(ObjectType::ClassObject(object)) = document.objects.get_mut(&definition) {
            if let ClassObjectData::PointCloudDefinitionEx(d) = &mut object.data {
                (d.point_count, d.extents_min, d.extents_max) = (outcome.cloud.total as i64, low, high);
            }
        }
        data.name = name;
        data.definition_handle = definition;
        data.reactor_handle = Handle::NULL;
        (data.extents_min, data.extents_max) = (low, high);
        // the new cloud is one scan, and shown
        data.hidden_scans.clear();
        data.hidden_regions.clear();
        let common = &mut extended.common;
        common.handle = Handle::NULL;
        common.reactors.clear();
        common.xdictionary_handle = None;
        point_cloud::hold(&outcome.to, &outcome.cloud);
        self.point_ui.held_clouds.insert(outcome.to.clone());
        let made = self.tabs[i].scene.add_entities_where_owned(vec![entity]);
        let Some(made) = made.first().copied().filter(|h| !h.is_null()) else { return notes };
        let document = &mut self.tabs[i].scene.session.document;
        link_reactor(document, made, definition);
        if relative_later {
            self.tabs[i].xref_relative_on_save.insert(relative_key(definition));
        }
        let mut changed = vec![(made, ChangeKind::Modified)];
        match running.original {
            Original::Keep => {}
            _ if locked => notes.push(crate::tr!("cloud-weed", "original-locked")),
            Original::Hide => {
                self.cloud_weed_hide(i, running.cloud);
                changed.push((running.cloud, ChangeKind::Modified));
            }
            Original::Detach => self.cloud_weed_detach(i, running.cloud, before.definition_handle, before.reactor_handle),
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_entities(&changed);
        self.refresh_properties();
        notes
    }

    /// Turns the switch of a cloud off, as the Point Cloud Manager does.
    fn cloud_weed_hide(&mut self, i: usize, handle: Handle) {
        let document = &mut self.tabs[i].scene.session.document;
        let clouds = pc_manager::clouds(document, &[]);
        let Some(shown) = clouds.into_iter().find(|c| c.handle == handle) else { return };
        let scans = shown.scans.into_iter().map(|(_, id)| id).collect();
        if let Some(EntityType::Extended(extended)) = document.get_entity_mut(handle) {
            if let ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
                data.hidden_regions = vec![0];
                data.hidden_scans = scans;
            }
        }
    }

    /// Takes a cloud out of the drawing, with its reference unless another
    /// cloud is of the same file.
    fn cloud_weed_detach(&mut self, i: usize, handle: Handle, definition: Handle, reactor: Handle) {
        let document = &self.tabs[i].scene.session.document;
        let others = listed(document).iter().any(|c| c.handle != handle && cloud(document, c.handle).is_some_and(|d| d.definition_handle == definition));
        self.tabs[i].scene.erase_entities(&[handle]);
        let document = &mut self.tabs[i].scene.session.document;
        document.objects.remove(&reactor);
        if let Some(ObjectType::ClassObject(object)) = document.objects.get_mut(&definition) {
            object.reactors.retain(|h| *h != reactor);
        }
        if !others && crate::io::xref::detach_reference(document, definition.value()).is_ok() {
            self.tabs[i].xref_unloaded.remove(&definition.value());
            self.tabs[i].xref_stat_cache.remove(&definition.value());
        }
        if let Some(work) = &mut self.palettes.cloud_weed.work {
            work.cloud = work.cloud.filter(|h| *h != handle);
        }
        self.post_ref_op(i);
    }

    /// Asks where the new file goes; the system asks before it gives one that
    /// is there already.
    fn cloud_weed_browse(&self, i: usize) -> Task<Message> {
        let document = &self.tabs[i].scene.session.document;
        let Some(work) = &self.palettes.cloud_weed.work else { return Task::none() };
        let source = work.cloud.and_then(|h| point_cloud::resolve_source(document, cloud(document, h)?));
        let Some(source) = source else { return Task::none() };
        let proposed = if work.to.trim().is_empty() { source.with_extension("las") } else { full_path(&source, &work.to) };
        let ask = async move {
            let mut dialog = crate::sys::file_dialog()
                .set_title(crate::tr!("cloud-weed", "step-file"))
                .add_filter("LAS", &["las"])
                .set_file_name(proposed.file_name().unwrap_or_default().to_string_lossy());
            if let Some(folder) = proposed.parent().filter(|p| p.is_dir()) {
                dialog = dialog.set_directory(folder);
            }
            dialog.save_file().await.map(|handle| crate::sys::handle_path(&handle))
        };
        Task::perform(ask, |file| Message::CloudWeed(CloudWeedMsg::ToFile(file)))
    }

    /// Everything the pallet says.
    pub(in crate::app) fn on_cloud_weed(&mut self, message: CloudWeedMsg) -> Task<Message> {
        use CloudWeedMsg as M;
        self.cloud_weed_forget_replaced();
        let i = self.active_tab;
        match message {
            M::Close => return self.update(Message::Dock(DockMsg::Close(PanelId::CloudWeed))),
            M::Finished(id) => {
                self.cloud_weed_finished(id);
                return Task::none();
            }
            _ => {}
        }
        let tab = self.tabs[i].id;
        let pallet = &mut self.palettes.cloud_weed;
        let Some(work) = pallet.work.as_mut().filter(|work| work.tab == tab) else { return Task::none() };
        match message {
            M::Weed => return self.cloud_weed_run(i),
            M::Browse => return self.cloud_weed_browse(i),
            M::Cloud(handle) => self.cloud_weed_choose(i, handle),
            // It says itself how it ended: the new file may just be whole.
            M::Cancel => {
                if let Some(running) = &work.running {
                    running.progress.stop.store(true, Ordering::Relaxed);
                }
            }
            M::Every => {
                pallet.typed.every = !pallet.typed.every;
                self.cloud_weed_propose(i);
            }
            M::Millimetres(on) => {
                pallet.typed.show_in(on);
                self.cloud_weed_propose(i);
            }
            M::Field(field, value) => {
                pallet.typed.set(field, value);
                self.cloud_weed_propose(i);
            }
            M::Rule(class, rule) => pallet.typed.rules[usize::from(class)] = rule,
            M::Original(original) => pallet.original = original,
            M::To(name) => {
                work.to_typed = !name.trim().is_empty();
                work.to = name;
                self.cloud_weed_propose(i);
            }
            M::ToFile(Some(file)) => {
                work.to_typed = true;
                work.to = file.display().to_string();
                self.cloud_weed_propose(i);
                if let Some(work) = &mut self.palettes.cloud_weed.work {
                    // The system asked about the very file it gave. A name that
                    // gets another ending is another file: not asked about yet.
                    work.write_over = work.exists && full_path(&file, &work.to) == file;
                }
            }
            M::WriteOver => work.write_over = !work.write_over,
            M::Close | M::Finished(_) | M::ToFile(None) => {}
        }
        Task::none()
    }
}

/// The key under which a drawing that has no file yet remembers to make the
/// path of a cloud's file relative.
fn relative_key(definition: Handle) -> String {
    format!("{}{:X}", crate::io::xref::POINT_CLOUD_KEY, definition.value())
}

fn start(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let word = command_text.split_whitespace().nth(1);
    let named = word.and_then(|word| u64::from_str_radix(word, 16).ok()).map(Handle::new);
    app.cloud_weed_open(i, named);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start,
});
