//! The boxes Georeferenced and Scaled to grid of Attach Point Cloud, over a
//! made-up cloud at the coordinates of a survey: what is placed, what the
//! drawing keeps of it, and that a plan and heights of two scales stay two.

use super::las_attach_tests::{attach, cloud, drawn, flight, history, run, E, N};
use super::test_support::new_app;
use super::*;
use crate::command::StepInput;
use crate::entities::point_cloud_state::{CloudState, APP};
use crate::modules::civil::point_geodetic::combined_factor;
use document::entities::{ExtendedEntityData, PointCloudExData};
use document::EntityType;
use glam::DVec3;

/// An empty drawing in metres, in the system of the flight.
fn surveyed_app() -> OpenCADStudio {
    let mut app = new_app();
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    document.header.insertion_units = 6;
    let crs = crate::io::crs::CrsDefinition::from_epsg(32719).expect("the system");
    crate::io::crs::set_document_crs(document, &crs).expect("set");
    app
}

fn feed(app: &mut OpenCADStudio, words: &[&str]) {
    for word in words {
        let point = word.split_once(',').and_then(|(x, y)| Some(DVec3::new(x.parse().ok()?, y.parse().ok()?, 0.0)));
        let step = match point {
            Some(at) => StepInput::Point(at),
            None if word.is_empty() => StepInput::Enter,
            None => StepInput::Text((*word).to_string()),
        };
        let task = app.feed_command(step);
        app.drive_headless_task(task).expect("the step");
    }
}

/// -POINTCLOUDATTACH with its file, at the insertion point prompt.
fn start(app: &mut OpenCADStudio, path: &std::path::Path) {
    let task = app.dispatch_command("-POINTCLOUDATTACH");
    app.drive_headless_task(task).expect("the command");
    feed(app, &[&path.to_string_lossy()]);
}

/// -POINTCLOUDATTACH with the answers to Georeferencing, the rest left.
fn attach_with(app: &mut OpenCADStudio, path: &std::path::Path, answers: &[&str]) {
    start(app, path);
    feed(app, &["G"]);
    feed(app, answers);
    app_finish(app);
}

fn app_finish(app: &mut OpenCADStudio) {
    while app.tabs[app.active_tab].active_cmd.is_some() {
        let task = app.feed_command(StepInput::Point(DVec3::ZERO));
        app.drive_headless_task(task).expect("the attach");
        feed(app, &["1", "0"]);
    }
}

fn state(app: &OpenCADStudio) -> CloudState {
    let (document, handle, _) = cloud(app);
    CloudState::of(document.get_entity(handle).expect("the cloud").common())
}

fn axes(data: &PointCloudExData) -> [document::types::Vector3; 4] {
    [data.ucs_origin, data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction]
}

/// What a cloud is apart from its handles, to compare two attaches.
fn whole(app: &OpenCADStudio) -> String {
    let (document, handle, data) = cloud(app);
    let mut data = data.clone();
    data.definition_handle = Handle::NULL;
    data.reactor_handle = Handle::NULL;
    let records = document.get_entity(handle).expect("the cloud").common().extended_data.records().len();
    format!("{data:?} {records}")
}

/// Every point of the cloud, as the tools take it.
fn taken(app: &OpenCADStudio) -> Vec<[f64; 3]> {
    super::surfaces::cloud_points(cloud(app).0).remove(0).2
}

/// The points of the scaled cloud against those of the same cloud attached as
/// it is: the levels are the same to the last bit, the plan is `factor` times
/// as large about `fixed`.
fn check_scaled(scaled: &[[f64; 3]], plain: &[[f64; 3]], factor: f64, fixed: [f64; 2]) {
    assert_eq!(scaled.len(), plain.len());
    for (s, p) in scaled.iter().zip(plain) {
        assert_eq!(s[2].to_bits(), p[2].to_bits(), "a level moved: {} {}", s[2], p[2]);
        for k in 0..2 {
            let wanted = fixed[k] + (p[k] - fixed[k]) * factor;
            assert!((s[k] - wanted).abs() < 5e-9, "{} for {wanted}", s[k]);
        }
    }
    let long = |points: &[[f64; 3]]| {
        let (a, b) = (points[0], points[points.len() - 1]);
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    assert!((long(scaled) / long(plain) - factor).abs() < 1e-9);
}

/// Both boxes ticked: the entity is what it was before there were boxes, with
/// no XDATA, whichever way it is attached.
#[test]
fn both_boxes_ticked_is_the_attach_of_before() {
    let path = flight().write("geo-both.las");
    let mut plain = surveyed_app();
    attach(&mut plain, "-POINTCLOUDATTACH", &path);
    let unit = document::types::Vector3::new;
    let data = cloud(&plain).2;
    assert_eq!(axes(data), [unit(0.0, 0.0, 0.0), unit(1.0, 0.0, 0.0), unit(0.0, 1.0, 0.0), unit(0.0, 0.0, 1.0)]);
    assert!(whole(&plain).ends_with(" 0"), "XDATA was written");
    assert_eq!(state(&plain), CloudState::default());
    let mut asked = surveyed_app();
    attach_with(&mut asked, &path, &["Y", "Y"]);
    assert_eq!(whole(&asked), whole(&plain));
    let mut window = surveyed_app();
    run(&mut window, &format!("ATTACH \"{}\"", path.display()));
    let shown = window.point_ui.point_cloud_attach.as_ref().expect("the window");
    assert!(shown.georeferenced && shown.scaled && shown.warning.is_empty(), "{}", shown.warning);
    let task = window.update(Message::PdfDialog(PdfDialogMsg::CloudOk));
    window.drive_headless_task(task).expect("the attach");
    assert_eq!(whole(&window), whole(&plain));
    let _ = std::fs::remove_file(path);
}

/// Georeferenced and not scaled: the window shows the factor it uses, and only
/// the plan takes it.
#[test]
fn a_cloud_not_scaled_takes_the_combined_factor_in_plan_only() {
    let path = flight().write("geo-scaled.las");
    let mut plain = surveyed_app();
    attach(&mut plain, "-POINTCLOUDATTACH", &path);
    let middle = DVec3::new(E + 15.0, N + 15.0, 56.0);
    let found = combined_factor(cloud(&plain).0, middle).expect("a factor");
    assert!((found.grid - 0.9996).abs() < 1e-7 && found.height < 1.0);

    let mut window = surveyed_app();
    run(&mut window, &format!("ATTACH \"{}\"", path.display()));
    let _ = window.update(Message::PdfDialog(PdfDialogMsg::CloudScaled(false)));
    let shown = window.point_ui.point_cloud_attach.as_ref().expect("the window");
    assert_eq!(shown.factor, format!("{:.8}", found.factor()));
    assert!(shown.factor_note.contains("worked out at height 56.000"), "{}", shown.factor_note);
    assert_eq!(shown.fixed, ["500015.000", "6900015.000"]);
    let task = window.update(Message::PdfDialog(PdfDialogMsg::CloudOk));
    window.drive_headless_task(task).expect("the attach");

    let mut typed = surveyed_app();
    attach_with(&mut typed, &path, &["Y", "N", "", ""]);
    for app in [&window, &typed] {
        let kept = state(app);
        assert_eq!(kept.factor.to_bits(), found.factor().to_bits());
        assert_eq!((kept.georeferenced, kept.scaled, kept.height), (true, true, Some(56.0)));
        check_scaled(&taken(app), &taken(&plain), found.factor(), [E + 15.0, N + 15.0]);
        assert_eq!(cloud(app).2.ucs_z_direction, document::types::Vector3::new(0.0, 0.0, 1.0));
        let said = history(app);
        assert!(said.contains("combined factor (grid and height) 0.9995"), "{said}");
        assert!(said.ends_with("1 point cloud attached"), "{said}");
    }
    let _ = std::fs::remove_file(path);
}

/// The factor typed over and the scanner's point: used as they are.
#[test]
fn a_typed_factor_and_the_scanner_are_used_as_typed() {
    let path = flight().write("geo-typed.las");
    let mut plain = surveyed_app();
    attach(&mut plain, "-POINTCLOUDATTACH", &path);
    let mut window = surveyed_app();
    run(&mut window, &format!("ATTACH \"{}\"", path.display()));
    for message in [
        PdfDialogMsg::CloudScaled(false),
        PdfDialogMsg::CloudFactor("0.9997".into()),
        PdfDialogMsg::CloudFixed(0, "500040".into()),
        PdfDialogMsg::CloudFixed(1, "6900001".into()),
        // Another placement does not take the typed ones away.
        PdfDialogMsg::CloudRotation("0".into()),
    ] {
        let _ = window.update(Message::PdfDialog(message));
    }
    let task = window.update(Message::PdfDialog(PdfDialogMsg::CloudOk));
    window.drive_headless_task(task).expect("the attach");
    let mut command = surveyed_app();
    attach_with(&mut command, &path, &["Y", "N", "0.9997", "500040,6900001"]);
    for app in [&window, &command] {
        assert_eq!(state(app), CloudState { factor: 0.9997, ..CloudState::default() }, "{}", history(app));
        check_scaled(&taken(app), &taken(&plain), 0.9997, [E + 40.0, N + 1.0]);
    }
    let _ = std::fs::remove_file(path);
}

/// Not georeferenced: true size, whatever the other box says, with a warning
/// in the window and on the command line.
#[test]
fn a_cloud_not_georeferenced_is_never_scaled() {
    let mut file = flight();
    file.offset = [0.0; 3];
    let path = file.write("geo-floating.las");
    let mut plain = surveyed_app();
    attach(&mut plain, "-POINTCLOUDATTACH", &path);
    let near = "The point cloud lies near 0,0. Is it georeferenced?";
    assert!(history(&plain).contains(near), "{}", history(&plain));
    for (answer, scaled) in [("Y", true), ("N", false)] {
        let mut app = surveyed_app();
        attach_with(&mut app, &path, &["N", answer]);
        assert_eq!(axes(cloud(&app).2), axes(cloud(&plain).2));
        assert_eq!(state(&app), CloudState { georeferenced: false, scaled, ..CloudState::default() });
        let said = history(&app);
        assert!(said.contains("Not georeferenced: the point cloud is at true size"), "{said}");
        assert!(!said.contains(near), "{said}");
    }
    let mut window = surveyed_app();
    run(&mut window, &format!("ATTACH \"{}\"", path.display()));
    let warning = |app: &OpenCADStudio| app.point_ui.point_cloud_attach.as_ref().expect("the window").warning.clone();
    assert_eq!(warning(&window), near);
    let _ = window.update(Message::PdfDialog(PdfDialogMsg::CloudGeoreferenced(false)));
    assert!(warning(&window).starts_with("Not georeferenced"));
    let _ = std::fs::remove_file(path);
}

/// Without a coordinate system the factor has to be typed.
#[test]
fn without_a_coordinate_system_the_factor_is_asked_for() {
    let path = flight().write("geo-none.las");
    let mut app = new_app();
    start(&mut app, &path);
    feed(&mut app, &["G", "Y", "N", ""]);
    let asked = app.tabs[app.active_tab].active_cmd.as_ref().expect("still asking").prompt();
    assert!(asked.contains("GEOGRAPHICLOCATION"), "{asked}");
    feed(&mut app, &["0.9998", ""]);
    app_finish(&mut app);
    assert_eq!(state(&app).factor, 0.9998);
    let mut window = new_app();
    run(&mut window, &format!("ATTACH \"{}\"", path.display()));
    let _ = window.update(Message::PdfDialog(PdfDialogMsg::CloudScaled(false)));
    let shown = window.point_ui.point_cloud_attach.as_ref().expect("the window");
    assert!(shown.factor.is_empty() && shown.factor_note.contains("GEOGRAPHICLOCATION"), "{}", shown.factor_note);
    let task = window.update(Message::PdfDialog(PdfDialogMsg::CloudOk));
    window.drive_headless_task(task).expect("the refusal");
    assert!(window.point_ui.point_cloud_attach.is_some(), "the window stays");
    let _ = std::fs::remove_file(path);
}

/// A scaled cloud in its drawing, and its factor.
fn scaled_app(name: &str) -> (OpenCADStudio, std::path::PathBuf, f64) {
    let path = flight().write(name);
    let mut app = surveyed_app();
    attach_with(&mut app, &path, &["Y", "N", "", ""]);
    let factor = state(&app).factor;
    (app, path, factor)
}

fn lengths(data: &PointCloudExData) -> [f64; 3] {
    [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction].map(|axis| axis.length())
}

fn all_clouds(app: &OpenCADStudio) -> Vec<(Handle, PointCloudExData, CloudState)> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Extended(extended) => match &extended.data {
                ExtendedEntityData::PointCloudEx(data) => {
                    Some((extended.common.handle, data.clone(), CloudState::of(&extended.common)))
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// MOVE, ROTATE, COPY, SCALE, undo and a crop leave the plan and the heights
/// each their scale.
#[test]
fn the_edits_keep_a_plan_and_heights_of_two_scales() {
    let (mut app, path, factor) = scaled_app("geo-edits.las");
    let i = app.active_tab;
    let handle = cloud(&app).1;
    let near = |data: &PointCloudExData, wanted: [f64; 3], what: &str| {
        let got = lengths(data);
        assert!(got.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-14 * b.max(1.0) * 4.0), "{what}: {got:?}");
    };
    let levels = |app: &OpenCADStudio| taken(app).iter().map(|p| p[2].to_bits()).collect::<Vec<_>>();
    let before = levels(&app);
    let select = |app: &mut OpenCADStudio| {
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(handle, false);
    };
    for line in ["MOVE 500000,6900000,0 500012.5,6900003,0", "ROTATE 500010,6900010 33.3"] {
        select(&mut app);
        run(&mut app, line);
        near(cloud(&app).2, [factor, factor, 1.0], line);
        assert_eq!(levels(&app), before, "{line}: {}", history(&app));
        assert_eq!(state(&app).factor, factor);
    }
    let turned = cloud(&app).2.ucs_x_direction;
    assert!((turned.y.atan2(turned.x).to_degrees() - 33.3).abs() < 1e-9, "it did turn");
    select(&mut app);
    run(&mut app, "COPY 0,0 100,0");
    feed(&mut app, &[""]);
    let both = all_clouds(&app);
    assert_eq!(both.len(), 2, "{}", history(&app));
    for (_, data, kept) in &both {
        near(data, [factor, factor, 1.0], "COPY");
        assert_eq!(kept.factor, factor, "the copy has the state");
    }
    app.undo_steps(1);
    assert_eq!(all_clouds(&app).len(), 1);
    select(&mut app);
    run(&mut app, "SCALE 500000,6900000,0 2");
    near(cloud(&app).2, [factor * 2.0, factor * 2.0, 2.0], "SCALE");
    app.undo_steps(1);
    near(cloud(&app).2, [factor, factor, 1.0], "undo");
    assert_eq!(levels(&app), before);
    let _ = std::fs::remove_file(path);
}

/// A crop drawn in the drawing cuts there: a rectangle over the scaled plan
/// keeps the points that lie in it.
#[test]
fn a_crop_cuts_where_it_is_drawn() {
    let (mut app, path, factor) = scaled_app("geo-crop.las");
    let handle = cloud(&app).1;
    let _ = app.dispatch_command("POINTCLOUDCROP");
    let task = app.feed_command(StepInput::EntityPick(handle, DVec3::new(E, N, 50.0)));
    app.drive_headless_task(task).expect("the pick");
    feed(&mut app, &["500005,6900005", "500020,6900012", "I"]);
    let data = cloud(&app).2;
    assert_eq!(data.croppings.len(), 1, "{}", history(&app));
    assert_eq!(lengths(data)[2], 1.0);
    let wanted = taken(&app).iter().filter(|p| (E + 5.0..=E + 20.0).contains(&p[0]) && (N + 5.0..=N + 12.0).contains(&p[1])).count();
    let (document, _, data) = cloud(&app);
    let shown = point_cloud::placed(document, data, [255; 3], None, &[], None).expect("points").instances.len();
    assert!(factor < 1.0 && wanted > 0);
    assert_eq!(shown, wanted);
    let _ = std::fs::remove_file(path);
}

/// Saved as DWG and as DXF and opened again: axes, origin and state to the
/// last bit, and the points where they were.
#[test]
fn the_two_scales_and_the_state_are_saved() {
    let folder = tempfile::tempdir().expect("a folder");
    let (mut app, path, factor) = scaled_app("geo-saved.las");
    let (before, kept, points) = (axes(cloud(&app).2), state(&app), drawn(&app));
    assert!(factor < 1.0 && before[1].x == factor);
    for name in ["scaled.dwg", "scaled.dxf"] {
        for op in ["save", "open"] {
            let request = serde_json::json!({ "op": op, "path": folder.path().join(name) });
            let reply = app.automation_op(&request.to_string());
            assert_eq!(reply["ok"], true, "{name}, {op}: {reply}");
        }
        assert_eq!(axes(cloud(&app).2), before, "{name}");
        assert_eq!(state(&app), kept, "{name}");
        assert_eq!(drawn(&app), points, "{name}");
    }
    let (document, handle, _) = cloud(&app);
    assert!(document.get_entity(handle).unwrap().common().extended_data.get_record(APP).is_some());
    let _ = std::fs::remove_file(path);
}

/// Properties has a scale for the plan and one for the heights, and typing one
/// leaves the other.
#[test]
fn properties_types_the_two_scales_apart() {
    use crate::entities::traits::PropertyEditable;
    let (mut app, path, factor) = scaled_app("geo-properties.las");
    let i = app.active_tab;
    let handle = cloud(&app).1;
    app.tabs[i].scene.select_entity(handle, false);
    app.refresh_properties();
    let shown = |field: &str| {
        let row = app.tabs[i].properties.sections.iter().flat_map(|s| &s.props).find(|row| row.field == field);
        format!("{:?}", row.unwrap_or_else(|| panic!("no row {field}")).value)
    };
    assert!(shown("ext_pcx_scale").contains(&format!("{factor:.8}")[..9]), "{}", shown("ext_pcx_scale"));
    assert!(shown("ext_pcx_height_scale").contains("\"1\""));
    assert!(shown("ext_pcx_georeferenced").contains("Yes"));
    assert!(shown("ext_pcx_factor_height").contains("56.000"));
    let mut entity = app.tabs[i].scene.session.document.get_entity(handle).unwrap().clone();
    let EntityType::Extended(extended) = &mut entity else { panic!("not a cloud") };
    let read = |extended: &document::entities::ExtendedEntity| match &extended.data {
        ExtendedEntityData::PointCloudEx(data) => lengths(data),
        _ => panic!("not a cloud"),
    };
    extended.apply_geom_prop("ext_pcx_height_scale", "0.5");
    assert_eq!(read(extended), [factor, factor, 0.5]);
    extended.apply_geom_prop("ext_pcx_scale", "2");
    let [x, y, z] = read(extended);
    assert!((x - 2.0).abs() < 1e-15 && (y - 2.0).abs() < 1e-15 && z == 0.5);
    let _ = std::fs::remove_file(path);
}

/// The manager lists the clouds under Fixed and Floating, each with its scale.
#[test]
fn the_manager_has_a_group_for_the_fixed_and_one_for_the_floating() {
    use crate::ui::window::pc_manager;
    let (mut app, path, _) = scaled_app("geo-manager.las");
    attach_with(&mut app, &path, &["N", "N"]);
    let document = &app.tabs[app.active_tab].scene.session.document;
    let clouds = all_clouds(&app);
    let keys: Vec<String> = clouds.iter().map(|(handle, ..)| format!("{:X}", handle.value())).collect();
    let manager = &mut app.palettes.pc_manager;
    manager.collapsed.extend(pc_manager::folding_keys(&pc_manager::clouds(document, &[])));
    let rows = |manager: &pc_manager::PcManager| -> Vec<String> {
        pc_manager::lines(manager, document, &[]).into_iter().map(|line| line.key).collect()
    };
    assert_eq!(rows(manager), ["fixed", keys[0].as_str(), "floating", keys[1].as_str()]);
    manager.collapsed.insert("fixed".into());
    assert_eq!(rows(manager), ["fixed", "floating", keys[1].as_str()]);
    let _ = std::fs::remove_file(path);
}

/// A volume and a surface from the scaled cloud have its plan, and a cloud
/// that floats says so before either.
#[test]
fn the_tools_take_the_scaled_plan_and_warn_of_a_floating_cloud() {
    let pile = "STOCKPILEVOLUME POINTS=GROUND TOE=FIND BASE=LEVEL LEVEL=50 PILEHEIGHT=0.5 PILEAREA=10 \
         TOETOLERANCE=0.05 LINKRADIUS=2 INDEXCELL=1 CONTEXTRADIUS=4 METHOD=AUTO GRIDSTEP=0.5 DENSITY=1.6";
    let path = flight().write("geo-tools.las");
    let volume = |answers: &[&str]| {
        let mut app = surveyed_app();
        attach_with(&mut app, &path, answers);
        let (i, handle) = (app.active_tab, cloud(&app).1);
        app.tabs[i].scene.select_entity(handle, false);
        run(&mut app, pile);
        app.cloud_area_picked(&format!("cloud {:X}", handle.value()));
        let said = history(&app);
        let volume = said.lines().find_map(|line| line.strip_prefix("Pile 1: "));
        let volume = volume.and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok());
        (volume.unwrap_or_else(|| panic!("no volume: {said}")), said)
    };
    let warning = "is not georeferenced: its levels and positions";
    let (plain, said) = volume(&["Y", "Y"]);
    assert!(!said.contains(warning));
    // A factor far from 1, to see the plan in the volume and the heights not.
    let (small, _) = volume(&["Y", "N", "0.9", ""]);
    assert!((small / plain - 0.81).abs() < 0.01, "{small} of {plain}");
    let (floating, said) = volume(&["N", "Y"]);
    assert_eq!(floating, plain);
    assert_eq!(said.matches(warning).count(), 2, "{said}");
    let _ = std::fs::remove_file(path);
}
