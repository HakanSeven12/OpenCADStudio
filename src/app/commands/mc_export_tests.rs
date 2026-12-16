//! MCEXPORT run on a drawing at survey coordinates, both files read back:
//! the LandXML by the application's own LandXML reader and by an XML
//! parser, the DXF by the DXF reader the application opens drawings with.

use super::*;
use document::types::Vector3;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A new metre drawing at E 500,000 / N 6,000,000 with:
///
/// - a TIN surface "FSL" from a 4 x 4 grid of points 10 m apart, level
///   100 + x / 100, with the feature line "TOE" as a breakline;
/// - the feature line "TOE" along the south edge, 100.00 to 100.30;
/// - a feature line "KB02" east from (0, 100) to (50, 100), then a quarter
///   circle turning left (radius 20 about (50, 120)) to (70, 120);
/// - a 3D polyline on layer "KERB" north from (10, 0) to (10, 50).
fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    let mut kerb = document::entities::Polyline3D::from_points(vec![Vector3::new(E + 10.0, N, 100.0), Vector3::new(E + 10.0, N + 50.0, 100.5)]);
    kerb.common.layer = "KERB".into();
    doc.add_entity(EntityType::Polyline3D(kerb)).unwrap();
    let site = c3d::add_site(doc, "Site 1", "").unwrap();
    let fl = |x: f64, y: f64, z: f64, bulge: f64| c3d::FeatureLineVertex { point: Vector3::new(E + x, N + y, z), bulge, elevation_point: false };
    let bulge = (std::f64::consts::PI / 8.0).tan();
    c3d::add_feature_line_vertices(doc, site, "KB02", &[fl(0.0, 100.0, 50.0, 0.0), fl(50.0, 100.0, 50.5, bulge), fl(70.0, 120.0, 51.0, 0.0)], None)
        .unwrap();
    let toe = c3d::add_feature_line_vertices(doc, site, "TOE", &[fl(0.0, 0.0, 100.0, 0.0), fl(30.0, 0.0, 100.3, 0.0)], None).unwrap();
    let mut points = Vec::new();
    for j in 0..4 {
        for k in 0..4 {
            let (x, y) = (10.0 * k as f64, 10.0 * j as f64);
            points.push(Vector3::new(E + x, N + y, 100.0 + x / 100.0));
        }
    }
    let lines = c3d::TinLines { objects: 1, polylines: Vec::new(), mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
    let definitions = [
        c3d::TinDefinition { operation: c3d::TinOperation::AddPoints(points), id: [0; 16], texts: Vec::new(), sources: Vec::new() },
        c3d::TinDefinition {
            operation: c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, lines),
            id: [0; 16],
            texts: vec!["Breaklines".into()],
            sources: vec![toe.value()],
        },
    ];
    c3d::add_tin_surface_with(doc, "FSL", &definitions, false, None).unwrap();
    app.tabs[i].dirty = false;
    (app, i)
}

fn log(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| format!("{}\n", e.text)).collect()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs_mc_export_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(app: &mut OpenCADStudio, i: usize, line: &str) {
    let _ = start_mcexport(app, line, i);
}

/// The PntList3D numbers under the first element named `tag` whose
/// `name` attribute is `name`.
fn list(doc: &roxmltree::Document, tag: &str, name: &str) -> Vec<f64> {
    let node = doc.descendants().find(|n| n.has_tag_name(tag) && n.attribute("name") == Some(name)).unwrap_or_else(|| panic!("no {tag} {name}"));
    let list = node.descendants().find(|n| n.has_tag_name("PntList3D")).unwrap();
    list.text().unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect()
}

#[test]
fn the_design_is_written_and_reads_back() {
    let (mut app, i) = app();
    let file = folder("both").join("Design 1.xml");
    run(&mut app, i, &format!(r#"MCEXPORT SURFACE "FSL" NAMES ON TAG "LineName" 12DA ON FILE "{}""#, file.display()));
    let out = log(&app);
    assert!(app.command_line.last_error.is_none(), "{out}");
    assert!(out.contains("1 surface(s) (18 triangles, 1 breaklines) and 3 line(s) written."), "{out}");

    // The application's own LandXML reader takes the surface back.
    let xml = std::fs::read_to_string(&file).unwrap();
    let surfaces = super::super::display::parse_landxml_surfaces(&xml).unwrap();
    assert_eq!(surfaces.len(), 1);
    assert_eq!(surfaces[0].name, "FSL");
    assert_eq!((surfaces[0].vertices.len(), surfaces[0].triangles.len()), (16, 18));
    let mut corners: Vec<[f64; 3]> = surfaces[0].vertices.clone();
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(corners[0], [E, N, 100.0], "easting, northing, level back in place");
    assert_eq!(corners[15], [E + 30.0, N + 30.0, 100.3]);

    // Names and linework.
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let names = |tag: &str| doc.descendants().filter(|n| n.has_tag_name(tag)).filter_map(|n| n.attribute("name")).collect::<Vec<_>>();
    assert_eq!(names("PlanFeature"), ["KERB", "KB02", "TOE"]);
    assert_eq!(names("Breakline"), ["TOE"]);
    assert_eq!(names("Boundary"), ["FSL"]);
    let edge = list(&doc, "Boundary", "FSL");
    assert_eq!(edge.len(), 13 * 3, "12 edges round the grid, closed");
    assert_eq!(edge[..3], edge[edge.len() - 3..]);
    assert_eq!(list(&doc, "PlanFeature", "KERB"), [N, E + 10.0, 100.0, N + 50.0, E + 10.0, 100.5]);
    let kb = list(&doc, "PlanFeature", "KB02");
    let points: Vec<&[f64]> = kb.chunks(3).collect();
    assert_eq!(points.len(), 2 + 79, "the straight, then the arc as 79 chords within 1 mm");
    for p in &points[1..] {
        let r = ((p[1] - (E + 50.0)).powi(2) + (p[0] - (N + 120.0)).powi(2)).sqrt();
        assert!((r - 20.0).abs() < 1e-3, "on the arc to the millimetre: r = {r}");
    }
    assert_eq!(points.last().unwrap(), &[N + 120.0, E + 70.0, 51.0]);

    // The DXF, read by the reader drawings are opened with.
    let dxf_path = file.with_extension("dxf");
    let bytes = std::fs::read(&dxf_path).unwrap();
    let read = document::DxfReader::from_reader(std::io::Cursor::new(bytes)).unwrap().read().unwrap();
    let mut named = Vec::new();
    let mut faces = Vec::new();
    for e in read.entities() {
        match e {
            EntityType::Polyline3D(p) => {
                let record = p.common.extended_data.get_record("LineName").expect("the name tag on every line");
                let Some(document::xdata::XDataValue::String(name)) = record.values.first() else { panic!("no name") };
                named.push((p.common.layer.clone(), name.clone(), p.vertices.len()));
                if name == "KERB" {
                    let first = p.vertices[0].position;
                    assert!((first.x - (E + 10.0)).abs() < 1e-4 && (first.y - N).abs() < 1e-4 && (first.z - 100.0).abs() < 1e-4);
                }
            }
            EntityType::Face3D(f) => faces.push(f.common.layer.clone()),
            _ => {}
        }
    }
    assert_eq!(named, [("KERB".into(), "KERB".into(), 2), ("0".into(), "KB02".into(), 81), ("0".into(), "TOE".into(), 2)]);
    assert_eq!(faces.len(), 18);
    assert!(faces.iter().all(|l| l == "0"), "the surface's own layer");

    // The lines' 12da: one model per layer, each line a named string.
    let lines = std::fs::read_to_string(file.with_extension("12da")).expect("the lines' 12da");
    assert!(lines.starts_with("null -999\n"));
    assert_eq!(lines.matches("string super {").count(), 3);
    for model in ["model \"KERB\"", "model \"0\""] {
        assert_eq!(lines.matches(model).count(), 1, "{model} once");
    }
    for name in ["\"KERB\"", "\"KB02\"", "\"TOE\""] {
        assert!(lines.contains(&format!("name      {name}")), "{name} in the 12da");
    }
    assert!(lines.contains(&format!("    {:.4} {:.4} 100.0000\n", E + 10.0, N)), "easting, northing, level");

    // The surface's 12da, in its own file: 16 points, 18 triangles from 1.
    let tin = std::fs::read_to_string(file.with_file_name("Design 1 TIN.12da")).expect("the surface's 12da");
    let block = |name: &str| -> Vec<Vec<f64>> {
        let start = tin.find(&format!("  {name} {{\n")).unwrap() + name.len() + 5;
        let end = start + tin[start..].find("  }").unwrap();
        tin[start..end].lines().map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect()).collect()
    };
    assert!(tin.contains("tin {\n  name                     \"FSL\""));
    let (points, triangles) = (block("points"), block("triangles"));
    assert_eq!((points.len(), triangles.len()), (16, 18));
    assert!(triangles.iter().flatten().all(|&v| (1.0..=16.0).contains(&v)));
    assert!(points.iter().any(|p| p[..] == [E, N, 100.0]));
    for name in ["Design 1.xml", "Design 1.dxf", "Design 1.12da", "Design 1 TIN.12da"] {
        assert!(out.contains(name) || log(&app).contains(name), "{name} reported saved");
    }
}

#[test]
fn lines_only_by_layer_keep_their_layer_names() {
    let (mut app, i) = app();
    let mut pit = document::entities::Polyline3D::from_points(vec![Vector3::new(E + 5.0, N + 5.0, 99.0), Vector3::new(E + 6.0, N + 5.0, 99.0)]);
    pit.common.layer = "DRAIN PIT".into();
    app.tabs[i].scene.session.document.add_entity(EntityType::Polyline3D(pit)).unwrap();
    let file = folder("lines").join("kerb.xml");
    run(&mut app, i, &format!(r#"MCEXPORT SURFACE NONE LAYERS "kerb,DRAIN PIT" NAMES OFF FILE "{}""#, file.display()));
    assert!(app.command_line.last_error.is_none(), "{}", log(&app));
    let xml = std::fs::read_to_string(&file).unwrap();
    assert!(!xml.contains("<Surface "), "no surface");
    let doc = roxmltree::Document::parse(&xml).unwrap();
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name("PlanFeature")).count(), 2);
    let read = document::DxfReader::from_reader(std::io::Cursor::new(std::fs::read(file.with_extension("dxf")).unwrap())).unwrap().read().unwrap();
    let lines: Vec<_> = read.entities().filter_map(|e| if let EntityType::Polyline3D(p) = e { Some(p) } else { None }).collect();
    let layers: Vec<&str> = lines.iter().map(|l| l.common.layer.as_str()).collect();
    assert_eq!(layers, ["KERB", "DRAIN PIT"], "the drawing's layers, spaces and all");
    assert!(lines.iter().all(|l| l.common.extended_data.records().is_empty()), "no names without the option");
    assert!(!app.prefs.mc_string_names, "remembered");
}

#[test]
fn what_cannot_be_written_is_refused() {
    let (mut app, i) = app();
    let file = folder("refused").join("x.xml");
    for (line, says) in [
        (format!(r#"MCEXPORT SURFACE "EG" FILE "{}""#, file.display()), "no surface named"),
        (format!(r#"MCEXPORT NAMES ON TAG "" FILE "{}""#, file.display()), "name tag"),
        (format!(r#"MCEXPORT SURFACE NONE LAYERS NONE FILE "{}""#, file.display()), "nothing to export"),
        ("MCEXPORT SURFACE NONE".to_string(), "save the drawing first"),
        ("MCEXPORT NAMES maybe".to_string(), "ON or OFF"),
    ] {
        app.command_line.last_error = None;
        run(&mut app, i, &line);
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains(says), "{line}: {error}");
    }
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    app.command_line.last_error = None;
    run(&mut app, i, &format!(r#"MCEXPORT FILE "{}""#, file.display()));
    assert!(app.command_line.last_error.clone().unwrap_or_default().contains("metres or feet"));
    assert!(!file.exists());
}

#[test]
fn renamed_and_dropped_items_are_reported() {
    let (mut app, i) = app();
    let doc = &mut app.tabs[i].scene.session.document;
    let mut twin = document::entities::Polyline3D::from_points(vec![Vector3::new(E + 20.0, N, 100.0), Vector3::new(E + 20.0, N + 50.0, 100.5)]);
    twin.common.layer = "KERB".into();
    doc.add_entity(EntityType::Polyline3D(twin)).unwrap();
    let mut dot = document::entities::Polyline3D::from_points(vec![Vector3::new(E, N, 1.0), Vector3::new(E, N, 1.0)]);
    dot.common.layer = "DOT".into();
    doc.add_entity(EntityType::Polyline3D(dot)).unwrap();
    let file = folder("report").join("r.xml");
    run(&mut app, i, &format!(r#"MCEXPORT SURFACE NONE NAMES OFF FILE "{}""#, file.display()));
    let out = log(&app);
    assert!(out.contains(r#""KERB" written as "KERB_2""#), "{out}");
    assert!(out.contains("left out, fewer than two points apart: DOT"), "{out}");
}

/// Bare, the command opens its dialog with the drawing's surfaces and
/// line layers and the remembered settings; OK runs the line it makes.
#[test]
fn the_dialog_runs_the_command() {
    let (mut app, i) = app();
    app.prefs.mc_name_tag = "LineName".into();
    let _ = start_mcexport(&mut app, "MCEXPORT", i);
    if !crate::sys::file_dia() {
        return;
    }
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::McExport));
    let state = app.dialogs.mc_export_dialog.as_mut().expect("the dialog's state");
    assert_eq!(state.surfaces, ["FSL"]);
    assert_eq!(state.surface.as_deref(), Some("FSL"));
    let layers: Vec<&str> = state.layers.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(layers, ["0", "KERB"]);
    assert_eq!(state.tag, "LineName");
    let file = folder("dialog").join("d.xml");
    state.file = file.to_string_lossy().into_owned();
    use crate::ui::window::mc_export::McExportMsg;
    let _ = app.update(Message::McExport(McExportMsg::Names(true)));
    let _ = app.update(Message::McExport(McExportMsg::Ok));
    assert!(app.dialogs.mc_export_dialog.is_none());
    assert!(file.exists() && file.with_extension("dxf").exists(), "{}", log(&app));
}

#[test]
fn one_12da_holds_the_surface_and_the_lines() {
    let (mut app, i) = app();
    let file = folder("one").join("Design 2.xml");
    run(&mut app, i, &format!(r#"MCEXPORT SURFACE "FSL" NAMES OFF 12DA ONE FILE "{}""#, file.display()));
    assert!(app.command_line.last_error.is_none(), "{}", log(&app));
    let one = std::fs::read_to_string(file.with_extension("12da")).expect("the one 12da");
    assert!(!file.with_file_name("Design 2 TIN.12da").exists(), "no separate surface file");
    assert_eq!(one.matches("null -999").count(), 1);
    assert_eq!(one.matches("tin {").count(), 1);
    assert_eq!(one.matches("string super {").count(), 3);
    assert!(one.find("tin {").unwrap() < one.find("string super {").unwrap(), "the surface first");
    assert_eq!(app.prefs.mc_12da, "ONE", "remembered");
}
