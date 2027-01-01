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
