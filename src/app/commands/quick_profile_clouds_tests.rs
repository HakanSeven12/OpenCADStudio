//! QUICKPROFILE with the point clouds of the drawing: clouds made in the
//! test at survey coordinates (E 500 000 / N 6 900 000), placed to the
//! millimetre, so every point the slice holds is known. Each cut is checked
//! against the points the drawing itself shows ([`point_cloud::placed`]).

use crate::app::OpenCADStudio;
use crate::modules::civil::quick_profile_clouds::{CloudCut, Slicer};
use crate::modules::insert::pc_attach::{AttachOptions, PointCloudPlacement};
use crate::scene::model::point_cloud::{self, test_scan_file_of};
use crate::ui::message::Message;
use crate::ui::window::quick_profile::{cloud_status, measure_text, snap, CloudState, QuickProfileMsg, PrintKind, Spot, CLOUD_POINT};
use document::entities::{ExtendedEntityData, PointCloudExCrop, PointCloudExData};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use std::sync::Arc;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// Rows of points every 0.5 m along x from 0 to 50, at `offsets` from
/// y = 10, level 20 + x / 100, placed at `(e, n)`.
fn rows(e: f64, n: f64, offsets: &[f64]) -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    for &dy in offsets {
        for k in 0..=100 {
            let x = k as f64 * 0.5;
            points.push([e + x, n + 10.0 + dy, 20.0 + x / 100.0]);
        }
    }
    points
}

/// A new drawing with the scan of `points` attached at `insertion` with
/// `axes` (each as long as the scale).
fn app_with(tag: &str, points: &[[f64; 3]], insertion: DVec3, axes: [DVec3; 3]) -> (OpenCADStudio, usize, Handle, std::path::PathBuf) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let path = test_scan_file_of(tag, points);
    let placement = PointCloudPlacement { path: path.clone(), insertion, axes, options: AttachOptions::default() };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).expect("the attach");
    let cloud = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find(|e| matches!(e, EntityType::Extended(x) if matches!(x.data, ExtendedEntityData::PointCloudEx(_))))
        .map(|e| e.common().handle)
        .expect("the cloud");
    (app, i, cloud, path)
}

/// The rows at their place, not turned or scaled.
fn app_with_rows(tag: &str, offsets: &[f64]) -> (OpenCADStudio, usize, Handle, std::path::PathBuf) {
    app_with(tag, &rows(E, N, offsets), DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z])
}

fn data_mut(app: &mut OpenCADStudio, i: usize, cloud: Handle) -> &mut PointCloudExData {
    let Some(EntityType::Extended(x)) = app.tabs[i].scene.session.document.get_entity_mut(cloud) else { panic!("no cloud") };
    let ExtendedEntityData::PointCloudEx(data) = &mut x.data else { panic!("not a cloud") };
    data
}

/// QUICKPROFILE along two clicks.
fn open(app: &mut OpenCADStudio, i: usize, a: [f64; 2], b: [f64; 2]) {
    let _ = app.dispatch_command("QUICKPROFILE");
    let command = app.tabs[i].active_cmd.as_mut().expect("QUICKPROFILE runs");
    let _ = command.on_entity_pick(Handle::NULL, DVec3::new(a[0], a[1], 0.0));
    let result = command.on_point(DVec3::new(b[0], b[1], 0.0));
    let task = app.apply_cmd_result(result);
    app.drive_headless_task(task).expect("the section");
}

fn send(app: &mut OpenCADStudio, m: QuickProfileMsg) {
    let task = app.update(Message::QuickProfile(m));
    app.drive_headless_task(task).expect("the message");
}

/// Ticks the clouds on with `thickness` and waits for the cut.
fn tick(app: &mut OpenCADStudio, thickness: &str) {
    send(app, QuickProfileMsg::Clouds);
    send(app, QuickProfileMsg::Thickness(thickness.into()));
}

fn profile(app: &OpenCADStudio, i: usize) -> &crate::ui::window::quick_profile::Profile {
    app.palettes.quick_profile.profile(app.tabs[i].id).expect("a profile")
}

fn cut(app: &OpenCADStudio, i: usize) -> Arc<CloudCut> {
    match &profile(app, i).clouds.state {
        CloudState::Done(cut) => cut.clone(),
        other => panic!("no cut: {other:?}"),
    }
}

fn status(app: &OpenCADStudio, i: usize) -> String {
    cloud_status(profile(app, i)).unwrap_or_default()
}

/// The points the drawing shows in the slice `thickness` wide along the
/// profile's line, through the same slice: chainage, level and colour.
fn drawing_slice(app: &OpenCADStudio, i: usize, thickness: f64, object_color: [u8; 3]) -> Vec<(f64, f64, [u8; 3])> {
    let doc = &app.tabs[i].scene.session.document;
    let slicer = Slicer::new(&profile(app, i).section.path, thickness);
    let mut out = Vec::new();
    for e in doc.entities() {
        let EntityType::Extended(x) = e else { continue };
        let ExtendedEntityData::PointCloudEx(data) = &x.data else { continue };
        let source = point_cloud::resolve_source(doc, data).expect("the file");
        if point_cloud::cached(&source).is_none() {
            point_cloud::test_wait_for_read(&source);
        }
        let placed = point_cloud::placed(doc, data, object_color, None, &point_cloud::hidden(data), None).expect("shown");
        for p in &placed.instances {
            let w = [0, 1, 2].map(|k| f64::from(p.pos[k]) + f64::from(p.pos_low[k]));
            if let Some(c) = slicer.station([w[0], w[1]]) {
                out.push((c, w[2], [p.color[0], p.color[1], p.color[2]]));
            }
        }
    }
    sorted(out)
}

fn sorted(mut points: Vec<(f64, f64, [u8; 3])>) -> Vec<(f64, f64, [u8; 3])> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points
}

fn cut_points(cut: &CloudCut) -> Vec<(f64, f64, [u8; 3])> {
    sorted(cut.points.iter().map(|p| (p.chainage, p.elevation, p.color)).collect())
}

/// The cut holds the same points as the drawing shows, to a tenth of a
/// millimetre, in the same colours.
fn same_as_drawing(cut: &CloudCut, drawing: &[(f64, f64, [u8; 3])]) {
    let got = cut_points(cut);
    assert_eq!(got.len(), drawing.len(), "points in the slice");
    for (g, d) in got.iter().zip(drawing) {
        assert!((g.0 - d.0).abs() < 1e-4 && (g.1 - d.1).abs() < 1e-4, "{g:?} {d:?}");
        assert_eq!(g.2, d.2, "colour at {g:?}");
    }
}

#[test]
fn the_box_is_off_at_first_and_the_profile_is_as_before() {
    let (mut app, i, _, path) = app_with_rows("qp-off", &[0.0]);
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    let p = profile(&app, i);
    assert!(!p.clouds.on);
    assert!(matches!(p.clouds.state, CloudState::Idle));
    assert_eq!(cloud_status(p), None);
    // The thickness waits at 0.2 m, in the drawing's units.
    assert_eq!(p.clouds.thickness, "0.2");
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_points_within_half_the_thickness_are_cut_at_chainage_and_level() {
    let (mut app, i, _, path) = app_with_rows("qp-slice", &[0.0, 0.05, -0.05, 0.3, -0.3]);
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.2");
    let cut = cut(&app, i);
    // x 5 to 45 every 0.5 m, three rows: those 0.3 m off are outside.
    assert_eq!(cut.found, 3 * 81);
    assert!(!cut.thinned());
    for p in &cut.points {
        let x = p.chainage + 5.0;
        assert!((x * 2.0 - (x * 2.0).round()).abs() < 1e-6, "chainage {}", p.chainage);
        assert!((p.elevation - (20.0 + x / 100.0)).abs() < 5e-4, "level {} at {x}", p.elevation);
    }
    assert_eq!(cut.z.map(|(lo, hi)| ((lo * 1000.0).round(), (hi * 1000.0).round())), Some((20_050.0, 20_450.0)));
    assert_eq!(status(&app, i), "243 points in the slice.");
    same_as_drawing(&cut, &drawing_slice(&app, i, 0.2, [255; 3]));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_turned_and_scaled_cloud_is_cut_where_the_drawing_shows_it() {
    let (s, c) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
    let axes = [DVec3::new(2.0 * c, 2.0 * s, 0.0), DVec3::new(-2.0 * s, 2.0 * c, 0.0), DVec3::new(0.0, 0.0, 2.0)];
    let at = DVec3::new(E + 100.0, N + 200.0, 0.0);
    // Made near 0 and placed at survey coordinates, turned 30° and twice
    // as big: rows 0.03 m off the middle land 0.06 m off.
    let (mut app, i, _, path) = app_with("qp-turned", &rows(0.0, 0.0, &[0.0, 0.03, -0.03, 0.3]), at, axes);
    let world = |x: f64, y: f64| [at.x + x * axes[0].x + y * axes[1].x, at.y + x * axes[0].y + y * axes[1].y];
    // A little past the points at both ends, which the slice stops at.
    open(&mut app, i, world(4.9, 10.0), world(45.1, 10.0));
    tick(&mut app, "0.2");
    let cut = cut(&app, i);
    assert_eq!(cut.found, 3 * 81);
    for p in &cut.points {
        // Chainage and level twice the file's.
        let x = p.chainage / 2.0 + 4.9;
        assert!((x * 2.0 - (x * 2.0).round()).abs() < 1e-6, "chainage {}", p.chainage);
        assert!((p.elevation - 2.0 * (20.0 + x / 100.0)).abs() < 1e-3, "level {} at {x}", p.elevation);
    }
    same_as_drawing(&cut, &drawing_slice(&app, i, 0.2, [255; 3]));
    let _ = std::fs::remove_file(path);
}

#[test]
fn cropped_and_hidden_points_stay_out() {
    let (mut app, i, cloud, path) = app_with_rows("qp-crop", &[0.0, 0.05]);
    // Keep x 10 to 20 only (the crop's edges between the points).
    let corner = |x: f64, y: f64| Vector3::new(E + x, N + y, 0.0);
    {
        let data = data_mut(&mut app, i, cloud);
        data.show_cropping = true;
        data.croppings = vec![PointCloudExCrop {
            crop_type: 1,
            inside: true,
            inverted: false,
            plane: corner(0.0, 0.0),
            x_direction: Vector3::new(1.0, 0.0, 0.0),
            y_direction: Vector3::new(0.0, 1.0, 0.0),
            points: vec![corner(9.75, 0.0), corner(20.25, 0.0), corner(20.25, 20.0), corner(9.75, 20.0)],
        }];
    }
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.2");
    let cropped = cut(&app, i);
    assert_eq!(cropped.found, 2 * 21);
    assert!(cropped.points.iter().all(|p| (5.0 - 1e-6..=15.0 + 1e-6).contains(&p.chainage)));
    same_as_drawing(&cropped, &drawing_slice(&app, i, 0.2, [255; 3]));

    // The cloud's one scan turned off: nothing in the slice, and it says so.
    let scan = point_cloud::load(&path).expect("read").scan_ranges[0].id.clone();
    data_mut(&mut app, i, cloud).hidden_scans.push(scan);
    send(&mut app, QuickProfileMsg::Thickness("0.2".into()));
    assert_eq!(cut(&app, i).found, 0);
    assert_eq!(status(&app, i), "No point cloud crosses this line.");
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_points_take_the_colours_the_drawing_shows() {
    let (mut app, i, cloud, path) = app_with_rows("qp-colour", &[0.0, 0.05]);
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    // Object colour: red.
    app.tabs[i].scene.session.document.get_entity_mut(cloud).unwrap().common_mut().color = document::types::Color::from_index(1);
    data_mut(&mut app, i, cloud).stylization_type = 2;
    tick(&mut app, "0.2");
    assert!(cut(&app, i).points.iter().all(|p| p.color == [255, 0, 0]));
    same_as_drawing(&cut(&app, i), &drawing_slice(&app, i, 0.2, [255, 0, 0]));
    // By elevation, over the cloud's height.
    data_mut(&mut app, i, cloud).stylization_type = 4;
    send(&mut app, QuickProfileMsg::Thickness("0.2".into()));
    let by_level = cut(&app, i);
    assert!(by_level.points.first().map(|p| p.color) != by_level.points.last().map(|p| p.color));
    same_as_drawing(&by_level, &drawing_slice(&app, i, 0.2, [255, 0, 0]));
    // By the classes POINTCLOUDCLASSIFY found: ground, and the far half
    // buildings.
    let n = rows(E, N, &[0.0, 0.05]).len();
    let classes: Vec<u8> = (0..n).map(|k| if k % 101 > 60 { 6 } else { 2 }).collect();
    assert!(point_cloud::classes::set(&path, classes));
    data_mut(&mut app, i, cloud).stylization_type = 6;
    send(&mut app, QuickProfileMsg::Thickness("0.2".into()));
    let by_class = cut(&app, i);
    assert_eq!(by_class.points.first().map(|p| p.color), Some(point_cloud::classes::color(2)));
    assert_eq!(by_class.points.last().map(|p| p.color), Some(point_cloud::classes::color(6)));
    same_as_drawing(&by_class, &drawing_slice(&app, i, 0.2, [255, 0, 0]));
    point_cloud::classes::clear(&path);
    let _ = std::fs::remove_file(path);
}

#[test]
fn it_says_when_there_is_nothing_to_show() {
    // No cloud in the drawing.
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.2");
    assert_eq!(status(&app, i), "The drawing has no point cloud.");

    // A cloud the line does not cross.
    let (mut app, i, _, path) = app_with_rows("qp-away", &[0.0]);
    open(&mut app, i, [E + 5.0, N + 30.0], [E + 45.0, N + 30.0]);
    tick(&mut app, "0.2");
    assert_eq!(cut(&app, i).found, 0);
    assert_eq!(status(&app, i), "No point cloud crosses this line.");

    // A thickness that is not a length: nothing is cut, and it says what to type.
    send(&mut app, QuickProfileMsg::Thickness("wide".into()));
    assert!(matches!(profile(&app, i).clouds.state, CloudState::Idle));
    assert!(status(&app, i).starts_with("Type the slice thickness"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_new_thickness_or_a_closed_tab_stops_the_cut_under_way() {
    // Closing lets go of the IFC files kept for every pallet.
    let _lock = crate::headless_ui_lock();
    let (mut app, i, _, path) = app_with_rows("qp-stop", &[0.0, 0.05, 0.3]);
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    send(&mut app, QuickProfileMsg::Clouds);
    // A cut started and not yet ended ...
    let first = app.update(Message::QuickProfile(QuickProfileMsg::Thickness("0.2".into())));
    let stop = profile(&app, i).clouds.stop.clone().expect("a cut under way");
    assert!(matches!(profile(&app, i).clouds.state, CloudState::Reading));
    assert_eq!(status(&app, i), "Reading the point clouds…");
    // ... is stopped by a new thickness, and its end is not taken.
    let second = app.update(Message::QuickProfile(QuickProfileMsg::Thickness("0.8".into())));
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    app.drive_headless_task(first).expect("the first cut ends");
    assert!(matches!(profile(&app, i).clouds.state, CloudState::Reading));
    app.drive_headless_task(second).expect("the second cut");
    assert_eq!(cut(&app, i).found, 3 * 81);

    // A closed tab stops its cut.
    let id = profile(&app, i).id;
    let _pending = app.update(Message::QuickProfile(QuickProfileMsg::Thickness("0.2".into())));
    let stop = profile(&app, i).clouds.stop.clone().expect("a cut under way");
    send(&mut app, QuickProfileMsg::Close(id));
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_new_tab_starts_with_the_last_tick_and_thickness_and_cuts_at_once() {
    let (mut app, i, _, path) = app_with_rows("qp-newtab", &[0.0, 0.05, 0.3]);
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.8");
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 25.0, N + 10.0]);
    let p = profile(&app, i);
    assert_eq!(p.name, "pview2");
    assert!(p.clouds.on);
    assert_eq!(p.clouds.thickness, "0.8");
    assert_eq!(cut(&app, i).found, 3 * 41);
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_click_snaps_to_a_point_of_the_cloud_and_the_page_shows_the_points() {
    let (mut app, i, _, path) = app_with_rows("qp-measure", &[0.0]);
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.2");
    let size = iced::Size::new(600.0, 300.0);
    send(&mut app, QuickProfileMsg::ChartSize(size));
    let p = profile(&app, i).clone();
    let f = p.frame(size).expect("a chart");
    // Near the point at chainage 10 (x 15, level 20.15).
    let at = f.point(10.0, 20.15);
    let spot = snap(&p, &f, iced::Point::new(at.x + 2.0, at.y - 1.0), None, false);
    assert_eq!(spot.surface, Some(CLOUD_POINT));
    assert!((spot.chainage - 10.0).abs() < 1e-6 && (spot.elevation - 20.15).abs() < 5e-4, "{spot:?}");
    send(&mut app, QuickProfileMsg::Measure(spot));
    send(&mut app, QuickProfileMsg::Measure(Spot { chainage: 30.0, elevation: 20.35, surface: Some(CLOUD_POINT) }));
    let p = profile(&app, i);
    let said = measure_text(p, &p.measures[0]);
    assert!(said.starts_with("Ch 10.000 RL 20.150 point cloud → Ch 30.000 RL 20.350 point cloud  H 20.000  V +0.200"), "{said}");

    // The page: a square for each point, and the clouds in the legend.
    let pdf = app.quick_profile_print_bytes(PrintKind::Pdf).expect("a profile").expect("a page");
    let doc = lopdf::Document::load_mem(&pdf).expect("a PDF");
    let page = *doc.get_pages().values().next().expect("a page");
    let ops = lopdf::content::Content::decode(&doc.get_page_content(page)).expect("its content").operations;
    let squares = ops.iter().filter(|o| o.operator == "re").count();
    assert_eq!(squares, 81 + 1, "the points and the legend's square");
    let legend = ops.iter().filter(|o| o.operator == "Tj").filter_map(|o| o.operands[0].as_str().ok()).any(|t| t.starts_with(b"Point clouds slice thickness 0.2  81 points"));
    assert!(legend, "the legend names the clouds");
    let _ = std::fs::remove_file(path);
}

/// A LAS file is cut where the drawing shows it, in its file's colours and
/// classes; the points its file withholds, and all of it with the unassigned
/// points turned off, stay out.
#[test]
fn a_las_cloud_is_cut_with_its_colours_and_classes() {
    use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
    // Rows along y = 10 and 10.05 every 0.5 m, level 20 + x / 100, in
    // millimetres from E 500000 / N 6900000: ground, and the far half
    // buildings; a withheld point on the line itself.
    let mut points = Vec::new();
    for dy in [0.0, 0.05] {
        for k in 0..=100 {
            let x = k as f64 * 0.5;
            let mm = |v: f64| (v * 1000.0).round() as i32;
            let far = x > 30.0;
            points.push(TestPoint {
                at: [mm(x), mm(10.0 + dy), mm(20.0 + x / 100.0)],
                rgb: if far { [200 * 256, 40 * 256, 40 * 256] } else { [40 * 256, 160 * 256, 60 * 256] },
                class: if far { 6 } else { 2 },
                ..Default::default()
            });
        }
    }
    points.push(TestPoint { at: [12_250, 10_000, 30_000], class: 2, withheld: true, ..Default::default() });
    let mut file = TestFile::new(2, 3, points);
    file.offset = [E, N, 0.0];
    let path = file.write("qp-las.las");
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let placement = PointCloudPlacement { path: path.clone(), insertion: DVec3::ZERO, axes: [DVec3::X, DVec3::Y, DVec3::Z], options: AttachOptions::default() };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).expect("the attach");
    let cloud = app.tabs[i].scene.session.document.entities().find(|e| matches!(e, EntityType::Extended(x) if matches!(x.data, ExtendedEntityData::PointCloudEx(_)))).map(|e| e.common().handle).expect("the cloud");
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.2");
    // Its own colours, at its own place, the withheld point left out.
    let by_colour = cut(&app, i);
    assert_eq!(by_colour.found, 2 * 81, "{}", status(&app, i));
    assert!(by_colour.points.iter().all(|p| p.elevation < 21.0), "the withheld point stays out");
    assert_eq!(by_colour.points.first().map(|p| p.color), Some([40, 160, 60]));
    assert_eq!(by_colour.points.last().map(|p| p.color), Some([200, 40, 40]));
    let first = by_colour.points.first().unwrap();
    assert!((first.chainage - 0.0).abs() < 1e-3 && (first.elevation - 20.05).abs() < 1e-3, "{first:?}");
    same_as_drawing(&by_colour, &drawing_slice(&app, i, 0.2, [255; 3]));
    // By the classes of its file.
    data_mut(&mut app, i, cloud).stylization_type = 6;
    send(&mut app, QuickProfileMsg::Thickness("0.2".into()));
    let by_class = cut(&app, i);
    assert_eq!(by_class.points.first().map(|p| p.color), Some(point_cloud::classes::color(2)));
    assert_eq!(by_class.points.last().map(|p| p.color), Some(point_cloud::classes::color(6)));
    same_as_drawing(&by_class, &drawing_slice(&app, i, 0.2, [255; 3]));
    // The unassigned points turned off: the drawing shows none, nor does the
    // slice.
    data_mut(&mut app, i, cloud).hidden_regions.push(0);
    send(&mut app, QuickProfileMsg::Thickness("0.2".into()));
    assert_eq!(cut(&app, i).found, 0);
    assert_eq!(status(&app, i), "No point cloud crosses this line.");
    let _ = std::fs::remove_file(path);
}

/// A file with more points than its cloud holds is read again near the line, so
/// the section has all of them. In classes that were found in the drawing, which
/// only the points of the cloud have, it has those and says so.
#[test]
fn a_section_through_a_large_file_has_every_point_of_it() {
    use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
    let _held = point_cloud::test_held_lock();
    let point = |k: i32| TestPoint { at: [k * 100, 10_000 + k % 3 * 20, 20_000 + k], class: 2, ..Default::default() };
    let mut file = TestFile::new(2, 3, (0..600).map(point).collect());
    file.offset = [E, N, 0.0];
    let path = file.write_compressed("qp-large.laz");
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let placement = PointCloudPlacement { path: path.clone(), insertion: DVec3::ZERO, axes: [DVec3::X, DVec3::Y, DVec3::Z], options: AttachOptions::default() };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).expect("the attach");
    let cloud = app.tabs[i].scene.session.document.entities().find(|e| matches!(e, EntityType::Extended(x) if matches!(x.data, ExtendedEntityData::PointCloudEx(_)))).map(|e| e.common().handle).expect("the cloud");
    point_cloud::test_hold_thinned(&path, 150).expect("a cloud");
    open(&mut app, i, [E + 5.0, N + 10.0], [E + 45.0, N + 10.0]);
    tick(&mut app, "0.2");
    let whole = cut(&app, i);
    let levels: Vec<_> = whole.points.iter().map(|p| (p.elevation * 1000.0).round() as i32).collect();
    assert!(levels.iter().copied().eq(20_050..=20_450), "{levels:?}");
    assert!(whole.read_thinned.is_empty());
    data_mut(&mut app, i, cloud).stylization_type = 6;
    assert!(point_cloud::classes::set(&path, vec![6; 150]));
    send(&mut app, QuickProfileMsg::Thickness("0.2".into()));
    let some = cut(&app, i);
    assert_eq!((some.found, some.read_thinned.len()), (100, 1));
    assert!(some.points.iter().all(|p| p.color == point_cloud::classes::color(6)));
    point_cloud::classes::clear(&path);
    point_cloud::release(&path);
    let _ = std::fs::remove_file(path);
}

/// A plan at the scale of the grid under heights of their own scale: the
/// section has the points where the drawing shows them, and every level is
/// the one of the scan.
#[test]
fn a_plan_scaled_apart_from_the_heights_keeps_its_levels() {
    let k = 0.9995;
    let points = rows(E, N, &[0.0]);
    let origin = DVec3::new(E * (1.0 - k), N * (1.0 - k), 0.0);
    let (mut app, i, _, path) = app_with("two-scales", &points, origin, [DVec3::X * k, DVec3::Y * k, DVec3::Z]);
    open(&mut app, i, [E, N + 10.0 * k], [E + 50.0, N + 10.0 * k]);
    tick(&mut app, "0.2");
    let cut = cut(&app, i);
    same_as_drawing(&cut, &drawing_slice(&app, i, 0.2, [255; 3]));
    let got = cut_points(&cut);
    assert_eq!(got.len(), 101);
    for (n, (chainage, level, _)) in got.iter().enumerate() {
        let x = n as f64 * 0.5;
        assert!((chainage - x * k).abs() < 1e-4 && (level - (20.0 + x / 100.0)).abs() < 1e-4, "{x}: {chainage} {level}");
    }
    let _ = std::fs::remove_file(path);
}
