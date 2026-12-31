//! POINTCLOUDCOMPARE in the application: the Compare Cloud with Surface pallet
//! measures a placed point cloud against a surface or objects of an attached
//! IFC file in the background and shows its points in the colours of the cut/fill map. The drawing changes only
//! with Keep in drawing, which is one undo step.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use document::xdata::XDataValue;
use document::entities::ViewportRenderMode;
use document::{Document, EntityType, Handle};
use glam::DVec3;
use iced::Task;

use super::cloud_align::{cloud, in_drawing, in_file, known_scanner, plain};
use super::conform_surface::{safe, today};
use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::entities::point_cloud_align::CloudAlign;
use crate::modules::civil::cloud_align::pick::ScannerPick;
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_compare::report::{write as write_report, Header};
use crate::modules::civil::cloud_compare::objects::{self, stamp, No, Pick, Source};
use crate::modules::civil::cloud_compare::pick::{Lines, ObjectsPick};
use crate::modules::civil::cloud_compare::run::{run, Answer, Design, Job, Painted, Task as Asked};
use crate::modules::civil::cloud_compare::settings::{Field, Kept, Typed};
use crate::modules::civil::cloud_compare::line::{self, Line, With};
use crate::modules::civil::cloud_compare::{legend, APP, LAYER_LEGEND, NAME, PICKED};
use crate::modules::civil::cutfill_map::fingerprint;
use crate::scene::model::point_cloud::{self, measured, CloudView};
use crate::scene::ChangeKind;
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::messages::RenderMenuMsg;
use crate::ui::window::cloud_align::listed;
use crate::ui::window::cloud_compare::{words, Classes, CloudCompareMsg, List, Running, Seen, Slot, Then, Work};

type Surface = (Handle, String);

/// A point cloud file and what was read from it.
type Read = (PathBuf, Arc<point_cloud::CloudPoints>);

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

/// The attached IFC files of model space by the handles of their inserts, with
/// their names. A layer that is off does not matter: the model is turned off to
/// see the colours of the cloud.
fn files_of(document: &Document) -> Vec<Surface> {
    let model = document.header.model_space_block_handle;
    let of = |e: &EntityType| {
        let EntityType::Insert(insert) = e else { return None };
        let block = document.block_records.get(&insert.block_name)?;
        let ifc = (block.flags.is_xref || block.flags.is_xref_overlay) && crate::io::xref::ifc_slice::is_ifc(Path::new(&block.xref_path));
        (ifc && insert.common.owner_handle == model).then(|| (insert.common.handle, block.name.clone()))
    };
    document.entities().filter_map(of).collect()
}

/// An attached IFC file as it is placed now; `folder` is that of the drawing.
fn source_of(document: &Document, folder: Option<&Path>, insert: Handle, pick: Pick) -> Option<Source> {
    let Some(EntityType::Insert(own)) = document.get_entity(insert) else { return None };
    let block = document.block_records.get(&own.block_name)?;
    let base = folder.map_or_else(|| std::env::current_dir().unwrap_or_default(), Path::to_path_buf);
    let to_drawing = crate::scene::render_graph::insert_matrix(document, own);
    Some(Source { insert, name: block.name.clone(), path: crate::io::xref::resolve_path(&block.xref_path, &base), to_drawing, pick })
}

/// The IFC reference a line names: its handle, else its name.
fn file_said(document: &Document, said: &str) -> Result<Handle, String> {
    let all = files_of(document);
    let handle = u64::from_str_radix(said, 16).ok().map(Handle::new);
    let named: Vec<Handle> = all.iter().filter(|f| f.1.eq_ignore_ascii_case(said)).map(|f| f.0).collect();
    match (all.iter().find(|f| Some(f.0) == handle), &named[..]) {
        (Some(f), _) => Ok(f.0),
        (None, [one]) => Ok(*one),
        (None, []) => Err(crate::tr!("cloud-compare", "no-such-ifc", name = said.to_string())),
        (None, _) => Err(crate::tr!("cloud-compare", "ifcs-share", name = said.to_string())),
    }
}

/// Where the scanner of the cloud chosen stood: picked in the window, or kept
/// by the drawing.
fn scanner(document: &Document, work: &Work) -> Option<DVec3> {
    let handle = work.cloud?;
    let picked = work.scanners.get(&handle).and_then(|at| Some(in_drawing(cloud(document, handle)?, *at)));
    picked.or_else(|| known_scanner(document, handle))
}

fn view_of(document: &Document, handle: Handle) -> Option<CloudView> {
    let data = cloud(document, handle)?;
    CloudView::of(document, data, [255; 3], None, &point_cloud::hidden(data))
}

/// What the answer hangs on: the cloud's file, its place and what it shows,
/// the classes found for it when some were chosen (`by_class`), and the
/// triangles of the surface, or the IFC files, their places and what is chosen
/// of them. Its colouring is not in it.
fn marks_of(tab: &crate::app::DocumentTab, work: &Work, design: Option<&Kept>, by_class: bool) -> String {
    let document = &tab.scene.session.document;
    let folder = tab.current_path.as_deref().and_then(Path::parent);
    let of_cloud = work.cloud.and_then(|handle| {
        let (data, view) = (cloud(document, handle)?, view_of(document, handle)?);
        let modified = std::fs::metadata(&view.source).and_then(|m| m.modified()).ok();
        let crops = data.show_cropping.then_some(&data.croppings);
        let classes = by_class.then(|| point_cloud::classes::found_generation(&view.source));
        Some(format!("{:?} {modified:?} {:?} {crops:?} {:?} {classes:?}", view.source, view.lie(), point_cloud::hidden(data)))
    });
    let of_file = |(insert, pick): &(Handle, Pick)| {
        let source = source_of(document, folder, *insert, pick.clone())?;
        let stamp = source.path.as_deref().and_then(stamp);
        Some(format!("{source:?} {stamp:?}"))
    };
    let of_design = design.map(|design| match design {
        Kept::Surface(h) => vec![crate::entities::civil::engine_tin(document, *h).map(|tin| format!("{:?}", fingerprint(&tin)))],
        Kept::Objects(picks) => picks.iter().map(of_file).collect(),
    });
    format!("{of_cloud:?} {of_design:?}")
}

/// The legends the drawing keeps for a cloud.
fn legend_of(document: &Document, cloud: Handle) -> Vec<Handle> {
    let of_cloud = |e: &&EntityType| {
        let record = e.common().extended_data.get_record(APP);
        e.common().layer == LAYER_LEGEND && record.is_some_and(|r| matches!(r.values.first(), Some(XDataValue::Handle(h)) if *h == cloud))
    };
    document.entities().filter(of_cloud).map(|e| e.common().handle).collect()
}

/// The report proposed: beside the drawing, `<drawing> <cloud> to <design>.txt`.
fn default_file(current: Option<&Path>, cloud: &str, design: &str) -> PathBuf {
    let stem = current.and_then(Path::file_stem).map(|s| format!("{} ", safe(&s.to_string_lossy()))).unwrap_or_default();
    let name = format!("{stem}{} to {}.txt", safe(cloud), safe(design));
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
        if let Some((typed, design)) = Typed::read(document, chosen) {
            pallet.typed = typed;
            work.by_objects = matches!(design, Kept::Objects(_));
            match design {
                Kept::Surface(surface) => work.surface = Some((surface, String::new())),
                Kept::Objects(picks) => {
                    let files = files_of(document);
                    work.picks = picks.into_iter().filter(|(h, _)| files.iter().any(|f| f.0 == *h)).collect();
                    work.file = work.picks.keys().next().copied();
                    work.follow();
                }
            }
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
        objects::release();
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == work.tab) {
            if tab.active_cmd.as_ref().is_some_and(|cmd| cmd.name() == NAME) {
                tab.active_cmd = None;
            }
        }
    }

    /// The pallet was closed. The colours stay until the cloud is moved, or
    /// shown in its own colours.
    pub(in crate::app) fn cloud_compare_closed(&mut self) {
        self.palettes.cloud_compare.show = false;
        self.cloud_compare_drop();
    }

    /// The cloud, its file or the surface changed after the comparison.
    fn cloud_compare_outdated(&self, i: usize, work: &Work) -> bool {
        let Some(outcome) = &work.outcome else { return false };
        let design = outcome.distances.as_ref().map(|d| d.design.kept());
        marks_of(&self.tabs[i], work, design.as_ref(), outcome.only.is_some()) != work.marks
    }

    /// The same for the window, which asks each time it is drawn: looked at
    /// once for every state of the drawing and every file `read` for the cloud.
    fn cloud_compare_seen_outdated(&self, i: usize, work: &Work, read: Option<&Read>) -> bool {
        let by_objects = work.outcome.as_ref().and_then(|o| o.distances.as_ref()).is_some_and(|d| d.design.objects().is_some());
        let files = work.lists.values().filter(|_| by_objects).map(|list| stamp(&list.path)).collect();
        let state = (self.tabs[i].scene.epochs.geometry_epoch, read.and_then(|(_, cloud)| cloud.modified), files);
        if let Some((_, changed)) = work.looked.borrow().as_ref().filter(|(at, _)| *at == state) {
            return *changed;
        }
        let changed = self.cloud_compare_outdated(i, work);
        *work.looked.borrow_mut() = Some((state, changed));
        changed
    }

    /// The file of the cloud chosen, as far as it is read.
    fn cloud_compare_read(&self, i: usize, work: &Work) -> Option<Read> {
        let document = &self.tabs[i].scene.session.document;
        let source = point_cloud::resolve_source(document, cloud(document, work.cloud?)?)?;
        let read = point_cloud::cached(&source)?;
        Some((source, read))
    }

    /// The classes of the cloud chosen, counted once for every set of them.
    fn cloud_compare_classes(work: &Work, (source, read): &Read) -> Option<Classes> {
        let Some(classes) = point_cloud::classes::of(source, read) else { return Some(Classes::default()) };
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
        let read = work.and_then(|work| self.cloud_compare_read(i, work));
        Seen {
            clouds: listed(document),
            surfaces,
            files: files_of(document),
            classes: work.zip(read.as_ref()).and_then(|(work, read)| Self::cloud_compare_classes(work, read)),
            scanner_known: work.is_some_and(|work| scanner(document, work).is_some()),
            outdated: work.is_some_and(|work| self.cloud_compare_seen_outdated(i, work, read.as_ref())),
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
    fn cloud_compare_line(&self, i: usize, normals_alone: bool) -> Option<String> {
        let pallet = &self.palettes.cloud_compare;
        let work = pallet.work.as_ref()?;
        let document = &self.tabs[i].scene.session.document;
        let picks = work.chosen();
        let surface = if normals_alone || work.by_objects { None } else { Some(work.surface.as_ref().and_then(|s| surface_now(document, s))?) };
        // the name when it finds this surface, else the handle
        let said = surface.map(|(handle, name)| {
            let finds = !name.contains('"') && surface_said(document, name.trim()).is_some_and(|s| s.0 == handle);
            if finds { name } else { format!("{:X}", handle.value()) }
        });
        let with = match &said {
            Some(surface) => With::Surface(surface),
            None if normals_alone => With::Nothing,
            None => With::Objects(&picks),
        };
        let mut line = line::write(work.cloud?, &with, &pallet.typed, work.metres);
        let picked = work.scanners.get(&work.cloud?).filter(|_| normals_alone || pallet.typed.wants_normals());
        if let Some(at) = picked.and_then(|at| Some(in_drawing(cloud(document, work.cloud?)?, *at))) {
            line.push_str(&format!(" SCANNER \"{},{},{}\"", at.x, at.y, at.z));
        }
        Some(line)
    }

    /// Compare or Find normals in the window: the line it builds is said, so
    /// that it can be put in a script, and run.
    fn cloud_compare_from_window(&mut self, i: usize, normals_alone: bool) -> Task<Message> {
        let pallet = &self.palettes.cloud_compare;
        let typed = &pallet.typed;
        let wrong = if normals_alone { typed.normals().is_err() } else { typed.measuring().is_err() || typed.colours().is_err() };
        let unready = |work: &Work| work.running.is_some() || work.cloud.is_none() || (!normals_alone && work.by_objects && work.design().is_none());
        if wrong || pallet.work.as_ref().is_none_or(unready) {
            return Task::none();
        }
        let Some(line) = self.cloud_compare_line(i, normals_alone) else {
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
        let Line { cloud: said, surface, ifc, typed: mut asked, keep, report, scanner, normals_only: normals_alone } = line::read(text, metres)?;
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
        let by_objects = !ifc.is_empty();
        let mut picks: BTreeMap<Handle, Pick> = BTreeMap::new();
        for (said, pick) in ifc {
            // one reference named twice takes both
            let own = picks.entry(file_said(document, &said)?).or_default();
            pick.say().iter().for_each(|(key, value)| {
                own.hear(key, value);
            });
        }
        let all = surfaces_of(document);
        let surface = match surface {
            Some(said) => Some(surface_said(document, &said).ok_or_else(|| crate::tr!("cloud-compare", "no-such-surface", name = said))?),
            None if all.len() == 1 => Some(all[0].clone()),
            None => None,
        };
        if surface.is_none() && !normals_alone && !by_objects {
            return Err(if all.is_empty() { crate::tr!("cloud-compare", "no-surfaces") } else { crate::tr!("cloud-compare", "say-surface") });
        }
        if asked.get(Field::TextHeight).is_empty() {
            asked.set(Field::TextHeight, plain(document.header.text_height, 4));
        }
        let wrong = if normals_alone { asked.normals().err() } else { asked.measuring().err().or(asked.colours().err()) };
        let wrong = wrong.or_else(|| asked.text_height().err().filter(|_| keep));
        if let Some(wrong) = wrong {
            return Err(words::wrong_text(wrong, by_objects));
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
        let scanner = scanner.and_then(|at| Some(in_file(cloud(&self.tabs[i].scene.session.document, chosen)?, DVec3::from(at))));
        let pallet = &mut self.palettes.cloud_compare;
        // the window keeps what is typed in it, its own unit and spaces included
        if typed {
            pallet.typed = asked;
        }
        if let Some(work) = &mut pallet.work {
            work.cloud = Some(chosen);
            if by_objects {
                work.by_objects = true;
                work.file = work.file.filter(|f| picks.contains_key(f)).or(picks.keys().next().copied());
                work.picks = picks;
                work.follow();
            } else if !normals_alone {
                work.by_objects = false;
                work.surface = surface;
            }
            if let Some(at) = scanner.filter(|_| typed) {
                work.scanners.insert(chosen, at);
            }
        }
        let then = Then { typed, keep, report: report.map(PathBuf::from) };
        let lists = self.cloud_compare_lists(i);
        Ok(Task::batch([self.cloud_compare_run(i, normals_alone, then), lists]))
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
            if let Some((d, painted)) = outcome.distances.as_ref().zip(work.painted.as_ref()) {
                said.extend(d.numbers.as_ref().map_or_else(|| vec![crate::tr!("cloud-compare", "none-measured")], |n| words::number_lines(painted, n)));
                said.extend(words::left_lines(&d.left, painted.objects));
                if let Some(of) = d.design.objects() {
                    said.extend(words::object_lines(painted, of));
                    said.extend(words::object_warnings(painted, of));
                }
            }
            if let Some(n) = &outcome.normals {
                said.push(crate::tr!("cloud-compare", "normals-found", count = words::count(n.good), thick = words::plain(n.thickness * 100.0, 1)));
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

    /// Starts a run in the background: the distances, or the normals alone.
    fn cloud_compare_run(&mut self, i: usize, normals_alone: bool, then: Then) -> Task<Message> {
        let by_line = then.typed;
        let pallet = &self.palettes.cloud_compare;
        let Some(work) = pallet.work.as_ref().filter(|work| work.running.is_none()) else { return Task::none() };
        let document = &self.tabs[i].scene.session.document;
        let Some(handle) = work.cloud else { return Task::none() };
        let Some(view) = view_of(document, handle) else {
            self.cloud_compare_without(crate::tr!("cloud-align", "file-missing"), by_line);
            return Task::none();
        };
        let asked = if normals_alone {
            pallet.typed.normals().ok().map(Asked::Normals)
        } else {
            let (Ok(options), Ok(_)) = (pallet.typed.measuring(), pallet.typed.colours()) else { return Task::none() };
            let folder = self.tabs[i].current_path.as_deref().and_then(Path::parent);
            let design = if work.by_objects {
                let sources: Vec<Source> = work.chosen().into_iter().filter_map(|(h, pick)| source_of(document, folder, h, pick)).collect();
                Some(Design::Objects(sources)).filter(|_| !work.chosen().is_empty())
            } else {
                let surface = work.surface.as_ref().and_then(|s| surface_now(document, s));
                surface.and_then(|surface| Some(Design::Surface { tin: crate::entities::civil::current_tin(document, surface.0)?, surface }))
            };
            design.map(|design| Asked::Distances { design, options })
        };
        let Some(task) = asked else {
            // the settings read, so it is the surface that does not
            if !normals_alone {
                self.cloud_compare_without(crate::tr!("cloud-compare", "empty-surface"), by_line);
            }
            return Task::none();
        };
        let design = match &task {
            Asked::Distances { design: Design::Surface { surface, .. }, .. } => Some(Kept::Surface(surface.0)),
            Asked::Distances { design: Design::Objects(sources), .. } => Some(Kept::Objects(sources.iter().map(|s| (s.insert, s.pick.clone())).collect())),
            Asked::Normals(_) => None,
        };
        let marks = marks_of(&self.tabs[i], work, design.as_ref(), pallet.typed.classes.is_some());
        let job = Job { view, scanner: scanner(document, work), task, only: pallet.typed.classes.clone(), metres: work.metres };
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

    /// The run `id` ended. An answer for a cloud or a design that changed
    /// meanwhile is thrown away.
    fn cloud_compare_finished(&mut self, id: u64) {
        let Some(work) = self.palettes.cloud_compare.work.as_ref() else { return };
        let Some(running) = work.running.as_ref().filter(|running| running.id == id) else { return };
        let then = running.then.clone();
        let answer = running.answer.lock().unwrap_or_else(|p| p.into_inner()).take().flatten();
        let Some(i) = self.tabs.iter().position(|tab| tab.id == work.tab) else { return };
        let of_distances = |answer: &Option<Answer>| match answer {
            Some(Answer::Done(o)) => o.distances.as_ref().map(|d| d.design.kept()),
            _ => None,
        };
        let design = of_distances(&answer);
        let by_class = matches!(&answer, Some(Answer::Done(o)) if o.only.is_some());
        let done = matches!(answer, Some(Answer::Done(_)));
        let same = !done || marks_of(&self.tabs[i], work, design.as_ref(), by_class) == work.marks;
        let Some(work) = self.palettes.cloud_compare.work.as_mut() else { return };
        work.running = None;
        *work.looked.borrow_mut() = None;
        let why = match &answer {
            _ if !same => crate::tr!("cloud-compare", "changed-meanwhile"),
            None => crate::tr!("cloud-align", "cancelled"),
            Some(Answer::Unread) => crate::tr!("cloud-compare", "unread"),
            Some(Answer::Empty) => crate::tr!("cloud-compare", "empty-cloud"),
            Some(Answer::NoneOfClass) => crate::tr!("cloud-compare", "none-of-class"),
            Some(Answer::NoSurface) => crate::tr!("cloud-compare", "empty-surface"),
            Some(Answer::NoFaces(No::Stopped)) => crate::tr!("cloud-align", "cancelled"),
            Some(Answer::NoFaces(No::Unread(why))) => crate::tr!("cloud-compare", "ifc-unread", why = why.clone()),
            Some(Answer::NoFaces(No::Objects)) => crate::tr!("cloud-compare", "no-objects"),
            Some(Answer::NoFaces(No::Bodies)) => crate::tr!("cloud-compare", "no-bodies"),
            Some(Answer::Done(_)) => String::new(),
        };
        let Some(Answer::Done(mut outcome)) = answer.filter(|_| same) else {
            return self.cloud_compare_without(why, then.typed);
        };
        let Some(work) = self.palettes.cloud_compare.work.as_mut() else { return };
        let source = outcome.view.source.clone();
        if let Some(found) = &mut outcome.normals {
            // The display keeps them; the window needs the counts only.
            measured::set_normals(&source, outcome.view.lie(), std::mem::take(&mut found.values));
        }
        work.outcome = Some(*outcome);
        if design.is_some() {
            self.cloud_compare_paint(i, then.typed);
        } else {
            self.cloud_compare_redraw(&source);
        }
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
        let Some(distances) = &outcome.distances else { return };
        let painted = match pallet.typed.colours().and_then(|request| Painted::of(distances, request)) {
            Ok(painted) => painted,
            Err(wrong) => {
                let why = words::wrong_text(wrong, distances.design.objects().is_some());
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

    /// Has the IFC files listed whose lists are not there or are of an older
    /// file, in the background.
    fn cloud_compare_lists(&mut self, i: usize) -> Task<Message> {
        let tab = &self.tabs[i];
        let document = &tab.scene.session.document;
        let folder = tab.current_path.as_deref().and_then(Path::parent);
        let Some(work) = self.palettes.cloud_compare.work.as_mut().filter(|work| work.by_objects && work.tab == tab.id) else { return Task::none() };
        let files = files_of(document);
        work.lists.retain(|h, _| files.iter().any(|f| f.0 == *h));
        work.file = work.file.filter(|h| files.iter().any(|f| f.0 == *h)).or(files.first().map(|f| f.0));
        let mut tasks = Vec::new();
        for (insert, name) in files {
            let path = source_of(document, folder, insert, Pick::default()).and_then(|s| s.path).unwrap_or_else(|| PathBuf::from(name));
            let stamp = stamp(&path);
            if work.lists.get(&insert).is_some_and(|list| list.path == path && list.stamp == stamp) {
                continue;
            }
            let list = List { path: path.clone(), stamp, slot: Arc::default(), all: None, chosen: BTreeSet::new() };
            let slot = Arc::clone(&list.slot);
            work.lists.insert(insert, list);
            let read = move || {
                let found = objects::list(&path).map(Arc::new);
                *slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
            };
            let label = crate::tr!("cloud-compare", "objects-reading");
            tasks.push(crate::app::update::background_task_with_progress(label, None, read, move |()| Message::CloudCompare(CloudCompareMsg::Listed(insert))));
        }
        Task::batch(tasks)
    }

    /// Lets the objects be clicked in the drawing.
    fn cloud_compare_pick_objects(&mut self, i: usize) -> Task<Message> {
        let document = &self.tabs[i].scene.session.document;
        let Some(work) = &self.palettes.cloud_compare.work else { return Task::none() };
        let (mut lines, mut names, mut chosen) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (insert, list) in work.lists.iter().filter(|(_, list)| !list.objects().is_empty()) {
            let Some(EntityType::Insert(own)) = document.get_entity(*insert) else { continue };
            let Some(block) = document.block_records.get(&own.block_name) else { continue };
            let of_block = block.entity_handles.iter().filter_map(|h| document.get_entity(*h));
            lines.insert(*insert, Lines::of(of_block, crate::scene::render_graph::insert_matrix(document, own)));
            names.extend(list.objects().iter().map(|o| ((*insert, o.step_id), words::object_name(o))));
            chosen.insert(*insert, list.chosen.clone());
        }
        let command = ObjectsPick::new(lines, names, chosen);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.focus_cmd_input()
    }

    /// Takes what a pick handed back: the IFC objects, or the scanner's place.
    fn cloud_compare_picked(&mut self, i: usize, rest: &str) {
        let mut words = rest.split_whitespace();
        if words.next() == Some("objects") {
            let tab = self.tabs[i].id;
            let Some(work) = self.palettes.cloud_compare.work.as_mut().filter(|work| work.tab == tab) else { return };
            for (insert, objects) in words.filter_map(|word| word.split_once(':')) {
                let Ok(insert) = u64::from_str_radix(insert, 16) else { continue };
                work.choose(Handle::new(insert), objects.split(',').filter_map(|n| n.parse().ok()).collect());
            }
            return;
        }
        let handle = words.next().and_then(|word| u64::from_str_radix(word, 16).ok()).map(Handle::new);
        let numbers: Vec<f64> = words.filter_map(|n| n.parse().ok()).collect();
        let (Some(handle), &[x, y, z]) = (handle, numbers.as_slice()) else { return };
        let tab = self.tabs[i].id;
        let Some(data) = cloud(&self.tabs[i].scene.session.document, handle) else { return };
        let at = in_file(data, DVec3::new(x, y, z));
        if let Some(work) = self.palettes.cloud_compare.work.as_mut().filter(|work| work.tab == tab) {
            work.scanners.insert(handle, at);
            // the normals look another way now
            work.forget_answer(None);
        }
    }

    /// Keep in drawing: the legend beside the cloud, and the settings and the
    /// scanner on the cloud, in one undo step.
    fn cloud_compare_keep(&mut self, i: usize) {
        let pallet = &self.palettes.cloud_compare;
        let Some(work) = &pallet.work else { return };
        let (Some(handle), Some(outcome), Some(painted), Ok(height)) = (work.cloud, &work.outcome, &work.painted, pallet.typed.text_height()) else { return };
        let Some(design) = outcome.distances.as_ref().map(|d| d.design.kept()) else { return };
        if !pallet.colours_as_typed() || pallet.changed() || self.cloud_compare_outdated(i, work) {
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
        if pallet.typed.kept(&design, handle).is_none() {
            let said = crate::tr!("cloud-compare", "too-many-kept");
            self.command_line.push_error(&said);
            if let Some(work) = &mut self.palettes.cloud_compare.work {
                work.said = Some(said);
            }
            return;
        }
        let corners = document::entities::point_cloud_ex_corners(data);
        let right = corners.iter().map(|c| c.x).fold(f64::MIN, f64::max);
        let top = corners.iter().map(|c| c.y).fold(f64::MIN, f64::max);
        let mut entities = legend::draw(outcome, painted, &pallet.typed.names, [right + height * 2.0, top], height);
        entities.iter_mut().for_each(|e| e.common_mut().layer = LAYER_LEGEND.to_string());
        let mut align = CloudAlign::of(document.get_entity(handle).map(EntityType::common).unwrap_or(&Default::default()));
        let picked = work.scanners.get(&handle).copied();
        let typed = pallet.typed.clone();

        self.push_undo_snapshot(i, NAME);
        self.ensure_layer(i, LAYER_LEGEND);
        self.tabs[i].scene.erase_entities(&old);
        let made = self.tabs[i].scene.add_entities(entities);
        let document = &mut self.tabs[i].scene.session.document;
        let tag = XDataValue::Handle(handle);
        for h in &made {
            crate::entities::dispatch::set_entity_xdata(document, *h, APP, Some(vec![tag.clone()]));
        }
        typed.write(&design, document, handle);
        if picked.is_some() {
            align.scanner = picked;
            align.write(document, handle);
        }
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
        let design = outcome.distances.as_ref().map_or_else(String::new, |d| d.design.title());
        let proposed = default_file(self.tabs[i].current_path.as_deref(), &outcome.view.name, &design);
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
        let pallet = &self.palettes.cloud_compare;
        let Some(work) = pallet.work.as_ref().filter(|_| pallet.colours_as_typed()) else { return };
        let (Some(outcome), Some(painted)) = (&work.outcome, &work.painted) else { return };
        let Some(distances) = &outcome.distances else { return };
        let current = self.tabs[i].current_path.as_deref().and_then(Path::file_name);
        let drawing = current.map_or_else(|| self.tabs[i].tab_title.clone(), |n| n.to_string_lossy().into_owned());
        let head = Header { date: today(), drawing, outdated: self.cloud_compare_outdated(i, work), names: pallet.typed.names.clone() };
        let (text, table) = write_report(outcome, distances, painted, &head);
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
            M::Listed(insert) => {
                if let Some(work) = self.palettes.cloud_compare.work.as_mut() {
                    if let Some(list) = work.lists.get_mut(&insert) {
                        let found = list.slot.lock().unwrap_or_else(|p| p.into_inner()).take();
                        list.all = found.or(list.all.take());
                    }
                    work.follow();
                }
                return Task::none();
            }
            _ => {}
        }
        let tab = self.tabs[i].id;
        let present = match (&message, &self.palettes.cloud_compare.work) {
            (M::Class(_), Some(work)) if work.tab == tab => self.cloud_compare_read(i, work).and_then(|read| Self::cloud_compare_classes(work, &read)).unwrap_or_default(),
            _ => Classes::default(),
        };
        let pallet = &mut self.palettes.cloud_compare;
        let Some(work) = pallet.work.as_mut().filter(|work| work.tab == tab) else { return Task::none() };
        match message {
            M::Class(class) => pallet.typed.tick(class, &present.iter().map(|c| c.0).collect::<Vec<_>>()),
            M::EveryClass => pallet.typed.classes = None,
            M::NoClass => pallet.typed.classes = Some(Default::default()),
            M::ClassName(class, name) => pallet.typed.name(class, &name),
            M::Compare => return self.cloud_compare_from_window(i, false),
            M::FindNormals => return self.cloud_compare_from_window(i, true),
            M::Cloud(handle) => {
                self.cloud_compare_choose(i, handle);
                return self.cloud_compare_lists(i);
            }
            M::ByObjects(on) => {
                work.by_objects = on;
                return self.cloud_compare_lists(i);
            }
            M::File(insert) => {
                work.file = Some(insert);
                pallet.filter = Default::default();
                return self.cloud_compare_lists(i);
            }
            M::Filter(filter) => pallet.filter = filter,
            M::Object(object) => {
                let Some((file, list)) = work.file.and_then(|file| Some((file, work.lists.get(&file)?))) else { return Task::none() };
                let mut chosen = list.chosen.clone();
                if !chosen.remove(&object) {
                    chosen.insert(object);
                }
                work.choose(file, chosen);
            }
            M::Shown(on) => {
                let Some((file, list)) = work.file.and_then(|file| Some((file, work.lists.get(&file)?))) else { return Task::none() };
                let mut chosen = list.chosen.clone();
                for object in list.objects().iter().filter(|o| pallet.filter.takes(o)) {
                    if on {
                        chosen.insert(object.step_id);
                    } else {
                        chosen.remove(&object.step_id);
                    }
                }
                work.choose(file, chosen);
            }
            M::NoObjects => {
                work.picks.clear();
                work.follow();
            }
            M::PickObjects => return self.cloud_compare_pick_objects(i),
            M::Surface(handle, name) => work.surface = Some((handle, name)),
            M::Scanner => {
                let Some(handle) = work.cloud else { return Task::none() };
                let command = ScannerPick::new(NAME, PICKED, handle, self.shown_points(i, |h| h == handle));
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                return self.focus_cmd_input();
            }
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
            M::NormalsOpen => pallet.normals_open = !pallet.normals_open,
            M::Way(way) => pallet.typed.way = way,
            M::Facing => pallet.typed.facing = !pallet.typed.facing,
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
            M::Close | M::Finished(_) | M::Listed(_) | M::ReportFile(None) => {}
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
        let lists = app.cloud_compare_lists(i);
        return Some(Task::batch([lists, app.finish_dispatch(command_text)]));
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

fn start_picked(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.cloud_compare_picked(i, &command_text[PICKED.len()..]);
    // Enter repeats the command, not the point it was given.
    Some(app.finish_dispatch(NAME))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_pointcloudcompare,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_picked,
});
