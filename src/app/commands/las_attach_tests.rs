//! A LAS file in a drawing: where it lands, what is said of it and what the
//! tools make of its classes. The flight is made up, at the coordinates of a
//! survey: a flat yard, a heap of a known volume and a tree over it.

use super::test_support::new_app;
use super::*;
use crate::command::StepInput;
use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
use document::entities::{ExtendedEntityData, PointCloudExData};

pub(super) const E: f64 = 500_000.0;
pub(super) const N: f64 = 6_900_000.0;
const HEAP: [u16; 3] = [180, 140, 90];
const TREE: [u16; 3] = [40, 160, 60];

/// The record that says that a file is in the system of an EPSG code.
pub(super) fn system(code: u16) -> (&'static str, u16, Vec<u8>) {
    let keys = [1, 1, 0, 1, 3072, 0, 1, code];
    let data = keys.iter().flat_map(|key| key.to_le_bytes()).collect();
    ("LASF_Projection", 34735, data)
}

/// Every quarter metre over 30 m by 30 m: ground at level 50 and a cone of it,
/// 6 m in radius and 4 m high, with the crown of a tree over the cone.
pub(super) fn flight() -> TestFile {
    let mut points = Vec::new();
    for (i, j) in (0..=120).flat_map(|i| (0..=120).map(move |j| (i, j))) {
        let (x, y) = (f64::from(i) * 0.25, f64::from(j) * 0.25);
        let away = (x - 15.0).hypot(y - 15.0);
        let mut point = |z: f64, class, rgb| {
            points.push(TestPoint {
                at: [x, y, z].map(|v| (v * 1000.0).round() as i32),
                class,
                rgb,
                ..Default::default()
            })
        };
        point(50.0 + (4.0 * (1.0 - away / 6.0)).max(0.0), 2, HEAP);
        if away < 3.0 {
            point(62.0 - away, 5, TREE);
        }
    }
    let mut file = TestFile::new(2, 3, points);
    file.offset = [E, N, 0.0];
    file.records = vec![system(32719)];
    file
}

pub(super) fn history(app: &OpenCADStudio) -> String {
    let lines = app.command_line.history.iter().map(|e| e.text.as_str());
    lines.collect::<Vec<_>>().join("\n")
}

pub(super) fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.run_command_line(line);
    app.drive_headless_task(task).expect("the command");
}

/// `command` with the file, and what it asks for left as it proposes.
pub(super) fn attach(app: &mut OpenCADStudio, command: &str, path: &std::path::Path) {
    run(app, &format!("{command} \"{}\"", path.display()));
    while app.tabs[app.active_tab].active_cmd.is_some() {
        let task = app.feed_command(StepInput::Enter);
        app.drive_headless_task(task).expect("the attach");
    }
}

pub(super) fn cloud(app: &OpenCADStudio) -> (&document::Document, Handle, &PointCloudExData) {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let found = document.entities().find_map(|entity| match entity {
        document::EntityType::Extended(extended) => match &extended.data {
            ExtendedEntityData::PointCloudEx(data) => Some((extended.common.handle, data)),
            _ => None,
        },
        _ => None,
    });
    let (handle, data) = found.unwrap_or_else(|| panic!("no cloud: {}", history(app)));
    (document, handle, data)
}

/// The corners of the box around the points drawn, and their colours.
pub(super) fn drawn(app: &OpenCADStudio) -> ([[f64; 3]; 2], Vec<[u8; 4]>) {
    let (document, _, data) = cloud(app);
    let placed =
        point_cloud::placed(document, data, [255; 3], None, &[], None).expect("points drawn");
    let mut span = [[f64::MAX; 3], [f64::MIN; 3]];
    for point in &placed.instances {
        for (k, (&pos, &low)) in point.pos.iter().zip(&point.pos_low).enumerate() {
            let at = f64::from(pos) + f64::from(low);
            span[0][k] = span[0][k].min(at);
            span[1][k] = span[1][k].max(at);
        }
    }
    let colours: std::collections::BTreeSet<_> = placed.instances.iter().map(|p| p.color).collect();
    (span, colours.into_iter().collect())
}

/// The colours that points of two classes are drawn in, as [`drawn`] has them.
fn colours_of(classes: [u8; 2]) -> [[u8; 4]; 2] {
    let mut colours = classes.map(|class| {
        let [r, g, b] = point_cloud::classes::color(class);
        [r, g, b, 255]
    });
    colours.sort();
    colours
}

fn view_height(app: &OpenCADStudio) -> f64 {
    let scene = &app.tabs[app.active_tab].scene;
    f64::from(scene.view_state.camera.borrow().ortho_size()) * 2.0
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 5e-4)
}

#[test]
fn a_las_file_attaches_at_its_own_coordinates() {
    let file = flight();
    let path = file.write("attach.las");
    for command in ["-POINTCLOUDATTACH", "-ATTACH"] {
        let mut app = new_app();
        attach(&mut app, command, &path);
        let said = history(&app);
        assert!(
            said.ends_with("1 point cloud attached"),
            "{command}: {said}"
        );
        assert!(
            said.contains(
                "Coordinate system of the file: WGS 84 / UTM zone 19S (EPSG:32719), Meters."
            ),
            "{said}"
        );
        let (span, colours) = drawn(&app);
        assert!(near(span[0], [E, N, 50.0]), "{span:?}");
        assert!(near(span[1], [E + 30.0, N + 30.0, 62.0]), "{span:?}");
        assert_eq!(colours, [[40, 160, 60, 255], [180, 140, 90, 255]]);
        let (document, _, data) = cloud(&app);
        let Some(ObjectType::ClassObject(object)) = document.objects.get(&data.definition_handle)
        else {
            panic!("no definition");
        };
        let ClassObjectData::PointCloudDefinitionEx(definition) = &object.data else {
            panic!("another object");
        };
        assert_eq!(definition.point_count, file.points.len() as i64);
        assert_eq!(definition.extents_min.x, E);
        run(&mut app, "ZOOM E");
        assert!(view_height(&app) < 100.0, "the way from 0,0,0 is in view");
    }
    let _ = std::fs::remove_file(path);
}

/// A compressed file is the cloud of its LAS file: in its colours, by its
/// classes, and again after the drawing is saved and opened.
#[test]
fn a_laz_file_attaches_like_its_las_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let files = [
        flight().write("plain.las"),
        flight().write_compressed("packed.laz"),
    ];
    let [plain, packed] = files.map(|path| {
        let mut app = new_app();
        run(&mut app, &format!("XATTACH \"{}\"", path.display()));
        let state = app.point_ui.point_cloud_attach.as_ref();
        let state = state.unwrap_or_else(|| panic!("no window: {}", history(&app)));
        assert!(!state.insert_on_screen, "it goes where the survey is");
        let window = [&state.summary, &state.data, &state.data_more, &state.size].map(Clone::clone);
        let mut app = new_app();
        let i = app.active_tab;
        attach(&mut app, "-POINTCLOUDATTACH", &path);
        let said = history(&app);
        assert!(said.ends_with("1 point cloud attached"), "{said}");
        assert!(said.contains("WGS 84 / UTM zone 19S (EPSG:32719), Meters."));
        let coloured = drawn(&app);
        app.stylize_point_clouds_for_test(i, &[cloud(&app).1], 6);
        let classified = drawn(&app);
        for op in ["save", "open"] {
            let saved = folder.path().join("survey.dwg");
            let request = serde_json::json!({ "op": op, "path": saved });
            let reply = app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{op}: {reply}");
        }
        assert_eq!(drawn(&app), classified, "opened again");
        let _ = std::fs::remove_file(path);
        (window, coloured, classified)
    });
    assert_eq!(packed, plain);
    assert_eq!(plain.2 .1, colours_of([2, 5]));
}

/// At the scale of 0.001 every point has its own millimetre: in what is drawn,
/// in what the tools take, and again after the drawing is saved and opened.
#[test]
fn every_point_comes_back_to_the_millimetre() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut seed = 7u32;
    let mut next = |most: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 8) % most) as i32
    };
    let mut points: Vec<[i32; 3]> = (0..5000)
        .map(|_| [next(900_000), next(900_000), next(90_000)])
        .collect();
    let of = |at: &[i32; 3]| TestPoint {
        at: *at,
        ..Default::default()
    };
    let mut file = TestFile::new(2, 0, points.iter().map(of).collect());
    file.offset = [E, N, 0.0];
    let path = file.write("millimetre.las");
    points.sort_unstable();
    let check = |app: &OpenCADStudio, when: &str| {
        let (document, _, data) = cloud(app);
        let placed =
            point_cloud::placed(document, data, [255; 3], None, &[], None).expect("points drawn");
        let drawn = placed.instances.iter().map(|point| {
            std::array::from_fn(|k| f64::from(point.pos[k]) + f64::from(point.pos_low[k]))
        });
        let taken = super::surfaces::cloud_points(document).remove(0).2;
        for (who, places) in [
            ("drawn", drawn.collect::<Vec<[f64; 3]>>()),
            ("taken", taken),
        ] {
            let millimetres = |at: &[f64; 3]| {
                let from = [E, N, 0.0];
                std::array::from_fn(|k| ((at[k] - from[k]) * 1000.0).round() as i32)
            };
            let mut places: Vec<[i32; 3]> = places.iter().map(millimetres).collect();
            places.sort_unstable();
            assert!(places == points, "{who}, {when}");
        }
    };
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    check(&app, "attached");
    for op in ["save", "open"] {
        let request = serde_json::json!({ "op": op, "path": folder.path().join("survey.dwg") });
        let reply = app.automation_op(&request.to_string());
        assert_eq!(reply["ok"], true, "{op}: {reply}");
    }
    check(&app, "opened again");
    let _ = std::fs::remove_file(path);
}

/// The window proposes the coordinates of the file, and the factor that takes
/// its unit to the drawing's.
#[test]
fn the_window_places_a_las_file_at_its_coordinates() {
    let foot = 1200.0 / 3937.0;
    for (command, code, says, factor) in [
        ("ATTACH", 32719, "Meters · Unit Factor 1.0000", 1.0),
        ("XATTACH", 2994, "Feet · Unit Factor 0.3048", 0.3048),
        ("XATTACH", 2272, "US Survey Feet · Unit Factor 0.3048", foot),
    ] {
        let mut file = flight();
        file.records = vec![system(code)];
        let path = file.write(&format!("window-{code}.las"));
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 6;
        run(&mut app, &format!("{command} \"{}\"", path.display()));
        let state = app.point_ui.point_cloud_attach.as_ref();
        let state = state.unwrap_or_else(|| panic!("no window: {}", history(&app)));
        assert_eq!(state.unit, says);
        assert!(state.data.starts_with("RGB: Yes"), "{}", state.data);
        assert!(state.preview.is_some(), "{code}: no picture");
        assert!(
            state.data_more.starts_with("Classification: Yes"),
            "{}",
            state.data_more
        );
        let task = app.update(Message::PdfDialog(PdfDialogMsg::CloudOk));
        app.drive_headless_task(task).expect("the attach");
        // The window zooms to the cloud, not to where it is inserted.
        assert!(view_height(&app) < 200.0, "{code}: {}", view_height(&app));
        let (span, _) = drawn(&app);
        let at = |x: f64, y: f64, z: f64| [x * factor, y * factor, z * factor];
        assert!(near(span[0], at(E, N, 50.0)), "{code}: {span:?}");
        assert!(
            near(span[1], at(E + 30.0, N + 30.0, 62.0)),
            "{code}: {span:?}"
        );
        let _ = std::fs::remove_file(path);
    }
}

/// The heap has its volume from the ground of the file, without the tree and
/// without a run that finds the classes, and a surface has the same ground.
#[test]
fn the_classes_of_the_file_colour_it_and_leave_the_tree_out() {
    let path = flight().write("heap.las");
    let mut app = new_app();
    let i = app.active_tab;
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let handle = cloud(&app).1;
    app.stylize_point_clouds_for_test(i, &[handle], 6);
    assert_eq!(drawn(&app).1, colours_of([2, 5]));
    app.tabs[i].scene.select_entity(handle, false);
    run(
        &mut app,
        "STOCKPILEVOLUME POINTS=GROUND TOE=FIND BASE=LEVEL LEVEL=50 PILEHEIGHT=0.5 PILEAREA=10 \
         TOETOLERANCE=0.05 LINKRADIUS=2 INDEXCELL=1 CONTEXTRADIUS=4 METHOD=AUTO GRIDSTEP=0.5 \
         DENSITY=1.6",
    );
    let said = history(&app);
    let volume = said.lines().find_map(|line| line.strip_prefix("Pile 1: "));
    let volume = volume.and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok());
    let volume = volume.unwrap_or_else(|| panic!("no volume: {said}"));
    let truth = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;
    assert!((volume / truth - 1.0).abs() < 0.01, "{volume} of {truth}");
    app.cloud_area_picked(&format!("cloud {:X}", handle.value()));
    let window = app.dialogs.surface_dialogs.create.as_mut();
    let row = &mut window.expect("the window").cloud.rows[0];
    row.set_ground_only(true);
    assert_eq!(row.kept.len(), 121 * 121);
    let _ = std::fs::remove_file(path);
}

/// The window that makes a surface thins the cloud to a distance, as it does a
/// scan.
#[test]
fn a_surface_thins_the_points_to_a_distance() {
    let file = flight();
    let path = file.write("distance.las");
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let handle = cloud(&app).1;
    app.cloud_area_picked(&format!("cloud {:X}", handle.value()));
    let window = app
        .dialogs
        .surface_dialogs
        .create
        .as_mut()
        .expect("the window");
    let row = &mut window.cloud.rows[0];
    let spacing: f64 = row.distance.parse().expect("the finest spacing");
    assert!((0.05..0.5).contains(&spacing), "{spacing}");
    assert_eq!(row.kept.len(), file.points.len());
    row.set_distance("1".into());
    // The ground has 900 square metres.
    assert!((500..1500).contains(&row.kept.len()), "{}", row.kept.len());
    row.set_distance(spacing.to_string());
    assert_eq!(row.kept.len(), file.points.len());
    let _ = std::fs::remove_file(path);
}

/// Properties says the unit of the file, as the window that attaches it does,
/// and that a cloud is coloured by its classes.
#[test]
fn properties_has_the_unit_and_the_classes_of_the_file() {
    let mut file = flight();
    file.records = vec![system(2994)];
    let path = file.write("properties.las");
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let handle = cloud(&app).1;
    app.tabs[i].scene.select_entity(handle, false);
    let row = |app: &mut OpenCADStudio, field: &str| {
        app.refresh_properties();
        let mut rows = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|s| &s.props);
        let row = rows.find(|row| row.field == field).expect("the row");
        format!("{:?}", row.value)
    };
    for (field, says) in [("ext_pcx_unit", "Feet"), ("ext_pcx_unit_factor", "0.3048")] {
        let shown = row(&mut app, field);
        assert!(shown.contains(says), "{field}: {shown}");
    }
    let colouring = "ext_pcx_stylization";
    assert!(row(&mut app, colouring).contains(r#"selected: "Scan Colors""#));
    app.stylize_point_clouds_for_test(i, &[handle], 6);
    assert!(row(&mut app, colouring).contains(r#"selected: "Classification""#));
    let _ = std::fs::remove_file(path);
}

/// Attaching has read the file, so the drawing does not read it again. The
/// cloud goes when no open drawing has it any more.
#[test]
fn a_cloud_is_kept_while_a_drawing_has_it() {
    let _alone = point_cloud::test_held_lock();
    let [first, second] = ["first.las", "second.las"].map(|name| flight().write(name));
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &first);
    assert!(point_cloud::test_is_held(&first));
    app.undo_steps(1);
    attach(&mut app, "-POINTCLOUDATTACH", &second);
    assert!(!point_cloud::test_is_held(&first), "its attach was undone");
    assert!(point_cloud::test_is_held(&second));
    let i = app.active_tab;
    app.push_test_document();
    app.tabs[i].dirty = false;
    let task = app.on_tab_close(i);
    app.drive_headless_task(task).expect("the close");
    assert!(!point_cloud::test_is_held(&second), "its drawing is closed");
    for path in [first, second] {
        let _ = std::fs::remove_file(path);
    }
}

/// Only the points that the file calls tree change, and undo gives them the
/// class of the file back.
#[test]
fn a_change_by_hand_starts_from_the_classes_of_the_file() {
    use document::entities::{LwPolyline, LwVertex};
    let path = flight().write("by-hand.las");
    let mut app = new_app();
    let i = app.active_tab;
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let handle = cloud(&app).1;
    app.stylize_point_clouds_for_test(i, &[handle], 6);
    let mut outline = LwPolyline::new();
    let corners = [(5.0, 5.0), (25.0, 5.0), (25.0, 25.0), (5.0, 25.0)];
    outline.vertices = corners
        .map(|(x, y)| LwVertex::new(document::types::Vector2::new(E + x, N + y)))
        .into();
    outline.is_closed = true;
    let outline = document::EntityType::LwPolyline(outline);
    let outline = app.tabs[i].scene.add_entity(outline);
    for (command, tree) in [("SET=BUILDING FROM=HIGHVEG", 6), ("UNDO", 5)] {
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(handle, false);
        app.tabs[i].scene.select_entity(outline, false);
        run(&mut app, &format!("POINTCLOUDCLASSIFY {command}"));
        let said = history(&app);
        assert_eq!(drawn(&app).1, colours_of([2, tree]), "{command}: {said}");
    }
    let _ = std::fs::remove_file(path);
}

/// The file is said to be in another system than the drawing only when both
/// are known and it is.
#[test]
fn a_drawing_in_another_coordinate_system_is_warned_of() {
    let path = flight().write("system.las");
    let warning = "The drawing is in another coordinate system: ";
    for (ours, warned) in [
        (None, None),
        (Some("EPSG:32719"), None),
        // Another datum in the same place.
        (Some("EPSG:5361"), None),
        (
            Some("EPSG:32718"),
            Some("WGS 84 / UTM zone 18S (EPSG:32718)."),
        ),
    ] {
        let mut app = new_app();
        if let Some(ours) = ours {
            use crate::ui::window::geographic_location::GeographicLocationMsg as Geo;
            run(&mut app, "GEOGRAPHICLOCATION");
            let _ = app.on_geographic_location(Geo::Definition(ours.into()));
            let _ = app.on_geographic_location(Geo::Apply);
        }
        attach(&mut app, "-POINTCLOUDATTACH", &path);
        let said = history(&app);
        assert!(said.ends_with("1 point cloud attached"), "{said}");
        assert_eq!(
            said.split(warning).nth(1).and_then(|s| s.lines().next()),
            warned
        );
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_cloud_is_there_after_saving_and_opening() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = flight().write("saved.las");
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let before = drawn(&app);
    for name in ["survey.dwg", "survey.dxf"] {
        let saved = folder.path().join(name);
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": saved });
            let reply = app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        assert_eq!(drawn(&app), before, "{name}");
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn heights_in_another_unit_are_warned_of() {
    let mut file = flight();
    let keys = [1, 1, 0, 2, 3072, 0, 1, 32719, 4099, 0, 1, 9002u16];
    let keys = keys.iter().flat_map(|key| key.to_le_bytes()).collect();
    file.records = vec![("LASF_Projection", 34735, keys)];
    let path = file.write("heights.las");
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let said = history(&app);
    assert!(
        said.contains("The heights of the file are in another unit: Feet."),
        "{said}"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_thinned_cloud_says_so() {
    let file = flight();
    let path = file.write("thinned.las");
    let mut app = new_app();
    let points = point_cloud::test_surveyed(&path, 1000).expect("the points");
    app.say_survey(app.active_tab, &points);
    let (total, step) = (file.points.len(), file.points.len().div_ceil(1000));
    let said = history(&app);
    let line = format!("The file holds {total} points; one of every {step} is read.\n");
    assert!(said.contains(&line), "{said}");
    assert!(said.ends_with("Close views read the others from the file."), "{said}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_file_cut_short_is_refused() {
    for path in [
        flight().write("cut.las"),
        flight().write_compressed("cut.laz"),
    ] {
        let whole = std::fs::read(&path).expect("the file");
        std::fs::write(&path, &whole[..whole.len() / 2]).expect("half of it");
        let mut app = new_app();
        attach(&mut app, "-POINTCLOUDATTACH", &path);
        let said = history(&app);
        assert!(
            said.ends_with("All scans are not found or invalid.\nAttach point cloud failed"),
            "{said}"
        );
        let _ = std::fs::remove_file(path);
    }
}

/// A flight, a number of millimetres higher, written as `name` in `folder`.
fn flight_above(folder: &std::path::Path, name: &str, up: i32) -> std::path::PathBuf {
    let mut file = flight();
    for point in &mut file.points {
        point.at[2] += up;
    }
    let path = folder.join(name);
    std::fs::write(&path, file.bytes()).expect("the scan");
    path
}

fn saved(app: &mut OpenCADStudio, path: &std::path::Path) {
    let reply = app.automation_op(&serde_json::json!({ "op": "save", "path": path }).to_string());
    assert_eq!(reply["ok"], true, "{reply}");
}

/// The path stored for the scan of the current drawing, and the file read for it.
fn scan(app: &OpenCADStudio) -> (String, Option<std::path::PathBuf>) {
    let (document, _, data) = cloud(app);
    let stored = point_cloud::definition(document, data).expect("its definition").source_filename.clone();
    (stored, point_cloud::resolve_source(document, data).map(|found| found.canonicalize().expect("a file")))
}

/// A folder with a scan `same.las` and a drawing beside it that shows it.
fn drawing_beside_its_scan(up: i32) -> (tempfile::TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().expect("a folder");
    let path = flight_above(folder.path(), "same.las", up);
    let drawing = folder.path().join("survey.dwg");
    let mut app = new_app();
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    saved(&mut app, &drawing);
    assert_eq!(scan(&app).0.trim_start_matches(['.', '\\']), "same.las");
    (folder, drawing)
}

/// Opens a drawing in a tab of its own, and finds its files as opening it in
/// the window does.
fn open_beside(app: &mut OpenCADStudio, drawing: &std::path::Path) -> usize {
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::New));
    let reply = app.automation_op(&serde_json::json!({ "op": "open", "path": drawing }).to_string());
    assert_eq!(reply["ok"], true, "{reply}");
    let document = &app.tabs[app.active_tab].scene.session.document;
    crate::io::xref::register_underlay_sources(document, drawing.parent().expect("its folder"));
    app.active_tab
}

fn file_in(folder: &tempfile::TempDir) -> std::path::PathBuf {
    folder.path().join("same.las").canonicalize().expect("the scan")
}

#[test]
fn each_open_drawing_reads_the_scan_beside_it() {
    let (one, two) = (drawing_beside_its_scan(0), drawing_beside_its_scan(7000));
    let mut app = new_app();
    let first = open_beside(&mut app, &one.1);
    let before = drawn(&app).0;
    let second = open_beside(&mut app, &two.1);
    assert_ne!(first, second);
    assert_eq!(scan(&app).1, Some(file_in(&two.0)));
    app.active_tab = first;
    assert_eq!(scan(&app).1, Some(file_in(&one.0)), "the first drawing reads the scan of the second");
    assert_eq!(drawn(&app).0, before);
}

/// A scan that is gone is not found: another drawing's is no stand-in.
#[test]
fn a_drawing_without_its_scan_takes_no_other() {
    let (one, two) = (drawing_beside_its_scan(0), drawing_beside_its_scan(7000));
    std::fs::remove_file(two.0.path().join("same.las")).expect("its own scan");
    let mut app = new_app();
    open_beside(&mut app, &one.1);
    open_beside(&mut app, &two.1);
    assert_eq!(scan(&app).1, None);
}

/// Two drawings of one folder, and one in another folder that names the same
/// file, share the scan.
#[test]
fn drawings_that_name_one_scan_share_it() {
    let (folder, drawing) = drawing_beside_its_scan(0);
    let (copy, below) = (folder.path().join("copy.dwg"), folder.path().join("below"));
    std::fs::copy(&drawing, &copy).expect("a copy");
    std::fs::create_dir(&below).expect("a folder");
    let mut app = new_app();
    let first = open_beside(&mut app, &drawing);
    let second = open_beside(&mut app, &copy);
    saved(&mut app, &below.join("moved.dwg"));
    assert!(scan(&app).0.starts_with(".."), "{}", scan(&app).0);
    for tab in [first, second] {
        app.active_tab = tab;
        assert_eq!(scan(&app).1, Some(file_in(&folder)));
    }
}

/// A scan attached by its name alone is the one that was chosen, before the
/// drawing is saved and after it, whatever another drawing calls its own.
#[test]
fn a_scan_attached_by_its_name_alone_stays_the_one_chosen() {
    let folders = [0, 7000].map(|up| {
        let folder = tempfile::tempdir().expect("a folder");
        flight_above(folder.path(), "same.las", up);
        folder
    });
    let elsewhere = tempfile::tempdir().expect("a folder");
    let mut app = new_app();
    let tabs = [0, 1].map(|k: usize| {
        let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::New));
        // both started from one template
        app.tabs[app.active_tab].scene.session.document.source_path = Some(elsewhere.path().join("metric.dwt").to_string_lossy().into_owned());
        run(&mut app, &format!("ATTACH \"{}\"", folders[k].path().join("same.las").display()));
        let state = app.point_ui.point_cloud_attach.as_mut().expect("the window");
        state.path_type.0 = crate::io::xref_model::Pathtype::None;
        let task = app.update(Message::PdfDialog(PdfDialogMsg::CloudOk));
        app.drive_headless_task(task).expect("the attach");
        app.active_tab
    });
    for k in [0, 1] {
        app.active_tab = tabs[k];
        assert_eq!(scan(&app), ("same.las".to_string(), Some(file_in(&folders[k]))), "drawing {k}");
    }
    app.active_tab = tabs[0];
    saved(&mut app, &elsewhere.path().join("survey.dwg"));
    assert_eq!(scan(&app).1, Some(file_in(&folders[0])), "after it is saved");
}
