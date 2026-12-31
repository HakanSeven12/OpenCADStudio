//! The Compare Cloud with Surface window with objects of an IFC file attached
//! to the drawing at survey coordinates: choosing them in the list and by
//! clicking, the answer, the report, what the cloud keeps, and what makes it
//! out of date. The building and the scan are made up.

use std::path::PathBuf;

use super::las_attach_tests::{attach, cloud, history, run, E, N};
use super::*;
use crate::command::StepInput;
use crate::ifc_plan::made_up::{At, MadeUp, Outline};
use crate::modules::civil::cloud_align::test_scans::file;
use crate::modules::civil::cloud_compare::settings::{Field, Kept, Typed};
use crate::scene::model::point_cloud::test_held_lock;
use crate::ui::window::cloud_compare::{CloudCompareMsg as M, Filter, Work};
use document::EntityType;
use glam::DVec3;

/// Two walls of 4 m along x, 200 mm thick, 10 m apart, on the ground floor
/// with a slab, and a third above.
fn building(wall: f64) -> String {
    let mut f = MadeUp::new(At::new([E, N, 20.0]), true);
    f.storey("Ground");
    f.object("IFCWALL", "Wall 1", At::new([2.0, 0.0, 0.0]), Outline::Rectangle(4.0, wall), 3.0);
    f.object("IFCWALL", "Wall 2", At::new([2.0, 10.0, 0.0]), Outline::Rectangle(4.0, wall), 3.0);
    f.object("IFCSLAB", "Slab", At::new([2.0, 5.0, -0.2]), Outline::Rectangle(6.0, 14.0), 0.2);
    f.storey("First");
    f.object("IFCWALL", "Wall 3", At::new([2.0, 0.0, 3.0]), Outline::Rectangle(4.0, wall), 3.0);
    f.text()
}

/// The history without the marks that keep a text in its direction.
fn said_plain(app: &OpenCADStudio) -> String {
    history(app).replace(['\u{2068}', '\u{2069}'], "")
}

struct Site {
    app: OpenCADStudio,
    folder: tempfile::TempDir,
    insert: Handle,
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Site {
    /// The south face of wall 1 scanned 5 mm in front of it.
    fn new(tag: &str) -> Site {
        let points = (0..=70).flat_map(|i| (0..=50).map(move |j| (f64::from(i), f64::from(j)))).map(|(i, j)| DVec3::new(E + 0.2 + i * 0.05, N - 0.105, 20.2 + j * 0.05)).collect();
        Site::of(tag, points)
    }

    /// The building with a scan of these points.
    fn of(tag: &str, points: Vec<DVec3>) -> Site {
        let held = test_held_lock();
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("building.ifc");
        std::fs::write(&path, building(0.2)).expect("the file");
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].current_path = Some(folder.path().join("host.dxf"));
        app.tabs[i].scene.session.document.header.insertion_units = 6;
        let model = crate::ifc_plan::load_model(building(0.2).as_bytes()).expect("the model");
        let view = crate::io::xref::ifc_slice::View::new(&model, 0, 1.0, 3.0).expect("the ground floor");
        let read = crate::io::xref::ifc_slice::from_model(&model, &path, &view).expect("its plan");
        app.place_ifc_at(i, &path, &view, read, [0.0, 0.0], 0.0);
        app.finish_pending_history(i);
        let insert = app.tabs[i].scene.session.document.entities().find(|e| matches!(e, EntityType::Insert(_))).map(|e| e.common().handle).expect("the reference");
        let scan = file(tag, &points);
        attach(&mut app, "-POINTCLOUDATTACH", &scan);
        crate::scene::model::point_cloud::load(&scan);
        run(&mut app, "POINTCLOUDCOMPARE");
        let mut site = Site { app, folder, insert, _held: held };
        for (field, value) in [(Field::Most, "0.5"), (Field::ToleranceAbove, "3"), (Field::ToleranceBelow, "3"), (Field::TextHeight, "0.5")] {
            site.say(M::Field(field, value.into()));
        }
        site.say(M::ByObjects(true));
        site
    }

    fn say(&mut self, message: M) {
        let task = self.app.update(Message::CloudCompare(message));
        self.app.drive_headless_task(task).expect("the window");
    }

    fn work(&self) -> &Work {
        self.app.palettes.cloud_compare.work.as_ref().unwrap_or_else(|| panic!("no window: {}", history(&self.app)))
    }

    fn document(&self) -> &document::Document {
        &self.app.tabs[self.app.active_tab].scene.session.document
    }

    fn outdated(&self) -> bool {
        self.app.cloud_compare_seen(self.app.active_tab).outdated
    }

    fn mean(&self) -> f64 {
        self.work().distances().and_then(|d| d.numbers).unwrap_or_else(|| panic!("{:?}, {}", self.work().said, history(&self.app))).mean
    }

    /// The names of the objects chosen.
    fn chosen(&self) -> Vec<String> {
        let list = &self.work().lists[&self.insert];
        list.objects().iter().filter(|o| list.chosen.contains(&o.step_id)).map(|o| o.name.clone()).collect()
    }

    fn number(&self, name: &str) -> u32 {
        self.work().lists[&self.insert].objects().iter().find(|o| o.name == name).expect("the object").step_id
    }

    fn ifc(&self) -> PathBuf {
        self.folder.path().join("building.ifc")
    }
}

#[test]
fn objects_are_chosen_in_the_list_and_compared_and_kept() {
    let mut site = Site::new("compare-ifc-app");
    let seen = site.app.cloud_compare_seen(site.app.active_tab);
    assert_eq!(seen.files.iter().map(|f| f.0).collect::<Vec<_>>(), [site.insert]);
    assert_eq!(site.work().file, Some(site.insert));
    assert_eq!(site.work().lists[&site.insert].objects().len(), 4, "{:?}", site.work().lists);
    // nothing chosen, nothing compared
    site.say(M::Compare);
    assert!(site.work().outcome.is_none() && site.work().design().is_none());
    // the walls of the ground floor, then all walls
    site.say(M::Filter(Filter { kind: Some("IFCWALL".into()), storey: Some("Ground".into()), name: String::new() }));
    site.say(M::Shown(true));
    assert_eq!(site.chosen(), ["Wall 1", "Wall 2"]);
    site.say(M::Filter(Filter { name: "wall".into(), ..Filter::default() }));
    site.say(M::Shown(true));
    assert_eq!(site.work().picks[&site.insert].say(), [("TYPES", "WALL".to_string())]);
    site.say(M::Object(site.number("Wall 3")));
    assert_eq!(site.chosen(), ["Wall 1", "Wall 2"]);

    site.say(M::Compare);
    assert!((site.mean() - 0.005).abs() < 1.2e-4, "{}", site.mean());
    assert!(!site.outdated() && !site.app.palettes.cloud_compare.changed());
    let said = history(&site.app);
    assert!(said.contains(&format!("IFC \"{:X}\" TYPES \"WALL@Ground\"", site.insert.value())), "{said}");

    let report = site.folder.path().join("walls.txt");
    site.say(M::ReportFile(Some(report.clone())));
    let text = std::fs::read_to_string(&report).expect("the report");
    for part in ["Point cloud compared with IFC objects", "Wall 1", "not scanned", "too much material", "+5"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("OUT OF DATE") && !text.contains("Wall 3"), "{text}");

    site.say(M::Keep);
    let kept = Typed::read(site.document(), cloud(&site.app).1).expect("the settings");
    let Kept::Objects(picks) = &kept.1 else { panic!("{kept:?}") };
    assert_eq!((picks[0].0, picks.len()), (site.insert, 1));
    assert!(site.document().entities().any(|e| matches!(e, EntityType::Text(t) if t.value.contains("too much material"))));
    // another choice: the answer is not of it any more
    site.say(M::Object(site.number("Slab")));
    assert!(site.app.palettes.cloud_compare.changed());

    // closed and opened again, also from a file, the choice is there
    let path = site.folder.path().join("host.dxf");
    for op in ["save", "open"] {
        let reply = site.app.automation_op(&serde_json::json!({ "op": op, "path": path }).to_string());
        assert_eq!(reply["ok"], true, "{op}: {reply}");
    }
    run(&mut site.app, "POINTCLOUDCOMPARE");
    assert!(site.work().by_objects);
    site.insert = *site.work().picks.keys().next().expect("the choice");
    assert_eq!(site.chosen(), ["Wall 1", "Wall 2"]);
    site.say(M::Compare);
    assert!((site.mean() - 0.005).abs() < 1.2e-4);
    site.say(M::NoObjects);
    assert!(site.chosen().is_empty() && site.work().design().is_none());
}

#[test]
fn objects_are_chosen_by_clicking_their_lines() {
    let mut site = Site::new("compare-ifc-click");
    let i = site.app.active_tab;
    site.say(M::PickObjects);
    let click = |site: &mut Site, x: f64, y: f64| {
        let task = site.app.feed_command(StepInput::EntityPick(site.insert, DVec3::new(E + x, N + y, 0.0)));
        site.app.drive_headless_task(task).expect("a click");
    };
    click(&mut site, 1.0, -0.1);
    click(&mut site, 1.0, 9.9);
    let said = history(&site.app);
    assert!(said.contains("Wall 1 (WALL, Ground)") && said.contains("Wall 2 (WALL, Ground)"), "{said}");
    // the first again: left out
    click(&mut site, 1.5, 0.1);
    let task = site.app.feed_command(StepInput::Enter);
    site.app.drive_headless_task(task).expect("enter");
    assert!(site.app.tabs[i].active_cmd.is_none());
    assert_eq!(site.chosen(), ["Wall 2"]);
}

#[test]
fn a_line_compares_with_objects_and_says_what_it_cannot_find() {
    let mut site = Site::new("compare-ifc-line");
    let name = site.app.cloud_compare_seen(site.app.active_tab).files[0].1.clone();
    site.say(M::Close);
    let report = site.folder.path().join("line.txt");
    run(&mut site.app, &format!("POINTCLOUDCOMPARE IFC \"{name}\" TYPES \"WALL\" MAXDISTANCE 0.5 TOLERANCE 0.003 UNIT mm KEEP YES REPORT \"{}\"", report.display()));
    assert!((site.mean() - 0.005).abs() < 1.2e-4);
    assert!(std::fs::read_to_string(&report).expect("the report").contains("Wall 3"));
    let said = said_plain(&site.app);
    assert!(said.contains("Wall 1 (WALL, Ground): mean +5") && said.contains("not scanned") && !said.contains("Farthest inside"), "{said}");
    // the window shows what the line chose
    assert_eq!(site.chosen(), ["Wall 1", "Wall 2", "Wall 3"]);
    for (line, why) in [("IFC \"nothing\" TYPES WALL", "no attached IFC file"), ("IFC \"NAME\"", "Which objects"), ("IFC \"NAME\" TYPES ROOF", "none of the objects")] {
        run(&mut site.app, &format!("POINTCLOUDCOMPARE {} MAXDISTANCE 0.5", line.replace("NAME", &name)));
        let said = history(&site.app);
        assert!(said.contains(why), "{line}: {said}");
    }
}

#[test]
fn a_model_that_changes_or_moves_makes_it_out_of_date() {
    let mut site = Site::new("compare-ifc-stale");
    let i = site.app.active_tab;
    site.say(M::Object(site.number("Wall 1")));
    site.say(M::Compare);
    assert!(!site.outdated());
    let place = |site: &mut Site, y: f64| {
        let insert = site.insert;
        if let Some(EntityType::Insert(own)) = site.app.tabs[i].scene.session.document.get_entity_mut(insert) {
            own.insert_point.y = y;
        }
        site.app.tabs[i].scene.bump_entities(&[(insert, crate::scene::ChangeKind::Modified)]);
    };
    place(&mut site, 0.010);
    assert!(site.outdated());
    site.say(M::Keep);
    assert!(Typed::read(site.document(), cloud(&site.app).1).is_none());
    site.say(M::Compare);
    assert!((site.mean() - 0.015).abs() < 1.2e-4 && !site.outdated(), "{}", site.mean());
    // a new issue of the file, with thicker walls
    std::fs::write(site.ifc(), building(0.21)).expect("the file");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    std::fs::OpenOptions::new().write(true).open(site.ifc()).and_then(|f| f.set_modified(later)).expect("its time");
    assert!(site.outdated());
    site.say(M::Compare);
    assert!((site.mean() - 0.010).abs() < 1.2e-4 && !site.outdated(), "{}", site.mean());
    assert_eq!(site.chosen(), ["Wall 1"]);
}
