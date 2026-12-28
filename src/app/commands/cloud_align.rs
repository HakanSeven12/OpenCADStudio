//! POINTCLOUDALIGN in the application: the Align Point Cloud pallet fits a
//! point cloud onto clouds that are placed already. Model space shows three
//! views meanwhile (the clouds that stay, the one to move, and both), and
//! nothing in the drawing changes until Accept, which is one undo step.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use document::entities::{ExtendedEntityData, PointCloudExData};
use document::{EntityType, Handle};
use glam::DVec3;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::entities::point_cloud_align::{CloudAlign as Record, CloudFit};
use crate::entities::point_cloud_state::CloudState;
use crate::modules::civil::cloud_align::pick::{AlignPick, ScannerPick, Side, NAME, PICKED};
use crate::modules::civil::cloud_align::run::{run, Answer, Job, Progress, Taken};
use crate::modules::civil::cloud_align::settings::Choices;
use crate::modules::civil::cloud_align::{propose_scale, start, Pair, Placement, ScaleFrom, Slice, SliceKind};
use crate::modules::civil::point_geodetic::combined_factor;
use crate::scene::cloud_look::CloudLook;
use crate::scene::model::point_cloud::{self, CloudView};
use crate::scene::{ChangeKind, WireModel};
use crate::ui::dock::PanelId;
use crate::ui::window::cloud_align::{number, words, CloudAlignMsg, Running, Shown, Slot, Work, FIXED_COLOR, MOVING_COLOR};

/// The three views, from the left.
const ONTO: usize = 0;
const MOVING: usize = 1;
const BOTH: usize = 2;

/// How thick the slice starts, in metres.
pub(super) const SLICE: f64 = 0.1;

/// The point cloud `handle` of a document.
pub(super) fn cloud(document: &document::Document, handle: Handle) -> Option<&PointCloudExData> {
    match document.get_entity(handle)? {
        EntityType::Extended(extended) => match &extended.data {
            ExtendedEntityData::PointCloudEx(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn dvec(v: document::types::Vector3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

pub(super) fn vector(v: DVec3) -> document::types::Vector3 {
    document::types::Vector3::new(v.x, v.y, v.z)
}

pub(super) fn axes(data: &PointCloudExData) -> [DVec3; 3] {
    [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction].map(dvec)
}

/// A point of a cloud's file, in the drawing.
pub(super) fn in_drawing(data: &PointCloudExData, p: [f64; 3]) -> DVec3 {
    axes(data).iter().zip(p).fold(dvec(data.ucs_origin), |at, (axis, v)| at + *axis * v)
}

/// A point of the drawing, in the coordinates of a cloud's file.
pub(super) fn in_file(data: &PointCloudExData, p: DVec3) -> [f64; 3] {
    let from = p - dvec(data.ucs_origin);
    axes(data).map(|axis| from.dot(axis) / axis.length_squared())
}

/// The middle of some points.
pub(super) fn middle(points: impl Iterator<Item = DVec3>) -> Option<DVec3> {
    let points: Vec<DVec3> = points.collect();
    let first = *points.first()?;
    Some(first + points.iter().map(|p| *p - first).sum::<DVec3>() / points.len() as f64)
}

/// The middle of the clouds that stay.
fn middle_of_onto(document: &document::Document, work: &Work) -> Option<DVec3> {
    let clouds = work.onto.iter().filter_map(|h| cloud(document, *h));
    middle(clouds.flat_map(document::entities::point_cloud_ex_corners).map(dvec))
}

fn fixed_picks(work: &Work) -> impl Iterator<Item = DVec3> + '_ {
    work.pairs.iter().filter_map(|pair| pair.fixed)
}

/// A number of the pallet, without the zeros nobody typed.
pub(super) fn plain(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

/// Works out the start and the scale again after the picks or the clouds
/// changed. The answer goes: it was for other input.
fn work_out(document: &document::Document, work: &mut Work) {
    work.position_scale = middle(fixed_picks(work))
        .or_else(|| middle_of_onto(document, work))
        .and_then(|at| combined_factor(document, at))
        .map(|found| found.factor());
    // The misses show before a scale is typed; Align waits for it.
    let scale = work.scale().unwrap_or(1.0);
    work.start = start(&work.pairs, scale, work.level_held, work.metres);
    if work.start.is_err() && work.shown == Shown::Start {
        work.shown = Shown::Nothing;
    }
    work.forget_answer(None);
}

/// Proposes the scale for the clouds chosen.
fn propose(document: &document::Document, work: &mut Work) {
    let state = |h: &Handle| document.get_entity(*h).map(|e| CloudState::of(e.common())).unwrap_or_default();
    let true_size = work.onto.iter().map(state).any(|state| !state.scaled);
    let system = middle_of_onto(document, work).and_then(|at| combined_factor(document, at)).is_some();
    (work.scale_from, work.scale_why) = propose_scale(state(&work.moving).factor != 1.0, true_size, system);
}

/// Where the scanner of a cloud stood, as the drawing knows it.
pub(super) fn known_scanner(document: &document::Document, handle: Handle) -> Option<DVec3> {
    let scanner = Record::of(document.get_entity(handle)?.common()).scanner?;
    Some(in_drawing(cloud(document, handle)?, scanner))
}

/// Where the slice cuts, once its numbers read.
fn slice(document: &document::Document, work: &Work) -> Option<Slice> {
    let through = middle(fixed_picks(work)).or_else(|| middle_of_onto(document, work))?;
    let bearing = if work.slice == SliceKind::Plan { 0.0 } else { number(&work.slice_bearing)?.to_radians() };
    let thick = number(&work.slice_thick).filter(|thick| *thick > 0.0)?;
    Some(Slice { kind: work.slice, at: number(&work.slice_at)?, thick, bearing, through })
}

/// Fills in the slice where nothing is typed: at the picks, along the first
/// pair of them.
fn default_slice(document: &document::Document, work: &mut Work) {
    if !work.slice_typed {
        work.slice_at.clear();
        work.slice_bearing.clear();
    }
    let through = middle(fixed_picks(work)).or_else(|| middle_of_onto(document, work));
    if work.slice_at.trim().is_empty() {
        work.slice_at = match (work.slice, through) {
            (SliceKind::Plan, Some(at)) => plain(at.z, 2),
            (SliceKind::Plan, None) => String::new(),
            _ => "0".to_string(),
        };
    }
    if work.slice_thick.trim().is_empty() {
        work.slice_thick = plain(SLICE / work.metres, 4);
    }
    if work.slice_bearing.trim().is_empty() {
        let picks: Vec<DVec3> = fixed_picks(work).take(2).collect();
        let along = picks.get(1).map(|b| *b - picks[0]).filter(|d| d.truncate().length() > 0.0);
        work.slice_bearing = along.map_or("0".to_string(), |d| plain(d.x.atan2(d.y).to_degrees().rem_euclid(360.0), 2));
    }
}

/// The place the third view shows the cloud at.
fn shown_place(work: &Work) -> Option<Placement> {
    match work.shown {
        Shown::Nothing => None,
        Shown::Start => work.start.as_ref().ok().map(|start| start.place),
        Shown::Answer => work.fitted().map(|fit| fit.place),
    }
}

pub(super) fn color(rgb: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    [r, g, b, 1.0]
}

/// The picks as crosses, and an arrow along each direction nothing holds.
fn marks(work: &Work) -> Vec<WireModel> {
    let wire = |name: &str, points: Vec<DVec3>, color| {
        WireModel::solid_f64(name.to_string(), points.into_iter().map(|p| p.to_array()).collect(), color, false)
    };
    let mut wires = Vec::new();
    let arm = 0.25 / work.metres;
    let sides = [(FIXED_COLOR, true), (MOVING_COLOR, false)];
    for pair in &work.pairs {
        for (rgb, fixed) in sides {
            let Some(at) = (if fixed { pair.fixed } else { pair.moving }) else { continue };
            for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
                wires.push(wire("cloud_align_pick", vec![at - axis * arm, at + axis * arm], color(rgb)));
            }
        }
    }
    let (Some(fit), Some(at)) = (work.fitted().filter(|_| work.shown == Shown::Answer), middle(fixed_picks(work))) else {
        return wires;
    };
    for loose in fit.loose.iter().filter(|loose| loose.slide) {
        let along = DVec3::new(loose.direction.x, loose.direction.y, loose.direction.z).normalize_or(DVec3::Y);
        let side = if along.z.abs() > 0.9 { DVec3::X } else { along.cross(DVec3::Z).normalize_or(DVec3::X) };
        let half = along * 3.0 / work.metres;
        for (tip, back) in [(at + half, -half), (at - half, half)] {
            let barb = |turn: f64| tip + back * 0.25 + side * turn * 0.5 / work.metres;
            wires.push(wire("cloud_align_loose", vec![at, tip, barb(1.0), tip, barb(-1.0)], [1.0, 0.8, 0.0, 1.0]));
        }
    }
    wires
}

impl OpenCADStudio {
    /// Opens the pallet for the cloud named, selected, or first still to be
    /// placed.
    fn cloud_align_open(&mut self, i: usize, named: Option<Handle>) {
        self.cloud_align_forget_replaced();
        if self.palettes.cloud_adjust.show {
            // Both show their own views in place of the drawing's.
            let _ = self.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::CloudAdjust)));
        }
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.command_line.push_error(&crate::tr!("cloud-align", "model-only"));
            return;
        }
        let selected = self.tabs[i].scene.selected_handles_in_order();
        let document = &self.tabs[i].scene.session.document;
        let clouds = crate::ui::window::cloud_align::listed(document);
        let is_cloud = |h: &Handle| clouds.iter().any(|c| c.handle == *h);
        if clouds.len() < 2 {
            self.command_line.push_error(&crate::tr!("cloud-align", "two-clouds"));
            return;
        }
        let selected = selected.into_iter().find(is_cloud);
        let tab = self.tabs[i].id;
        let open = self.palettes.cloud_align.work.as_ref().filter(|work| work.tab == tab && is_cloud(&work.moving)).map(|work| work.moving);
        let Some(moving) = named.filter(is_cloud).or(selected).or(open).or_else(|| clouds.iter().find(|c| !c.georeferenced).map(|c| c.handle)) else {
            self.command_line.push_error(&crate::tr!("cloud-align", "none-floating"));
            return;
        };
        if open != Some(moving) {
            let onto = clouds.iter().filter(|c| c.georeferenced && c.handle != moving).map(|c| c.handle).collect();
            let mut work = Work::new(tab, crate::entities::civil::metres_per_unit(document), moving, onto);
            work.scanners = clouds.iter().filter_map(|c| Some((c.handle, known_scanner(document, c.handle)?))).collect();
            work.generation = self.tabs[i].document_generation;
            propose(document, &mut work);
            work_out(document, &mut work);
            default_slice(document, &mut work);
            self.cloud_align_drop();
            self.palettes.cloud_align.work = Some(work);
        }
        self.palettes.cloud_align.show = true;
        self.dock_open_at_default(PanelId::CloudAlign);
        // Now, and not after this message: the drawing's own view makes room
        // for the pallet before it is set aside, as it takes it back when the
        // pallet closes, and the three views are framed in what is left.
        self.dock_keep_view();
        self.cloud_align_show(i, true);
    }

    /// Drops the work when its drawing was closed or another one opened in its
    /// tab: the handles are no longer those of its clouds.
    fn cloud_align_forget_replaced(&mut self) {
        let Some(work) = &self.palettes.cloud_align.work else { return };
        let same = |tab: &crate::app::DocumentTab| tab.id == work.tab && tab.document_generation == work.generation;
        if !self.tabs.iter().any(same) {
            self.cloud_align_drop();
        }
    }

    /// Ends what is being aligned: its run stops and its drawing gets its own
    /// views back.
    fn cloud_align_drop(&mut self) {
        let Some(mut work) = self.palettes.cloud_align.work.take() else { return };
        work.stop();
        let Some(i) = self.tabs.iter().position(|tab| tab.id == work.tab) else { return };
        if self.tabs[i].active_cmd.as_ref().is_some_and(|cmd| cmd.name() == NAME) {
            self.tabs[i].active_cmd = None;
        }
        self.tabs[i].scene.clear_preview_wire();
        if self.tabs[i].scene.bring_views_back() && i == self.active_tab {
            self.sync_render_mode_to_active_tile(i);
        }
    }

    /// The pallet was closed. Without Accept nothing in the drawing changed.
    pub(in crate::app) fn cloud_align_closed(&mut self) {
        self.palettes.cloud_align.show = false;
        self.palettes.cloud_align.typing = None;
        self.cloud_align_drop();
    }

    /// Makes the three views show what the pallet says; `frame` them too when
    /// other clouds or another slice are to be seen.
    fn cloud_align_show(&mut self, i: usize, frame: bool) {
        use iced::widget::pane_grid::{Axis, Configuration as C};
        let tab = self.tabs[i].id;
        let Some(work) = self.palettes.cloud_align.work.as_mut().filter(|work| work.tab == tab) else { return };
        let scene = &mut self.tabs[i].scene;
        let split = |ratio, a, b| C::Split { axis: Axis::Vertical, ratio, a: Box::new(a), b: Box::new(b) };
        let thirds = split(1.0 / 3.0, C::Pane(ONTO), split(0.5, C::Pane(MOVING), C::Pane(BOTH)));
        let new = scene.set_views_aside(thirds);
        if new {
            // Wireframe 2D draws no points.
            for tile in scene.view_state.model_tiles.borrow_mut().iter_mut() {
                tile.render_mode = document::entities::ViewportRenderMode::Wireframe3D;
            }
        }
        // Without its three views (a layout, or views made anew by hand) the
        // pallet still works; there is nothing to show then.
        if scene.views_are_aside() && scene.view_state.model_tiles.borrow().len() == 3 {
            let clouds = crate::ui::window::cloud_align::listed(&scene.session.document);
            let all_but = |keep: &dyn Fn(Handle) -> bool| clouds.iter().map(|c| c.handle).filter(|h| !keep(*h)).collect();
            let onto = |h: Handle| work.onto.contains(&h);
            scene.set_hidden_clouds_of(ONTO, all_but(&onto));
            scene.set_hidden_clouds_of(MOVING, all_but(&|h| h == work.moving));
            scene.set_hidden_clouds_of(BOTH, all_but(&onto));
            let blue = work.onto.iter().map(|h| (*h, FIXED_COLOR));
            let red = std::iter::once((work.moving, MOVING_COLOR));
            let colored = !work.scan_colors;
            let look = |colors: std::collections::BTreeMap<Handle, [u8; 3]>| CloudLook {
                colors: if colored { colors } else { Default::default() },
                ..Default::default()
            };
            let cut = slice(&scene.session.document, work);
            let mut both = look(blue.clone().chain(red.clone()).collect());
            both.moved = shown_place(work).map(|place| (work.moving, place.transform(work.metres))).into_iter().collect();
            both.planes = cut.map(|slice| slice.planes().to_vec()).unwrap_or_default();
            scene.set_cloud_look_of(ONTO, look(blue.collect()));
            scene.set_cloud_look_of(MOVING, look(red.collect()));
            scene.set_cloud_look_of(BOTH, both);
            if new || frame {
                scene.frame_view(ONTO, None);
                scene.frame_view(MOVING, None);
                scene.frame_view(BOTH, cut.map(|slice| slice.eye()));
            }
        }
        // A command draws the marks itself while it asks.
        if self.tabs[i].active_cmd.is_none() {
            let wires = marks(work);
            self.tabs[i].scene.set_preview_wires(wires);
        }
        if new && i == self.active_tab {
            self.sync_render_mode_to_active_tile(i);
        }
    }

    /// Asks for the next point: the other half of the last pair, or a new
    /// one.
    fn cloud_align_pick(&mut self, i: usize) {
        let tab = self.tabs[i].id;
        let Some(work) = self.palettes.cloud_align.work.as_ref().filter(|work| work.tab == tab) else { return };
        if work.onto.is_empty() {
            self.command_line.push_error(&crate::tr!("cloud-align", "tick-onto"));
            return;
        }
        let half = work.pairs.iter().position(|pair| pair.moving.is_none());
        let (side, number) = half.map_or((Side::Fixed, work.pairs.len() + 1), |k| (Side::Moving, k + 1));
        let clouds = match side {
            Side::Fixed => self.shown_points(i, |h| work.onto.contains(&h)),
            Side::Moving => self.shown_points(i, |h| h == work.moving),
        };
        self.cloud_align_ask(i, Box::new(AlignPick::new(side, number, clouds, marks(work))));
    }

    fn cloud_align_ask(&mut self, i: usize, command: Box<dyn CadCommand>) {
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(command);
    }

    /// Takes what a pick handed back.
    fn cloud_align_picked(&mut self, i: usize, rest: &str) {
        let tab = self.tabs[i].id;
        let words: Vec<&str> = rest.split_whitespace().collect();
        let (what, numbers) = match words.as_slice() {
            ["scanner", handle, numbers @ ..] => (u64::from_str_radix(handle, 16).ok().map(Handle::new), numbers),
            [_, numbers @ ..] => (None, numbers),
            [] => return,
        };
        let numbers: Vec<f64> = numbers.iter().filter_map(|n| n.parse().ok()).collect();
        let (&[x, y, z], Some(work)) = (numbers.as_slice(), self.palettes.cloud_align.work.as_mut().filter(|work| work.tab == tab)) else {
            return;
        };
        let at = DVec3::new(x, y, z);
        if let Some(handle) = what {
            work.scanners.insert(handle, at);
            work.forget_answer(None);
            return self.cloud_align_show(i, false);
        }
        let fixed = words[0] == "fixed";
        // A point in another view would be one of a cloud that is not shown
        // there.
        let scene = &self.tabs[i].scene;
        let view = scene.view_state.active_model_tile.get();
        if scene.views_are_aside() && scene.view_state.model_tiles.borrow().len() == 3 && view != if fixed { ONTO } else { MOVING } {
            let wants = if fixed { crate::tr!("cloud-align", "pick-left") } else { crate::tr!("cloud-align", "pick-middle") };
            self.command_line.push_error(&wants);
            return self.cloud_align_pick(i);
        }
        if fixed {
            work.pairs.push(Pair { fixed: Some(at), moving: None });
        } else if let Some(pair) = work.pairs.iter_mut().find(|pair| pair.moving.is_none()) {
            pair.moving = Some(at);
        }
        work_out(&self.tabs[i].scene.session.document, work);
        default_slice(&self.tabs[i].scene.session.document, work);
        self.cloud_align_show(i, false);
        self.cloud_align_pick(i);
    }

    /// The clouds that take part, as they are now.
    fn cloud_align_marks(&self, i: usize, work: &Work) -> Vec<(Handle, String)> {
        let document = &self.tabs[i].scene.session.document;
        let taking = std::iter::once(&work.moving).chain(&work.onto);
        taking.map(|h| (*h, cloud(document, *h).map_or_else(String::new, |data| format!("{data:?}")))).collect()
    }

    /// Starts the fit in the background.
    fn cloud_align_run(&mut self, i: usize) -> Task<Message> {
        let tab = self.tabs[i].id;
        let pallet = &self.palettes.cloud_align;
        let Some(work) = pallet.work.as_ref().filter(|work| work.tab == tab && work.running.is_none()) else { return Task::none() };
        let (Ok(start), Some(scale), false, true) = (&work.start, work.scale(), work.onto.is_empty(), pallet.settings.in_order()) else { return Task::none() };
        let document = &self.tabs[i].scene.session.document;
        let take = |handle: Handle| {
            let data = cloud(document, handle)?;
            // The fit looks at no colour.
            let view = CloudView::of(document, data, [255; 3], None, &point_cloud::hidden(data))?;
            Some(Taken { view, scanner: work.scanners.get(&handle).copied() })
        };
        let onto: Option<Vec<Taken>> = work.onto.iter().map(|h| take(*h)).collect();
        let (Some(moving), Some(onto)) = (take(work.moving), onto) else {
            let said = crate::tr!("cloud-align", "file-missing");
            if let Some(work) = &mut self.palettes.cloud_align.work {
                work.forget_answer(Some(said));
            }
            return Task::none();
        };
        let job = Job {
            moving,
            onto,
            start: start.place,
            settings: pallet.settings.clone(),
            choices: Choices { scale, level_held: work.level_held, nothing_moved: work.nothing_moved },
            metres: work.metres,
        };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (progress, answer, kept) = (Arc::new(Progress::default()), Slot::default(), work.kept.clone());
        let marks = self.cloud_align_marks(i, work);
        let percent = Arc::clone(&progress.percent);
        let running = Running { id, progress: Arc::clone(&progress), answer: Arc::clone(&answer) };
        if let Some(work) = &mut self.palettes.cloud_align.work {
            work.forget_answer(None);
            work.marks = marks;
            work.running = Some(running);
        }
        self.cloud_align_show(i, false);
        let work = move || {
            let found = run(&job, &progress, &kept);
            *answer.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
        };
        let label = crate::t!("Align Point Cloud").into_owned();
        crate::app::update::background_task_with_progress(label, Some(percent), work, move |()| {
            Message::CloudAlign(CloudAlignMsg::Finished(id))
        })
    }

    /// The run `id` ended. An answer for clouds that changed meanwhile is
    /// thrown away.
    fn cloud_align_finished(&mut self, id: u64) {
        let Some(work) = self.palettes.cloud_align.work.as_ref() else { return };
        let Some(running) = work.running.as_ref().filter(|running| running.id == id) else { return };
        let answer = running.answer.lock().unwrap_or_else(|p| p.into_inner()).take().flatten();
        let i = self.tabs.iter().position(|tab| tab.id == work.tab);
        let same = i.is_some_and(|i| self.cloud_align_marks(i, work) == work.marks);
        let Some(work) = self.palettes.cloud_align.work.as_mut() else { return };
        work.running = None;
        match answer {
            _ if !same => work.forget_answer(Some(crate::tr!("cloud-align", "clouds-changed"))),
            None => work.forget_answer(Some(crate::tr!("cloud-align", "cancelled"))),
            Some(answer) => {
                work.answer = Some(answer);
                // A place that was not chosen is not shown as one.
                work.shown = if work.fitted().is_some() { Shown::Answer } else { Shown::Nothing };
            }
        }
        if let Some(i) = i {
            self.cloud_align_show(i, false);
        }
    }

    /// Accept: the cloud goes to its place, in one undo step.
    fn cloud_align_accept(&mut self, i: usize) -> Task<Message> {
        let tab = self.tabs[i].id;
        let Some(work) = self.palettes.cloud_align.work.as_ref().filter(|work| work.tab == tab) else { return Task::none() };
        let Some(fit) = work.acceptable() else { return Task::none() };
        if self.cloud_align_marks(i, work) != work.marks {
            let said = crate::tr!("cloud-align", "clouds-changed");
            if let Some(work) = &mut self.palettes.cloud_align.work {
                work.forget_answer(Some(said));
            }
            self.cloud_align_show(i, false);
            return Task::none();
        }
        if self.tabs[i].scene.is_layer_locked(work.moving) {
            self.command_line.push_error(&crate::tr!("cloud-align", "layer-locked"));
            return Task::none();
        }
        let document = &self.tabs[i].scene.session.document;
        let (Some(entity), Some(data)) = (document.get_entity(work.moving), cloud(document, work.moving)) else { return Task::none() };
        let (place, metres, moving) = (fit.place, work.metres, work.moving);
        let origin = place.drawing_point(dvec(data.ucs_origin), metres);
        let turned = axes(data).map(|axis| place.direction(axis));
        // A cloud scaled before keeps its factor.
        let before = CloudState::of(entity.common());
        let scaled_before = before.scaled && before.factor != 1.0;
        let factor = if scaled_before { before.factor * place.scale } else { place.scale };
        let state = match work.scale_from {
            ScaleFrom::AsItIs => CloudState { georeferenced: true, scaled: scaled_before, ..before },
            ScaleFrom::Typed => CloudState { georeferenced: true, scaled: true, factor, height: None },
            ScaleFrom::Position => {
                let height = middle(fixed_picks(work)).map(|at| at.z);
                CloudState { georeferenced: true, scaled: true, factor, height }
            }
        };
        let clouds = crate::ui::window::cloud_align::listed(document);
        let name = |h: Handle| clouds.iter().find(|c| c.handle == h).map_or_else(String::new, |c| c.name.clone());
        // Where the scanners stood goes into the coordinates of the files,
        // which no later move of a cloud changes.
        let mut records: Vec<(Handle, Record)> = Vec::new();
        for h in std::iter::once(&moving).chain(&work.onto) {
            let (Some(entity), Some(data)) = (document.get_entity(*h), cloud(document, *h)) else { continue };
            let before = Record::of(entity.common());
            let scanner = work.scanners.get(h).map(|at| in_file(data, *at));
            let fit = if *h == moving {
                Some(CloudFit { rms: fit.rms, overlap: fit.overlap, by_hand: work.by_hand(), onto: work.onto.iter().map(|h| name(*h)).collect() })
            } else {
                before.fit.clone()
            };
            let known = known_scanner(document, *h);
            if *h == moving || known != work.scanners.get(h).copied() {
                records.push((*h, Record { scanner, fit }));
            }
        }
        let said = crate::tr!("cloud-align", "placed", name = name(moving), quality = words::quality_text(fit));
        self.push_undo_snapshot(i, NAME);
        let document = &mut self.tabs[i].scene.session.document;
        if let Some(EntityType::Extended(extended)) = document.get_entity_mut(moving) {
            if let ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
                data.ucs_origin = vector(origin);
                [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction] = turned.map(vector);
            }
        }
        state.write(document, moving);
        let changes: Vec<(Handle, ChangeKind)> = records.iter().map(|(h, _)| (*h, ChangeKind::Modified)).collect();
        for (handle, record) in &records {
            record.write(document, *handle);
        }
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(&said);
        self.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::CloudAlign)))
    }

    /// Everything the pallet says.
    pub(in crate::app) fn on_cloud_align(&mut self, message: CloudAlignMsg) -> Task<Message> {
        use CloudAlignMsg as M;
        self.cloud_align_forget_replaced();
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        match message {
            M::Close => return self.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::CloudAlign))),
            M::Finished(id) => {
                self.cloud_align_finished(id);
                return Task::none();
            }
            M::SettingsOpen => {
                self.palettes.cloud_align.settings_open = !self.palettes.cloud_align.settings_open;
                return Task::none();
            }
            M::Setting(setting, typed) => {
                let pallet = &mut self.palettes.cloud_align;
                let before = pallet.settings.clone();
                if let Some(value) = number(&typed) {
                    pallet.settings.set(setting, value);
                }
                pallet.typing = Some((setting, typed));
                if before != pallet.settings {
                    if let Some(work) = &mut pallet.work {
                        work.forget_answer(None);
                    }
                }
                self.cloud_align_show(i, false);
                return Task::none();
            }
            M::Align => return self.cloud_align_run(i),
            M::Accept => return self.cloud_align_accept(i),
            M::Pick | M::NoneOfThese => {
                if message == M::NoneOfThese {
                    if let Some(work) = &mut self.palettes.cloud_align.work {
                        work.forget_answer(None);
                    }
                }
                self.cloud_align_show(i, false);
                self.cloud_align_pick(i);
                return self.focus_cmd_input();
            }
            M::Scanner(handle) => {
                let clouds = self.shown_points(i, |h| h == handle);
                self.cloud_align_ask(i, Box::new(ScannerPick::new(NAME, PICKED, handle, clouds)));
                return self.focus_cmd_input();
            }
            M::Move(handle) => {
                if self.palettes.cloud_align.work.as_ref().is_some_and(|work| work.moving != handle) {
                    self.cloud_align_open(i, Some(handle));
                }
                return Task::none();
            }
            _ => {}
        }
        let document = &self.tabs[i].scene.session.document;
        let Some(work) = self.palettes.cloud_align.work.as_mut().filter(|work| work.tab == tab) else { return Task::none() };
        let mut frame = false;
        match message {
            M::Onto(handle) => {
                if !work.onto.remove(&handle) {
                    work.onto.insert(handle);
                }
                propose(document, work);
                work_out(document, work);
                frame = true;
            }
            M::Remove(k) => {
                if k < work.pairs.len() {
                    work.pairs.remove(k);
                }
                work_out(document, work);
                // The prompt that waits may number another pair now.
                if self.tabs[i].active_cmd.as_ref().is_some_and(|cmd| cmd.name() == NAME) {
                    self.cloud_align_pick(i);
                }
            }
            M::ShowStart => work.shown = if work.shown == Shown::Start { Shown::Nothing } else { Shown::Start },
            M::Scale(from) => {
                work.scale_from = from;
                work_out(document, work);
            }
            M::ScaleText(typed) => {
                work.typed_scale = typed;
                work.scale_from = ScaleFrom::Typed;
                work_out(document, work);
            }
            M::Level(held) => {
                work.level_held = held;
                work_out(document, work);
            }
            M::NoScanner(handle) => {
                work.scanners.remove(&handle);
                work.forget_answer(None);
            }
            M::NothingMoved => {
                work.nothing_moved = !work.nothing_moved;
                work.forget_answer(None);
            }
            M::Cancel => {
                if work.stop() {
                    work.said = Some(crate::tr!("cloud-align", "cancelled"));
                }
            }
            M::Choose(k) => {
                if matches!(&work.answer, Some(Answer::Places { places, .. }) if k < places.len()) {
                    // Another place has other loose directions to check.
                    work.checked = work.checked && work.chosen == Some(k);
                    work.chosen = Some(k);
                    work.shown = Shown::Answer;
                }
            }
            M::Checked => work.checked = !work.checked,
            M::Slice(kind) => {
                work.slice = kind;
                work.slice_at.clear();
                default_slice(document, work);
                frame = true;
            }
            M::SliceAt(typed) => {
                work.slice_at = typed;
                work.slice_typed = true;
            }
            M::SliceThick(typed) => work.slice_thick = typed,
            M::SliceBearing(typed) => {
                work.slice_bearing = typed;
                work.slice_typed = true;
                frame = true;
            }
            M::Colors => work.scan_colors = !work.scan_colors,
            _ => {}
        }
        self.cloud_align_show(i, frame);
        Task::none()
    }
}

/// `POINTCLOUDALIGN`, or with the handle of the cloud to move.
fn start_pointcloudalign(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let word = command_text.split_whitespace().nth(1);
    let named = word.and_then(|word| u64::from_str_radix(word, 16).ok()).map(Handle::new);
    app.cloud_align_open(i, named);
    Some(app.finish_dispatch(command_text))
}

fn start_picked(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.cloud_align_picked(i, &command_text[PICKED.len()..]);
    // Enter repeats the command, not the point it was given.
    Some(app.finish_dispatch(NAME))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_pointcloudalign,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_picked,
});
