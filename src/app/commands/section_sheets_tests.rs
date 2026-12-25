//! SECTIONSHEETS carried out, at survey coordinates (E 500 000 /
//! N 6 900 000).

use super::*;
use document::classes::civil as c3d;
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
    assert!(app.section_sheets_rebuild(i, "Nope").unwrap_err().contains("Nope"));
}

#[test]
fn the_users_title_block_gets_its_attributes_by_tag() {
    let mut app = app();
    let i = app.active_tab;
    let definition = |tag: &str, y: f64| {
        EntityType::AttributeDefinition(AttributeDefinition { insertion_point: Vector3::new(300.0, y, 0.0), height: 2.5, ..AttributeDefinition::new(tag.into(), tag.into(), "?".into()) })
    };
    let frame = document::entities::Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(400.0, 0.0, 0.0));
    app.tabs[i].scene.define_block_raw("Frame A3", Vector3::new(0.0, 0.0, 0.0), vec![EntityType::Line(frame), definition("TITLE", 15.0), definition("SHEET", 10.0), definition("SHEETS", 5.0), definition("OTHER", 2.0)]);
    let _ = app.run_command_line(&format!("{LINE} BLOCK \"Frame A3\""));
    let names = layouts(&app);
    let doc = &app.tabs[i].scene.session.document;
    for (k, name) in names.iter().enumerate() {
        let owner = block_record_of(doc, name).unwrap();
        let inserts: Vec<&Insert> = doc.entities().filter(|e| e.common().owner_handle == owner).filter_map(|e| if let EntityType::Insert(b) = e { Some(b) } else { None }).collect();
        assert_eq!(inserts.len(), 1, "{name}");
        let value = |tag: &str| inserts[0].attributes.iter().find(|a| a.tag == tag).map(|a| a.get_value().to_string());
        assert_eq!(value("TITLE").as_deref(), Some("Made-up road"));
        assert_eq!(value("SHEET"), Some((k + 1).to_string()));
        assert_eq!(value("SHEETS"), Some(names.len().to_string()));
        assert_eq!(value("OTHER").as_deref(), Some("?"), "a tag of its own keeps its default");
        // Our own box and sheet text are left out.
        assert!(!texts_on(&app, name).iter().any(|t| t.starts_with("SHEET ")));
    }
    assert!(app.section_sheets_make(i, &match parse(&format!("{LINE} BLOCK \"Missing\"")).unwrap() {
        Command::Make(r) => r,
        Command::Rebuild(_) => unreachable!(),
    })
    .unwrap_err()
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
    again.section_sheets_rebuild(j, "MC01 XS").unwrap();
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
