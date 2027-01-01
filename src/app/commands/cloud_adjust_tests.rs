//! The Adjust Point Clouds window in the application: its two views, groups,
//! targets, what waits for a tick, Accept as one undo step, the report, and
//! what a save keeps. Every scan is made up.

use super::las_attach_tests::{attach, history, run};
use super::test_support::new_app;
use super::*;
use crate::entities::point_cloud_adjust::{targets_of, CloudAdjust as Record, CloudGroup};
use crate::entities::point_cloud_align::{CloudAlign, CloudFit};
use crate::entities::point_cloud_state::CloudState;
use crate::modules::civil::cloud_adjust::pick::PICKED;
use crate::modules::civil::cloud_adjust::settings::{Own, Setting};
use crate::modules::civil::cloud_adjust::{Care, PairWord, Role};
use crate::modules::civil::cloud_align::test_scans::{file, seen, street, Scan, AT};
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::window::cloud_adjust::{listed, CloudAdjustMsg as M, Work};
use document::entities::ExtendedEntityData;
use glam::{DQuat, DVec3};

/// The scanners along the street.
const SCANNERS: [DVec3; 4] =
    [DVec3::new(0.5, -14.0, 1.6), DVec3::new(-0.8, -4.0, 1.7), DVec3::new(0.9, 6.0, 1.6), DVec3::new(-0.4, 16.0, 1.5)];

/// How far off each scan was placed. The first one is on its coordinates.
const OFF: [DVec3; 4] =
    [DVec3::ZERO, DVec3::new(0.021, -0.013, 0.008), DVec3::new(0.034, 0.020, -0.011), DVec3::new(-0.027, 0.041, 0.017)];

/// The plan scale of the drawing.
const SCALE: f64 = 0.9996;

fn plan() -> DVec3 {
    DVec3::new(SCALE, SCALE, 1.0)
}

fn turned(k: usize) -> DQuat {
    DQuat::from_rotation_z(0.6 * k as f64)
}

/// The true place of scanner `k`.
fn truth(k: usize) -> DVec3 {
    AT + SCANNERS[k] * plan()
}

struct Site {
    app: OpenCADStudio,
    clouds: Vec<Handle>,
    files: Vec<std::path::PathBuf>,
}

fn vector(v: DVec3) -> document::types::Vector3 {
    document::types::Vector3::new(v.x, v.y, v.z)
}

impl Site {
    /// A drawing with `count` scans of the street, the first one fixed and the
    /// others placed onto it, each a few centimetres out.
    fn new(tag: &str, count: usize) -> Self {
        Self::with(tag, count, 0.8)
    }

    /// The same, with a point every `step` degrees.
    fn with(tag: &str, count: usize, step: f64) -> Self {
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 6;
        let scene = street();
        let mut files = Vec::new();
        for k in 0..count {
            let scan = Scan { at: SCANNERS[k], step, up: 70.0, range: 30.0, seed: 3 + 8 * k as u64 };
            let points: Vec<DVec3> = seen(&scene, &scan).into_iter().map(|p| turned(k).inverse() * (p - SCANNERS[k])).collect();
            files.push(file(&format!("{tag}-{k}"), &points));
            attach(&mut app, "-POINTCLOUDATTACH", &files[k]);
        }
        let found = listed(&app.tabs[i].scene.session.document);
        let of = |k: usize| found.iter().find(|c| c.name.ends_with(&format!("-{k}"))).expect("the scan").handle;
        let mut site = Self { app, clouds: (0..count).map(of).collect(), files };
        for (k, &off) in OFF.iter().enumerate().take(count) {
            site.put(k, truth(k) + off);
            let handle = site.clouds[k];
            let document = &mut site.app.tabs[i].scene.session.document;
            CloudState { factor: SCALE, ..Default::default() }.write(document, handle);
            let fit = (k > 0).then(|| CloudFit { rms: 0.002, overlap: 0.5, by_hand: false, onto: vec!["before".into()] });
            CloudAlign { scanner: Some([0.0; 3]), fit }.write(document, handle);
        }
        site.app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1200.0, 600.0);
        run(&mut site.app, "ZOOM E");
        site
    }

    /// Puts scan `k` with its scanner at `at`, at the scale of the plan.
    fn put(&mut self, k: usize, at: DVec3) {
        let i = self.app.active_tab;
        let handle = self.clouds[k];
        if let Some(document::EntityType::Extended(extended)) = self.app.tabs[i].scene.session.document.get_entity_mut(handle) {
            if let ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
                data.ucs_origin = vector(at);
                [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction] =
                    [DVec3::X, DVec3::Y, DVec3::Z].map(|axis| vector(turned(k) * axis * plan()));
            }
        }
    }

    fn open(&mut self) {
        run(&mut self.app, "POINTCLOUDADJUST");
        // The other places are looked for in a test of their own.
        self.say(M::LookElsewhere);
    }

    fn say(&mut self, message: M) {
        let task = self.app.update(Message::CloudAdjust(message));
        self.app.drive_headless_task(task).expect("the window");
    }

    fn work(&self) -> &Work {
        self.app.palettes.cloud_adjust.work.as_ref().unwrap_or_else(|| panic!("no window: {}", history(&self.app)))
    }

    fn care(&self) -> Care {
        self.work().outcome().unwrap_or_else(|| panic!("{:?} {:?}", self.work().answer, self.work().said)).care()
    }

    fn document(&self) -> &document::Document {
        &self.app.tabs[self.app.active_tab].scene.session.document
    }

    fn common(&self, k: usize) -> document::entities::EntityCommon {
        self.document().get_entity(self.clouds[k]).expect("the cloud").common().clone()
    }

    /// Where the scanner of each cloud lies.
    fn places(&self) -> Vec<DVec3> {
        let all = listed(self.document());
        self.clouds.iter().map(|h| all.iter().find(|c| c.handle == *h).expect("the cloud").frame.origin).collect()
    }

    fn off(&self, k: usize) -> f64 {
        (self.places()[k] - truth(k)).length()
    }

    fn target(&mut self, k: usize, at: DVec3, known: DVec3) {
        let numbers = [at.x, at.y, at.z, known.x, known.y, known.z].map(|v| v.to_string()).join(" ");
        run(&mut self.app, &format!("{PICKED} {:X} {numbers}", self.clouds[k].value()));
    }

    fn drawn(&self, tile: usize) -> Vec<Handle> {
        // A view does not wait for a file, and the tests beside this one may
        // have pushed it out of the store they share.
        for file in &self.files {
            crate::scene::model::point_cloud::load(file);
        }
        let scene = &self.app.tabs[self.app.active_tab].scene;
        let (hidden, look) = (scene.hidden_clouds_of(tile), scene.cloud_look_of(tile));
        let set = scene.point_clouds_for_viewport(scene.model_space_block_handle(), &Default::default(), false, tile as u64, &hidden, &look, None);
        let mut all: Vec<Handle> = set.entities.to_vec();
        all.sort();
        all
    }
}

#[test]
fn a_street_is_adjusted_in_one_undo_step_and_saved() {
    let mut site = Site::new("adjust-app", 4);
    let before = site.places();
    site.open();
    let roles: Vec<Role> = site.clouds.iter().map(|h| site.work().role(*h)).collect();
    assert_eq!(roles, [Role::Fixed, Role::Moves, Role::Moves, Role::Moves]);
    assert_eq!(site.app.tabs[site.app.active_tab].scene.view_state.model_tiles.borrow().len(), 2);
    assert_eq!((site.drawn(0).len(), site.drawn(1).len()), (4, 0));
    site.say(M::Adjust);
    assert_eq!(site.care(), Care::Good, "{:?}", site.work().outcome().map(|o| &o.adjusted));
    assert_eq!(site.places(), before);
    // a pair and its links are on show
    assert_eq!(site.drawn(1).len(), 2);
    assert!(!site.app.tabs[site.app.active_tab].scene.previews.preview_wires.is_empty());
    site.say(M::Accept);
    let after = site.places();
    assert_eq!(after[0], before[0]);
    for (k, off) in OFF.iter().enumerate().skip(1) {
        assert!(site.off(k) < 0.003, "scan {k} is {} m off", site.off(k));
        let record = Record::of(&site.common(k)).expect("the record");
        assert!(record.checked && (record.moved - off.length()).abs() < 0.004, "{record:?}");
        assert!((CloudState::of(&site.common(k)).factor - SCALE).abs() < 1e-12);
    }
    assert!(Record::of(&site.common(0)).is_none());
    // not twice
    site.say(M::Accept);
    assert_eq!(site.places(), after);

    // the report says that it is in the drawing
    let folder = tempfile::tempdir().expect("a folder");
    let report = folder.path().join("street.txt");
    site.say(M::ReportFile(Some(report.clone())));
    let text = std::fs::read_to_string(&report).expect("the report");
    assert!(text.contains("accepted: the clouds") && !text.contains("NOT accepted"), "{text}");
    assert!(std::fs::read_to_string(report.with_extension("csv")).expect("the table").contains("# Pairs"));

    site.say(M::Close);
    assert!(site.app.palettes.cloud_adjust.work.is_none());
    assert_eq!(site.app.tabs[site.app.active_tab].scene.view_state.model_tiles.borrow().len(), 1);
    run(&mut site.app, "U");
    assert_eq!(site.places(), before);
    assert!(Record::of(&site.common(1)).is_none());
    run(&mut site.app, "REDO");
    assert_eq!(site.places(), after);
    let record = Record::of(&site.common(2));
    assert!(record.is_some());
    for name in ["adjusted.dwg", "adjusted.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            let reply = site.app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        for (now, then) in site.places().iter().zip(&after) {
            assert!((*now - *then).length() < 1e-8, "{name}");
        }
        assert_eq!(Record::of(&site.common(2)), record, "{name}");
    }
}

#[test]
fn a_wrong_link_of_a_group_is_shown_and_only_the_user_takes_the_scan_out() {
    let mut site = Site::new("adjust-group", 4);
    // scans 1 to 3 came linked, and scan 3 is 60 mm off in there
    let shift = DVec3::new(0.02, 0.01, 0.005);
    for k in 1..4 {
        site.put(k, truth(k) + shift + if k == 3 { DVec3::X * 0.06 } else { DVec3::ZERO });
    }
    site.open();
    site.say(M::LinkOpen);
    site.say(M::LinkTick(site.clouds[1]));
    // one alone is no group
    site.say(M::Link);
    assert!(CloudGroup::of(&site.common(1)).is_none());
    site.say(M::LinkTick(site.clouds[2]));
    site.say(M::LinkTick(site.clouds[3]));
    site.say(M::Link);
    let group = CloudGroup::of(&site.common(3)).expect("the group");
    assert_eq!(CloudGroup::of(&site.common(1)).map(|g| g.name), Some(group.name.clone()));
    let before = site.places();
    site.say(M::Adjust);
    assert_eq!(site.care(), Care::Bad);
    let o = site.work().outcome().expect("an answer");
    let bad: Vec<_> = o.adjusted.pairs.iter().filter(|p| o.pair_word(p) == PairWord::Disagrees).collect();
    assert!(!bad.is_empty() && bad.iter().all(|p| p.a == 3 || p.b == 3), "{bad:?}");
    // the user has to look first
    site.say(M::Accept);
    assert_eq!(site.places(), before);
    assert!(CloudGroup::of(&site.common(3)).is_some());
    site.say(M::TakeOut(site.clouds[3]));
    assert!(CloudGroup::of(&site.common(3)).is_none() && CloudGroup::of(&site.common(2)).is_some());
    assert!(site.work().answer.is_none());
    site.say(M::Adjust);
    assert_eq!(site.care(), Care::Good, "{:?}", site.work().outcome().map(|o| &o.adjusted.pairs));
    site.say(M::Accept);
    assert!((1..4).all(|k| site.off(k) < 0.003));
    // the group is kept by the drawing, and each step can be undone
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["group.dwg", "group.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            assert_eq!(site.app.automation_op(&request.to_string())["ok"], true, "{name}, {op}");
        }
        assert_eq!(CloudGroup::of(&site.common(2)).map(|g| g.name), Some(group.name.clone()), "{name}");
        assert!(CloudGroup::of(&site.common(3)).is_none());
    }
}

#[test]
fn a_group_is_linked_undone_and_dissolved() {
    let mut site = Site::new("adjust-undo", 3);
    site.open();
    site.say(M::LinkOpen);
    site.say(M::LinkTick(site.clouds[1]));
    site.say(M::LinkTick(site.clouds[2]));
    site.say(M::Link);
    assert!(CloudGroup::of(&site.common(1)).is_some());
    // the group has one role
    site.say(M::Role(site.clouds[1], Role::Fixed));
    assert_eq!(site.work().role(site.clouds[2]), Role::Fixed);
    run(&mut site.app, "U");
    assert!(CloudGroup::of(&site.common(1)).is_none());
    run(&mut site.app, "REDO");
    // of two, none is left when one goes
    site.say(M::TakeOut(site.clouds[1]));
    assert!(CloudGroup::of(&site.common(1)).is_none() && CloudGroup::of(&site.common(2)).is_none());
}

#[test]
fn a_group_goes_along_with_the_scan_that_was_placed() {
    let mut site = Site::new("adjust-along", 4);
    let i = site.app.active_tab;
    // scans 1 to 3 came linked near zero, at true size
    for (k, &scanner) in SCANNERS.iter().enumerate().skip(1) {
        let handle = site.clouds[k];
        let document = &mut site.app.tabs[i].scene.session.document;
        if let Some(document::EntityType::Extended(extended)) = document.get_entity_mut(handle) {
            if let ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
                data.ucs_origin = vector(scanner);
                [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction] =
                    [DVec3::X, DVec3::Y, DVec3::Z].map(|axis| vector(turned(k) * axis));
            }
        }
        CloudState { georeferenced: false, scaled: false, ..Default::default() }.write(document, handle);
        CloudAlign::default().write(document, handle);
    }
    site.open();
    assert_eq!(site.work().role(site.clouds[2]), Role::LeftOut);
    site.say(M::LinkOpen);
    for k in 1..4 {
        site.say(M::LinkTick(site.clouds[k]));
    }
    site.say(M::Link);
    // then the Align window places scan 2
    site.put(2, truth(2) + OFF[2]);
    CloudState { factor: SCALE, ..Default::default() }.write(&mut site.app.tabs[i].scene.session.document, site.clouds[2]);
    let floating = site.places();
    site.say(M::BringAlong(site.clouds[2]));
    for k in [1, 3] {
        assert!((site.places()[k] - truth(k) - OFF[2]).length() < 1e-6, "{k}");
        let state = CloudState::of(&site.common(k));
        assert!(state.georeferenced && state.scaled && (state.factor - SCALE).abs() < 1e-9, "{state:?}");
        assert_eq!(site.work().role(site.clouds[k]), Role::Moves);
    }
    run(&mut site.app, "U");
    assert_eq!(site.places(), floating);
    run(&mut site.app, "REDO");
    site.say(M::Adjust);
    assert_eq!(site.care(), Care::Good, "{:?}", site.work().outcome().map(|o| &o.adjusted));
    site.say(M::Accept);
    assert!((1..4).all(|k| site.off(k) < 0.003));
}

#[test]
fn an_open_chain_waits_for_the_tick_and_a_target_closes_it() {
    let mut site = Site::with("adjust-target", 2, 1.2);
    let before = site.places();
    site.open();
    site.say(M::Adjust);
    // one pair, and nothing checks it
    assert_eq!(site.care(), Care::Look);
    site.say(M::Accept);
    assert_eq!(site.places(), before);
    // the scanner of scan 1 is a point with known coordinates
    site.target(1, before[1], truth(1));
    assert_eq!(site.work().targets.len(), 1);
    assert!(site.work().answer.is_none());
    // Enter later does not give the target once more
    assert_ne!(site.app.tabs[site.app.active_tab].last_cmd.as_deref().map(|cmd| cmd.contains("PICKED")), Some(true));
    site.say(M::Adjust);
    assert_eq!(site.care(), Care::Good, "{:?}", site.work().outcome().map(|o| &o.adjusted));
    site.say(M::Accept);
    assert!(site.off(1) < 0.003);
    let kept = targets_of(&site.common(1));
    assert_eq!((kept.len(), kept[0].used), (1, true));
    assert!(DVec3::from(kept[0].at).length() < 1e-6, "kept in the coordinates of the file: {kept:?}");
    // opened again, it is there, where the cloud lies now
    site.say(M::Close);
    site.open();
    assert_eq!(site.work().targets.len(), 1);
    // only checking, it says how far off a wrong one is
    site.say(M::RemoveTarget(0));
    site.target(1, site.places()[1], truth(1) + DVec3::Y * 0.05);
    site.say(M::TargetUsed(0));
    site.say(M::Adjust);
    assert_eq!(site.care(), Care::Bad);
    let now = site.places();
    site.say(M::Checked);
    site.say(M::Accept);
    assert_ne!(site.places(), now, "ticked, it can be accepted");
}

#[test]
fn other_ticks_want_another_run() {
    let mut site = Site::new("adjust-ticks", 3);
    site.open();
    site.say(M::Adjust);
    let before = site.places();
    site.say(M::UsePair(0));
    site.say(M::Checked);
    site.say(M::Accept);
    assert_eq!(site.places(), before, "the answer is not the one of these ticks");
    site.say(M::Adjust);
    let o = site.work().outcome().expect("an answer");
    assert_eq!(o.adjusted.pairs.iter().filter(|p| o.pair_word(p) == PairWord::LeftOut).count(), 1);
    // with another setting the answer goes
    site.say(M::Setting(Setting::Own(Own::Disagrees), "0,00".into()));
    assert!(site.work().answer.is_some(), "not a number it can have");
    site.say(M::Setting(Setting::Own(Own::Disagrees), "0.004".into()));
    assert!(site.work().answer.is_none());
    // a search of too many steps is not started
    site.say(M::Setting(Setting::Own(Own::WideStep), "0.0000001".into()));
    site.say(M::Adjust);
    assert!(site.work().running.is_none() && site.work().answer.is_none());
}

#[test]
fn a_run_is_cancelled_and_an_old_answer_is_not_used() {
    let mut site = Site::with("adjust-stop", 3, 1.2);
    site.open();
    let task = site.app.update(Message::CloudAdjust(M::Adjust));
    let id = site.work().running.as_ref().expect("it runs").id;
    site.say(M::Cancel);
    assert!(site.work().running.is_none() && site.work().said.is_some());
    site.app.drive_headless_task(task).expect("the run");
    site.say(M::Finished(id));
    assert!(site.work().answer.is_none());
    // a cloud is erased while it runs
    let task = site.app.update(Message::CloudAdjust(M::Adjust));
    let i = site.app.active_tab;
    let erased = site.clouds[2];
    site.app.push_undo_snapshot(i, "ERASE");
    site.app.tabs[i].scene.erase_entities(&[erased]);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.work().answer.is_none());
    assert_eq!(site.work().said.as_deref(), Some(crate::tr!("cloud-adjust", "clouds-changed").as_str()));
    run(&mut site.app, "U");
    // a cloud moves after it
    site.say(M::Adjust);
    assert!(site.work().outcome().is_some());
    site.put(1, truth(1) + DVec3::X);
    let before = site.places();
    site.say(M::Checked);
    site.say(M::Accept);
    assert_eq!(site.places(), before);
    assert!(site.work().answer.is_none());
    // closed while it runs
    let task = site.app.update(Message::CloudAdjust(M::Adjust));
    let _ = site.app.update(Message::Dock(DockMsg::Close(PanelId::CloudAdjust)));
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.app.palettes.cloud_adjust.work.is_none());
}

#[test]
fn a_locked_layer_stops_accept() {
    let mut site = Site::with("adjust-locked", 3, 1.2);
    site.open();
    site.say(M::Adjust);
    site.say(M::Checked);
    let i = site.app.active_tab;
    let layer = site.common(1).layer;
    site.app.tabs[i].scene.session.document.layers.get_mut(&layer).expect("the layer").lock();
    let before = site.places();
    site.say(M::Accept);
    assert_eq!(site.places(), before);
    assert!(site.work().outcome().is_some());
}

#[test]
fn only_one_of_the_two_windows_shows_its_views() {
    let mut site = Site::new("adjust-both", 2);
    site.open();
    run(&mut site.app, &format!("POINTCLOUDALIGN {:X}", site.clouds[1].value()));
    assert!(!site.app.palettes.cloud_adjust.show && site.app.palettes.cloud_align.show);
    let tiles = |site: &Site| site.app.tabs[site.app.active_tab].scene.view_state.model_tiles.borrow().len();
    assert_eq!(tiles(&site), 3);
    run(&mut site.app, "POINTCLOUDADJUST");
    assert!(site.app.palettes.cloud_adjust.show && !site.app.palettes.cloud_align.show);
    assert_eq!(tiles(&site), 2);
    site.say(M::Close);
    assert_eq!(tiles(&site), 1);
}
