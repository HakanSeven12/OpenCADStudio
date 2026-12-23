//! STOCKPILEVOLUME on a yard made in the test at survey coordinates
//! (E 500 000 / N 6 900 000): a flat yard at level 50 with two cones of
//! material, 6 m radius and 4 m high (150.80 m³ each), so the truth is known.

use super::*;
use crate::modules::insert::pc_attach::{AttachOptions, PointCloudPlacement};
use crate::scene::model::point_cloud::test_scan_file_of;
use glam::DVec3;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;
const LEVEL: f64 = 50.0;
const RADIUS: f64 = 6.0;
const HEIGHT: f64 = 4.0;
const CONES: [(f64, f64); 2] = [(20.0, 30.0), (45.0, 30.0)];

const SETTINGS_TYPED: &str = "POINTS=ALL TOE=FIND BASE=LEVEL LEVEL=50 PILEHEIGHT=0.5 PILEAREA=10 TOETOLERANCE=0.05 \
LINKRADIUS=2 INDEXCELL=1 CONTEXTRADIUS=4 METHOD=AUTO GRIDSTEP=0.5 DENSITY=1.6";

fn truth() -> f64 {
    std::f64::consts::PI * RADIUS * RADIUS * HEIGHT / 3.0
}

/// The yard: ground every 0.25 m over 60 m by 60 m, with the cones on it.
fn yard() -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    for i in 0..=240 {
        for j in 0..=240 {
            let (x, y) = (i as f64 * 0.25, j as f64 * 0.25);
            let top = CONES.iter().map(|c| HEIGHT * (1.0 - (x - c.0).hypot(y - c.1) / RADIUS)).fold(0.0, f64::max);
            points.push([E + x, N + y, LEVEL + top]);
        }
    }
    points
}

fn app_with_yard(tag: &str) -> (OpenCADStudio, Handle, std::path::PathBuf) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let path = test_scan_file_of(tag, &yard());
    let i = app.active_tab;
    let placement = PointCloudPlacement { path: path.clone(), insertion: DVec3::ZERO, axes: [DVec3::X, DVec3::Y, DVec3::Z], options: AttachOptions::default() };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).expect("the attach");
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find(|e| matches!(e, EntityType::Extended(x) if matches!(x.data, document::entities::ExtendedEntityData::PointCloudEx(_))))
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

fn select(app: &mut OpenCADStudio, handles: &[Handle]) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    for h in handles {
        app.tabs[i].scene.select_entity(*h, false);
    }
}

/// The volume above the base said for `pile`.
fn volume_of(said: &str, pile: &str) -> f64 {
    let line = said.lines().find(|l| l.starts_with(&format!("{pile}: "))).unwrap_or_else(|| panic!("{pile} in {said}"));
    line[pile.len() + 2..].split_whitespace().next().unwrap().parse().unwrap()
}

fn toes_drawn(app: &OpenCADStudio) -> usize {
    let i = app.active_tab;
    app.tabs[i].scene.session.document.entities().filter(|e| matches!(e, EntityType::LwPolyline(_)) && e.common().layer == LAYER).count()
}

#[test]
fn the_settings_not_typed_are_named_and_nothing_runs() {
    let (mut app, handle, path) = app_with_yard("stockpile-missing");
    select(&mut app, &[handle]);
    run(&mut app, "STOCKPILEVOLUME POINTS=ALL");
    let said = history(&app);
    assert!(said.contains("not typed yet: TOE, BASE, INDEXCELL, CONTEXTRADIUS, METHOD"), "{said}");
    run(&mut app, "STOCKPILEVOLUME TOE=FIND BASE=PLANE INDEXCELL=1 CONTEXTRADIUS=4 METHOD=OVERLAY PILEHEIGHT=0.5 PILEAREA=10 TOETOLERANCE=0.05 LINKRADIUS=2");
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("BASE=PLANE"), "{:?}", app.command_line.last_error);
    run(&mut app, "STOCKPILEVOLUME METHOD=SOMETIMES");
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("METHOD is one of OVERLAY, GRID, AUTO"));
    assert!(app.dialogs.stockpile_volume.job.is_none());
    assert_eq!(toes_drawn(&app), 0);
    let _ = std::fs::remove_file(path);
}

#[test]
fn two_piles_are_found_measured_drawn_and_reported_and_the_file_is_not_changed() {
    let (mut app, handle, path) = app_with_yard("stockpile-found");
    let before = std::fs::read(&path).unwrap();
    let report = std::env::temp_dir().join("ocs-stockpile-test-report.txt");
    select(&mut app, &[handle]);
    run(&mut app, &format!("STOCKPILEVOLUME {SETTINGS_TYPED} REPORT={}", report.display()));
    let said = history(&app);
    assert!(app.dialogs.stockpile_volume.job.is_none(), "{said}");
    for pile in ["Pile 1", "Pile 2"] {
        let volume = volume_of(&said, pile);
        assert!(((volume - truth()) / truth()).abs() < 0.01, "{pile}: {volume}");
    }
    assert!(said.contains(" t."), "the tonnes: {said}");
    assert_eq!(toes_drawn(&app), 2);
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("Pile 2") && text.contains("DENSITY"), "{text}");
    let csv = std::fs::read_to_string(report.with_extension("csv")).unwrap();
    assert_eq!(csv.lines().next().unwrap().split(',').next(), Some("name"));
    assert_eq!(std::fs::read(&path).unwrap(), before, "the attached file is never changed");
    let _ = std::fs::remove_file(&report);
    let _ = std::fs::remove_file(report.with_extension("csv"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn ground_points_need_the_classes_first() {
    let (mut app, handle, path) = app_with_yard("stockpile-ground");
    select(&mut app, &[handle]);
    run(&mut app, &format!("STOCKPILEVOLUME {SETTINGS_TYPED} POINTS=GROUND"));
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("POINTCLOUDCLASSIFY"), "{:?}", app.command_line.last_error);
    // With every point called ground the same piles are found.
    let i = app.active_tab;
    assert!(point_cloud::classes::set(&path, vec![2; yard().len()]));
    select(&mut app, &[handle]);
    run(&mut app, "STOCKPILEVOLUME");
    assert!(((volume_of(&history(&app), "Pile 1") - truth()) / truth()).abs() < 0.01);
    point_cloud::classes::clear(&path);
    let _ = (i, std::fs::remove_file(path));
}

#[test]
fn a_drawn_toe_cut_by_a_line_gives_two_halves() {
    let (mut app, handle, path) = app_with_yard("stockpile-drawn");
    let i = app.active_tab;
    let mut toe = document::entities::LwPolyline::new();
    let c = CONES[0];
    toe.vertices = (0..72)
        .map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 72.0;
            document::entities::LwVertex::new(document::types::Vector2::new(E + c.0 + 6.5 * a.cos(), N + c.1 + 6.5 * a.sin()))
        })
        .collect();
    toe.is_closed = true;
    let toe = app.tabs[i].scene.add_entity(EntityType::LwPolyline(toe));
    let line = document::entities::Line::from_points(
        document::types::Vector3::new(E + c.0, N + c.1 - 10.0, 0.0),
        document::types::Vector3::new(E + c.0, N + c.1 + 10.0, 0.0),
    );
    let line = app.tabs[i].scene.add_entity(EntityType::Line(line));
    select(&mut app, &[handle, toe, line]);
    run(&mut app, &format!("STOCKPILEVOLUME {SETTINGS_TYPED} TOE=DRAWN BASE=PLANE"));
    let said = history(&app);
    let (left, right) = (volume_of(&said, "Pile 1 left"), volume_of(&said, "Pile 1 right"));
    assert!(((left + right - truth()) / truth()).abs() < 0.01, "{left} + {right}");
    assert!((left - right).abs() < 0.02 * left, "{left} {right}");
    assert_eq!(toes_drawn(&app), 0, "a drawn toe is not drawn again");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_cancelled_run_draws_nothing() {
    let (mut app, handle, path) = app_with_yard("stockpile-cancel");
    select(&mut app, &[handle]);
    let task = app.update(Message::Command(format!("STOCKPILEVOLUME {SETTINGS_TYPED}")));
    assert!(app.dialogs.stockpile_volume.job.is_some());
    run(&mut app, "STOCKPILEVOLUME CANCEL");
    app.drive_headless_task(task).expect("the run ends");
    assert!(app.dialogs.stockpile_volume.job.is_none());
    assert_eq!(toes_drawn(&app), 0);
    assert!(history(&app).contains("cancelled, nothing drawn"));
    let _ = std::fs::remove_file(path);
}

/// Picture data for the pull request: a yard with three piles, two of them
/// touching and cut apart by a line, written to `D:/OCS-test/point-cloud/`.
/// Run with `--ignored`.
#[test]
#[ignore]
fn pictures() {
    let out = std::path::Path::new("D:/OCS-test/point-cloud");
    let piles = [(15.0, 40.0, 6.0, 4.0), (24.0, 40.0, 6.0, 4.0), (42.0, 15.0, 8.0, 5.0)];
    let mut points = Vec::new();
    for i in 0..=240 {
        for j in 0..=240 {
            let (x, y) = (i as f64 * 0.25, j as f64 * 0.25);
            let top = piles.iter().map(|p| p.3 * (1.0 - (x - p.0).hypot(y - p.1) / p.2)).fold(0.0, f64::max);
            points.push([E + x, N + y, LEVEL + top]);
        }
    }
    let path = test_scan_file_of("stockpile-pictures", &points);
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let placement = PointCloudPlacement { path: path.clone(), insertion: DVec3::ZERO, axes: [DVec3::X, DVec3::Y, DVec3::Z], options: AttachOptions::default() };
    let task = app.attach_point_cloud(i, "POINTCLOUDATTACH".into(), placement);
    app.drive_headless_task(task).expect("the attach");
    let cloud = app.tabs[i].scene.session.document.entities().find(|e| matches!(e, EntityType::Extended(_))).map(|e| e.common().handle).unwrap();
    let line = document::entities::Line::from_points(document::types::Vector3::new(E + 19.5, N + 30.0, 0.0), document::types::Vector3::new(E + 19.5, N + 50.0, 0.0));
    let line = app.tabs[i].scene.add_entity(EntityType::Line(line));
    select(&mut app, &[cloud, line]);
    let report = out.join("stockpile-report.txt");
    run(&mut app, &format!("STOCKPILEVOLUME {SETTINGS_TYPED} REPORT={}", report.display()));
    let mut toes = String::from("toe,e,n\n");
    for (k, e) in app.tabs[i].scene.session.document.entities().filter(|e| e.common().layer == LAYER).enumerate() {
        if let EntityType::LwPolyline(p) = e {
            for v in &p.vertices {
                toes.push_str(&format!("{k},{:.3},{:.3}\n", v.location.x - E, v.location.y - N));
            }
        }
    }
    std::fs::write(out.join("stockpile-toes.csv"), toes).unwrap();
    let mut cloud_csv = String::from("e,n,h\n");
    for p in points.iter().step_by(3) {
        cloud_csv.push_str(&format!("{:.2},{:.2},{:.3}\n", p[0] - E, p[1] - N, p[2]));
    }
    std::fs::write(out.join("stockpile-cloud.csv"), cloud_csv).unwrap();
    std::fs::write(out.join("stockpile-history.txt"), history(&app)).unwrap();
    std::fs::copy(&path, out.join("stockpiles-made-up.rcs")).expect("a copy to try out");
    let _ = std::fs::remove_file(path);
}
