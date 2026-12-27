//! POINTCLOUDADJUST in the application: the Adjust Point Clouds pallet adjusts
//! all placed point clouds together. Model space shows two views meanwhile
//! (all clouds with the pairs between them, and a slice through one pair).
//! No cloud moves until Accept, which is one undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};
use glam::DVec3;
use iced::Task;

use super::cloud_align::{cloud, color, dvec, in_drawing, in_file, known_scanner, middle, plain, vector, SLICE};
use super::conform_surface::{safe, today};
use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::entities::point_cloud_adjust::{targets_of, write_targets, CloudAdjust as Record, CloudGroup, CloudTarget};
use crate::entities::point_cloud_align::CloudAlign;
use crate::entities::point_cloud_state::CloudState;
use crate::modules::civil::cloud_adjust::group::Frame;
use crate::modules::civil::cloud_adjust::pick::{TargetPick, NAME, PICKED};
use crate::modules::civil::cloud_adjust::report::{write as write_report, Header};
use crate::modules::civil::cloud_adjust::run::{run, Job, Member, Target};
use crate::modules::civil::cloud_adjust::{propose_role, Care, Known, Role};
use crate::modules::civil::cloud_align::run::{Progress, Taken};
use crate::modules::civil::cloud_align::{Slice, SliceKind};
use crate::scene::cloud_look::CloudLook;
use crate::scene::model::point_cloud::{self, CloudView};
use crate::scene::{ChangeKind, WireModel};
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::window::cloud_adjust::{groups, listed, CloudAdjustMsg, Listed, Marks, Running, Slot, Work};
use crate::ui::window::cloud_align::{number, FIXED_COLOR, MOVING_COLOR};

/// The two views, from the left.
const ALL: usize = 0;
const PAIR: usize = 1;

/// The colour of the clouds that move, in the left view.
const PLACED_COLOR: [u8; 3] = [170, 150, 120];

/// What the drawing says of a cloud.
fn known(document: &Document, handle: Handle) -> Known {
    let Some(entity) = document.get_entity(handle) else { return Known::default() };
    let common = entity.common();
    let by_fit = CloudAlign::of(common).fit.is_some() || CloudGroup::of(common).is_some() || Record::of(common).is_some();
    Known { georeferenced: CloudState::of(common).georeferenced, placed_by_fit: by_fit }
}

/// The targets the drawing keeps.
fn known_targets(document: &Document, clouds: &[Listed]) -> Vec<(Handle, CloudTarget)> {
    let of = |handle: Handle| document.get_entity(handle).map(|e| targets_of(e.common())).unwrap_or_default();
    clouds.iter().flat_map(|c| of(c.handle).into_iter().map(|t| (c.handle, t))).collect()
}

/// The targets on clouds that take part, where they lie now.
fn targets_now(document: &Document, work: &Work) -> Vec<Target> {
    let one = |(on, t): &(Handle, CloudTarget)| {
        let at = in_drawing(cloud(document, *on)?, t.at);
        Some(Target { cloud: *on, name: t.name.clone(), at, known: DVec3::from(t.known), used: t.used })
    };
    work.targets.iter().filter(|(on, _)| work.takes(*on)).filter_map(one).collect()
}

/// The clouds that take part, as they are now, and how they hang together.
fn marks_of(document: &Document, work: &Work) -> Marks {
    let one = |h: &Handle| {
        let group = document.get_entity(*h).and_then(|e| CloudGroup::of(e.common()));
        (*h, cloud(document, *h).map_or_else(String::new, |data| format!("{data:?} {group:?}")))
    };
    work.roles.keys().filter(|h| work.takes(**h)).map(one).collect()
}

/// The body each cloud that takes part moves with: a group is one.
fn bodies(work: &Work, clouds: &[Listed]) -> Vec<(Handle, Option<usize>)> {
    let mut of_group: BTreeMap<&str, usize> = BTreeMap::new();
    let mut count = 0;
    let mut out = Vec::new();
    for c in clouds.iter().filter(|c| work.takes(c.handle)) {
        let body = (work.role(c.handle) == Role::Moves).then(|| {
            let mut new = || {
                count += 1;
                count - 1
            };
            match &c.group {
                Some(group) => *of_group.entry(&group.name).or_insert_with(new),
                None => new(),
            }
        });
        out.push((c.handle, body));
    }
    out
}

/// Where the links of a cloud start: at its scanner, or in its middle.
fn hub(document: &Document, handle: Handle) -> Option<DVec3> {
    let of_box = || middle(document::entities::point_cloud_ex_corners(cloud(document, handle)?).into_iter().map(dvec));
    known_scanner(document, handle).or_else(of_box)
}

/// The middle of the overlap of the pair on show.
fn overlap(document: &Document, work: &Work) -> Option<DVec3> {
    let outcome = work.outcome()?;
    let pair = outcome.adjusted.pairs.get(work.pair?)?;
    let there = pair.misfit.map(|m| DVec3::from(m.centre.to_array()) / work.metres);
    there.or_else(|| {
        let of = |s: usize| hub(document, outcome.job.members[s].handle);
        middle([of(pair.a), of(pair.b)].into_iter().flatten())
    })
}

/// Fills in the slice where nothing is typed: through the overlap, along the
/// line from the one cloud to the other.
fn default_slice(document: &Document, work: &mut Work) {
    let Some(through) = overlap(document, work) else { return };
    if work.slice_at.trim().is_empty() {
        work.slice_at = if work.slice == SliceKind::Plan { plain(through.z, 2) } else { "0".to_string() };
    }
    if work.slice_thick.trim().is_empty() {
        work.slice_thick = plain(SLICE / work.metres, 4);
    }
    if work.slice_bearing.trim().is_empty() {
        let ends = work.outcome().zip(work.pair).and_then(|(o, pair)| {
            let pair = &o.adjusted.pairs[pair];
            Some((hub(document, o.job.members[pair.a].handle)?, hub(document, o.job.members[pair.b].handle)?))
        });
        let along = ends.map(|(a, b)| b - a).filter(|d| d.truncate().length() > 0.0);
        work.slice_bearing = along.map_or("0".to_string(), |d| plain(d.x.atan2(d.y).to_degrees().rem_euclid(360.0), 2));
    }
}

/// Where the slice cuts, once its numbers read.
fn slice(document: &Document, work: &Work) -> Option<Slice> {
    let through = overlap(document, work)?;
    let bearing = if work.slice == SliceKind::Plan { 0.0 } else { number(&work.slice_bearing)?.to_radians() };
    let thick = number(&work.slice_thick).filter(|thick| *thick > 0.0)?;
    Some(Slice { kind: work.slice, at: number(&work.slice_at)?, thick, bearing, through })
}

/// The colour of a pair in the drawing.
fn pair_color(care: Care) -> [u8; 3] {
    match care {
        Care::Quiet => [130, 130, 130],
        Care::Good => [60, 220, 90],
        Care::Look => [255, 215, 0],
        Care::Bad => [255, 60, 50],
    }
}

/// The pairs as lines between their clouds, and the targets as crosses.
fn wires(document: &Document, work: &Work) -> Vec<WireModel> {
    let wire = |name: &str, points: Vec<DVec3>, rgb: [u8; 3]| {
        WireModel::solid_f64(name.to_string(), points.into_iter().map(|p| p.to_array()).collect(), color(rgb), false)
    };
    let mut out = Vec::new();
    if let Some(o) = work.outcome() {
        let hubs: Vec<Option<DVec3>> = o.job.members.iter().map(|m| hub(document, m.handle)).collect();
        let mut order: Vec<usize> = (0..o.adjusted.pairs.len()).collect();
        // what wants looking at lies on top
        order.sort_by_key(|p| o.pair_care(&o.adjusted.pairs[*p]));
        for p in order {
            let pair = &o.adjusted.pairs[p];
            let (Some(a), Some(b)) = (hubs[pair.a], hubs[pair.b]) else { continue };
            let rgb = pair_color(o.pair_care(pair));
            out.push(wire("cloud_adjust_pair", vec![a, b], rgb));
            if work.pair == Some(p) {
                // the pair on show is drawn double
                let side = (b - a).cross(DVec3::Z).normalize_or(DVec3::X) * 0.15 / work.metres;
                out.push(wire("cloud_adjust_pair", vec![a + side, b + side], rgb));
                out.push(wire("cloud_adjust_pair", vec![a - side, b - side], rgb));
            }
        }
    }
    let arm = 0.25 / work.metres;
    for target in targets_now(document, work) {
        for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
            out.push(wire("cloud_adjust_target", vec![target.at - axis * arm, target.at + axis * arm], [255, 255, 255]));
        }
    }
    out
}

/// Puts a cloud of the drawing where `frame` says.
fn place(document: &mut Document, handle: Handle, frame: &Frame) {
    if let Some(EntityType::Extended(extended)) = document.get_entity_mut(handle) {
        if let ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
            data.ucs_origin = vector(frame.origin);
            [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction] = frame.axes.map(vector);
        }
    }
}

/// The report proposed: beside the drawing, `<drawing> cloud adjustment.txt`.
fn default_file(current: Option<&Path>) -> PathBuf {
    let stem = current.and_then(Path::file_stem).map(|s| format!("{} ", safe(&s.to_string_lossy()))).unwrap_or_default();
    let name = format!("{stem}cloud adjustment.txt");
    current.map_or_else(|| PathBuf::from(&name), |path| path.with_file_name(&name))
}

impl OpenCADStudio {
    fn cloud_adjust_open(&mut self, i: usize) {
        self.cloud_adjust_forget_replaced();
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.command_line.push_error(&crate::tr!("cloud-adjust", "model-only"));
            return;
        }
        if listed(&self.tabs[i].scene.session.document).len() < 2 {
            self.command_line.push_error(&crate::tr!("cloud-adjust", "two-clouds"));
            return;
        }
        if self.palettes.cloud_align.show {
            // Both show their own views in place of the drawing's.
            let _ = self.update(Message::Dock(DockMsg::Close(PanelId::CloudAlign)));
        }
        let tab = self.tabs[i].id;
        if !self.palettes.cloud_adjust.work.as_ref().is_some_and(|work| work.tab == tab) {
            self.cloud_adjust_drop();
            let document = &self.tabs[i].scene.session.document;
            let clouds = listed(document);
            let mut work = Work::new(tab, self.tabs[i].document_generation, crate::entities::civil::metres_per_unit(document));
            work.targets = known_targets(document, &clouds);
            self.palettes.cloud_adjust.work = Some(work);
        }
        // A cloud attached since then takes its place in the list.
        let document = &self.tabs[i].scene.session.document;
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            for c in listed(document) {
                work.roles.entry(c.handle).or_insert_with(|| propose_role(known(document, c.handle)));
            }
        }
        self.palettes.cloud_adjust.show = true;
        self.dock_open_at_default(PanelId::CloudAdjust);
        // Now, and not after this message: the drawing's own view makes room
        // for the pallet before it is set aside.
        self.dock_keep_view();
        self.cloud_adjust_show(i, true);
    }

    /// Drops the work when its drawing was closed or another one opened in its
    /// tab.
    fn cloud_adjust_forget_replaced(&mut self) {
        let Some(work) = &self.palettes.cloud_adjust.work else { return };
        let same = |tab: &crate::app::DocumentTab| tab.id == work.tab && tab.document_generation == work.generation;
        if !self.tabs.iter().any(same) {
            self.cloud_adjust_drop();
        }
    }

    /// Ends the adjustment: its run stops and its drawing gets its own views
    /// back.
    fn cloud_adjust_drop(&mut self) {
        let Some(mut work) = self.palettes.cloud_adjust.work.take() else { return };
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

    /// The pallet was closed. Without Accept no cloud moved.
    pub(in crate::app) fn cloud_adjust_closed(&mut self) {
        self.palettes.cloud_adjust.show = false;
        self.palettes.cloud_adjust.typing = None;
        self.cloud_adjust_drop();
    }

    /// Makes the two views show what the pallet says; `frame` them too when
    /// something else is to be seen.
    fn cloud_adjust_show(&mut self, i: usize, frame: bool) {
        use iced::widget::pane_grid::{Axis, Configuration as C};
        let tab = self.tabs[i].id;
        let Some(work) = self.palettes.cloud_adjust.work.as_ref().filter(|work| work.tab == tab) else { return };
        let scene = &mut self.tabs[i].scene;
        let halves = C::Split { axis: Axis::Vertical, ratio: 0.5, a: Box::new(C::Pane(ALL)), b: Box::new(C::Pane(PAIR)) };
        let new = scene.set_views_aside(halves);
        if new {
            // Wireframe 2D draws no points.
            for tile in scene.view_state.model_tiles.borrow_mut().iter_mut() {
                tile.render_mode = document::entities::ViewportRenderMode::Wireframe3D;
            }
        }
        // Without its views (a layout, or views made anew by hand) the pallet
        // still works; there is nothing to show then.
        if scene.views_are_aside() && scene.view_state.model_tiles.borrow().len() == 2 {
            let handles: Vec<Handle> = listed(&scene.session.document).iter().map(|c| c.handle).collect();
            let all_but = |keep: &dyn Fn(Handle) -> bool| handles.iter().copied().filter(|h| !keep(*h)).collect();
            let shown = work.outcome().zip(work.pair).map(|(o, p)| {
                let pair = &o.adjusted.pairs[p];
                (o, [pair.a, pair.b])
            });
            let ends: Vec<Handle> = shown.iter().flat_map(|(o, ends)| ends.map(|s| o.job.members[s].handle)).collect();
            scene.set_hidden_clouds_of(ALL, all_but(&|h| work.takes(h)));
            // A cloud shown where it would go is not shown where it is.
            let moves = work.after && work.accepted.is_none();
            scene.set_hidden_clouds_of(PAIR, all_but(&|h| !moves && ends.contains(&h)));
            let plain = |h: &Handle| (*h, if work.role(*h) == Role::Fixed { FIXED_COLOR } else { PLACED_COLOR });
            let all = CloudLook { colors: handles.iter().map(plain).collect(), ..Default::default() };
            let cut = slice(&scene.session.document, work);
            let mut pair = CloudLook {
                colors: ends.iter().copied().zip([FIXED_COLOR, MOVING_COLOR]).collect(),
                planes: cut.map(|slice| slice.planes().to_vec()).unwrap_or_default(),
                ..Default::default()
            };
            if let Some((o, ends)) = shown.filter(|_| moves) {
                pair.moved = ends.into_iter().map(|s| (o.job.members[s].handle, o.placement(s).transform(work.metres))).collect();
            }
            scene.set_cloud_look_of(ALL, all);
            scene.set_cloud_look_of(PAIR, pair);
            if new {
                scene.frame_view(ALL, Some(DVec3::Z));
            }
            if new || frame {
                scene.frame_view(PAIR, cut.map(|slice| slice.eye()));
            }
        }
        // A command draws the marks itself while it asks.
        if self.tabs[i].active_cmd.is_none() {
            let wires = wires(&self.tabs[i].scene.session.document, work);
            self.tabs[i].scene.set_preview_wires(wires);
        }
        if new && i == self.active_tab {
            self.sync_render_mode_to_active_tile(i);
        }
    }

    /// Asks for a target of a cloud.
    fn cloud_adjust_ask_target(&mut self, i: usize, handle: Handle) -> Task<Message> {
        let Some(work) = &self.palettes.cloud_adjust.work else { return Task::none() };
        let document = &self.tabs[i].scene.session.document;
        let Some(name) = listed(document).into_iter().find(|c| c.handle == handle).map(|c| c.name) else { return Task::none() };
        let marks = wires(document, work);
        let command = TargetPick::new(handle, name, self.shown_points(i, |h| h == handle), marks);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.focus_cmd_input()
    }

    /// Takes the target a pick handed back.
    fn cloud_adjust_picked(&mut self, i: usize, rest: &str) {
        let tab = self.tabs[i].id;
        let mut words = rest.split_whitespace();
        let handle = words.next().and_then(|word| u64::from_str_radix(word, 16).ok()).map(Handle::new);
        let numbers: Vec<f64> = words.filter_map(|n| n.parse().ok()).collect();
        let (Some(cloud), &[x, y, z, e, n, h]) = (handle, numbers.as_slice()) else { return };
        let Some(work) = self.palettes.cloud_adjust.work.as_mut().filter(|work| work.tab == tab) else { return };
        let Some(data) = self::cloud(&self.tabs[i].scene.session.document, cloud) else { return };
        let free = |k: &i64| {
            let name = crate::tr!("cloud-adjust", "target-name", number = *k);
            work.targets.iter().all(|(_, t)| t.name != name)
        };
        let number = (1..).find(free).unwrap_or(1);
        let name = crate::tr!("cloud-adjust", "target-name", number = number);
        let at = in_file(data, DVec3::new(x, y, z));
        work.targets.push((cloud, CloudTarget { name, at, known: [e, n, h], used: true }));
        work.forget_answer(None);
        self.cloud_adjust_show(i, false);
    }

    /// Writes to clouds of the drawing as one undo step, before or beside the
    /// adjustment.
    fn cloud_adjust_write(&mut self, i: usize, touched: &[Handle], write: impl FnOnce(&mut Document)) -> bool {
        let locked = touched.iter().find(|h| self.tabs[i].scene.is_layer_locked(**h));
        if let Some(locked) = locked {
            let clouds = listed(&self.tabs[i].scene.session.document);
            let name = clouds.into_iter().find(|c| c.handle == *locked).map_or_else(String::new, |c| c.name);
            self.command_line.push_error(&crate::tr!("cloud-adjust", "layer-locked", name = name));
            return false;
        }
        self.push_undo_snapshot(i, NAME);
        write(&mut self.tabs[i].scene.session.document);
        let changes: Vec<(Handle, ChangeKind)> = touched.iter().map(|h| (*h, ChangeKind::Modified)).collect();
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        true
    }

    /// Links the clouds ticked, as they lie to each other now.
    fn cloud_adjust_link(&mut self, i: usize) {
        let clouds = listed(&self.tabs[i].scene.session.document);
        let Some(ticked) = self.palettes.cloud_adjust.work.as_ref().and_then(|work| work.linking.clone()) else { return };
        let taken: Vec<&Listed> = clouds.iter().filter(|c| c.group.is_none() && ticked.contains(&c.handle)).collect();
        if taken.len() < 2 {
            return;
        }
        let groups = groups(&clouds);
        let named = |k: i64| crate::tr!("cloud-adjust", "group-name", number = k);
        let name = (1..).map(named).find(|name| !groups.contains_key(name.as_str())).unwrap_or_default();
        let handles: Vec<Handle> = taken.iter().map(|c| c.handle).collect();
        let done = self.cloud_adjust_write(i, &handles, |document| {
            for c in &taken {
                CloudGroup::write(Some(&CloudGroup { name: name.clone(), place: c.frame.numbers() }), document, c.handle);
            }
        });
        if !done {
            return;
        }
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            work.linking = None;
            for h in &handles {
                if work.takes(*h) {
                    work.roles.insert(*h, Role::Moves);
                }
            }
            work.forget_answer(None);
        }
        self.command_line.push_output(&crate::tr!("cloud-adjust", "linked", count = handles.len() as i64, name = name));
    }

    /// Takes a cloud out of its group. The last one left is no group.
    fn cloud_adjust_take_out(&mut self, i: usize, handle: Handle) {
        let clouds = listed(&self.tabs[i].scene.session.document);
        let Some(out) = clouds.iter().find(|c| c.handle == handle) else { return };
        let Some(group) = &out.group else { return };
        let mut touched: Vec<Handle> = clouds.iter().filter(|c| c.group.as_ref().is_some_and(|g| g.name == group.name)).map(|c| c.handle).collect();
        if touched.len() > 2 {
            touched = vec![handle];
        }
        let done = self.cloud_adjust_write(i, &touched, |document| touched.iter().for_each(|h| CloudGroup::write(None, document, *h)));
        if done {
            if let Some(work) = &mut self.palettes.cloud_adjust.work {
                work.forget_answer(None);
            }
            self.command_line.push_output(&crate::tr!("cloud-adjust", "taken-out", name = out.name.clone()));
        }
    }

    /// Takes the other clouds of a group to where they belong beside `handle`,
    /// which was placed.
    fn cloud_adjust_bring(&mut self, i: usize, handle: Handle) {
        let document = &self.tabs[i].scene.session.document;
        let clouds = listed(document);
        let Some(leader) = clouds.iter().find(|c| c.handle == handle) else { return };
        let Some(group) = &leader.group else { return };
        let linked = Frame::from_numbers(&group.place);
        let state_of = |h: Handle| document.get_entity(h).map(|e| CloudState::of(e.common())).unwrap_or_default();
        let placed = state_of(handle);
        let grown = leader.frame.plan_scale() / linked.plan_scale();
        let mut to = Vec::new();
        for c in clouds.iter().filter(|c| c.handle != handle) {
            let Some(own) = c.group.as_ref().filter(|g| g.name == group.name) else { continue };
            let Some(frame) = Frame::from_numbers(&own.place).along(&linked, &leader.frame) else {
                self.command_line.push_error(&crate::tr!("cloud-adjust", "cannot-bring"));
                return;
            };
            // The scale it had already stays in its factor.
            let factor = state_of(c.handle).factor * frame.plan_scale() / c.frame.plan_scale();
            let factor = if grown == 1.0 && (factor - 1.0).abs() < 1e-9 { 1.0 } else { factor };
            to.push((c.handle, frame, CloudState { factor, ..placed }));
        }
        let handles: Vec<Handle> = to.iter().map(|(h, ..)| *h).collect();
        let done = self.cloud_adjust_write(i, &handles, |document| {
            for (h, frame, state) in &to {
                place(document, *h, frame);
                state.write(document, *h);
            }
        });
        if !done {
            return;
        }
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            let role = if work.role(handle) == Role::Fixed { Role::Fixed } else { Role::Moves };
            for h in handles.iter().chain([&handle]) {
                work.roles.insert(*h, role);
            }
            work.forget_answer(None);
        }
        let said = crate::tr!("cloud-adjust", "brought-along", count = handles.len() as i64, name = leader.name.clone());
        self.command_line.push_output(&said);
    }

    /// Starts the adjustment in the background.
    fn cloud_adjust_run(&mut self, i: usize) -> Task<Message> {
        let pallet = &self.palettes.cloud_adjust;
        let Some(work) = pallet.work.as_ref().filter(|work| work.running.is_none() && work.missing().is_none() && pallet.settings.in_order()) else { return Task::none() };
        let document = &self.tabs[i].scene.session.document;
        let clouds = listed(document);
        let take = |(handle, body): (Handle, Option<usize>)| {
            let data = cloud(document, handle)?;
            // The fit looks at no colour.
            let view = CloudView::of(document, data, [255; 3], None, &point_cloud::hidden(data))?;
            let frame = clouds.iter().find(|c| c.handle == handle)?.frame;
            Some(Member { handle, taken: Taken { view, scanner: known_scanner(document, handle) }, frame, body })
        };
        let members: Option<Vec<Member>> = bodies(work, &clouds).into_iter().map(take).collect();
        let Some(members) = members else {
            let said = crate::tr!("cloud-align", "file-missing");
            if let Some(work) = &mut self.palettes.cloud_adjust.work {
                work.forget_answer(Some(said));
            }
            return Task::none();
        };
        let job = Job {
            members,
            targets: targets_now(document, work),
            left_out: work.left_out.clone(),
            settings: pallet.settings.clone(),
            level_held: work.level_held,
            look_elsewhere: work.look_elsewhere,
            metres: work.metres,
        };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (progress, answer, kept) = (Arc::new(Progress::default()), Slot::default(), work.kept.clone());
        let marks = marks_of(document, work);
        let percent = Arc::clone(&progress.percent);
        let running = Running { id, progress: Arc::clone(&progress), answer: Arc::clone(&answer) };
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            work.forget_answer(None);
            work.marks = marks;
            work.running = Some(running);
        }
        self.cloud_adjust_show(i, false);
        let work = move || {
            let found = run(&job, &progress, &kept);
            *answer.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
        };
        let label = crate::t!("Adjust Point Clouds").into_owned();
        crate::app::update::background_task_with_progress(label, Some(percent), work, move |()| {
            Message::CloudAdjust(CloudAdjustMsg::Finished(id))
        })
    }

    /// The run `id` ended. An answer for clouds that changed meanwhile is
    /// thrown away.
    fn cloud_adjust_finished(&mut self, id: u64) {
        let Some(work) = self.palettes.cloud_adjust.work.as_ref() else { return };
        let Some(running) = work.running.as_ref().filter(|running| running.id == id) else { return };
        let answer = running.answer.lock().unwrap_or_else(|p| p.into_inner()).take().flatten();
        let i = self.tabs.iter().position(|tab| tab.id == work.tab);
        let same = i.is_some_and(|i| marks_of(&self.tabs[i].scene.session.document, work) == work.marks);
        let Some(work) = self.palettes.cloud_adjust.work.as_mut() else { return };
        work.running = None;
        match answer {
            _ if !same => work.forget_answer(Some(crate::tr!("cloud-adjust", "clouds-changed"))),
            None => work.forget_answer(Some(crate::tr!("cloud-align", "cancelled"))),
            Some(answer) => {
                work.answer = Some(answer);
                work.after = true;
                // what wants looking at most is on show first
                work.pair = work.outcome().and_then(|o| {
                    let pairs = &o.adjusted.pairs;
                    (0..pairs.len()).rev().max_by_key(|p| o.pair_care(&pairs[*p]))
                });
            }
        }
        if let Some(i) = i {
            self.cloud_adjust_show_pair(i);
        }
    }

    /// Shows the pair chosen, with a slice through its overlap.
    fn cloud_adjust_show_pair(&mut self, i: usize) {
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            work.slice_at.clear();
            work.slice_bearing.clear();
            default_slice(&self.tabs[i].scene.session.document, work);
        }
        self.cloud_adjust_show(i, true);
    }

    /// Accept: every cloud goes to its place, in one undo step.
    fn cloud_adjust_accept(&mut self, i: usize) {
        let Some(work) = self.palettes.cloud_adjust.work.as_ref() else { return };
        let Some(outcome) = work.acceptable().cloned() else { return };
        let document = &self.tabs[i].scene.session.document;
        let clouds = listed(document);
        let mut moved = Vec::new();
        for (k, (member, state)) in outcome.job.members.iter().zip(&outcome.adjusted.stations).enumerate() {
            // One that hangs on nothing was not adjusted.
            let Some(known) = state.accuracy.filter(|_| member.body.is_some()) else { continue };
            let [east, north, height] = known.shift;
            let accuracy = [east, north, height, known.turn[2]];
            let record = Record { moved: state.moved, turned: state.turn.norm(), accuracy, checked: state.checked };
            moved.push((member.handle, outcome.frame(k), record));
        }
        let targets: Vec<(Handle, Vec<CloudTarget>)> = clouds
            .iter()
            .filter_map(|c| {
                let kept: Vec<CloudTarget> = work.targets.iter().filter(|(on, _)| *on == c.handle).map(|(_, t)| t.clone()).collect();
                (targets_of(document.get_entity(c.handle)?.common()) != kept).then_some((c.handle, kept))
            })
            .collect();
        let touched: BTreeSet<Handle> = moved.iter().map(|(h, ..)| *h).chain(targets.iter().map(|(h, _)| *h)).collect();
        let touched: Vec<Handle> = touched.into_iter().collect();
        let done = self.cloud_adjust_write(i, &touched, |document| {
            for (handle, kept) in &targets {
                write_targets(kept, document, *handle);
            }
            for (handle, frame, record) in &moved {
                place(document, *handle, frame);
                record.write(document, *handle);
            }
        });
        if !done {
            return;
        }
        let said = crate::tr!("cloud-adjust", "accepted", count = moved.len() as i64);
        self.command_line.push_output(&said);
        let document = &self.tabs[i].scene.session.document;
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            work.marks = marks_of(document, work);
            work.accepted = Some(work.marks.clone());
            work.said = Some(said);
        }
        self.cloud_adjust_show(i, false);
    }

    /// Asks where the report goes.
    fn cloud_adjust_ask_report(&self, i: usize) -> Task<Message> {
        let proposed = default_file(self.tabs[i].current_path.as_deref());
        let ask = async move {
            let mut dialog = crate::sys::file_dialog()
                .set_title(crate::tr!("cloud-adjust", "report-title"))
                .add_filter("TXT", &["txt"])
                .set_file_name(proposed.file_name().unwrap_or_default().to_string_lossy());
            if let Some(folder) = proposed.parent().filter(|p| p.is_dir()) {
                dialog = dialog.set_directory(folder);
            }
            dialog.save_file().await.map(|handle| crate::sys::handle_path(&handle))
        };
        Task::perform(ask, |file| Message::CloudAdjust(CloudAdjustMsg::ReportFile(file)))
    }

    /// Writes the report, and the same tables as CSV beside it.
    fn cloud_adjust_report(&mut self, i: usize, file: &Path) {
        let Some(work) = self.palettes.cloud_adjust.work.as_ref() else { return };
        let Some(outcome) = work.outcome() else { return };
        let current = self.tabs[i].current_path.as_deref().and_then(Path::file_name);
        let drawing = current.map_or_else(|| self.tabs[i].tab_title.clone(), |n| n.to_string_lossy().into_owned());
        let (text, table) = write_report(outcome, &Header { date: today(), drawing, accepted: work.accepted.is_some() });
        let csv = file.with_extension("csv");
        let file = if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) { file.with_extension("txt") } else { file.to_path_buf() };
        let said = match std::fs::write(&file, text).and_then(|()| std::fs::write(&csv, table)) {
            Ok(()) => crate::tr!("cloud-adjust", "report-saved", text = file.display().to_string(), table = csv.display().to_string()),
            Err(why) => crate::tr!("cloud-adjust", "report-failed", why = why.to_string()),
        };
        self.command_line.push_output(&said);
        if let Some(work) = &mut self.palettes.cloud_adjust.work {
            work.said = Some(said);
        }
    }

    /// Everything the pallet says.
    pub(in crate::app) fn on_cloud_adjust(&mut self, message: CloudAdjustMsg) -> Task<Message> {
        use CloudAdjustMsg as M;
        self.cloud_adjust_forget_replaced();
        let i = self.active_tab;
        match message {
            M::Close => return self.update(Message::Dock(DockMsg::Close(PanelId::CloudAdjust))),
            M::Finished(id) => {
                self.cloud_adjust_finished(id);
                return Task::none();
            }
            M::SettingsOpen => {
                self.palettes.cloud_adjust.settings_open = !self.palettes.cloud_adjust.settings_open;
                return Task::none();
            }
            _ => {}
        }
        let tab = self.tabs[i].id;
        let document = &self.tabs[i].scene.session.document;
        let Some(work) = self.palettes.cloud_adjust.work.as_mut().filter(|work| work.tab == tab) else { return Task::none() };
        // An answer is only good for clouds that are still where it found
        // them: something else moved one, or Accept was undone.
        if work.answer.is_some() && marks_of(document, work) != work.marks {
            work.forget_answer(Some(crate::tr!("cloud-adjust", "clouds-changed")));
            self.cloud_adjust_show(i, true);
            return Task::none();
        }
        match message {
            M::Adjust => return self.cloud_adjust_run(i),
            M::Accept => self.cloud_adjust_accept(i),
            M::AddTarget(handle) => return self.cloud_adjust_ask_target(i, handle),
            M::Link => self.cloud_adjust_link(i),
            M::TakeOut(handle) => self.cloud_adjust_take_out(i, handle),
            M::BringAlong(handle) => self.cloud_adjust_bring(i, handle),
            M::SaveReport => return self.cloud_adjust_ask_report(i),
            M::ReportFile(Some(file)) => self.cloud_adjust_report(i, &file),
            M::Pair(p) => {
                if work.outcome().is_some_and(|o| p < o.adjusted.pairs.len()) {
                    work.pair = Some(p);
                    self.cloud_adjust_show_pair(i);
                }
                return Task::none();
            }
            M::Slice(kind) => {
                work.slice = kind;
                work.slice_at.clear();
                default_slice(document, work);
                self.cloud_adjust_show(i, true);
                return Task::none();
            }
            M::SliceBearing(typed) => {
                work.slice_bearing = typed;
                self.cloud_adjust_show(i, true);
                return Task::none();
            }
            M::Setting(setting, typed) => {
                let pallet = &mut self.palettes.cloud_adjust;
                let changed = number(&typed).is_some_and(|value| value != pallet.settings.get(setting) && pallet.settings.set(setting, value));
                pallet.typing = Some((setting, typed));
                if let Some(work) = pallet.work.as_mut().filter(|_| changed) {
                    work.forget_answer(None);
                }
            }
            M::Role(handle, role) => {
                let clouds = listed(document);
                let group = clouds.iter().find(|c| c.handle == handle).and_then(|c| c.group.clone());
                work.roles.insert(handle, role);
                // A group moves, or stays, as one piece.
                for c in clouds.iter().filter(|c| role != Role::LeftOut && c.group.is_some()) {
                    if work.takes(c.handle) && c.group.as_ref().map(|g| &g.name) == group.as_ref().map(|g| &g.name) {
                        work.roles.insert(c.handle, role);
                    }
                }
                work.forget_answer(None);
            }
            M::LinkOpen => work.linking = if work.linking.is_some() { None } else { Some(BTreeSet::new()) },
            M::LinkTick(handle) => {
                if let Some(ticked) = &mut work.linking {
                    if !ticked.remove(&handle) {
                        ticked.insert(handle);
                    }
                }
            }
            M::TargetUsed(k) => {
                if let Some((_, target)) = work.targets.get_mut(k) {
                    target.used = !target.used;
                    work.forget_answer(None);
                }
            }
            M::RemoveTarget(k) => {
                if k < work.targets.len() {
                    work.targets.remove(k);
                    work.forget_answer(None);
                }
            }
            M::Level(held) => {
                work.level_held = held;
                work.forget_answer(None);
            }
            M::LookElsewhere => {
                work.look_elsewhere = !work.look_elsewhere;
                work.forget_answer(None);
            }
            M::Cancel => {
                if work.stop() {
                    work.said = Some(crate::tr!("cloud-align", "cancelled"));
                }
            }
            M::UsePair(p) => {
                let ends = work.outcome().and_then(|o| {
                    let pair = o.adjusted.pairs.get(p)?;
                    Some((o.job.members[pair.a].handle, o.job.members[pair.b].handle))
                });
                if let Some((a, b)) = ends {
                    let pair = (a.min(b), a.max(b));
                    if !work.left_out.remove(&pair) {
                        work.left_out.insert(pair);
                    }
                }
            }
            M::Checked => work.checked = !work.checked,
            M::After(after) => work.after = after,
            M::SliceAt(typed) => work.slice_at = typed,
            M::SliceThick(typed) => work.slice_thick = typed,
            M::Close | M::Finished(_) | M::SettingsOpen | M::ReportFile(None) => {}
        }
        self.cloud_adjust_show(i, false);
        Task::none()
    }
}

fn start_pointcloudadjust(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.cloud_adjust_open(i);
    Some(app.finish_dispatch(command_text))
}

fn start_picked(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.cloud_adjust_picked(i, &command_text[PICKED.len()..]);
    // Enter repeats the command, not the target it was given.
    Some(app.finish_dispatch(NAME))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.trim().eq_ignore_ascii_case(NAME),
    start: start_pointcloudadjust,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_picked,
});
