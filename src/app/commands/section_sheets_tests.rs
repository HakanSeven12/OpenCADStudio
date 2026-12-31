//! SECTIONSHEETS carried out, at survey coordinates (E 500 000 /
//! N 6 900 000).

use super::*;
use document::classes::aec::civil as c3d;
use document::entities::{AttributeDefinition, Insert};
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A grid of triangles over x -10..110 by y -30..30 (1 m apart across), the
/// level from `y`.
fn grid(z: impl Fn(f64) -> f64) -> (Vec<Vector3>, Vec<[usize; 3]>) {
    let (xs, ys): (Vec<f64>, Vec<f64>) = ((0..=12).map(|k| k as f64 * 10.0 - 10.0).collect(), (0..=60).map(|k| k as f64 - 30.0).collect());
    let points: Vec<Vector3> = ys.iter().flat_map(|y| xs.iter().map(|x| Vector3::new(E + x, N + y, z(*y))).collect::<Vec<_>>()).collect();
    let at = |i: usize, j: usize| j * xs.len() + i;
    let mut triangles = Vec::new();
    for j in 0..ys.len() - 1 {
        for i in 0..xs.len() - 1 {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    (points, triangles)
}

/// "Ground" flat at 100, "Design" a bank 4 m high, 10 m wide at the top
/// and 20 m at the foot, and "Road" 100 m east along y = 0.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let bank = |y: f64| {
        let o = y.abs();
        100.0 + if o <= 5.0 { 4.0 } else if o <= 10.0 { 4.0 * (10.0 - o) / 5.0 } else { 0.0 }
    };
    for (name, z) in [("Ground", &(|_: f64| 100.0) as &dyn Fn(f64) -> f64), ("Design", &bank)] {
        let (points, triangles) = grid(z);
        c3d::add_tin_surface_from_triangles(doc, name, &points, &triangles, &vec![false; triangles.len()], None).unwrap();
    }
    c3d::add_alignment(doc, "Road", &[Vector2::new(E, N), Vector2::new(E + 100.0, N)], None).unwrap();
    app
}

const LINE: &str = r#"SECTIONSHEETS ALIGNMENT "Road" SURFACE "Ground" COLOUR 3 SURFACE "Design" COLOUR 1 CORNERS YES FROM "Ground" TO "Design" CROSSFALL "Design" STEEP 20 SLOPEDECIMALS 1 INTERVAL 20 LEFT 15 RIGHT 15 SCALE 200 EXAGGERATION 2 COLUMNS 2 CENTRE 100 TABLE 5 DECIMALS 3 TEXT 2 DATUM 1 PAPER 420,297 MARGIN 10 TITLEHEIGHT 20 TITLE "Made-up road" NAME "XS""#;

fn layouts(app: &OpenCADStudio) -> Vec<String> {
    let mut names: Vec<String> = layouts_of(&app.tabs[app.active_tab].scene.session.document, "XS").into_iter().map(|l| l.0).collect();
    names.sort();
    names
}

/// The texts on layout `name`.
fn texts_on(app: &OpenCADStudio, name: &str) -> Vec<String> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let owner = block_record_of(doc, name).expect("the layout");
    doc.entities().filter(|e| e.common().owner_handle == owner).filter_map(|e| if let EntityType::Text(t) = e { Some(t.value.clone()) } else { None }).collect()
}

#[test]
fn a_set_is_made_one_layout_a_sheet_numbered_in_one_undo_step() {
    let mut app = app();
    let _ = app.run_command_line(LINE);
    let names = layouts(&app);
    assert!(names.len() >= 2, "{names:?}");
    let n = names.len();
    for (k, name) in names.iter().enumerate() {
        assert_eq!(name, &format!("XS {:02}", k + 1));
        let texts = texts_on(&app, name);
        assert!(texts.iter().any(|t| t == &format!("SHEET {} OF {n}", k + 1)), "{name}: {texts:?}");
        assert!(texts.iter().any(|t| t == "Made-up road"));
    }
    // Every section, once: 0, 20, .. 100.
    let all: Vec<String> = names.iter().flat_map(|n| texts_on(&app, n)).filter(|t| t.starts_with("CH ") && !t.contains(" TO ")).collect();
    assert_eq!(all, ["CH 0.000", "CH 20.000", "CH 40.000", "CH 60.000", "CH 80.000", "CH 100.000"]);
    // The bank's top level, its 4 m of fill and its 1:1.25 batters are written.
    let first = texts_on(&app, &names[0]);
    assert!(first.iter().any(|t| t == "104.000") && first.iter().any(|t| t == "4.000") && first.iter().any(|t| t.starts_with("1:1.")), "{first:?}");
    // No viewport onto the model was put on the sheets.
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let owner = block_record_of(doc, &names[0]).unwrap();
    // Only the sheet's own overall viewport.
    let viewports = doc.entities().filter(|e| e.common().owner_handle == owner && matches!(e, EntityType::Viewport(_))).count();
    assert!(viewports <= 1, "{viewports} viewports");
    // The page: A3 landscape.
    let page = doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name == names[0] => Some((l.max_limits, l.paper_width, l.paper_height)),
        _ => None,
    });
    assert_eq!(page, Some(((420.0, 297.0), 297.0, 420.0)));
    app.undo_active_tab();
    assert!(layouts(&app).is_empty(), "{:?}", layouts(&app));
    assert!(objects_of(&app.tabs[app.active_tab].scene.session.document, "XS").is_empty());
}

#[test]
fn rebuilt_with_more_or_fewer_sections_every_sheet_is_numbered_again() {
    let mut app = app();
    let _ = app.run_command_line(LINE);
    let n = layouts(&app).len();
    let _ = app.run_command_line(&LINE.replace("INTERVAL 20", "INTERVAL 5"));
    let more = layouts(&app);
    let m = more.len();
    assert!(m > n, "{n} then {m}");
    for (k, name) in more.iter().enumerate() {
        let texts = texts_on(&app, name);
        assert!(texts.iter().any(|t| t == &format!("SHEET {} OF {m}", k + 1)), "{name}");
        assert_eq!(texts.iter().filter(|t| t.starts_with("SHEET ")).count(), 1, "the old number is gone from {name}");
    }
    // Something of the user's on the last sheet keeps it when the set shrinks.
    let i = app.active_tab;
    let owner = block_record_of(&app.tabs[i].scene.session.document, more.last().unwrap()).unwrap();
    let mut mine = document::entities::Line::from_points(Vector3::new(5.0, 5.0, 0.0), Vector3::new(50.0, 5.0, 0.0));
    mine.common.owner_handle = owner;
    let mine = app.tabs[i].scene.add_entity(EntityType::Line(mine));
    let _ = app.run_command_line(&LINE.replace("INTERVAL 20", "INTERVAL 50"));
    let fewer = layouts(&app);
    assert!(fewer.contains(more.last().unwrap()), "kept: {fewer:?}");
    assert!(app.tabs[i].scene.session.document.get_entity(mine).is_some(), "the user's line stays");
    assert!(texts_on(&app, more.last().unwrap()).is_empty(), "nothing of the set is left on it");
    // The others it no longer needs are gone; the ones it needs say how many.
    let used: Vec<&String> = fewer.iter().filter(|n| !texts_on(&app, n).is_empty()).collect();
    assert_eq!(fewer.len(), used.len() + 1);
    for (k, name) in used.iter().enumerate() {
        assert!(texts_on(&app, name).iter().any(|t| t == &format!("SHEET {} OF {}", k + 1, used.len())));
    }
}

#[test]
fn rebuild_makes_the_set_again_with_its_own_settings() {
    let mut app = app();
    let _ = app.run_command_line(&LINE.replace("NAME", "FIRST 7 TOTAL 40 NAME"));
    let names = layouts(&app);
    assert_eq!(names[0], "XS 07");
    assert!(texts_on(&app, "XS 07").iter().any(|t| t == "SHEET 7 OF 40"));
    let i = app.active_tab;
    assert_eq!(app.section_sheet_sets(i), ["XS"]);
    // The design raised 1 m: the rebuilt table shows it.
    let gone: Vec<Handle> = super::super::surfaces::surfaces(&app.tabs[i].scene.session.document).into_iter().filter(|(n, _)| n == "Design").map(|(_, h)| Handle::new(h)).collect();
    assert_eq!(gone.len(), 1);
    app.tabs[i].scene.erase_entities(&gone);
    let (points, triangles) = grid(|y: f64| {
        let o = y.abs();
        101.0 + if o <= 5.0 { 4.0 } else if o <= 10.0 { 4.0 * (10.0 - o) / 5.0 } else { 0.0 }
    });
    c3d::add_tin_surface_from_triangles(&mut app.tabs[i].scene.session.document, "Design", &points, &triangles, &vec![false; triangles.len()], None).unwrap();
    let _ = app.run_command_line("SECTIONSHEETS REBUILD \"XS\"");
    assert_eq!(layouts(&app), names);
    let texts = texts_on(&app, "XS 07");
    assert!(texts.iter().any(|t| t == "105.000") && !texts.iter().any(|t| t == "104.000"), "{texts:?}");
    assert!(app.section_sheets_rebuild(i, "Nope").err().unwrap().contains("Nope"));
}

#[test]
fn the_users_title_block_gets_its_attributes_by_tag() {
    let mut app = app();
    let i = app.active_tab;
    let definition = |tag: &str, y: f64| {
        EntityType::AttributeDefinition(Box::new(AttributeDefinition { insertion_point: Vector3::new(300.0, y, 0.0), height: 2.5, ..AttributeDefinition::new(tag.into(), tag.into(), "?".into()) }))
    };
    let frame = document::entities::Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(400.0, 0.0, 0.0));
    app.tabs[i].scene.define_block_raw("Frame A3", Vector3::new(0.0, 0.0, 0.0), vec![EntityType::Line(frame), definition("TITLE", 15.0), definition("SHEET", 10.0), definition("SHEETS", 5.0), definition("OTHER", 2.0)]);
    let _ = app.run_command_line(&format!("{LINE} BLOCK \"Frame A3\""));
    let names = layouts(&app);
    let doc = &app.tabs[i].scene.session.document;
    for (k, name) in names.iter().enumerate() {
        let owner = block_record_of(doc, name).unwrap();
        let inserts: Vec<&Insert> = doc.entities().filter(|e| e.common().owner_handle == owner).filter_map(|e| if let EntityType::Insert(b) = e { Some(b.as_ref()) } else { None }).collect();
        assert_eq!(inserts.len(), 1, "{name}");
        let value = |tag: &str| inserts[0].attributes.iter().find(|a| a.tag == tag).map(|a| a.get_value().to_string());
        assert_eq!(value("TITLE").as_deref(), Some("Made-up road"));
        assert_eq!(value("SHEET"), Some((k + 1).to_string()));
        assert_eq!(value("SHEETS"), Some(names.len().to_string()));
        assert_eq!(value("OTHER").as_deref(), Some("?"), "a tag of its own keeps its default");
        // Our own box and sheet text are left out.
        assert!(!texts_on(&app, name).iter().any(|t| t.starts_with("SHEET ")));
    }
    assert!(app.section_sheets_start(i, &match parse(&format!("{LINE} BLOCK \"Missing\"")).unwrap() {
        Command::Make(r) => *r,
        _ => unreachable!(),
    })
    .err()
    .unwrap()
    .contains("Missing"));
}

#[test]
fn the_panel_makes_the_set_and_loads_it_back() {
    use SectionSheetsMsg as M;
    let mut app = app();
    let _ = app.run_command_line("SECTIONSHEETS");
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::SectionSheets));
    for m in [
        M::Surface(0, "Ground".into()),
        M::Colour(0, "3".into()),
        M::AddSurface,
        M::Surface(1, "Design".into()),
        M::Colour(1, "1".into()),
        M::CutFill(true),
        M::Base("Ground".into()),
        M::Design("Design".into()),
        M::Interval("20".into()),
        M::Left("15".into()),
        M::Right("15".into()),
        M::Scale("200".into()),
        M::Exaggeration("2".into()),
        M::Columns("2".into()),
        M::Centre("100".into()),
        M::Table("5".into()),
        M::Decimals("3".into()),
        M::TextHeight("2".into()),
        M::Datum("1".into()),
        M::PaperWidth("420".into()),
        M::PaperHeight("297".into()),
        M::Margin("10".into()),
        M::TitleHeight("20".into()),
        M::Name("XS".into()),
    ] {
        let _ = app.update_section_sheets(m);
    }
    // One alignment: chosen already.
    let state = app.dialogs.section_sheets_dialog.as_ref().unwrap();
    assert_eq!(state.alignment.as_deref(), Some("Road"));
    let request = state.request().unwrap();
    let _ = app.update_section_sheets(M::Make);
    assert_eq!(app.active_modal, None);
    assert!(layouts(&app).len() >= 2);
    // Opened again: the set is listed and loads back as it was made.
    let _ = app.run_command_line("SECTIONSHEETS");
    let _ = app.update_section_sheets(M::Name("Other".into()));
    let _ = app.update_section_sheets(M::Set("XS".into()));
    let _ = app.update_section_sheets(M::Load);
    let state = app.dialogs.section_sheets_dialog.as_ref().unwrap();
    assert_eq!(state.sets, ["XS"]);
    assert_eq!(state.request().unwrap(), request);
    let _ = app.update_section_sheets(M::Rebuild);
    assert_eq!(app.active_modal, None);
}

/// Adds `e` to the paper of layout `name`.
fn on_paper(app: &mut OpenCADStudio, name: &str, mut e: EntityType) -> Handle {
    let i = app.active_tab;
    e.common_mut().owner_handle = block_record_of(&app.tabs[i].scene.session.document, name).unwrap();
    app.tabs[i].scene.add_entity(e)
}

#[test]
fn a_layout_of_the_users_named_like_a_sheet_is_never_touched() {
    let mut app = app();
    let i = app.active_tab;
    // One in the way of the first sheet: nothing is made, and it is said.
    app.tabs[i].scene.add_layout("XS 01").unwrap();
    let line = document::entities::Line::from_points(Vector3::new(5.0, 5.0, 0.0), Vector3::new(50.0, 5.0, 0.0));
    let mine = on_paper(&mut app, "XS 01", EntityType::Line(line));
    let _ = app.run_command_line(LINE);
    assert_eq!(layouts(&app), ["XS 01"]);
    assert!(texts_on(&app, "XS 01").is_empty());
    assert!(said(&app).iter().any(|l| l.contains("XS 01") && l.contains("not a sheet of this set")), "{:?}", said(&app));
    app.tabs[i].scene.erase_entities(&[mine]);
    // One past the last sheet, with nothing but a viewport on it, stays.
    app.tabs[i].scene.add_layout("XS 99").unwrap();
    on_paper(&mut app, "XS 99", EntityType::Viewport(Box::new(document::entities::Viewport::new())));
    let _ = app.run_command_line(LINE);
    assert!(texts_on(&app, "XS 01").iter().any(|t| t.starts_with("SHEET 1 OF ")));
    assert!(layouts(&app).contains(&"XS 99".to_string()), "{:?}", layouts(&app));
}

#[test]
fn a_drawing_in_feet_is_drawn_at_the_typed_scale() {
    // The width of the datum line of the first section, 30 units across.
    let datum = |units: i16| {
        let mut app = app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = units;
        let _ = app.run_command_line(LINE);
        let doc = &app.tabs[i].scene.session.document;
        let owner = block_record_of(doc, "XS 01").expect("the first sheet");
        let width = doc
            .entities()
            .filter(|e| e.common().owner_handle == owner && e.common().layer == ss::LAYER_LINES)
            .find_map(|e| match e {
                EntityType::LwPolyline(p) if p.common.color == document::types::Color::ByLayer => Some((p.vertices[1].location.x - p.vertices[0].location.x).abs()),
                _ => None,
            })
            .expect("a datum line");
        width
    };
    // 1:200: 5 mm a metre, 1.524 mm a foot.
    assert!((datum(6) - 150.0).abs() < 1e-6, "{}", datum(6));
    assert!((datum(2) - 45.72).abs() < 1e-6, "{}", datum(2));
}

/// Where the try-out goes: `OCS_TRY_OUT`, else the temp folder.
fn try_out_dir() -> std::path::PathBuf {
    std::env::var_os("OCS_TRY_OUT").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("section-sheets"))
}

/// The made-up road of the SECTIONVOLUMES try-out (`OCS_ROAD`, a DWG with
/// alignment MC01 and surfaces Ground and Design) put on A3 sheets, saved
/// and published as one PDF.
#[test]
#[ignore = "writes the try-out files"]
fn make_the_try_out_sheets() {
    let road = std::env::var("OCS_ROAD").expect("OCS_ROAD names the made-up road's DWG");
    let dir = try_out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let opened = app.automation_op(&serde_json::json!({"op":"open", "path": road}).to_string());
    assert_eq!(opened["ok"], serde_json::json!(true), "{opened}");
    let line = r#"SECTIONSHEETS ALIGNMENT "MC01" SURFACE "Ground" COLOUR 3 SURFACE "Design" COLOUR 1 CORNERS YES FROM "Ground" TO "Design" CROSSFALL "Design" STEEP 20 SLOPEDECIMALS 1 INTERVAL 10 KEYPOINTS YES LEFT 20 RIGHT 20 SCALE 250 EXAGGERATION 2 COLUMNS 2 CENTRE 100 TABLE 5 MERGE 0.5 DECIMALS 3 TEXT 1.8 DATUM 1 PAPER 420,297 MARGIN 10 TITLEHEIGHT 18 TITLE "Made-up road MC01 cross sections" NAME "MC01 XS""#;
    std::fs::write(dir.join("command.txt"), line).unwrap();
    let _ = app.run_command_line(line);
    let i = app.active_tab;
    let mut names: Vec<String> = layouts_of(&app.tabs[i].scene.session.document, "MC01 XS").into_iter().map(|l| l.0).collect();
    names.sort();
    assert!(names.len() >= 3, "{names:?}");
    let messages: Vec<String> = app.command_line.history.iter().map(|l| l.text.clone()).collect();
    std::fs::write(dir.join("command line.txt"), messages.join("\n")).unwrap();
    let saved = app.automation_op(&serde_json::json!({"op":"save", "path": dir.join("made-up road - sheets.dwg").to_string_lossy()}).to_string());
    assert_eq!(saved["ok"], serde_json::json!(true), "{saved}");
    let pdf = dir.join("made-up road - sheets.pdf");
    let _ = std::fs::remove_file(&pdf);
    // Names with spaces go to PUBLISH with commas between.
    let _ = app.run_command_line(&format!("PUBLISH \"{}\" {}", pdf.display(), names.join(",")));
    assert!(pdf.exists(), "{:?}", app.command_line.history.iter().rev().take(5).map(|l| l.text.clone()).collect::<Vec<_>>());
    // Opened again: the set, its sheets and its settings are all there, and
    // it rebuilds from them.
    let mut again = OpenCADStudio::new_for_test();
    let opened = again.automation_op(&serde_json::json!({"op":"open", "path": dir.join("made-up road - sheets.dwg").to_string_lossy()}).to_string());
    assert_eq!(opened["ok"], serde_json::json!(true), "{opened}");
    let j = again.active_tab;
    assert_eq!(again.section_sheet_sets(j), ["MC01 XS"]);
    let mut reopened: Vec<String> = layouts_of(&again.tabs[j].scene.session.document, "MC01 XS").into_iter().map(|l| l.0).collect();
    reopened.sort();
    assert_eq!(reopened, names);
    let before = texts_on_set(&again, &names);
    let _ = again.section_sheets_rebuild(j, "MC01 XS").unwrap();
    assert_eq!(texts_on_set(&again, &names), before, "the same sheets again");
}

/// Every text on the layouts `names`, sorted.
fn texts_on_set(app: &OpenCADStudio, names: &[String]) -> Vec<String> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let mut out: Vec<String> = names
        .iter()
        .flat_map(|name| {
            let owner = block_record_of(doc, name).expect("the layout");
            doc.entities().filter(move |e| e.common().owner_handle == owner).filter_map(|e| if let EntityType::Text(t) = e { Some(t.value.clone()) } else { None })
        })
        .collect();
    out.sort();
    out
}

/// Everything set `set` drew, in words: each object's layout, kind, layer,
/// colour, points (to 0.001 mm) and text, sorted.
fn drawn(app: &OpenCADStudio, set: &str) -> Vec<String> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let layout_of = |owner: Handle| layouts_of(doc, set).into_iter().find(|l| l.1 == owner).map(|l| l.0).unwrap_or_default();
    let r = |v: f64| format!("{:.3}", v);
    let mut out: Vec<String> = objects_of(doc, set)
        .into_iter()
        .filter_map(|h| doc.get_entity(h))
        .map(|e| {
            let c = e.common();
            let head = format!("{} {} {:?}", layout_of(c.owner_handle), c.layer, c.color);
            match e {
                EntityType::LwPolyline(p) => format!("{head} PL {}", p.vertices.iter().map(|v| format!("{},{}", r(v.location.x), r(v.location.y))).collect::<Vec<_>>().join(" ")),
                // The date is the day's: left out.
                EntityType::Text(t) => format!("{head} TX {} {} {} {} {:?}", if t.value == today() { "DATE" } else { t.value.as_str() }, r(t.insertion_point.x), r(t.insertion_point.y), r(t.height), r(t.rotation)),
                other => format!("{head} {:?}", std::mem::discriminant(other)),
            }
        })
        .collect();
    out.sort();
    out
}

/// A 64-bit FNV-1a digest of `lines`.
fn digest(lines: &[String]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in lines.iter().flat_map(|l| l.bytes().chain(std::iter::once(b'\n'))) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// What the line of the first part drew, recorded before descriptions,
/// strings and crossings were added: a set made with it, and its REBUILD,
/// draw exactly that still.
const FIRST_PART: (usize, u64) = (352, 0x446a_dec1_f590_4d33);

#[test]
fn a_set_of_the_first_part_is_drawn_and_rebuilt_exactly_as_before() {
    let mut app = app();
    let _ = app.run_command_line(LINE);
    let made = drawn(&app, "XS");
    let _ = app.run_command_line(r#"SECTIONSHEETS REBUILD "XS""#);
    assert_eq!(drawn(&app, "XS"), made, "the rebuild draws the same");
    assert_eq!((made.len(), digest(&made)), FIRST_PART);
}

/// Adds `e` to model space on `layer`.
fn put(app: &mut OpenCADStudio, layer: &str, mut e: EntityType) -> Handle {
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    if doc.layers.get(layer).is_none() {
        let _ = doc.layers.add(document::tables::Layer::new(layer));
    }
    e.common_mut().layer = layer.to_string();
    app.tabs[i].scene.add_entity(e)
}

fn poly3d(points: &[[f64; 3]]) -> EntityType {
    EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(points.iter().map(|p| Vector3::new(E + p[0], N + p[1], p[2])).collect())))
}

/// The pipe size of the catalog nearest 0.6 m outside whose inside and
/// outside both read.
fn a_sized_pipe(app: &mut OpenCADStudio) -> (Handle, String) {
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let network = c3d::add_pipe_network(doc, "Storm", None).unwrap();
    let mut best: Option<(f64, String)> = None;
    for family in c3d::network_part_families() {
        for size in c3d::network_pipe_sizes(family) {
            let Ok(h) = c3d::add_pipe_of_size(doc, network, size, Vector3::new(E - 50.0, N + 50.0, 0.0), Vector3::new(E - 40.0, N + 50.0, 0.0)) else { continue };
            let read = doc.get_entity(h).and_then(|e| super::super::conform_surface::civil(e, "AECC_PIPE")).and_then(|a| ocs_model::entities::civil::pipe_cut_data(a, doc));
            doc.remove_entity(h);
            if let Some((_, _, Some(_), Some(outer))) = read {
                let far = (outer - 0.6).abs();
                if best.as_ref().is_none_or(|b| far < b.0) {
                    best = Some((far, size.to_string()));
                }
            }
        }
    }
    (network, best.expect("a pipe size that reads its inside and outside").1)
}

/// The made-up road with strings, pipes and a service: "Edges" is a surface
/// built from two breaklines (the kerb on layer KERB, described "Kerb
/// line", and the edge on layer EDGE, not described) 5 m each side at
/// 104; a flat fence 12 m right; a pipe along the road 3 m left at 97
/// (crossing chainage 40 square) and one across it at 96 (crossing
/// chainage 60 skew); a gas line across chainage 80 whose level is its top.
fn full() -> (OpenCADStudio, String, String) {
    let mut app = app();
    let kerb = put(&mut app, "KERB", poly3d(&[[-5.0, 5.0, 104.0], [105.0, 5.0, 104.0]]));
    let edge = put(&mut app, "EDGE", poly3d(&[[-5.0, -5.0, 104.0], [105.0, -5.0, 104.0]]));
    let fence = document::entities::LwPolyline::from_points(vec![Vector2::new(E - 5.0, N - 12.0), Vector2::new(E + 105.0, N - 12.0)]);
    put(&mut app, "FENCE", EntityType::LwPolyline(fence));
    put(&mut app, "GAS", poly3d(&[[75.0, -20.0, 99.0], [85.0, 20.0, 99.0]]));
    let i = app.active_tab;
    {
        let doc = &mut app.tabs[i].scene.session.document;
        let mut layer = doc.layers.get("KERB").unwrap().clone();
        layer.description = "Kerb line".into();
        doc.layers.remove("KERB");
        let _ = doc.layers.add(layer);
        let corners: Vec<Vector3> = [(-5.0, 5.0), (105.0, 5.0), (105.0, -5.0), (-5.0, -5.0)].iter().map(|(x, y)| Vector3::new(E + x, N + y, 104.0)).collect();
        let edges = c3d::add_tin_surface(doc, "Edges", &corners, None).unwrap();
        c3d::add_tin_surface_breakline(doc, edges, c3d::TinBreaklineType::Standard, &[kerb, edge], 0.1, 0.0, 0.0, 0.0, "Road edges").unwrap();
    }
    let (network, size) = a_sized_pipe(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let square = c3d::add_pipe_of_size(doc, network, &size, Vector3::new(E + 30.0, N + 3.0, 97.0), Vector3::new(E + 50.0, N + 3.0, 97.0)).unwrap();
    c3d::add_pipe_of_size(doc, network, &size, Vector3::new(E + 55.0, N - 10.0, 96.0), Vector3::new(E + 65.0, N + 10.0, 96.0)).unwrap();
    let a = super::super::conform_surface::civil(doc.get_entity(square).unwrap(), "AECC_PIPE").unwrap();
    let name = a.network_part_name().unwrap_or_default();
    let (.., inner, _) = ocs_model::entities::civil::pipe_cut_data(a, doc).unwrap();
    // The invert under the square crossing, by hand.
    let invert = format!("{:.3}", 97.0 - inner.unwrap() / 2.0);
    (app, name, invert)
}

const FULL: &str = r#"SECTIONSHEETS ALIGNMENT "Road" SURFACE "Ground" COLOUR 3 LABEL "Existing" STRINGLAYERS "FENCE" SURFACE "Design" COLOUR 1 CORNERS YES SURFACE "Edges" COLOUR 5 DRAWN NO ROW NO STRINGS YES STRINGTEXT DESCRIPTION STRINGPLACE SECTION STRINGCOLUMNS YES STRINGCHECK 0.05 PIPES YES SERVICE "GAS" DIAMETER 0.1 LEVEL TOP FROM "Ground" TO "Design" CROSSFALL "Design" STEEP 20 SLOPEDECIMALS 1 INTERVAL 20 LEFT 15 RIGHT 15 SCALE 200 EXAGGERATION 2 COLUMNS 2 CENTRE 100 TABLE 5 DECIMALS 3 TEXT 2 DATUM 1 PAPER 420,297 MARGIN 10 TITLEHEIGHT 20 TITLE "Made-up road" NOTE "Levels on the made-up datum" NOTEAT 20 "Culvert" NOTEAT 25 "Driveway" NAME "XS""#;

fn all_texts(app: &OpenCADStudio) -> Vec<String> {
    layouts(app).iter().flat_map(|n| texts_on(app, n)).collect()
}

fn said(app: &OpenCADStudio) -> Vec<String> {
    app.command_line.history.iter().map(|l| l.text.clone()).collect()
}

#[test]
fn strings_pipes_services_and_notes_are_on_the_sheets_and_rebuilt() {
    let (mut app, pipe, invert) = full();
    let _ = app.run_command_line(FULL);
    let texts = all_texts(&app);
    let said = said(&app);
    assert!(!layouts(&app).is_empty(), "{said:?}");
    // Row name and legend; the set's note; the note at 20; the one at 25 said.
    assert!(texts.iter().any(|t| t == "Existing") && !texts.iter().any(|t| t == "Ground"), "{texts:?}");
    assert!(texts.iter().filter(|t| *t == "Levels on the made-up datum").count() == layouts(&app).len(), "on every sheet");
    assert_eq!(texts.iter().filter(|t| *t == "Culvert").count(), 1);
    assert!(!texts.iter().any(|t| t == "Driveway"));
    assert!(said.iter().any(|l| l.contains("25.000") && l.contains("Driveway")), "{said:?}");
    // Strings: the kerb by its layer's description, the edge and the fence by their layers' names (said).
    let sections = 6;
    assert_eq!(texts.iter().filter(|t| *t == "Kerb line").count(), sections, "{texts:?}");
    assert_eq!(texts.iter().filter(|t| *t == "EDGE").count(), sections);
    assert_eq!(texts.iter().filter(|t| *t == "FENCE").count(), sections);
    assert!(said.iter().any(|l| l.contains("named by their layer")), "{said:?}");
    assert!(said.iter().any(|l| l.contains("No description") && l.contains("EDGE") && l.contains("FENCE")), "{said:?}");
    assert!(said.iter().any(|l| l.contains("FENCE") && l.contains("no level")), "the flat fence is said");
    assert!(!said.iter().any(|l| l.contains("from its surface")), "the edges sit on their surface: {said:?}");
    // The pipes: the square crossing at chainage 40, 3 m left, its invert by hand.
    assert!(texts.iter().any(|t| *t == format!("{pipe} OS -3.000 IL {invert}")), "{pipe} {invert}: {texts:?}");
    assert!(texts.iter().any(|t| t.contains(" OS 0.000 IL ") && t.starts_with(&pipe[..pipe.len().min(4)])), "the skew one at 60");
    // The gas line, known by its top.
    assert!(texts.iter().any(|t| t == "GAS OS 0.000 TOP 99.000"), "{texts:?}");
    // Rebuilt by name: the same.
    let made = drawn(&app, "XS");
    let _ = app.run_command_line(r#"SECTIONSHEETS REBUILD "XS""#);
    assert_eq!(drawn(&app, "XS"), made);
    // A kerb line gone: what is left is used and the rest said.
    let i = app.active_tab;
    let kerb = app.tabs[i].scene.session.document.entities().find(|e| e.common().layer == "KERB").map(|e| e.common().handle).unwrap();
    app.tabs[i].scene.erase_entities(&[kerb]);
    let _ = app.run_command_line(r#"SECTIONSHEETS REBUILD "XS""#);
    assert!(!all_texts(&app).iter().any(|t| t == "Kerb line"));
    assert!(self::said(&app).iter().any(|l| l.contains("no longer in the drawing")), "{:?}", self::said(&app));
}

/// The made-up IFC file (a pipe into a pit, and a slab) attached along the
/// road, raised 80 m so its pipe's centre is at 99, and a 3D solid.
fn with_bodies() -> (OpenCADStudio, tempfile::TempDir) {
    const THREE: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/quick-profile/three-bodies.ifc"));
    let mut app = app();
    let i = app.active_tab;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("three.ifc");
    std::fs::write(&path, THREE).unwrap();
    app.tabs[i].current_path = Some(dir.path().join("host.dxf"));
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    let model = crate::ifc_plan::load_model(THREE).unwrap();
    let view = crate::io::xref::ifc_slice::View::new(&model, 0, 1.0, 3.0).unwrap();
    let read = crate::io::xref::ifc_slice::from_model(&model, &path, &view).unwrap();
    app.place_ifc_at(i, &path, &view, read, [0.0, 0.0], 0.0);
    app.finish_pending_history(i);
    let doc = &mut app.tabs[i].scene.session.document;
    let h = doc.entities().find(|e| matches!(e, EntityType::Insert(x) if x.block_name.to_lowercase().starts_with("three"))).map(|e| e.common().handle).unwrap();
    let Some(EntityType::Insert(insert)) = doc.get_entity_mut(h) else { unreachable!() };
    insert.insert_point.z = 80.0;
    // A box 2 m along, 1 m across and 1 m high, 8 m left of chainage 60, from 100 to 101.
    let body = crate::scene::model::solid_model::box_solid([E + 60.0, N + 8.0, 100.5], 2.0, 1.0, 1.0).unwrap();
    let entity = crate::app::model_ops::entity_with_boolean_body(EntityType::Solid3D(Box::new(document::entities::Solid3D::new())), &body).unwrap();
    let solid = app.tabs[i].scene.add_entity(entity);
    app.tabs[i].scene.models.solid_models.insert(solid, body);
    (app, dir)
}

fn bodies_request() -> Request {
    let line = LINE.replace("INTERVAL 20", "INTERVAL 20 EXTRA 5,12.5").replace("SURFACE \"Design\" COLOUR 1", "SURFACE \"Design\" COLOUR 1 PIPES NO BODIES YES");
    match parse(&line).unwrap() {
        Command::Make(r) => *r,
        _ => unreachable!(),
    }
}

#[test]
fn ifc_objects_and_solids_are_cut_in_the_background_and_written_when_done() {
    let _lock = crate::headless_ui_lock();
    let (mut app, _dir) = with_bodies();
    let i = app.active_tab;
    let Ok(Begun::Background(id, work)) = app.section_sheets_begin(i, &bodies_request()) else { panic!("in the background") };
    assert!(layouts(&app).is_empty(), "nothing written yet");
    // Another run waits for this one.
    assert!(app.section_sheets_begin(i, &bodies_request()).err().unwrap().contains("CANCEL"));
    work();
    assert!(app.section_sheets_done(id).unwrap());
    let texts = all_texts(&app);
    // The IFC pipe (0.3 radius in the file) cut square at chainage 5: its top 0.3 over its centre at 99.
    assert!(texts.iter().any(|t| t == "Pipe 1 OS 0.000 TOP 99.300"), "{texts:?}");
    // The pit (2 m square, walls 0.2, from x 11 to 13 by the file) at 12.5: its walls at 1 m each side, its top at 20 + 80.
    assert!(texts.iter().any(|t| t == "Pit 1 OS 0.000 TOP 100.000"), "{texts:?}");
    let solid = crate::tr!("quick-profile", "body-solid");
    assert!(texts.iter().any(|t| *t == format!("{solid} OS -8.000 TOP 101.000")), "{texts:?}");
}

#[test]
fn a_run_cancelled_writes_nothing() {
    let _lock = crate::headless_ui_lock();
    let (mut app, _dir) = with_bodies();
    let i = app.active_tab;
    let Ok(Begun::Background(id, work)) = app.section_sheets_begin(i, &bodies_request()) else { panic!("in the background") };
    let _ = app.run_command_line("SECTIONSHEETS CANCEL");
    work();
    assert!(!app.section_sheets_done(id).unwrap());
    assert!(layouts(&app).is_empty());
    assert!(said(&app).iter().any(|l| l.contains("cancelled")));
    // Free again.
    assert!(matches!(app.section_sheets_begin(i, &bodies_request()), Ok(Begun::Background(..))));
}

/// Draws a circle as the user would, while a run is worked out: one
/// undo step that changes the drawing.
fn an_edit_meanwhile(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let (epoch, depth) = (app.tabs[i].scene.epochs.geometry_epoch, app.tabs[i].history.undo_stack.len());
    let _ = app.run_command_line(&format!("CIRCLE {},{} 2", E + 50.0, N + 30.0));
    app.finish_pending_history(i);
    assert_ne!(app.tabs[i].scene.epochs.geometry_epoch, epoch, "the circle changes the drawing");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1, "the circle is one undo step");
}

fn circles(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.session.document.entities().filter(|e| matches!(e, EntityType::Circle(_))).count()
}

/// A run with IFC objects and bodies that the user overtakes by drawing
/// something writes nothing: no layout, no object; it is said, and undo
/// holds only the user's own edit. A set already in the drawing keeps its
/// sheets as they were.
#[test]
fn a_run_overtaken_by_an_edit_writes_nothing() {
    let _lock = crate::headless_ui_lock();
    let (mut app, _dir) = with_bodies();
    let i = app.active_tab;
    let changed = "the drawing changed while the sheets were worked out";
    // A new set.
    let (count, depth) = (app.tabs[i].scene.session.document.entities().count(), app.tabs[i].history.undo_stack.len());
    let Ok(Begun::Background(id, work)) = app.section_sheets_begin(i, &bodies_request()) else { panic!("in the background") };
    an_edit_meanwhile(&mut app);
    work();
    let _ = app.update_section_sheets(SectionSheetsMsg::Done(id));
    assert!(layouts(&app).is_empty(), "{:?}", layouts(&app));
    assert!(objects_of(&app.tabs[i].scene.session.document, "XS").is_empty());
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), count + 1, "only the circle was added");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1, "undo holds only the circle");
    assert!(said(&app).iter().any(|l| l.contains(changed)), "{:?}", said(&app));
    app.undo_active_tab();
    assert_eq!(circles(&app), 0, "undo takes the circle back");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
    assert!(app.dialogs.section_sheets_job.is_none(), "free for the next run");
    // A set already in the drawing, made again with another title and overtaken.
    let Ok(Begun::Background(id, work)) = app.section_sheets_begin(i, &bodies_request()) else { panic!("in the background") };
    work();
    assert!(app.section_sheets_done(id).unwrap());
    // The set's undo step is closed, as the program's loop closes it.
    app.finish_pending_history(i);
    let (names, made) = (layouts(&app), drawn(&app, "XS"));
    assert!(!names.is_empty());
    let (count, depth) = (app.tabs[i].scene.session.document.entities().count(), app.tabs[i].history.undo_stack.len());
    let mut again = bodies_request();
    again.title = "Another title".into();
    let Ok(Begun::Background(id, work)) = app.section_sheets_begin(i, &again) else { panic!("in the background") };
    an_edit_meanwhile(&mut app);
    work();
    let before = said(&app).iter().filter(|l| l.contains(changed)).count();
    let _ = app.update_section_sheets(SectionSheetsMsg::Done(id));
    assert_eq!(said(&app).iter().filter(|l| l.contains(changed)).count(), before + 1, "said again");
    assert_eq!(layouts(&app), names);
    assert_eq!(drawn(&app, "XS"), made, "the old sheets are untouched");
    assert!(!all_texts(&app).iter().any(|t| t == "Another title"));
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), count + 1, "only the circle was added");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1, "undo holds only the circle");
    app.undo_active_tab();
    assert_eq!(circles(&app), 0);
    assert_eq!(drawn(&app, "XS"), made, "undoing the circle leaves the set as it was");
}

/// The level of surface `name` at `p`, read as Quick Profile reads it.
fn level_of(doc: &document::Document, name: &str, p: [f64; 2]) -> Option<f64> {
    use crate::modules::civil::quick_profile::{elevation_at, section};
    let cut = section(doc, &[[p[0] - 0.01, p[1]], [p[0] + 0.01, p[1]]], None);
    cut.surfaces.iter().find(|s| s.name == name).and_then(|s| elevation_at(&s.runs, 0.01))
}

/// Where the plan lines a→b and c→d cross: the fraction along each.
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> (f64, f64) {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    let q = [c[0] - a[0], c[1] - a[1]];
    ((q[0] * s[1] - q[1] * s[0]) / den, (q[0] * r[1] - q[1] * r[0]) / den)
}

/// The made-up road with everything the second part draws: named kerb
/// feature lines that a surface is built from, a fence on a layer for the
/// surface of triangles only, a pipe network with a square and a skew
/// crossing, a gas service known by its top, the made-up IFC file (a pipe
/// into a pit, and a slab) and a 3D solid, with descriptions and notes.
/// The crossings are checked against a second calculation done here; the
/// sheets are saved as DWG and published as one PDF.
#[test]
#[ignore = "writes the try-out files"]
fn make_the_try_out_sheets_with_strings_and_crossings() {
    use crate::modules::civil::alignreport::{from_drawing, horizontal};
    let _lock = crate::headless_ui_lock();
    let road = std::env::var("OCS_ROAD").expect("OCS_ROAD names the made-up road's DWG");
    let dir = try_out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let opened = app.automation_op(&serde_json::json!({"op":"open", "path": road}).to_string());
    assert_eq!(opened["ok"], serde_json::json!(true), "{opened}");
    let i = app.active_tab;
    let mut log: Vec<String> = Vec::new();
    let h = {
        let doc = &app.tabs[i].scene.session.document;
        let (_, a) = crate::app::commands::conform_surface::alignments(doc).into_iter().find(|(n, _)| n == "MC01").expect("MC01");
        horizontal::build(&from_drawing::read(doc, doc.get_entity(a).unwrap()).expect("MC01 reads").alignment).unwrap()
    };
    let start = h.point_at_along(0.0, 0.0).unwrap().chainage;
    let at = |ch: f64, off: f64| {
        let p = h.point_at(ch, off).unwrap();
        [p.easting, p.northing]
    };
    // What each surface is made of.
    {
        let doc = &app.tabs[i].scene.session.document;
        for (_, name, _) in crate::modules::civil::quick_profile::surfaces(doc) {
            let e = doc.model_space_entities().find(|e| crate::app::commands::conform_surface::civil(e, "AECC_TIN_SURFACE").and_then(|a| a.surface_name()).as_deref() == Some(name.as_str()));
            let kinds: Vec<String> = e.and_then(|e| crate::app::commands::conform_surface::civil(e, "AECC_TIN_SURFACE")).and_then(|a| a.tin_definitions()).map(|(d, _)| d.iter().map(|d| format!("{:?}", std::mem::discriminant(&d.operation))).collect()).unwrap_or_default();
            log.push(format!("surface {name}: {} definition(s)", kinds.len()));
        }
    }
    // A straight stretch 40 m long, past the first 20 m.
    let straight = |from: f64, length: f64| (0..=length as i32).all(|k| h.point_at(from + f64::from(k), 0.0).is_ok_and(|p| p.radius.is_none()));
    let first = (2..).map(|k| start + 10.0 * f64::from(k)).find(|c| straight(c - 12.0, 72.0)).expect("a straight stretch");
    log.push(format!("bearing at {} and {}: {:.6} {:.6}", first - 12.0, first + 60.0, h.point_at(first - 12.0, 0.0).unwrap().bearing, h.point_at(first + 60.0, 0.0).unwrap().bearing));
    let (pipe_ch, skew_ch, gas_ch, ifc_ch, solid_ch) = (first, first + 10.0, first + 20.0, first + 30.0, first - 10.0);
    log.push(format!("straight from {first}: square pipe at {pipe_ch}, skew pipe at {skew_ch}, gas at {gas_ch}, IFC from {ifc_ch}, solid at {solid_ch}"));
    let doc = &mut app.tabs[i].scene.session.document;
    let ground = |doc: &document::Document, p: [f64; 2]| level_of(doc, "Ground", p).expect("on Ground");
    let design = |doc: &document::Document, p: [f64; 2]| level_of(doc, "Design", p).or_else(|| level_of(doc, "Ground", p)).unwrap();
    for (name, layer, desc) in [("KERB", "KERB", "Kerb and channel"), ("FENCE", "FENCE", ""), ("GAS", "GAS", "Gas main")] {
        let mut l = document::tables::Layer::new(layer);
        l.description = desc.into();
        let _ = doc.layers.add(l);
        let _ = name;
    }
    // The kerbs: named feature lines 5.5 m each side, on Design, every 2 m.
    let site = c3d::add_site(doc, "Try-out", "").unwrap();
    let along: Vec<f64> = (0..).map(|k| start + 2.0 * f64::from(k)).take_while(|c| h.point_at(*c, 0.0).is_ok()).collect();
    let mut kerbs = Vec::new();
    for (name, off) in [("KERB LEFT", -5.5), ("KERB RIGHT", 5.5)] {
        let points: Vec<Vector3> = along.iter().map(|c| at(*c, off)).map(|p| Vector3::new(p[0], p[1], design(doc, p))).collect();
        kerbs.push(c3d::add_feature_line(doc, site, name, &points, Some("KERB")).unwrap());
    }
    let outline: Vec<Vector3> = [(along[0], -5.5), (*along.last().unwrap(), -5.5), (*along.last().unwrap(), 5.5), (along[0], 5.5)].iter().map(|(c, o)| at(*c, *o)).map(|p| Vector3::new(p[0], p[1], design(doc, p))).collect();
    let kerb_surface = c3d::add_tin_surface(doc, "Kerbs", &outline, None).unwrap();
    c3d::add_tin_surface_breakline(doc, kerb_surface, c3d::TinBreaklineType::Standard, &kerbs, 0.1, 0.0, 0.0, 0.0, "Kerb lines").unwrap();
    // The fence: a 3D polyline 16 m right, on Ground.
    let fence: Vec<Vector3> = along.iter().map(|c| at(*c, 16.0)).map(|p| Vector3::new(p[0], p[1], ground(doc, p))).collect();
    let mut fence = EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(fence)));
    fence.common_mut().layer = "FENCE".into();
    app.tabs[i].scene.add_entity(fence);
    // The pipes: one along the road 8 m left (cut square), one across at 50°.
    let (network, size) = a_sized_pipe(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let deep = |doc: &document::Document, p: [f64; 2]| ground(doc, p) - 1.8;
    let (s0, s1) = (at(pipe_ch - 6.0, -8.0), at(pipe_ch + 6.0, -8.0));
    let (z0, z1) = (deep(doc, s0), deep(doc, s1));
    let square = c3d::add_pipe_of_size(doc, network, &size, Vector3::new(s0[0], s0[1], z0), Vector3::new(s1[0], s1[1], z1)).unwrap();
    let (k0, k1) = (at(skew_ch - 7.0, -10.0), at(skew_ch + 7.0, 6.0));
    let (z0, z1) = (deep(doc, k0), deep(doc, k1) - 0.2);
    let skew = c3d::add_pipe_of_size(doc, network, &size, Vector3::new(k0[0], k0[1], z0), Vector3::new(k1[0], k1[1], z1)).unwrap();
    let read = |h: Handle| {
        let a = crate::app::commands::conform_surface::civil(doc.get_entity(h).unwrap(), "AECC_PIPE").unwrap();
        (a.network_part_name().unwrap_or_default(), ocs_model::entities::civil::pipe_cut_data(a, doc).unwrap())
    };
    let ((square_name, (sa, sb, inner, outer)), (skew_name, (ka, kb, ..))) = (read(square), read(skew));
    let (inner, outer) = (inner.unwrap(), outer.unwrap());
    log.push(format!("pipe size {size}: inside {inner:.3}, outside {outer:.3}"));
    // The gas line across at 60°, 0.9 m under Ground at its top.
    let (g0, g1) = (at(gas_ch - 9.0, -15.0), at(gas_ch + 9.0, 15.0));
    let gas = EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(vec![Vector3::new(g0[0], g0[1], ground(doc, g0) - 0.9), Vector3::new(g1[0], g1[1], ground(doc, g1) - 0.9)])));
    let gas_z = (ground(doc, g0) - 0.9, ground(doc, g1) - 0.9);
    let mut gas = gas;
    gas.common_mut().layer = "GAS".into();
    app.tabs[i].scene.add_entity(gas);
    // A 3D solid: a headwall 1.2 by 1.2 by 1 m, 10 m left at solid_ch, standing on Ground.
    let w = at(solid_ch, -10.0);
    let wall_z = ground(&app.tabs[i].scene.session.document, w);
    let body = crate::scene::model::solid_model::box_solid([w[0], w[1], wall_z + 0.5], 1.2, 1.2, 1.0).unwrap();
    let entity = crate::app::model_ops::entity_with_boolean_body(EntityType::Solid3D(Box::new(document::entities::Solid3D::new())), &body).unwrap();
    let solid = app.tabs[i].scene.add_entity(entity);
    app.tabs[i].scene.models.solid_models.insert(solid, body);
    // The made-up IFC, not turned (its x is east): its site origin 3 m
    // left of ifc_ch − 5, its pipe's centre 1.5 m under Ground. (Turned
    // about the drawing's origin, a reference this far out lands about a
    // metre off: the insert's turn is not exact enough. Kept apart.)
    const THREE: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/quick-profile/three-bodies.ifc"));
    let path = dir.join("made-up IFC.ifc");
    std::fs::write(&path, THREE).unwrap();
    let origin = at(ifc_ch - 5.0, -3.0);
    let site_xy = [500_000.0, 6_900_000.0];
    let put = [origin[0] - site_xy[0], origin[1] - site_xy[1]];
    let turn = 0.0;
    // Where the pit's middle (x 12) is along the road: its own section.
    let pit_ch = h.point_at(ifc_ch - 5.0, 0.0).unwrap().chainage + 12.0 * (std::f64::consts::FRAC_PI_2 - h.point_at(ifc_ch, 0.0).unwrap().bearing).cos();
    app.tabs[i].current_path = Some(dir.join("made-up road - strings and crossings.dwg"));
    // The made-up road is in metres; its file does not say so.
    let model = crate::ifc_plan::load_model(THREE).unwrap();
    let view = crate::io::xref::ifc_slice::View::new(&model, 0, 1.0, 3.0).unwrap();
    let ifc_read = crate::io::xref::ifc_slice::from_model(&model, &path, &view).unwrap();
    app.place_ifc_at(i, &path, &view, ifc_read, put, turn);
    app.finish_pending_history(i);
    let pipe_centre = ground(&app.tabs[i].scene.session.document, at(ifc_ch, -3.0)) - 1.5;
    let raise = pipe_centre - 19.0;
    {
        let doc = &mut app.tabs[i].scene.session.document;
        let h = doc.entities().find(|e| matches!(e, EntityType::Insert(x) if x.block_name.to_lowercase().contains("made-up ifc"))).map(|e| e.common().handle).expect("the IFC insert");
        let Some(EntityType::Insert(insert)) = doc.get_entity_mut(h) else { unreachable!() };
        insert.insert_point.z = raise;
    }
    let line = format!(
        r#"SECTIONSHEETS ALIGNMENT "MC01" SURFACE "Ground" COLOUR 3 LABEL "Existing" STRINGLAYERS "FENCE" SURFACE "Design" COLOUR 1 CORNERS YES SURFACE "Kerbs" COLOUR 5 DRAWN NO ROW NO STRINGS YES STRINGTEXT NAME STRINGPLACE SECTION STRINGCOLUMNS YES STRINGCHECK 0.02 PIPES YES BODIES YES SERVICE "GAS" DIAMETER 0.15 LEVEL TOP FROM "Ground" TO "Design" CROSSFALL "Design" STEEP 20 SLOPEDECIMALS 1 INTERVAL 10 KEYPOINTS YES EXTRA {pit} LEFT 20 RIGHT 20 SCALE 250 EXAGGERATION 2 COLUMNS 2 CENTRE 100 TABLE 5 MERGE 0.5 DECIMALS 3 TEXT 1.8 DATUM 1 PAPER 420,297 MARGIN 10 TITLEHEIGHT 18 TITLE "Made-up road MC01 cross sections" NOTE "Made-up data. Services from lines on layers; levels are their tops." NOTEAT {ifc_ch} "IFC pipe into a pit" NOTEAT {gap} "No section here" NAME "MC01 XS2""#,
        pit = (pit_ch * 1000.0).round() / 1000.0,
        gap = first + 3.0,
    );
    std::fs::write(dir.join("command - strings and crossings.txt"), &line).unwrap();
    let Command::Make(request) = parse(&line).unwrap() else { unreachable!() };
    match app.section_sheets_begin(i, &request).unwrap() {
        Begun::Background(id, work) => {
            work();
            assert!(app.section_sheets_done(id).unwrap());
        }
        Begun::Written => panic!("with bodies it runs in the background"),
    }
    let names: Vec<String> = {
        let mut n: Vec<String> = layouts_of(&app.tabs[i].scene.session.document, "MC01 XS2").into_iter().map(|l| l.0).collect();
        n.sort();
        n
    };
    let texts = texts_on_set(&app, &names);
    let messages: Vec<String> = app.command_line.history.iter().map(|l| l.text.clone()).collect();
    // The second calculation: where each line crosses the section line, by
    // the plan intersection worked out here, and its level along the line.
    let section_line = |ch: f64| (at(ch, -20.0), at(ch, 20.0));
    let cross = |ch: f64, a: [f64; 3], b: [f64; 3]| {
        let (l, r) = section_line(ch);
        let (t, u) = crossing(l, r, [a[0], a[1]], [b[0], b[1]]);
        // Written to 3 decimals, a tiny negative is 0.
        let tidy = |v: f64| if v.abs() < 0.0005 { 0.0 } else { v };
        (tidy(-20.0 + 40.0 * t), a[2] + (b[2] - a[2]) * u)
    };
    let (o, z) = cross(pipe_ch, sa, sb);
    let want = format!("{square_name} OS {o:.3} IL {:.3}", z - inner / 2.0);
    log.push(format!("square crossing, worked out: {want}"));
    assert!(texts.contains(&want), "{want}");
    let (o, z) = cross(skew_ch, ka, kb);
    let want = format!("{skew_name} OS {o:.3} IL {:.3}", z - inner / 2.0);
    log.push(format!("skew crossing, worked out: {want}"));
    assert!(texts.contains(&want), "{want}");
    let (o, z) = cross(gas_ch, [g0[0], g0[1], gas_z.0], [g1[0], g1[1], gas_z.1]);
    let want = format!("GAS OS {o:.3} TOP {z:.3}");
    log.push(format!("gas, worked out: {want}"));
    assert!(texts.contains(&want), "{want} {:?}", texts.iter().filter(|t| t.starts_with("GAS")).collect::<Vec<_>>());
    let want = format!("{} OS -10.000 TOP {:.3}", crate::tr!("quick-profile", "body-solid"), wall_z + 1.0);
    log.push(format!("solid, worked out: {want}"));
    assert!(texts.contains(&want), "{want}");
    let (o, _) = cross(ifc_ch, [origin[0], origin[1], 0.0], [origin[0] + 10.0, origin[1], 0.0]);
    let want = format!("Pipe 1 OS {o:.3} TOP {:.3}", pipe_centre + 0.3);
    log.push(format!("IFC pipe, worked out: {want}"));
    assert!(texts.contains(&want), "{want} {:?} {}", texts.iter().filter(|t| t.contains("Pipe 1") || t.contains("Pit 1") || t.contains("Slab")).collect::<Vec<_>>(), log.join(" | "));
    assert!(texts.iter().any(|t| t.starts_with("Pit 1 OS ")), "the pit");
    for name in ["KERB LEFT", "KERB RIGHT", "FENCE", "IFC pipe into a pit"] {
        assert!(texts.iter().any(|t| t == name), "{name}");
    }
    assert!(messages.iter().any(|m| m.contains("No section here")), "{messages:?}");
    // The sizes: the rings of the square and skew crossings on the paper,
    // against the outside diameter (square: as wide as it is, twice as high
    // with the exaggeration; skew: wider by 1 / sin of the angle).
    let doc = &app.tabs[i].scene.session.document;
    let rings: Vec<[f64; 2]> = doc
        .entities()
        .filter(|e| e.common().layer == "SECTION-SHEET-CROSSINGS")
        .filter_map(|e| if let EntityType::LwPolyline(p) = e { Some(p) } else { None })
        .filter(|p| p.vertices.len() >= 40)
        .map(|p| {
            let (xs, ys): (Vec<f64>, Vec<f64>) = p.vertices.iter().map(|v| (v.location.x, v.location.y)).unzip();
            let span = |v: &[f64]| v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
            [span(&xs), span(&ys)]
        })
        .collect();
    let mm = 1000.0 / 250.0;
    let (l, r) = section_line(skew_ch);
    let (d, e) = ([r[0] - l[0], r[1] - l[1]], [kb[0] - ka[0], kb[1] - ka[1]]);
    let sin = ((d[0] * e[1] - d[1] * e[0]) / (d[0].hypot(d[1]) * e[0].hypot(e[1]))).abs();
    for (what, size) in [("square", [outer * mm, outer * mm * 2.0]), ("skew", [outer / sin * mm, outer * mm * 2.0])] {
        let near = rings.iter().any(|g| (g[0] - size[0]).abs() < 0.02 && (g[1] - size[1]).abs() < 0.05);
        log.push(format!("{what} ring, worked out {:.3} by {:.3} mm: {}", size[0], size[1], if near { "drawn so" } else { "NOT FOUND" }));
        assert!(near, "{what} {size:?} in {rings:?}");
    }
    std::fs::write(dir.join("strings and crossings - checks.txt"), log.join("\n")).unwrap();
    std::fs::write(dir.join("command line - strings and crossings.txt"), messages.join("\n")).unwrap();
    let saved = app.automation_op(&serde_json::json!({"op":"save", "path": dir.join("made-up road - strings and crossings.dwg").to_string_lossy()}).to_string());
    assert_eq!(saved["ok"], serde_json::json!(true), "{saved}");
    let pdf = dir.join("made-up road - strings and crossings.pdf");
    let _ = std::fs::remove_file(&pdf);
    let _ = app.run_command_line(&format!("PUBLISH \"{}\" {}", pdf.display(), names.join(",")));
    assert!(pdf.exists());
}
