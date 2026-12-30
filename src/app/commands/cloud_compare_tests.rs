//! The Compare Cloud with Surface window in the application, at survey
//! coordinates: the colours on the points, the report, Keep in drawing as one
//! undo step and what a save keeps, a scaled cloud, Cancel, and normals for a
//! cloud whose file has none. Every cloud and surface is made up.

use super::las_attach_tests::{attach, cloud, drawn, history, run, E, N};
use super::test_support::new_app;
use super::*;
use crate::entities::point_cloud_align::CloudAlign;
use crate::modules::civil::cloud_align::test_scans::file;
use crate::modules::civil::cloud_compare::run::NOT_MEASURED;
use crate::modules::civil::cloud_compare::settings::{Field, Kept, Typed, Way};
use crate::modules::civil::cloud_compare::{APP, LAYER_LEGEND, PICKED};
use crate::scene::model::point_cloud::test_held_lock;
use crate::ui::window::cloud_compare::{CloudCompareMsg as M, Work};
use document::classes::aec::civil as c3d;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

/// A batter of 1:2, 20 m by 20 m, `up` higher than its first place.
fn surface(app: &mut OpenCADStudio, name: &str, up: f64) {
    let i = app.active_tab;
    let v: Vec<Vector3> = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)].iter().map(|(x, y)| Vector3::new(E + x, N + y, 50.0 + x / 2.0 + up)).collect();
    let document = &mut app.tabs[i].scene.session.document;
    c3d::add_tin_surface_from_triangles(document, name, &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).expect("the surface");
    app.tabs[i].scene.bump_geometry();
}

/// Square to a slope of 1:2 is this share of the height.
fn square() -> f64 {
    2.0 / 5f64.sqrt()
}

struct Site {
    app: OpenCADStudio,
    /// The points of the clouds are let go for the whole process when a drawing
    /// of another test closes.
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Site {
    /// The batter scanned: 40 mm high in the south, 30 mm low in the north, in
    /// between as designed; one point far above it and one beside it.
    fn new(tag: &str) -> Self {
        let held = test_held_lock();
        let mut points = Vec::new();
        for (i, j) in (0..=70).flat_map(|i| (0..=70).map(move |j| (i, j))) {
            let (x, y) = (3.0 + f64::from(i) * 0.2, 3.0 + f64::from(j) * 0.2);
            let off = if y < 8.0 { 0.040 } else if y > 12.0 { -0.030 } else { 0.0 };
            points.push(DVec3::new(E + x, N + y, 50.0 + x / 2.0 + off));
        }
        points.push(DVec3::new(E + 10.0, N + 10.0, 75.0));
        points.push(DVec3::new(E - 6.0, N + 10.0, 50.0));
        Self::on(&file(tag, &points), held)
    }

    /// The cloud of a file, and the batter.
    fn on(path: &std::path::Path, held: std::sync::MutexGuard<'static, ()>) -> Self {
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 6;
        attach(&mut app, "-POINTCLOUDATTACH", path);
        crate::scene::model::point_cloud::load(path);
        surface(&mut app, "Batter", 0.0);
        run(&mut app, "POINTCLOUDCOMPARE");
        let mut site = Self { app, _held: held };
        site.typed(&[
            (Field::Most, "2"),
            (Field::ToleranceAbove, "10"),
            (Field::ToleranceBelow, "10"),
            (Field::LimitsAbove, "20, 50"),
            (Field::LimitsBelow, "20, 50"),
            (Field::TextHeight, "0.5"),
        ]);
        site
    }

    fn say(&mut self, message: M) {
        let task = self.app.update(Message::CloudCompare(message));
        self.app.drive_headless_task(task).expect("the window");
    }

    fn typed(&mut self, fields: &[(Field, &str)]) {
        for (field, value) in fields {
            self.say(M::Field(*field, value.to_string()));
        }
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

    fn mean_and_count(&self) -> (f64, usize) {
        let n = self.work().distances().and_then(|d| d.numbers).unwrap_or_else(|| panic!("{:?}", self.work().said));
        (n.mean, n.count)
    }

    /// The colours the drawing shows the points in.
    fn colours(&self) -> Vec<[u8; 3]> {
        drawn(&self.app).1.into_iter().map(|[r, g, b, _]| [r, g, b]).collect()
    }

    fn legend(&self) -> usize {
        self.document().entities().filter(|e| e.common().layer == LAYER_LEGEND).count()
    }

    fn texts(&self) -> Vec<String> {
        let text = |e: &EntityType| if let EntityType::Text(t) = e { Some(t.value.clone()) } else { None };
        self.document().entities().filter(|e| e.common().layer == LAYER_LEGEND).filter_map(text).collect()
    }

    /// Moves the cloud, or gives it another size.
    fn place(&mut self, up: f64, scale: f64) {
        let i = self.app.active_tab;
        let handle = cloud(&self.app).1;
        if let Some(EntityType::Extended(extended)) = self.app.tabs[i].scene.session.document.get_entity_mut(handle) {
            if let document::entities::ExtendedEntityData::PointCloudEx(data) = &mut extended.data {
                data.ucs_origin.z += up;
                data.ucs_x_direction = Vector3::new(scale, 0.0, 0.0);
                data.ucs_y_direction = Vector3::new(0.0, scale, 0.0);
                // the south west corner of the batter stays
                data.ucs_origin.x = E * (1.0 - scale);
                data.ucs_origin.y = N * (1.0 - scale);
            }
        }
        self.app.tabs[i].scene.bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    }
}

#[test]
fn the_points_are_coloured_and_what_is_kept_is_one_undo_step() {
    let mut site = Site::new("compare-app");
    assert!(site.work().cloud.is_some() && site.work().surface.as_ref().is_some_and(|s| s.1 == "Batter"));
    let own = site.colours();
    site.say(M::Compare);
    let (_, count) = site.mean_and_count();
    assert_eq!(count, 71 * 71);
    let n = site.work().distances().and_then(|d| d.numbers).expect("numbers");
    assert!((n.highest.distance - 0.040 * square()).abs() < 2e-4 && (n.lowest.distance + 0.030 * square()).abs() < 2e-4, "{n:?}");
    let painted = site.work().painted.as_ref().expect("colours");
    let mut wanted = vec![painted.colour(0.035), painted.colour(0.0), painted.colour(-0.026), NOT_MEASURED];
    assert!(wanted[0][0] > wanted[0][2] && wanted[2][2] > wanted[2][0], "red above, blue below: {wanted:?}");
    wanted.sort();
    // the drawing thins the points out, so one that stands alone may be missing
    let shown = site.colours();
    assert!(shown.iter().all(|c| wanted.contains(c)) && shown.len() >= 3, "{shown:?}, {wanted:?}");

    // other limits colour at once, without measuring again
    let above = |site: &Site| site.work().painted.as_ref().map(|p| p.sides()[0]);
    let before = above(&site);
    site.typed(&[(Field::LimitsAbove, "50"), (Field::ToleranceAbove, "40")]);
    assert_eq!((above(&site), before), (Some(0), Some(25 * 71)));
    // a limit inside the tolerance is said, and the colours stay as they were
    site.typed(&[(Field::LimitsAbove, "20, 50")]);
    assert_eq!(above(&site), Some(0));
    assert!(site.work().said.is_some() && site.app.palettes.cloud_compare.changed());
    site.typed(&[(Field::ToleranceAbove, "10")]);
    assert_eq!(above(&site), before);

    let folder = tempfile::tempdir().expect("a folder");
    let report = folder.path().join("batter.txt");
    site.say(M::ReportFile(Some(report.clone())));
    let text = std::fs::read_to_string(&report).expect("the report");
    assert!(text.contains("Batter") && text.contains("+36") && !text.contains("OUT OF DATE"), "{text}");
    assert!(std::fs::read_to_string(report.with_extension("csv")).expect("the table").contains("# Colours"));

    assert_eq!(site.legend(), 0);
    // nothing is written to a cloud on a locked layer
    let lock = |site: &mut Site, on: bool| {
        let i = site.app.active_tab;
        let layer = site.document().get_entity(cloud(&site.app).1).expect("the cloud").common().layer.clone();
        site.app.tabs[i].scene.session.document.layers.get_mut(&layer).expect("the layer").flags.locked = on;
    };
    lock(&mut site, true);
    site.say(M::Keep);
    assert!(site.legend() == 0 && Typed::read(site.document(), cloud(&site.app).1).is_none());
    lock(&mut site, false);
    site.say(M::Keep);
    let legend = site.legend();
    assert!(legend > 10, "{:?}", site.work().said);
    let handle = cloud(&site.app).1;
    let kept = Typed::read(site.document(), handle).expect("the settings");
    assert_eq!((kept.0.get(Field::LimitsAbove), &kept.1), ("20, 50", &Kept::Surface(Handle::new(super::surfaces::surfaces(site.document())[0].1))));
    // again: the old legend goes, and it still is up to date
    assert!(!site.outdated());
    site.say(M::Keep);
    assert_eq!(site.legend(), legend);
    run(&mut site.app, "U");
    assert_eq!(site.legend(), legend);
    run(&mut site.app, "U");
    assert_eq!(site.legend(), 0);
    assert!(Typed::read(site.document(), handle).is_none());
    run(&mut site.app, "REDO");
    assert_eq!(site.legend(), legend);
    let texts = site.texts();
    assert!(texts.iter().any(|t| t.contains("cloud above the surface")), "{texts:?}");

    for name in ["compared.dwg", "compared.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            let reply = site.app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        assert_eq!(site.legend(), legend, "{name}");
        assert_eq!(site.texts().len(), texts.len(), "{name}");
        let handle = cloud(&site.app).1;
        let tagged = |e: &&EntityType| e.common().extended_data.get_record(APP).is_some();
        assert_eq!(site.document().entities().filter(tagged).count(), legend + 1, "{name}");
        assert_eq!(Typed::read(site.document(), handle), Some(kept.clone()), "{name}");
        // the window takes them up again, and compares as before
        run(&mut site.app, "POINTCLOUDCOMPARE");
        assert_eq!(site.app.palettes.cloud_compare.typed, kept.0, "{name}");
        site.say(M::Compare);
        assert_eq!(site.mean_and_count().1, count, "{name}");
        site.say(M::Keep);
        assert_eq!(site.legend(), legend, "{name}: the legend is replaced");
    }
    site.say(M::OwnColours);
    assert_eq!(site.colours(), own);
    site.say(M::Close);
    assert!(site.app.palettes.cloud_compare.work.is_none() && !site.app.palettes.cloud_compare.show);
    // without a surface there is nothing to compare with, and it is said
    let i = site.app.active_tab;
    let gone = super::surfaces::surfaces(site.document())[0].1;
    site.app.tabs[i].scene.erase_entities(&[Handle::new(gone)]);
    run(&mut site.app, "POINTCLOUDCOMPARE");
    assert!(site.app.cloud_compare_seen(i).surfaces.is_empty() && site.work().surface.is_none());
    site.say(M::Compare);
    assert!(site.work().outcome.is_none() && site.work().said.is_some());
}

#[test]
fn a_cloud_or_a_surface_that_changes_makes_it_out_of_date() {
    let mut site = Site::new("compare-stale");
    let own = site.colours();
    site.say(M::Compare);
    let flat = site.mean_and_count();
    assert!(!site.outdated() && site.colours() != own);
    // at the scale of the plan, about a corner: the slope is a little steeper
    site.place(0.0, 0.9996);
    assert!(site.outdated());
    assert_eq!(site.colours(), own, "colours of another place do not show");
    // what is out of date is not kept
    site.say(M::Keep);
    assert_eq!(site.legend(), 0);
    site.say(M::Compare);
    assert!(!site.outdated());
    // x is 0.9996 as large and the height is not: 0.0004 x / 2 too high
    let (mean, count) = site.mean_and_count();
    assert_eq!(count, flat.1);
    assert!((mean - flat.0 - 0.0004 * 10.0 / 2.0 * square()).abs() < 2e-5, "{mean} {flat:?}");
    // the surface goes, and another one of its name comes
    let i = site.app.active_tab;
    let old = super::surfaces::surfaces(site.document())[0].1;
    site.app.tabs[i].scene.erase_entities(&[Handle::new(old)]);
    surface(&mut site.app, "Batter", 0.1);
    assert!(site.outdated());
    let folder = tempfile::tempdir().expect("a folder");
    let report = folder.path().join("old.txt");
    site.say(M::ReportFile(Some(report.clone())));
    assert!(std::fs::read_to_string(&report).expect("the report").contains("OUT OF DATE"));
    site.say(M::Compare);
    assert!((site.mean_and_count().0 - mean + 0.1 * square()).abs() < 1e-5);
    // another way of measuring waits for Compare
    site.say(M::Way(Way::Height));
    assert!(site.app.palettes.cloud_compare.changed() && !site.outdated());
    let legend = site.legend();
    site.say(M::Keep);
    assert_eq!(site.legend(), legend);
}

/// The scan file is written anew, ten seconds later, and nothing else happens.
fn replace_the_scan(site: &Site) -> std::path::PathBuf {
    let path = point_cloud::resolve_source(site.document(), cloud(&site.app).2).expect("its file");
    let bytes = std::fs::read(&path).expect("the scan");
    std::fs::write(&path, bytes).expect("written");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    std::fs::OpenOptions::new().write(true).open(&path).and_then(|f| f.set_modified(later)).expect("its time");
    path
}

#[test]
fn a_scan_file_that_was_replaced_is_out_of_date() {
    let mut site = Site::new("compare-replaced");
    site.say(M::Compare);
    assert!(!site.outdated());
    let path = replace_the_scan(&site);
    assert!(site.outdated(), "the window sees it");
    crate::scene::model::point_cloud::test_wait_for_read(&path);
    assert!(site.outdated(), "read again, it still is another file");
    site.say(M::Compare);
    assert!(!site.outdated());
}

#[test]
fn keep_and_the_report_look_for_a_replaced_scan_file() {
    let mut site = Site::new("compare-replaced-keep");
    site.say(M::Compare);
    assert!(!site.outdated());
    // the window is not drawn again before the press
    replace_the_scan(&site);
    site.say(M::Keep);
    assert_eq!(site.legend(), 0);
    let folder = tempfile::tempdir().expect("a folder");
    let report = folder.path().join("replaced.txt");
    site.say(M::ReportFile(Some(report.clone())));
    assert!(std::fs::read_to_string(&report).expect("the report").contains("OUT OF DATE"));
}

#[test]
fn colours_of_other_settings_are_not_kept() {
    let mut site = Site::new("compare-step");
    site.say(M::Compare);
    site.typed(&[(Field::LimitsAbove, ""), (Field::LimitsBelow, "")]);
    let before = site.colours();
    assert!(site.app.palettes.cloud_compare.colours_as_typed());
    // it reads as a number, and gives more colours than there can be
    site.typed(&[(Field::Step, "0.0001")]);
    assert!(site.app.palettes.cloud_compare.typed.colours().is_ok());
    assert!(site.colours() == before && site.work().said.is_some());
    site.say(M::Keep);
    assert!(site.legend() == 0 && Typed::read(site.document(), cloud(&site.app).1).is_none());
    assert!(!site.app.palettes.cloud_compare.colours_as_typed());
    let folder = tempfile::tempdir().expect("a folder");
    let report = folder.path().join("step.txt");
    site.say(M::ReportFile(Some(report.clone())));
    assert!(!report.exists());
    site.typed(&[(Field::Step, "20")]);
    assert!(site.app.palettes.cloud_compare.colours_as_typed());
    site.say(M::ReportFile(Some(report.clone())));
    assert!(report.exists());
    site.say(M::Keep);
    assert_eq!(Typed::read(site.document(), cloud(&site.app).1).expect("the settings").0.get(Field::Step), "20");
}

#[test]
fn thirty_limits_are_there_after_a_save() {
    let mut site = Site::new("compare-many");
    let limits = (0..30).map(|k| format!("{}.123456", 11 + k)).collect::<Vec<_>>().join(" ");
    site.typed(&[(Field::LimitsAbove, &limits), (Field::LimitsBelow, &limits)]);
    site.say(M::Compare);
    site.say(M::Keep);
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["many.dwg", "many.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            assert_eq!(site.app.automation_op(&request.to_string())["ok"], true, "{name}, {op}");
        }
        let (kept, _) = Typed::read(site.document(), cloud(&site.app).1).expect("the settings");
        assert_eq!([Field::LimitsAbove, Field::LimitsBelow].map(|f| kept.get(f).to_string()), [limits.clone(), limits.clone()], "{name}");
    }
}

#[test]
fn a_run_is_cancelled_and_an_old_answer_is_not_used() {
    let mut site = Site::new("compare-stop");
    let own = site.colours();
    let task = site.app.update(Message::CloudCompare(M::Compare));
    let id = site.work().running.as_ref().expect("it runs").id;
    site.say(M::Cancel);
    assert!(site.work().running.is_none() && site.work().said.is_some());
    site.app.drive_headless_task(task).expect("the run");
    site.say(M::Finished(id));
    assert!(site.work().outcome.is_none());
    assert_eq!(site.colours(), own);
    // the cloud moves while it runs
    let task = site.app.update(Message::CloudCompare(M::Compare));
    site.place(1.0, 1.0);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.work().outcome.is_none());
    assert_eq!(site.work().said.as_deref(), Some(crate::tr!("cloud-compare", "changed-meanwhile").as_str()));
    // closed while it runs
    let task = site.app.update(Message::CloudCompare(M::Compare));
    site.say(M::Close);
    site.app.drive_headless_task(task).expect("the run");
    assert!(site.app.palettes.cloud_compare.work.is_none());
    // a view that draws no points says so, and a press turns it
    run(&mut site.app, "POINTCLOUDCOMPARE");
    let i = site.app.active_tab;
    assert!(site.app.cloud_compare_seen(i).without_points);
    site.say(M::ShowPoints);
    assert!(!site.app.cloud_compare_seen(i).without_points);
    // a value is missing: nothing starts
    run(&mut site.app, "POINTCLOUDCOMPARE");
    site.typed(&[(Field::Most, "")]);
    site.say(M::Compare);
    assert!(site.work().running.is_none() && site.work().outcome.is_none());
}

#[test]
fn a_cloud_without_normals_gets_them_for_its_colouring() {
    let mut site = Site::new("compare-normals");
    let handle = cloud(&site.app).1;
    let i = site.app.active_tab;
    // the file has none
    site.app.stylize_point_clouds_for_test(i, &[handle], 3);
    assert_ne!(cloud(&site.app).2.stylization_type, 3);
    site.typed(&[(Field::Radius, "1"), (Field::Spacing, "0.2")]);
    // high above the batter: the normals look up
    run(&mut site.app, &format!("{PICKED} scanner {:X} {} {} 90", handle.value(), E + 10.0, N + 10.0));
    assert!(site.app.cloud_compare_seen(i).scanner_known);
    site.say(M::FindNormals);
    let found = site.work().outcome.as_ref().and_then(|o| o.normals.as_ref()).expect("normals");
    assert!(found.good > 4500 && found.left.iter().sum::<usize>() + found.good == 71 * 71 + 2, "{:?}", found.left);
    site.app.stylize_point_clouds_for_test(i, &[handle], 3);
    assert_eq!(cloud(&site.app).2.stylization_type, 3, "{}", history(&site.app));
    let up = [(-1.0 / 5f64.sqrt() + 1.0) * 127.5, 127.5, (square() + 1.0) * 127.5];
    let near = |c: &[u8; 3]| c.iter().zip(up).all(|(c, u)| (f64::from(*c) - u).abs() < 3.0);
    assert!(site.colours().iter().any(near), "{:?}, {up:?}", site.colours());
    // the scanner goes into the drawing with the rest
    site.say(M::Way(Way::AlongNormal));
    site.say(M::Compare);
    assert!(site.work().painted.is_some(), "{:?}", site.work().said);
    site.say(M::Keep);
    let kept = CloudAlign::of(site.document().get_entity(handle).expect("the cloud").common()).scanner.expect("the scanner");
    assert!((kept[2] - 90.0).abs() < 1e-6);
}

/// A LAS 1.4 file with a class of the user's own, 70, and plants over it: read,
/// chosen, named, coloured, changed by hand to another own class, and kept.
#[test]
fn a_class_of_the_users_own_is_compared_alone() {
    use crate::scene::model::point_cloud::classes::color;
    use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
    let held = test_held_lock();
    let mut points = Vec::new();
    for (i, j) in (0..=70).flat_map(|i| (0..=70).map(move |j| (i, j))) {
        let (x, y) = (3.0 + f64::from(i) * 0.2, 3.0 + f64::from(j) * 0.2);
        for (up, class) in [(0.040, 70), (0.5, 5)] {
            let at = [x, y, 50.0 + x / 2.0 + up].map(|v| (v * 1000.0).round() as i32);
            points.push(TestPoint { at, class, ..Default::default() });
        }
    }
    let mut las = TestFile::new(4, 7, points);
    las.offset = [E, N, 0.0];
    let path = las.write("compare-own-class.las");
    let mut site = Site::on(&path, held);
    let i = site.app.active_tab;
    let half = 71 * 71;
    let classes = |site: &Site| site.app.cloud_compare_seen(i).classes.expect("read").to_vec();
    assert_eq!(classes(&site), [(5, half), (70, half)]);
    // all are in at first
    site.say(M::Compare);
    assert_eq!(site.mean_and_count().1, 2 * half);
    site.say(M::Class(5));
    assert!(site.app.palettes.cloud_compare.changed(), "the choice waits for Compare");
    site.say(M::ClassName(70, "lining".into()));
    site.say(M::Compare);
    let (mean, count) = site.mean_and_count();
    assert!(count == half && (mean - 0.040 * square()).abs() < 1e-3, "{mean} {count}");
    assert!(!site.app.palettes.cloud_compare.changed() && !site.outdated());
    let shown = site.colours();
    assert!(shown.contains(&NOT_MEASURED) && shown.len() == 2, "{shown:?}");

    // by hand to another own class, in the south half
    let handle = cloud(&site.app).1;
    let mut outline = document::entities::LwPolyline::new();
    let corners = [(0.0, 0.0), (20.0, 0.0), (20.0, 9.9), (0.0, 9.9)];
    outline.vertices = corners.map(|(x, y)| document::entities::LwVertex::new(document::types::Vector2::new(E + x, N + y))).into();
    outline.is_closed = true;
    let outline = site.app.tabs[i].scene.add_entity(EntityType::LwPolyline(outline));
    site.app.tabs[i].scene.session.deselect_all();
    site.app.tabs[i].scene.select_entity(handle, false);
    site.app.tabs[i].scene.select_entity(outline, false);
    run(&mut site.app, "POINTCLOUDCLASSIFY SET=255 FROM=70");
    let south = 35 * 71;
    assert_eq!(classes(&site), [(5, half), (70, half - south), (255, south)], "{}", history(&site.app));
    assert!(site.outdated(), "its classes are others now");
    site.app.stylize_point_clouds_for_test(i, &[handle], 6);
    let mut own = [5, 70, 255].map(color).to_vec();
    own.sort();
    assert_eq!(site.colours(), own);
    // a class that came after the choice is not in it
    site.say(M::Compare);
    assert_eq!(site.mean_and_count().1, half - south);
    site.say(M::NoClass);
    site.say(M::Compare);
    assert!(site.work().outcome.is_none());
    assert_eq!(site.work().said.as_deref(), Some(crate::tr!("cloud-compare", "none-of-class").as_str()));
    site.say(M::Class(70));
    site.say(M::Class(255));
    site.say(M::Compare);
    assert_eq!(site.mean_and_count().1, half);

    let folder = tempfile::tempdir().expect("a folder");
    let report = folder.path().join("lining.txt");
    site.say(M::ReportFile(Some(report.clone())));
    let text = std::fs::read_to_string(&report).expect("the report");
    assert!(text.contains("70 lining, 255"), "{text}");
    site.say(M::Keep);
    let kept = Typed::read(site.document(), handle).expect("the settings").0;
    assert_eq!(kept.classes, Some([70, 255].into()));
    for name in ["classes.dwg", "classes.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            let reply = site.app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        run(&mut site.app, "POINTCLOUDCOMPARE");
        let typed = &site.app.palettes.cloud_compare.typed;
        assert_eq!((&typed.classes, typed.names[&70].as_str()), (&kept.classes, "lining"), "{name}");
        assert!(site.texts().iter().any(|t| t == "Classes: 70 lining, 255"), "{name}: {:?}", site.texts());
    }
    let _ = std::fs::remove_file(path);
}

/// Everything on one line, run from a script, with the prefix and without it,
/// and with the window closed: the next row waits for the answer.
#[test]
fn a_script_compares_with_one_line() {
    let mut site = Site::new("compare-script");
    site.say(M::Compare);
    let by_hand = site.mean_and_count();
    // the window says the line it ran
    let built = history(&site.app).lines().rfind(|l| l.contains("POINTCLOUDCOMPARE CLOUD")).expect("the line").trim().to_string();
    let built = built[built.find("POINTCLOUDCOMPARE").expect("its name")..].to_string();
    assert!(built.contains("SURFACE \"Batter\"") && built.contains("TOLERANCE \"0.01,0.01\""), "{built}");
    site.say(M::OwnColours);
    site.say(M::Close);
    let own = site.colours();
    let folder = tempfile::tempdir().expect("a folder");
    let typed = "POINTCLOUDCOMPARE SURFACE batter MAXDISTANCE 2 TOLERANCE 0.01 LIMITS 0.02,0.05 HEIGHT 0.5 CLASSNAME \"70=lining\"";
    for (k, line) in [typed.to_string(), format!("_{typed}"), built.clone(), format!("_{built}")].into_iter().enumerate() {
        let report = folder.path().join(format!("report {k}.txt"));
        // the rows after it need its answer: one undo step, and it is gone
        let script = format!("{line} KEEP YES REPORT \"{}\"\nPOINTCLOUDCOMPARE\n", report.display());
        let task = site.app.run_script("compare.scr", &script);
        site.app.drive_headless_task(task).expect("the script");
        assert!(!site.app.cloud_compare_busy() && site.app.scripts.script_queue.is_empty());
        assert_eq!(site.mean_and_count(), by_hand, "{line}");
        assert!(site.legend() > 10 && site.colours() != own, "{line}");
        let text = std::fs::read_to_string(&report).unwrap_or_else(|why| panic!("{why}: {}", history(&site.app)));
        assert!(text.contains("Batter") && text.contains("+36"), "{text}");
        assert!(report.with_extension("csv").exists());
        assert!(site.app.palettes.cloud_compare.show, "the bare name opens the window");
        run(&mut site.app, "U");
        assert_eq!(site.legend(), 0);
        site.say(M::OwnColours);
        site.say(M::Close);
        assert_eq!(site.colours(), own);
    }
    // a script waits while it runs
    let task = site.app.dispatch_command(typed);
    assert!(site.app.script_busy());
    let errors = site.app.command_line.error_revision;
    let _ = site.app.dispatch_command(typed);
    assert_ne!(site.app.command_line.error_revision, errors, "one at a time");
    site.app.drive_headless_task(task).expect("the run");
    assert!(!site.app.script_busy());
    // what is wrong is an error, and nothing runs
    let handle = cloud(&site.app).1.value();
    for (line, said) in [
        ("SURFACE Bank MAXDISTANCE 2", "Bank"),
        ("CLOUD other MAXDISTANCE 2", "other"),
        ("TOLERANCE 0.01", "POINTCLOUDCOMPARE:"),
        ("MAXDISTANCE 2 STEP 0.0000001", "POINTCLOUDCOMPARE:"),
        ("MAXDISTANCE 2 DEPTH 3", "DEPTH"),
    ] {
        let before = site.app.command_line.error_revision;
        run(&mut site.app, &format!("POINTCLOUDCOMPARE {line}"));
        assert_ne!(site.app.command_line.error_revision, before, "{line}");
        assert!(history(&site.app).contains(said), "{line}: {}", history(&site.app));
    }
    // the normals alone, with the scanner on the line
    run(&mut site.app, &format!("_POINTCLOUDCOMPARE CLOUD {handle:X} NORMALSONLY YES RADIUS 1 SPACING 0.2 SCANNER {},{},90", E + 10.0, N + 10.0));
    assert!(site.work().outcome.as_ref().is_some_and(|o| o.normals.as_ref().is_some_and(|n| n.good > 4500)), "{}", history(&site.app));
}

/// A drawing that opens works nothing out: the cloud has its own colours. One
/// without the data keeps the colouring it had.
#[test]
fn an_opened_drawing_shows_the_cloud_as_it_was() {
    let mut site = Site::new("compare-opened");
    let handle = cloud(&site.app).1;
    let i = site.app.active_tab;
    site.app.stylize_point_clouds_for_test(i, &[handle], 0);
    let (own, colouring) = (site.colours(), cloud(&site.app).2.stylization_type);
    site.say(M::Compare);
    assert_ne!(site.colours(), own);
    site.say(M::Keep);
    assert_eq!(cloud(&site.app).2.stylization_type, colouring);
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("kept.dwg");
    for op in ["save", "open"] {
        let request = serde_json::json!({ "op": op, "path": path });
        assert_eq!(site.app.automation_op(&request.to_string())["ok"], true);
    }
    let kept = site.document().get_entity(cloud(&site.app).1).expect("the cloud").common().extended_data.get_record(APP).expect("the data").clone();
    use document::xdata::XDataValue;
    let handles: Vec<u64> = kept.values.iter().filter_map(|v| if let XDataValue::Handle(h) = v { Some(h.value()) } else { None }).collect();
    assert_eq!(handles, [cloud(&site.app).1.value(), super::surfaces::surfaces(site.document())[0].1]);
    assert!(kept.values.iter().all(|v| matches!(v, XDataValue::Handle(_) | XDataValue::String(_))), "settings and handles only");
    assert!(!site.app.cloud_compare_busy());
    assert_eq!(cloud(&site.app).2.stylization_type, colouring);
}
