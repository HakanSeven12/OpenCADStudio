//! The Weed Point Cloud window in the application, at survey coordinates: the
//! new cloud at the same place, one undo step, what a save keeps, the original
//! kept, hidden or detached, no file written over unasked, and Cancel. Every
//! cloud is made up.

use super::las_attach_tests::{attach, flight, history, run, E, N};
use super::super::pointcloud_classify::tests::SETTINGS_TYPED;
use super::test_support::new_app;
use super::*;
use crate::entities::point_cloud_state::CloudState;
use crate::modules::civil::cloud_weed::settings::{Field, Rule};
use crate::scene::model::point_cloud::las::test_support::{compressed, Cut};
use crate::scene::model::point_cloud::test_held_lock;
use crate::ui::window::cloud_align::listed;
use crate::ui::window::cloud_weed::{CloudWeedMsg as M, Original, Unfit, Work};
use document::entities::PointCloudExData;
use document::EntityType;
use std::path::PathBuf;

struct Site {
    app: OpenCADStudio,
    folder: tempfile::TempDir,
    source: PathBuf,
    bytes: Vec<u8>,
    /// The points of the clouds are let go for the whole process when a drawing
    /// of another test closes.
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Site {
    /// A flight over a heap and a tree: a point every 250 mm.
    fn new() -> Self {
        Self::of("flight.las", flight().bytes())
    }

    /// The cloud of a file of this name.
    fn of(name: &str, bytes: Vec<u8>) -> Self {
        let held = test_held_lock();
        let folder = tempfile::tempdir().expect("a folder");
        let source = folder.path().join(name);
        std::fs::write(&source, &bytes).expect("the flight");
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 6;
        attach(&mut app, "-POINTCLOUDATTACH", &source);
        point_cloud::load(&source);
        run(&mut app, "POINTCLOUDWEED");
        let mut site = Self { app, folder, source, bytes, _held: held };
        site.say(M::Millimetres(true));
        site.say(M::Field(Field::Spacing, "600".into()));
        site
    }

    fn say(&mut self, message: M) {
        let task = self.app.update(Message::CloudWeed(message));
        self.app.drive_headless_task(task).expect("the window");
    }

    fn work(&self) -> &Work {
        self.app.palettes.cloud_weed.work.as_ref().unwrap_or_else(|| panic!("no window: {}", history(&self.app)))
    }

    fn document(&self) -> &document::Document {
        &self.app.tabs[self.app.active_tab].scene.session.document
    }

    fn handles(&self) -> Vec<Handle> {
        listed(self.document()).iter().map(|c| c.handle).collect()
    }

    fn data(&self, handle: Handle) -> &PointCloudExData {
        super::super::cloud_align::cloud(self.document(), handle).expect("a cloud")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.folder.path()).expect("the folder").map(|f| f.expect("a file").file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    fn definitions(&self) -> usize {
        let is = |o: &&ObjectType| matches!(o, ObjectType::ClassObject(o) if matches!(o.data, ClassObjectData::PointCloudDefinitionEx(_)));
        self.document().objects.values().filter(is).count()
    }

    fn reactors(&self) -> usize {
        let is = |o: &&ObjectType| matches!(o, ObjectType::ClassObject(o) if matches!(o.data, ClassObjectData::PointCloudDefinitionReactorEx(_)));
        self.document().objects.values().filter(is).count()
    }

    fn undo_steps(&self) -> usize {
        self.app.tabs[self.app.active_tab].history.undo_stack.len()
    }
}

#[test]
fn the_new_cloud_lies_on_the_old_one_and_is_one_undo_step() {
    let mut site = Site::new();
    let old = site.handles()[0];
    let i = site.app.active_tab;
    // placed at the scale of a plan, floating, and coloured by class
    if let Some(EntityType::Extended(extended)) = site.app.tabs[i].scene.session.document.get_entity_mut(old) {
        if let document::entities::ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
            data.ucs_x_direction = vector(glam::DVec3::X * 0.9996);
            data.ucs_y_direction = vector(glam::DVec3::Y * 0.9996);
            data.ucs_origin = vector(glam::DVec3::new(E * 0.0004, N * 0.0004, 0.0));
            data.stylization_type = 5;
        }
    }
    let state = CloudState { georeferenced: false, scaled: true, factor: 0.9996, height: Some(50.0) };
    state.write(&mut site.app.tabs[i].scene.session.document, old);
    assert_eq!(site.work().cloud, Some(old));
    assert_eq!(PathBuf::from(&site.work().to), site.file("flight 600 mm.las"));
    let steps = site.undo_steps();
    site.say(M::Weed);
    let told = site.work().told.clone().unwrap_or_else(|| panic!("{:?}", site.work().said));
    assert!(told.warnings.is_empty() && told.lines[0].contains("before") && told.lines[1].contains("mm"), "{told:?}");
    let handles = site.handles();
    assert_eq!(handles.len(), 2, "{}", history(&site.app));
    let new = handles.into_iter().find(|h| *h != old).expect("the new cloud");
    let (a, b) = (site.data(old), site.data(new));
    assert_eq!((a.ucs_origin, a.ucs_x_direction, a.ucs_y_direction, a.ucs_z_direction, a.stylization_type), (b.ucs_origin, b.ucs_x_direction, b.ucs_y_direction, b.ucs_z_direction, b.stylization_type));
    assert!(b.name == "flight 600 mm" && a.definition_handle != b.definition_handle && a.reactor_handle != b.reactor_handle && !b.reactor_handle.is_null());
    let common = |h| site.document().get_entity(h).expect("a cloud").common();
    assert_eq!((CloudState::of(common(new)), &common(new).layer), (state, &common(old).layer));
    assert_eq!((site.definitions(), site.reactors()), (2, 2));
    // the points are points of the old one, 600 mm apart
    let points = point_cloud::load(&site.file("flight 600 mm.las")).expect("the new file");
    assert!(points.total > 1000 && points.total < 3000, "{}", points.total);
    assert_eq!(points.crs.as_ref().map(|c| c.name.clone()), point_cloud::load(&site.source).and_then(|c| c.crs.as_ref().map(|c| c.name.clone())));
    assert_eq!(std::fs::read(&site.source).expect("the flight"), site.bytes, "the original is as it was");
    // the next run is offered another name
    assert_eq!(PathBuf::from(&site.work().to), site.file("flight 600 mm (2).las"));

    assert_eq!(site.undo_steps(), steps + 1);
    run(&mut site.app, "U");
    assert_eq!((site.handles(), site.definitions(), site.reactors()), (vec![old], 1, 1));
    run(&mut site.app, "REDO");
    assert_eq!((site.handles().len(), site.definitions(), site.reactors()), (2, 2, 2));
    for name in ["weeded.dwg", "weeded.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": site.file(name) });
            let reply = site.app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        let clouds = listed(site.document());
        let new = clouds.iter().find(|c| c.name == "flight 600 mm").unwrap_or_else(|| panic!("{name}")).handle;
        assert_eq!((clouds.len(), CloudState::of(site.document().get_entity(new).expect("the cloud").common())), (2, state), "{name}");
        let source = point_cloud::resolve_source(site.document(), site.data(new)).expect("its file");
        assert_eq!(source.canonicalize().ok(), site.file("flight 600 mm.las").canonicalize().ok(), "{name}");
    }
}

/// The new file of a compressed cloud is that of its LAS file.
#[test]
fn a_compressed_cloud_is_weeded_into_a_las_file() {
    let las = flight().bytes();
    let laz = compressed(&las, Cut::Every(5000));
    let [plain, packed] = [("flight.las", las), ("flight.laz", laz)].map(|(name, bytes)| {
        let mut site = Site::of(name, bytes);
        assert_eq!(PathBuf::from(&site.work().to), site.file("flight 600 mm.las"));
        site.say(M::Weed);
        assert_eq!(site.handles().len(), 2, "{name}: {:?}", site.work().said);
        assert_eq!(std::fs::read(&site.source).expect("the flight"), site.bytes);
        std::fs::read(site.file("flight 600 mm.las")).expect("the new file")
    });
    assert!(packed == plain);
}

#[test]
fn the_original_is_hidden_or_detached_in_the_same_step() {
    let mut site = Site::new();
    let old = site.handles()[0];
    let steps = site.undo_steps();
    site.say(M::Original(Original::Hide));
    site.say(M::Weed);
    let new = site.handles().into_iter().find(|h| *h != old).expect("the new cloud");
    assert!(point_cloud::shows_no_points(site.document(), site.data(old)) && !point_cloud::shows_no_points(site.document(), site.data(new)));
    run(&mut site.app, "U");
    assert!(site.undo_steps() == steps && !point_cloud::shows_no_points(site.document(), site.data(old)));

    site.say(M::Original(Original::Detach));
    site.say(M::Weed);
    let left = site.handles();
    assert!(left.len() == 1 && left[0] != old, "{}", history(&site.app));
    assert_eq!((site.definitions(), site.reactors()), (1, 1));
    assert_eq!(std::fs::read(&site.source).expect("the flight"), site.bytes);
    run(&mut site.app, "U");
    assert_eq!((site.handles(), site.definitions(), site.reactors(), site.undo_steps()), (vec![old], 1, 1, steps));
    // a second cloud of the same file keeps the reference
    let source = site.source.clone();
    attach(&mut site.app, "-POINTCLOUDATTACH", &source);
    assert_eq!((site.handles().len(), site.definitions()), (2, 1));
    site.say(M::Cloud(old));
    site.say(M::Weed);
    assert_eq!((site.handles().len(), site.definitions(), site.reactors()), (2, 2, 2));
    assert!(!site.handles().contains(&old));
}

#[test]
fn a_locked_layer_keeps_the_original_and_says_so() {
    let mut site = Site::new();
    let old = site.handles()[0];
    let i = site.app.active_tab;
    let layer = site.document().get_entity(old).expect("the cloud").common().layer.clone();
    site.app.tabs[i].scene.session.document.layers.get_mut(&layer).expect("the layer").flags.locked = true;
    site.say(M::Original(Original::Detach));
    site.say(M::Weed);
    assert!(site.handles().len() == 2 && site.handles().contains(&old), "{}", history(&site.app));
    assert_eq!(site.work().told.as_ref().map(|t| t.warnings.len()), Some(1));
}

#[test]
fn no_file_is_written_over_without_asking() {
    let mut site = Site::new();
    let mine = site.file("mine.las");
    std::fs::write(&mine, b"something else").expect("a file");
    // a name alone is beside the original, and `.las` is added
    site.say(M::To("mine".into()));
    assert!(site.work().exists);
    site.say(M::Weed);
    assert!(site.work().running.is_none() && site.work().told.is_none());
    assert_eq!(std::fs::read(&mine).expect("the file"), b"something else");
    // the file of the cloud itself is never written over
    site.say(M::To("flight.las".into()));
    site.say(M::WriteOver);
    site.say(M::Weed);
    assert_eq!(site.work().said.as_deref(), Some(crate::tr!("cloud-weed", "itself").as_str()));
    assert_eq!(std::fs::read(&site.source).expect("the flight"), site.bytes);
    // asked for: twice, so that the drawing knows the file already
    for spacing in ["600", "1200"] {
        site.say(M::Field(Field::Spacing, spacing.into()));
        site.say(M::To("mine".into()));
        assert!(!site.work().write_over);
        site.say(M::WriteOver);
        site.say(M::Weed);
        assert!(site.work().told.is_some(), "{:?}", site.work().said);
        let points = point_cloud::load(&mine).expect("the new file");
        let of_mine = listed(site.document()).into_iter().filter(|c| c.name.starts_with("mine")).map(|c| site.data(c.handle).definition_handle).next_back().expect("the new cloud");
        let Some(ObjectType::ClassObject(object)) = site.document().objects.get(&of_mine) else { panic!("no definition") };
        assert!(matches!(&object.data, ClassObjectData::PointCloudDefinitionEx(d) if d.point_count == points.total as i64));
    }
    assert_eq!(site.definitions(), 2);
    assert_eq!(site.files(), ["flight.las", "mine.las"]);
}

#[test]
fn a_run_that_is_cancelled_or_fails_leaves_everything_as_it_was() {
    let mut site = Site::new();
    let steps = site.undo_steps();
    let task = site.app.update(Message::CloudWeed(M::Weed));
    site.say(M::Cancel);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.work().running.is_none() && site.work().told.is_none());
    assert_eq!(site.work().said.as_deref(), Some(crate::tr!("cloud-weed", "cancelled").as_str()));
    // a folder that is not there
    site.say(M::To("nowhere/new.las".into()));
    site.say(M::Weed);
    assert!(site.work().said.is_some() && site.work().told.is_none());
    // closed while it runs
    site.say(M::To(String::new()));
    let task = site.app.update(Message::CloudWeed(M::Weed));
    site.say(M::Close);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.app.palettes.cloud_weed.work.is_none() && !site.app.palettes.cloud_weed.show);
    assert_eq!((site.files(), site.undo_steps(), site.handles().len()), (vec!["flight.las".to_string()], steps, 1));
}

/// The system asks about the file that is chosen there. When the new file gets
/// another name than that, nobody has asked about it yet.
#[test]
fn only_the_very_file_the_system_asked_about_is_written_over() {
    let mut site = Site::new();
    let named = ["site.bak", "site.bak.las", "site.laz", "site.las", "own.LAS"].map(|name| site.file(name));
    named.iter().for_each(|file| std::fs::write(file, b"somebody's").expect("a file"));
    let [bak, bak_las, laz, las, own] = named;
    for (chosen, written) in [(&bak, &bak_las), (&laz, &las)] {
        site.say(M::ToFile(Some(chosen.clone())));
        assert!(site.work().exists && !site.work().write_over, "{chosen:?}");
        site.say(M::Weed);
        assert!(site.work().told.is_none());
        assert_eq!(std::fs::read(written).expect("there"), b"somebody's");
    }
    // the very files, whatever the letters of their ending
    for chosen in [&las, &own] {
        site.say(M::ToFile(Some(chosen.clone())));
        assert!(site.work().exists && site.work().write_over, "{chosen:?}");
        site.say(M::Weed);
        assert!(site.work().told.is_some(), "{:?}", site.work().said);
        assert_ne!(std::fs::read(chosen).expect("there"), b"somebody's");
    }
    // one that is not there yet needs no asking
    site.say(M::ToFile(Some(site.file("new.las"))));
    assert!(!site.work().exists && !site.work().write_over);
}

/// The cloud is erased while it is weeded: the file is written and the drawing
/// is left alone.
#[test]
fn a_cloud_that_goes_meanwhile_is_not_brought_back() {
    let mut site = Site::new();
    let old = site.handles();
    let i = site.app.active_tab;
    let task = site.app.update(Message::CloudWeed(M::Weed));
    site.app.tabs[i].scene.erase_entities(&old);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.handles().is_empty() && site.file("flight 600 mm.las").exists());
    assert!(history(&site.app).contains(&crate::tr!("cloud-weed", "original-gone")));
}

#[test]
fn classes_are_listed_and_one_is_left_out() {
    let mut site = Site::new();
    let i = site.app.active_tab;
    let seen = site.app.cloud_weed_seen(i);
    let classes: Vec<u8> = seen.classes.iter().map(|c| c.0).collect();
    assert_eq!((classes, seen.unfit, seen.points), (vec![2, 5], None, Some(seen.classes.iter().map(|c| c.1 as u64).sum())));
    site.say(M::Field(Field::EdgeSpacing, "250".into()));
    site.say(M::Rule(5, Rule::LeftOut));
    site.say(M::Rule(2, Rule::Coarse));
    assert_eq!(PathBuf::from(&site.work().to), site.file("flight 600-250 mm.las"));
    site.say(M::Weed);
    let points = point_cloud::load(&site.file("flight 600-250 mm.las")).unwrap_or_else(|| panic!("{:?}", site.work().said));
    let found = point_cloud::classes::of(&site.file("flight 600-250 mm.las"), &points).expect("classes");
    assert!(found.values.iter().all(|c| *c == 2));
}

#[test]
fn a_cloud_that_is_no_las_file_says_so() {
    let _held = test_held_lock();
    let path = crate::scene::model::point_cloud::test_scan_file("weed-other", 20);
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    run(&mut app, "POINTCLOUDWEED");
    let i = app.active_tab;
    assert_eq!(app.cloud_weed_seen(i).unfit, Some(Unfit::NotLas));
    let task = app.update(Message::CloudWeed(M::Weed));
    app.drive_headless_task(task).expect("the window");
    assert!(app.palettes.cloud_weed.work.as_ref().is_some_and(|work| work.running.is_none()));
    let _ = std::fs::remove_file(path);
}

/// Classes live only as long as the program: the new file is how they are kept.
/// Found by the command, polished by hand with own numbers, written with every
/// point and weeded, and there again in another program run.
#[test]
fn classes_found_and_set_by_hand_are_there_after_closing_and_opening() {
    use document::entities::{LwPolyline, LwVertex};
    let mut site = Site::new();
    let i = site.app.active_tab;
    let handle = site.handles()[0];
    let square = |low: f64, high: f64| {
        let mut outline = LwPolyline::new();
        outline.vertices = [(low, low), (high, low), (high, high), (low, high)].map(|(x, y)| LwVertex::new(document::types::Vector2::new(E + x, N + y))).into();
        outline.is_closed = true;
        EntityType::LwPolyline(outline)
    };
    let select = |site: &mut Site, handles: &[Handle]| {
        let scene = &mut site.app.tabs[i].scene;
        scene.session.deselect_all();
        handles.iter().for_each(|h| scene.select_entity(*h, false));
    };
    select(&mut site, &[handle]);
    run(&mut site.app, &format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED}"));
    // shotcrete and a slab, say, and the highest number there is
    for (low, high, class) in [(1.1, 5.1, 64), (20.1, 24.1, 200), (26.1, 29.9, 255)] {
        let outline = site.app.tabs[i].scene.add_entity(square(low, high));
        select(&mut site, &[handle, outline]);
        run(&mut site.app, &format!("POINTCLOUDCLASSIFY SET={class}"));
    }
    type Of = std::collections::BTreeMap<[u64; 3], u8>;
    let of = |path: &std::path::Path| -> Of {
        let points = point_cloud::load(path).expect("points");
        let classes = point_cloud::classes::of(path, &points).expect("classes");
        points.positions.iter().map(|p| p.map(f64::to_bits)).zip(classes.values.iter().copied()).collect()
    };
    let now = of(&site.source);
    let has = |all: &Of, class: u8| all.values().filter(|c| **c == class).count();
    assert!([64, 200, 255].iter().all(|c| has(&now, *c) > 50), "{}", history(&site.app));

    site.say(M::Every);
    assert_eq!(PathBuf::from(&site.work().to), site.file("flight copy.las"));
    site.say(M::Weed);
    let told = site.work().told.clone().unwrap_or_else(|| panic!("{:?}", site.work().said));
    assert!(told.every && told.warnings.is_empty() && told.lines[2].contains("1.4"), "{told:?}");
    site.say(M::Every);
    site.say(M::Weed);
    let request = serde_json::json!({ "op": "save", "path": site.file("kept.dwg") });
    assert_eq!(site.app.automation_op(&request.to_string())["ok"], true);

    // closed: what was found is gone, and the flight has the classes of its file
    let Site { app, folder, source, bytes, _held } = site;
    drop(app);
    let files = ["flight.las", "flight copy.las", "flight 600 mm.las"].map(|name| folder.path().join(name));
    files.iter().for_each(|file| point_cloud::classes::clear(file));
    assert_eq!(std::fs::read(&source).expect("the flight"), bytes);
    let mut app = new_app();
    let request = serde_json::json!({ "op": "open", "path": folder.path().join("kept.dwg") });
    assert_eq!(app.automation_op(&request.to_string())["ok"], true);
    let document = &app.tabs[app.active_tab].scene.session.document;
    assert_eq!(listed(document).len(), 3);
    let old = of(&files[0]);
    assert!(old != now && has(&old, 64) == 0);
    assert!(of(&files[1]) == now, "every point, with the class it had");
    let weeded = of(&files[2]);
    assert!(weeded.len() < now.len() && weeded.iter().all(|(at, class)| now.get(at) == Some(class)));
    assert!([64, 200, 255].iter().all(|c| has(&weeded, *c) > 5));
}
