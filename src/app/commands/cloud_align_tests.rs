//! The Align Point Cloud window in the application: its three views, the
//! picks, the four answers, Accept as one undo step, and what a save keeps.
//! Every scan is made up.

use super::las_attach_tests::{attach, history, run};
use super::test_support::new_app;
use super::*;
use crate::entities::point_cloud_align::CloudAlign as Record;
use crate::entities::point_cloud_state::CloudState;
use crate::modules::civil::cloud_align::pick::PICKED;
use crate::modules::civil::cloud_align::run::Answer;
use crate::modules::civil::cloud_align::settings::Setting;
use crate::modules::civil::cloud_align::test_scans::{away, bridge, cutting, file, seen, street, Scan, Scene, AT};
use crate::modules::civil::cloud_align::{ScaleFrom, ScaleWhy, SliceKind};
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::window::cloud_align::{CloudAlignMsg as M, Shown, Work};
use document::entities::{ExtendedEntityData, PointCloudExData};
use glam::DVec3;

const CORNERS: [DVec3; 3] = [DVec3::new(-7.5, -5.0, 5.0), DVec3::new(7.5, 11.0, 6.0), DVec3::new(5.3, 8.0, 8.0)];
const SCANNERS: [DVec3; 2] = [DVec3::new(0.5, -6.0, 1.6), DVec3::new(-0.8, 3.0, 1.7)];

struct Site {
    app: OpenCADStudio,
    fixed: Handle,
    moving: Handle,
    /// The plan scale of the drawing.
    scale: f64,
}

/// Where a spot of the scene lies in the drawing.
fn grid(p: DVec3, scale: f64) -> DVec3 {
    AT + DVec3::new(p.x * scale, p.y * scale, p.z)
}

fn point_cloud(document: &document::Document, handle: Handle) -> &PointCloudExData {
    match document.get_entity(handle) {
        Some(document::EntityType::Extended(extended)) => match &extended.data {
            ExtendedEntityData::PointCloudEx(data) => data,
            _ => panic!("no point cloud"),
        },
        _ => panic!("nothing there"),
    }
}

impl Site {
    /// A drawing with a scan of the scene in its place and another one that is
    /// still to be placed.
    fn new(tag: &str, scene: Scene, step: f64, range: f64, scale: f64) -> Self {
        let mut app = new_app();
        app.tabs[app.active_tab].scene.session.document.header.insertion_units = 6;
        let look = |k: usize| seen(&scene, &Scan { at: SCANNERS[k], step, up: 70.0, range, seed: 5 + k as u64 * 8 });
        let fixed: Vec<DVec3> = look(0).into_iter().map(|p| grid(p, scale)).collect();
        let moving: Vec<DVec3> = look(1).into_iter().map(away).collect();
        attach(&mut app, "-POINTCLOUDATTACH", &file(&format!("{tag}-stays"), &fixed));
        attach(&mut app, "-POINTCLOUDATTACH", &file(&format!("{tag}-moves"), &moving));
        let clouds = crate::ui::window::cloud_align::listed(&app.tabs[app.active_tab].scene.session.document);
        let of = |end: &str| clouds.iter().find(|c| c.name.ends_with(end)).expect(end).handle;
        let (fixed, moving) = (of("stays"), of("moves"));
        let i = app.active_tab;
        CloudState { georeferenced: false, scaled: false, ..Default::default() }.write(&mut app.tabs[i].scene.session.document, moving);
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1200.0, 600.0);
        run(&mut app, "ZOOM E");
        Self { app, fixed, moving, scale }
    }

    fn street(tag: &str) -> Self {
        Self::new(tag, street(), 0.8, 40.0, 1.0)
    }

    fn say(&mut self, message: M) {
        let task = self.app.update(Message::CloudAlign(message));
        self.app.drive_headless_task(task).expect("the window");
    }

    fn work(&self) -> &Work {
        self.app.palettes.cloud_align.work.as_ref().unwrap_or_else(|| panic!("no window: {}", history(&self.app)))
    }

    fn scene(&self) -> &crate::scene::Scene {
        &self.app.tabs[self.app.active_tab].scene
    }

    fn data(&self) -> &PointCloudExData {
        point_cloud(&self.scene().session.document, self.moving)
    }

    /// A point picked in the view it belongs to.
    fn pick(&mut self, word: &str, view: usize, p: DVec3) {
        self.app.focus_model_pane(view);
        run(&mut self.app, &format!("{PICKED} {word} {} {} {}", p.x, p.y, p.z));
    }

    /// The window opened, three pairs picked some centimetres out, and where
    /// the scanners stood.
    fn picked(&mut self) {
        run(&mut self.app, "POINTCLOUDALIGN");
        let out = [DVec3::new(0.05, -0.04, 0.03), DVec3::new(-0.05, 0.04, -0.02), DVec3::new(0.01, 0.06, 0.03)];
        for (corner, out) in CORNERS.into_iter().zip(out) {
            self.pick("fixed", 0, grid(corner, self.scale) + out);
            self.pick("moving", 1, away(corner));
        }
        self.app.tabs[self.app.active_tab].active_cmd = None;
        for (handle, at) in [(self.fixed, grid(SCANNERS[0], self.scale)), (self.moving, away(SCANNERS[1]))] {
            run(&mut self.app, &format!("{PICKED} scanner {:X} {} {} {}", handle.value(), at.x, at.y, at.z));
        }
        self.say(M::ScaleText(self.scale.to_string()));
    }

    /// How far the cloud lies from where it belongs.
    fn off(&self) -> f64 {
        let data = self.data();
        let v = |v: document::types::Vector3| DVec3::new(v.x, v.y, v.z);
        let at = |p: DVec3| {
            v(data.ucs_origin) + v(data.ucs_x_direction) * p.x + v(data.ucs_y_direction) * p.y + v(data.ucs_z_direction) * p.z
        };
        CORNERS.into_iter().map(|c| (at(away(c)) - grid(c, self.scale)).length()).fold(0.0, f64::max)
    }

    /// The clouds the view draws, and the middle of the points of each.
    fn drawn(&self, tile: usize) -> Vec<(Handle, [u8; 3])> {
        let scene = self.scene();
        let look = scene.cloud_look_of(tile);
        let set = scene.point_clouds_for_viewport(
            scene.model_space_block_handle(),
            &Default::default(),
            false,
            tile as u64,
            &scene.hidden_clouds_of(tile),
            &look,
            None,
        );
        let color = |cloud: &crate::scene::model::point_cloud::PlacedCloud| {
            let [r, g, b, _] = cloud.instances[0].color;
            [r, g, b]
        };
        set.entities.iter().copied().zip(set.clouds.iter().map(|c| color(c))).collect()
    }
}

const BLUE: [u8; 3] = crate::ui::window::cloud_align::FIXED_COLOR;
const RED: [u8; 3] = crate::ui::window::cloud_align::MOVING_COLOR;

#[test]
fn the_window_shows_three_views_and_gives_the_old_ones_back() {
    let mut site = Site::street("views");
    let camera = site.scene().view_state.camera.borrow().target;
    let before = format!("{:?}", site.data());
    run(&mut site.app, "POINTCLOUDALIGN");
    let (fixed, moving) = (site.fixed, site.moving);
    assert_eq!((site.work().moving, site.work().onto.iter().copied().collect::<Vec<_>>()), (moving, vec![fixed]));
    assert_eq!(site.scene().view_state.model_tiles.borrow().len(), 3);
    assert_eq!(site.drawn(0), [(fixed, BLUE)]);
    assert_eq!(site.drawn(1), [(moving, RED)]);
    assert_eq!(site.drawn(2), [(fixed, BLUE)]);
    site.say(M::Colors);
    assert_ne!(site.drawn(0)[0].1, BLUE);
    // a save writes the views of the drawing, not those of the window
    let i = site.app.active_tab;
    site.app.tabs[i].scene.sync_camera_to_document();
    let saved = site.scene().session.document.vports.iter().filter(|v| v.name.eq_ignore_ascii_case("*Active")).count();
    assert_eq!(saved, 1);
    assert_eq!(site.scene().view_state.model_tiles.borrow().len(), 3);
    site.say(M::Close);
    assert!(site.app.palettes.cloud_align.work.is_none() && !site.app.palettes.cloud_align.show);
    assert_eq!(site.scene().view_state.model_tiles.borrow().len(), 1);
    // moved aside for the docked pallet and back again
    let back = site.scene().view_state.camera.borrow().target;
    assert!((back - camera).length() < 1e-6, "{back} {camera}");
    assert_eq!(site.drawn(0).len(), 2);
    assert_eq!(format!("{:?}", site.data()), before);
}

#[test]
fn a_layout_and_back_brings_the_views_of_the_drawing() {
    let mut site = Site::street("layout");
    run(&mut site.app, "POINTCLOUDALIGN");
    run(&mut site.app, "LAYOUT S Layout1");
    assert_ne!(site.scene().session.current_layout, "Model", "{}", history(&site.app));
    site.say(M::Close);
    run(&mut site.app, "LAYOUT S Model");
    assert_eq!(site.scene().session.current_layout, "Model");
    assert_eq!(site.scene().view_state.model_tiles.borrow().len(), 1);
    assert_eq!(site.drawn(0).len(), 2);
}

#[test]
fn a_point_counts_only_in_the_view_it_is_asked_in() {
    let mut site = Site::street("wrong-view");
    run(&mut site.app, "POINTCLOUDALIGN");
    site.pick("fixed", 2, grid(CORNERS[0], 1.0));
    assert!(site.work().pairs.is_empty());
    assert!(site.app.tabs[site.app.active_tab].active_cmd.is_some(), "it asks again");
    site.pick("fixed", 0, grid(CORNERS[0], 1.0));
    site.pick("moving", 1, away(CORNERS[0]));
    assert_eq!(site.work().pairs.len(), 1);
    assert!(site.work().start.is_err());
    // Enter later repeats the command, not the point
    assert_eq!(site.app.tabs[site.app.active_tab].last_cmd.as_deref(), Some("POINTCLOUDALIGN"));
    // the way back is one press
    site.say(M::Remove(0));
    assert!(site.work().pairs.is_empty());
}

#[test]
fn a_street_is_placed_in_one_undo_step() {
    let mut site = Site::new("accept", street(), 0.8, 40.0, 0.9996);
    site.picked();
    assert_eq!(site.work().scale_why, ScaleWhy::NoSystem);
    assert!(site.work().start.as_ref().expect("a start").misses.iter().all(|m| m.unwrap() < 0.12));
    // the start is only shown
    let before = format!("{:?}", site.data());
    site.say(M::ShowStart);
    assert_eq!(site.drawn(2).len(), 2);
    assert_eq!(format!("{:?}", site.data()), before);
    // nothing to accept yet
    site.say(M::Accept);
    assert_eq!(format!("{:?}", site.data()), before);
    site.say(M::Align);
    assert!(matches!(site.work().answer, Some(Answer::Fits { .. })), "{:?} {:?}", site.work().answer, site.work().said);
    assert_eq!(site.work().shown, Shown::Answer);
    assert_eq!(format!("{:?}", site.data()), before);
    site.say(M::Accept);
    assert!(site.off() < 0.005, "{} m off", site.off());
    // heights are as they were
    let data = site.data();
    let up = data.ucs_z_direction;
    assert!((up.z - 1.0).abs() < 1e-5, "{up:?}");
    assert!((data.ucs_x_direction.length() - 0.9996).abs() < 1e-9);
    let common = |site: &Site| site.scene().session.document.get_entity(site.moving).unwrap().common().clone();
    let state = CloudState::of(&common(&site));
    assert_eq!((state.georeferenced, state.scaled, state.factor, state.height), (true, true, 0.9996, None));
    let record = Record::of(&common(&site));
    let fit = record.fit.clone().expect("the fit");
    assert!(!fit.by_hand && fit.rms < 0.01 && fit.overlap > 0.2, "{fit:?}");
    assert_eq!(fit.onto, ["accept-stays"]);
    // the scanner is kept in the coordinates of the file: it moves with it
    let scanner = DVec3::from(record.scanner.expect("the scanner"));
    assert!((scanner - away(SCANNERS[1])).length() < 1e-6);
    // the window is gone and the views are back
    assert!(site.app.palettes.cloud_align.work.is_none());
    assert_eq!(site.scene().view_state.model_tiles.borrow().len(), 1);
    let placed = format!("{:?}", site.data());
    run(&mut site.app, "U");
    assert_eq!(format!("{:?}", site.data()), before);
    assert_eq!(Record::of(&common(&site)), Record::default());
    assert!(!CloudState::of(&common(&site)).georeferenced);
    run(&mut site.app, "REDO");
    assert_eq!(format!("{:?}", site.data()), placed);
    assert_eq!(Record::of(&common(&site)), record);
    // saved and opened again
    let folder = tempfile::tempdir().expect("a folder");
    let origin = |site: &Site| format!("{:?}", site.data().ucs_origin);
    let at = origin(&site);
    for name in ["placed.dwg", "placed.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            let reply = site.app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        assert_eq!(origin(&site), at, "{name}");
        assert_eq!(Record::of(&common(&site)), record, "{name}");
    }
}

#[test]
fn a_fit_that_can_slide_waits_for_the_tick() {
    let mut site = Site::new("slides", cutting(), 0.8, 40.0, 1.0);
    site.picked();
    site.say(M::Align);
    assert!(site.work().fitted().is_some_and(|fit| fit.loose.iter().any(|w| w.slide)), "{:?}", site.work().answer);
    let before = format!("{:?}", site.data());
    site.say(M::Accept);
    assert_eq!(format!("{:?}", site.data()), before);
    site.say(M::Checked);
    site.say(M::Accept);
    assert_ne!(format!("{:?}", site.data()), before);
}

#[test]
fn of_several_places_none_is_chosen_beforehand() {
    let mut site = Site::new("several", bridge(), 0.4, 20.0, 1.0);
    site.picked();
    site.say(M::Setting(Setting::ReachTries, "3".into()));
    site.say(M::Align);
    let Some(Answer::Places { places, .. }) = &site.work().answer else { panic!("{:?}", site.work().answer) };
    let count = places.len();
    assert!(count >= 2);
    assert!(site.work().chosen.is_none() && site.work().acceptable().is_none());
    assert_eq!(site.drawn(2).len(), 1, "a place nobody chose is not shown");
    site.say(M::Choose(count));
    assert!(site.work().chosen.is_none());
    site.say(M::Choose(1));
    assert_eq!(site.drawn(2).len(), 2);
    site.say(M::NoneOfThese);
    assert!(site.work().answer.is_none());
    assert!(site.app.tabs[site.app.active_tab].active_cmd.is_some(), "back to picking");
    site.app.tabs[site.app.active_tab].active_cmd = None;
    site.say(M::Align);
    site.say(M::Choose(1));
    site.say(M::Checked);
    site.say(M::Accept);
    let common = site.scene().session.document.get_entity(site.moving).unwrap().common();
    assert!(Record::of(common).fit.expect("placed").by_hand);
}

/// The message of the run, taken before the window hears it.
fn start_run(site: &mut Site) -> (iced::Task<Message>, u64) {
    let task = site.app.update(Message::CloudAlign(M::Align));
    let id = site.work().running.as_ref().expect("it runs").id;
    (task, id)
}

#[test]
fn an_answer_for_a_cloud_erased_meanwhile_is_thrown_away() {
    let mut site = Site::street("erased");
    site.picked();
    let (task, _) = start_run(&mut site);
    let i = site.app.active_tab;
    let fixed = site.fixed;
    site.app.tabs[i].scene.erase_entities(&[fixed]);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.work().answer.is_none());
    assert_eq!(site.work().said.as_deref(), Some(crate::tr!("cloud-align", "clouds-changed").as_str()));
}

#[test]
fn a_cloud_moved_after_the_fit_is_not_placed() {
    let mut site = Site::street("moved");
    site.picked();
    site.say(M::Align);
    assert!(site.work().acceptable().is_some());
    let i = site.app.active_tab;
    let moving = site.moving;
    if let Some(document::EntityType::Extended(extended)) = site.app.tabs[i].scene.session.document.get_entity_mut(moving) {
        if let ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
            data.ucs_origin.x += 1.0;
        }
    }
    let before = format!("{:?}", site.data());
    site.say(M::Accept);
    assert_eq!(format!("{:?}", site.data()), before);
    assert!(site.work().answer.is_none() && site.work().said.is_some());
}

#[test]
fn a_run_is_cancelled() {
    let mut site = Site::street("cancelled");
    site.picked();
    let (task, id) = start_run(&mut site);
    site.say(M::Cancel);
    assert!(site.work().running.is_none() && site.work().said.is_some());
    site.app.drive_headless_task(task).expect("the run");
    site.say(M::Finished(id));
    assert!(site.work().answer.is_none());
    // closed while it runs: nothing is left
    let (task, _) = start_run(&mut site);
    let _ = site.app.update(Message::Dock(DockMsg::Close(PanelId::CloudAlign)));
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.app.palettes.cloud_align.work.is_none());
}

#[test]
fn a_start_far_off_is_refused() {
    let mut site = Site::street("refused");
    site.picked();
    // the pairs crossed over
    for _ in 0..3 {
        site.say(M::Remove(0));
    }
    for (a, b) in [(0, 1), (1, 0)] {
        site.pick("fixed", 0, grid(CORNERS[a], 1.0) + DVec3::X * 60.0);
        site.pick("moving", 1, away(CORNERS[b]));
    }
    site.say(M::Align);
    assert!(matches!(site.work().answer, Some(Answer::Refused(_))), "{:?}", site.work().answer);
    assert!(site.work().acceptable().is_none());
}

#[test]
fn the_scale_comes_from_the_position_and_never_twice() {
    let mut site = Site::street("scale");
    let i = site.app.active_tab;
    let document = &mut site.app.tabs[i].scene.session.document;
    let crs = crate::io::crs::CrsDefinition::from_epsg(32719).expect("the system");
    crate::io::crs::set_document_crs(document, &crs).expect("set");
    run(&mut site.app, "POINTCLOUDALIGN");
    assert_eq!((site.work().scale_from, site.work().scale_why), (ScaleFrom::Position, ScaleWhy::System));
    let factor = site.work().scale().expect("the factor");
    assert!((factor - 0.9996).abs() < 5e-5, "{factor}");
    site.say(M::Close);
    // the cloud that stays is at true size
    let fixed = site.fixed;
    let document = &mut site.app.tabs[i].scene.session.document;
    CloudState { scaled: false, ..Default::default() }.write(document, fixed);
    run(&mut site.app, "POINTCLOUDALIGN");
    assert_eq!((site.work().scale(), site.work().scale_why), (Some(1.0), ScaleWhy::FixedAtTrueSize));
}

#[test]
fn the_slice_follows_its_numbers() {
    let mut site = Site::street("slice");
    site.picked();
    let planes = |site: &Site| site.scene().cloud_look_of(2).planes.clone();
    let middle = CORNERS.iter().map(|c| c.z).sum::<f64>() / 3.0 + AT.z;
    let [_, _, up, d] = planes(&site)[0];
    assert_eq!(up, 1.0);
    assert!((0.05 - d - middle).abs() < 0.03, "{d}");
    site.say(M::SliceAt("41.2".into()));
    assert!((planes(&site)[0][3] - (0.05 - 41.2)).abs() < 1e-9);
    // half typed: no slice, and the text stays
    site.say(M::SliceAt("".into()));
    assert!(planes(&site).is_empty() && site.work().slice_at.is_empty());
    site.say(M::Slice(SliceKind::Along));
    assert_eq!(planes(&site).len(), 2);
    assert_eq!(planes(&site)[0][2], 0.0);
    assert!(site.scene().cloud_look_of(0).planes.is_empty());
}
