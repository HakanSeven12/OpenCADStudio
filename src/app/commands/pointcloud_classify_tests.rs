//! POINTCLOUDCLASSIFY on a cloud made in the test at survey coordinates
//! (E 500 000 / N 6 900 000): a ground that falls 5 % to the east, a tree
//! and points that float high above everything, so the truth of every point
//! is known.

use super::*;
use crate::modules::insert::pc_attach::PointCloudPlacement;
use crate::modules::insert::pc_attach::AttachOptions;
use crate::scene::model::point_cloud::test_scan_file_of;
use glam::DVec3;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// The settings of the test clouds, as typed.
pub(in crate::app::commands) const SETTINGS_TYPED: &str = "NEIGHBOURS=8 SIGMA=2.5 NOISERADIUS=2 MINNEIGHBOURS=3 NOISEROUNDS=3 \
LOWNOISE=0.5 HIGHNOISE=3 DROP=1 CLOTHSIZE=0.5 RIGIDNESS=0.5 ITERATIONS=50 STEP=1 THRESHOLD=0.5 \
SEARCHRADIUS=1.5 MARGIN=1 MAXSLOPE=1 SUPPORTRADIUS=0.7 SLOPEFIT=0.3 SLOPEPASSES=3 PLANEFIT=2 \
PLANEPOINTS=6 PLANEPASSES=3 INDEXCELL=1 SURFACECELL=1 LOWVEG=0.5 MEDIUMVEG=2 HIGHVEG=5 VEGTOP=1000 \
BUILDINGHEIGHT=2 BUILDINGRADIUS=2 FLATNESS=0.3 BUILDINGSIZE=6 BUILDINGPOINTS=12";

fn ground(x: f64) -> f64 {
    20.0 - 0.05 * x
}

/// The site: a ground grid of 0.5 m over 40 m by 40 m, a cone-shaped tree
/// 6 m high in the middle, and three points far above it all. The first
/// `ground_points` points are the ground.
fn site() -> (Vec<[f64; 3]>, usize) {
    let mut points = Vec::new();
    for i in 0..=80 {
        for j in 0..=80 {
            let (x, y) = (i as f64 * 0.5, j as f64 * 0.5);
            points.push([E + x, N + y, ground(x)]);
        }
    }
    let ground_points = points.len();
    // From 1 m up: a point within THRESHOLD (0.5 m) of the ground is ground.
    for level in 2..=12 {
        let t = level as f64 / 12.0;
        let r = 2.0 * (1.0 - t) + 0.2;
        for k in 0..16 {
            let a = k as f64 / 16.0 * std::f64::consts::TAU;
            let (x, y) = (20.0 + r * a.cos(), 20.0 + r * a.sin());
            points.push([E + x, N + y, ground(x) + 6.0 * t]);
        }
    }
    for (x, y) in [(5.0, 5.0), (30.0, 10.0), (12.0, 33.0)] {
        points.push([E + x, N + y, ground(x) + 40.0]);
    }
    (points, ground_points)
}

/// A drawing with the site attached as a point cloud, and the cloud.
fn app_with_site(tag: &str) -> (OpenCADStudio, Handle, std::path::PathBuf, usize) {
    app_with_site_attached(tag, AttachOptions::default())
}

fn app_with_site_attached(tag: &str, options: AttachOptions) -> (OpenCADStudio, Handle, std::path::PathBuf, usize) {
    let (points, ground_points) = site();
    let (app, handle, path) = app_with_points(tag, &points, options);
    (app, handle, path, ground_points)
}

fn app_with_points(tag: &str, points: &[[f64; 3]], options: AttachOptions) -> (OpenCADStudio, Handle, std::path::PathBuf) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let path = test_scan_file_of(tag, points);
    let i = app.active_tab;
    let placement = PointCloudPlacement {
        path: path.clone(),
        insertion: DVec3::ZERO,
        axes: [DVec3::X, DVec3::Y, DVec3::Z],
        options,
    };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).expect("the attach");
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find(|e| matches!(e, document::EntityType::Extended(x) if matches!(x.data, document::entities::ExtendedEntityData::PointCloudEx(_))))
        .map(|e| e.common().handle)
        .expect("the cloud");
    (app, handle, path)
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.update(Message::Command(line.to_string()));
    app.drive_headless_task(task).expect("the command");
}

fn history(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn select(app: &mut OpenCADStudio, handle: Handle) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, false);
}

#[test]
fn the_settings_not_typed_are_named_and_nothing_runs() {
    let (mut app, handle, path, _) = app_with_site("classify-missing");
    select(&mut app, handle);
    run(&mut app, "POINTCLOUDCLASSIFY NEIGHBOURS=8 SIGMA=2.5");
    let said = history(&app);
    assert!(said.contains("not typed yet: NOISERADIUS, MINNEIGHBOURS"), "{said}");
    assert!(!said.contains("NEIGHBOURS, SIGMA"), "{said}");
    assert!(app.dialogs.pointcloud_classify.job.is_none());
    assert!(point_cloud::classes::get(&path, site().0.len()).is_none());
    run(&mut app, "POINTCLOUDCLASSIFY COLOUR=2");
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("\"COLOUR\" is no setting"));
    run(&mut app, "POINTCLOUDCLASSIFY RIGIDNESS=3");
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("RIGIDNESS is a number from 0 to 1"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_run_finds_the_ground_keeps_the_classes_and_writes_the_report() {
    let (mut app, handle, path, ground_points) = app_with_site("classify-run");
    select(&mut app, handle);
    let report = std::env::temp_dir().join(format!("ocs-classify-report-{}.txt", std::process::id()));
    run(&mut app, &format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED} REPORT={}", report.display()));
    assert!(app.dialogs.pointcloud_classify.job.is_none(), "the run has ended: {}", history(&app));
    let total = site().0.len();
    let classes = point_cloud::classes::get(&path, total).expect("classes kept");
    let found_ground = classes.values[..ground_points].iter().filter(|c| **c == 2).count();
    let wrong_ground = classes.values[ground_points..].iter().filter(|c| **c == 2).count();
    assert!(found_ground as f64 >= 0.98 * ground_points as f64, "ground found {found_ground} of {ground_points}");
    assert!(wrong_ground <= 3, "tree or noise called ground: {wrong_ground}");
    assert!(classes.values[total - 3..].iter().all(|c| *c == 18), "the floating points are high noise: {:?}", &classes.values[total - 3..]);
    let said = history(&app);
    assert!(said.contains("ground"), "{said}");
    let text = std::fs::read_to_string(&report).expect("the text report");
    assert!(text.contains("ground") && text.contains("cloth resolution"), "{text}");
    let csv = std::fs::read_to_string(report.with_extension("csv")).expect("the csv report");
    assert!(csv.starts_with("kind,name,value"), "{csv}");
    // The attached file is never changed.
    let (points, _) = site();
    assert_eq!(std::fs::read(&path).unwrap(), std::fs::read(test_scan_file_of("classify-run-again", &points)).unwrap());
    for f in [report.clone(), report.with_extension("csv"), path] {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn a_hall_and_a_level_behind_a_wall_are_named() {
    // a hall of 12 by 10 m, 6 m high, and a level 3 m up behind a wall that
    // runs across the site, all with their walls
    let raised = |x: f64, y: f64| if (10.0..=22.0).contains(&x) && (8.0..=18.0).contains(&y) { 6.0 } else if y >= 30.0 { 3.0 } else { 0.0 };
    let mut points = Vec::new();
    for i in 0..=80 {
        for j in 0..=80 {
            let (x, y) = (i as f64 * 0.5, j as f64 * 0.5);
            let beside = [(-0.5, 0.0), (0.5, 0.0), (0.0, -0.5), (0.0, 0.5)].map(|(dx, dy)| raised(x + dx, y + dy));
            let (top, foot) = (raised(x, y), beside.into_iter().fold(raised(x, y), f64::min));
            points.extend((0..).map(|k| top - 0.5 * f64::from(k)).take_while(|h| *h >= foot).map(|h| [E + x, N + y, ground(x) + h]));
        }
    }
    let (mut app, handle, path) = app_with_points("classify-raised", &points, AttachOptions::default());
    select(&mut app, handle);
    let report = std::env::temp_dir().join(format!("ocs-classify-raised-{}.txt", std::process::id()));
    run(&mut app, &format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED} REPORT={}", report.display()));
    let said = history(&app);
    let hall = "12.0 x 10.0, 6.";
    assert!(said.contains("1 raised patch(es) with steep sides all round were taken for buildings") && said.contains(hall), "{said}");
    assert!(said.contains("1 raised patch(es) with steep sides stayed ground") && said.contains("40.0 x "), "{said}");
    let text = std::fs::read_to_string(&report).expect("the text report");
    assert!(text.contains(hall) && text.contains("kept as ground"), "{text}");
    let csv = std::fs::read_to_string(report.with_extension("csv")).expect("the csv report");
    assert!(csv.contains("raised_building,") && csv.contains("raised_ground,"), "{csv}");
    for f in [report.clone(), report.with_extension("csv"), path] {
        let _ = std::fs::remove_file(f);
    }
}

/// A cloud scaled to the grid in plan and not in height is classified as it
/// stands in the drawing: its ground, tree and noise are found as well.
#[test]
fn a_plan_scaled_apart_from_the_heights_is_classified_too() {
    let options = AttachOptions {
        georeference: crate::command::requests::CloudGeoreference { scaled: false, factor: Some(0.9997), ..Default::default() },
        ..AttachOptions::default()
    };
    let (mut app, handle, path, ground_points) = app_with_site_attached("classify-scaled", options);
    let i = app.active_tab;
    let taken = crate::app::commands::surfaces::cloud_points(&app.tabs[i].scene.session.document).remove(0).2;
    assert!((taken[ground_points - 1][0] - taken[0][0] - 40.0 * 0.9997).abs() < 1e-3);
    select(&mut app, handle);
    run(&mut app, &format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED}"));
    let total = site().0.len();
    let classes = point_cloud::classes::get(&path, total).expect("classes kept");
    let ground = |part: &[u8]| part.iter().filter(|class| **class == 2).count();
    assert!(ground(&classes.values[..ground_points]) as f64 >= 0.98 * ground_points as f64);
    assert!(ground(&classes.values[ground_points..]) <= 3);
    assert!(classes.values[total - 3..].iter().all(|class| *class == 18));
    let _ = std::fs::remove_file(path);
}

#[test]
fn classification_colours_are_allowed_only_once_the_cloud_has_classes() {
    let (mut app, handle, path, _) = app_with_site("classify-stylize");
    let i = app.active_tab;
    app.stylize_point_clouds_for_test(i, &[handle], 6);
    assert!(history(&app).contains("does not support this stylization type"), "{}", history(&app));
    select(&mut app, handle);
    run(&mut app, &format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED}"));
    app.stylize_point_clouds_for_test(i, &[handle], 6);
    assert!(history(&app).ends_with("1 point cloud(s) stylized"), "{}", history(&app));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_cancelled_run_keeps_no_classes() {
    let (mut app, handle, path, _) = app_with_site("classify-cancel");
    select(&mut app, handle);
    // Started without being driven, then cancelled before it ends.
    let task = app.update(Message::Command(format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED}")));
    assert!(app.dialogs.pointcloud_classify.job.is_some());
    run(&mut app, "POINTCLOUDCLASSIFY CANCEL");
    assert!(history(&app).contains("cancelled, no classes kept"));
    app.drive_headless_task(task).expect("the run ends");
    assert!(point_cloud::classes::get(&path, site().0.len()).is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_ground_filter_keeps_only_the_ground_points_of_a_classified_cloud() {
    use crate::ui::window::surface_dialogs::{CloudArea, CloudRow};
    let (points, ground_points) = site();
    let nodes = std::sync::Arc::new(Vec::new());
    let ranks = vec![(0u32, 0u32); points.len()];
    let mut classes = vec![5u8; points.len()];
    classes[..ground_points].iter_mut().for_each(|c| *c = 2);
    let mut row = CloudRow::new(CloudArea::Cloud, "site".into(), points.clone(), ranks.clone(), nodes.clone()).with_classes(Some(classes));
    row.set_ground_only(true);
    assert_eq!(row.kept.len(), ground_points);
    row.set_ground_only(false);
    assert_eq!(row.kept.len(), points.len());
    // A cloud without classes cannot be filtered.
    let mut plain = CloudRow::new(CloudArea::Cloud, "site".into(), points.clone(), ranks, nodes);
    plain.set_ground_only(true);
    assert_eq!(plain.kept.len(), points.len());
}

/// A richer made-up yard for the pictures: a ground falling 5 % to the
/// east with a ditch, four trees, a building with a flat roof, a car and
/// noise, points spread a little off a 0.4 m grid.
fn yard() -> Vec<[f64; 3]> {
    let mut seed: u64 = 7;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let g = |x: f64, y: f64| 20.0 - 0.05 * x - 1.2 * (-((y - 45.0) / 1.5).powi(2)).exp();
    let mut points = Vec::new();
    let building = |x: f64, y: f64| (10.0..22.0).contains(&x) && (8.0..18.0).contains(&y);
    for i in 0..150 {
        for j in 0..150 {
            let (x, y) = (i as f64 * 0.4 + rnd() * 0.3, j as f64 * 0.4 + rnd() * 0.3);
            if building(x, y) {
                // The roof, 6 m up; no ground is seen under it.
                points.push([E + x, N + y, g(16.0, 13.0) + 6.0]);
            } else {
                points.push([E + x, N + y, g(x, y) + (rnd() - 0.5) * 0.03]);
            }
        }
    }
    for (cx, cy, h) in [(40.0, 20.0, 9.0), (48.0, 12.0, 7.0), (30.0, 52.0, 11.0), (8.0, 35.0, 5.0)] {
        for _ in 0..900 {
            let t: f64 = rnd();
            let r = (1.0 - t) * h * 0.35 * rnd().sqrt();
            let a = rnd() * std::f64::consts::TAU;
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            points.push([E + x, N + y, g(cx, cy) + 1.0 + t * (h - 1.0)]);
        }
    }
    for _ in 0..400 {
        let (x, y) = (30.0 + rnd() * 4.5, 30.0 + rnd() * 1.8);
        points.push([E + x, N + y, g(x, y) + 1.2 + rnd() * 0.3]);
    }
    for _ in 0..12 {
        let (x, y) = (rnd() * 60.0, rnd() * 60.0);
        points.push([E + x, N + y, g(x, y) + 30.0 + rnd() * 20.0]);
    }
    for _ in 0..8 {
        let (x, y) = (rnd() * 60.0, rnd() * 60.0);
        points.push([E + x, N + y, g(x, y) - 4.0 - rnd() * 3.0]);
    }
    points
}

/// Writes the yard as OCS draws it coloured by class, for the pictures:
/// `cargo test --lib pointcloud_classify_tests::pictures -- --ignored`.
#[test]
#[ignore]
fn pictures() {
    let folder = std::path::PathBuf::from("D:/OCS-test/point-cloud");
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let points = yard();
    let path = test_scan_file_of("pictures", &points);
    let i = app.active_tab;
    let placement = PointCloudPlacement { path: path.clone(), insertion: DVec3::ZERO, axes: [DVec3::X, DVec3::Y, DVec3::Z], options: AttachOptions::default() };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).unwrap();
    let handle = app.tabs[i].scene.session.document.entities()
        .find(|e| matches!(e, document::EntityType::Extended(x) if matches!(x.data, document::entities::ExtendedEntityData::PointCloudEx(_))))
        .map(|e| e.common().handle).unwrap();
    select(&mut app, handle);
    let report = folder.join("yard-report.txt");
    run(&mut app, &format!("POINTCLOUDCLASSIFY {SETTINGS_TYPED} REPORT={}", report.display()));
    app.stylize_point_clouds_for_test(i, &[handle], 6);
    let doc = &app.tabs[i].scene.session.document;
    let Some(document::EntityType::Extended(x)) = doc.get_entity(handle) else { panic!() };
    let document::entities::ExtendedEntityData::PointCloudEx(data) = &x.data else { panic!() };
    let placed = point_cloud::placed(doc, data, [255, 255, 255], None, &[], None).expect("placed");
    let mut csv = String::from("x,y,z,r,g,b\n");
    for p in &placed.instances {
        let w = |k: usize| f64::from(p.pos[k]) + f64::from(p.pos_low[k]);
        csv.push_str(&format!("{:.3},{:.3},{:.3},{},{},{}\n", w(0) - E, w(1) - N, w(2), p.color[0], p.color[1], p.color[2]));
    }
    std::fs::write(folder.join("yard-drawn.csv"), csv).unwrap();
    std::fs::write(folder.join("yard-history.txt"), history(&app)).unwrap();
    std::fs::copy(&path, folder.join("yard-made-up.rcs")).expect("a copy to try out");
    let _ = std::fs::remove_file(path);
}

#[test]
fn points_inside_a_drawn_outline_change_class_by_hand_and_undo_takes_it_back() {
    let (mut app, handle, path, ground_points) = app_with_site("classify-by-hand");
    let count = site().0.len();
    let i = app.active_tab;
    let mut square = document::entities::LwPolyline::new();
    square.vertices = [(17.0, 17.0), (23.0, 17.0), (23.0, 23.0), (17.0, 23.0)]
        .iter()
        .map(|&(x, y)| document::entities::LwVertex::new(document::types::Vector2::new(E + x, N + y)))
        .collect();
    square.is_closed = true;
    let square = app.tabs[i].scene.add_entity(document::EntityType::LwPolyline(square));
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, false);
    app.tabs[i].scene.select_entity(square, false);
    run(&mut app, "POINTCLOUDCLASSIFY SET=TREES");
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("\"TREES\" is no class"));
    // The tree stands 1 m and more above ground at level 19; the ground in
    // the square is below 19.2, so a level above 19.5 takes the tree only.
    run(&mut app, "POINTCLOUDCLASSIFY SET=HIGHVEG LOW=19.5 HIGH=100");
    let said = history(&app);
    assert!(said.contains("176 points of point cloud"), "{said}");
    let values = point_cloud::classes::get(&path, count).expect("classes by hand").values;
    assert_eq!(values.iter().filter(|v| **v == 5).count(), 176);
    assert!(values[..ground_points].iter().all(|v| *v == 1), "the ground is untouched");
    assert!(app.tabs[i].scene.session.document.entities().any(|e| matches!(e, document::EntityType::Extended(_))));
    run(&mut app, "POINTCLOUDCLASSIFY UNDO");
    let values = point_cloud::classes::get(&path, count).unwrap().values;
    assert!(values.iter().all(|v| *v == 1), "all back");
    assert!(history(&app).contains("176 points have their class back"));
    point_cloud::classes::clear(&path);
    let _ = std::fs::remove_file(path);
}
