//! SURFACEELEVATIONS carried out, at survey coordinates (E 500 000 / N 6 900 000).

use super::*;
use document::types::Vector3;
use document::EntityType;

/// A drawing with the surface "Top", 40 m square, rising from 10 to 14 to
/// the east.
fn app() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let v: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)].iter().map(|&(x, y)| Vector3::new(500_000.0 + x, 6_900_000.0 + y, 10.0 + 0.1 * x)).collect();
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    let top = c3d::add_tin_surface_from_triangles(doc, "Top", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    (app, top)
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

fn ranges_of(app: &OpenCADStudio, h: Handle) -> Vec<c3d::TinElevationRange> {
    match app.tabs[app.active_tab].scene.session.document.get_entity(h) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => a.tin_elevation_ranges().unwrap_or_default(),
            _ => panic!("not civil"),
        },
        _ => panic!("no surface"),
    }
}

fn shows_elevations(app: &OpenCADStudio, h: Handle) -> bool {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    cv::surface_style_shows(doc, c3d::surface_style(doc, h).unwrap(), cv::SURFACE_ELEVATIONS)
}

fn undo(app: &mut OpenCADStudio) {
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
}

#[test]
fn a_typed_line_colors_the_surface_and_one_undo_takes_it_back() {
    let (mut app, top) = app();
    assert!(!shows_elevations(&app, top));
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "top" EVERY 1 TRANSPARENCY 40"#);
    let got = ranges_of(&app, top);
    assert_eq!((got.len(), got[0].min_elevation, got[3].max_elevation), (4, 10.0, 14.0));
    assert!(got.iter().all(|r| (r.area_2d - 400.0).abs() < 1e-6), "{got:?}");
    assert!(shows_elevations(&app, top));
    let transparency = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.document.get_entity(top).unwrap().common().transparency;
    assert_eq!(transparency(&app), Transparency::Explicit(102));
    // The colors are as transparent as the surface, its lines are not.
    let wires = app.tabs[app.active_tab].scene.entity_wires();
    let (fills, lines): (Vec<_>, Vec<_>) = wires.iter().partition(|w| !w.fill_tris.is_empty());
    assert_eq!(fills.len(), 4);
    assert!(fills.iter().all(|w| (w.color[3] - 0.6).abs() < 1e-3) && lines.iter().all(|w| w.color[3] == 1.0));
    undo(&mut app);
    assert!(ranges_of(&app, top).is_empty() && !shows_elevations(&app, top));
    assert_ne!(transparency(&app), Transparency::Explicit(102));
}

#[test]
fn colors_are_replaced_and_removed() {
    let (mut app, top) = app();
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" RANGES 8 FADE YES"#);
    assert_eq!(ranges_of(&app, top).len(), 56);
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" RANGES 2 FROM 11 TO 13"#);
    assert_eq!(ranges_of(&app, top).iter().map(|r| (r.min_elevation, r.max_elevation)).collect::<Vec<_>>(), [(11.0, 12.0), (12.0, 13.0)]);
    // Nothing changes for a line that asks for what a surface cannot hold.
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" EVERY 0.01"#);
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "None" RANGES 4"#);
    assert_eq!(ranges_of(&app, top).len(), 2);
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" OFF"#);
    assert!(ranges_of(&app, top).is_empty());
}

#[test]
fn the_height_in_3d_views_is_set_kept_and_taken_back() {
    let (mut app, top) = app();
    let true_height = |app: &OpenCADStudio| {
        let doc = &app.tabs[app.active_tab].scene.session.document;
        c3d::surface_elevations_in_3d(doc, c3d::surface_style(doc, top).unwrap())
    };
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" RANGES 2"#);
    assert!(!true_height(&app));
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" RANGES 2 TRUEHEIGHT YES"#);
    assert!(true_height(&app) && shows_elevations(&app, top));
    // A line that does not name it leaves it, and the panel shows it.
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" RANGES 3"#);
    run(&mut app, "SURFACEELEVATIONS");
    assert!(true_height(&app) && app.dialogs.surface_elevations_dialog.as_ref().unwrap().true_height);
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" OFF"#);
    assert!(!true_height(&app));
}

#[test]
fn the_panel_fills_itself_in_and_stays_open() {
    use SurfaceElevationsMsg as M;
    let (mut app, top) = app();
    run(&mut app, "SURFACEELEVATIONS");
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::SurfaceElevations));
    let state = app.dialogs.surface_elevations_dialog.as_ref().unwrap();
    assert_eq!((state.source, state.limits[0]), (Some(0), Some((10.0, 14.0))));
    for m in [M::Count("4".into()), M::Fade(false), M::Apply] {
        let _ = app.update(Message::SurfaceElevations(m));
    }
    assert_eq!(ranges_of(&app, top).len(), 4);
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::SurfaceElevations));
    assert!(matches!(app.dialogs.surface_elevations_dialog.as_ref().unwrap().said, Some(Ok(_))));
    let _ = app.update(Message::SurfaceElevations(M::Remove));
    assert!(ranges_of(&app, top).is_empty());
}

/// Over the first 20 m the surface rises from 10 to 12, over the rest it is
/// above: half the box, and all of it.
#[test]
fn a_range_stores_what_the_surface_measures_in_it() {
    let (mut app, top) = app();
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" EVERY 2"#);
    let got = ranges_of(&app, top);
    assert!((got[0].area_2d - 800.0).abs() < 1e-6 && (got[0].area_3d - 800.0 * 1.01f64.sqrt()).abs() < 1e-6, "{got:?}");
    assert!((got[0].volume - (800.0 + 1600.0)).abs() < 1e-6 && (got[1].volume - 800.0).abs() < 1e-6, "{got:?}");
    assert_eq!(got[0].extents, [500_000.0, 6_900_000.0, 500_020.0, 6_900_040.0]);
}

#[test]
fn an_edited_surface_is_measured_again() {
    let (mut app, _) = app();
    let points: Vec<Vector3> = (0..15).map(|k| (f64::from(k % 5) * 10.0, f64::from(k / 5) * 20.0)).map(|(x, y)| Vector3::new(500_000.0 + x, 6_900_000.0 + y, 10.0 + 0.1 * x)).collect();
    let i = app.active_tab;
    let top = c3d::add_tin_surface(&mut app.tabs[i].scene.session.document, "Points", &points, None).unwrap();
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Points" EVERY 2"#);
    let before = ranges_of(&app, top);
    run(&mut app, &format!("_SURFACEEDIT {:X} R 1", top.value()));
    let after = ranges_of(&app, top);
    // From 11 to 15 now: 10 m of it under 12, 20 m from 12 to 14.
    assert_eq!(after.iter().map(|r| (r.color_word, r.min_elevation, r.max_elevation)).collect::<Vec<_>>(), before.iter().map(|r| (r.color_word, r.min_elevation, r.max_elevation)).collect::<Vec<_>>());
    assert!((after[0].area_2d - 400.0).abs() < 1e-6 && (after[1].area_2d - 800.0).abs() < 1e-6, "{after:?}");
    undo(&mut app);
    assert_eq!(ranges_of(&app, top), before);
}

/// An edit on a surface of given triangles (an import) builds on them
/// (#5340): the swapped diagonal is drawn, and Undo takes it back.
#[test]
fn an_edge_of_given_triangles_is_swapped() {
    let (mut app, top) = app();
    let diagonal = |app: &OpenCADStudio, a: (f64, f64), b: (f64, f64)| {
        let Some(EntityType::Extended(x)) = app.tabs[app.active_tab].scene.session.document.get_entity(top) else { panic!("no surface") };
        let document::entities::ExtendedEntityData::Civil(arch) = &x.data else { panic!("not civil") };
        let at = |p: (f64, f64)| Vector3::new(500_000.0 + p.0, 6_900_000.0 + p.1, 10.0 + 0.1 * p.0);
        arch.tin_surface().unwrap().visible_triangles().any(|t| t.contains(&at(a)) && t.contains(&at(b)))
    };
    assert!(diagonal(&app, (0.0, 0.0), (40.0, 40.0)));
    run(&mut app, &format!("_SURFACEEDIT {:X} W {} {}", top.value(), 500_020.0, 6_900_020.0));
    assert!(diagonal(&app, (40.0, 0.0), (0.0, 40.0)) && !diagonal(&app, (0.0, 0.0), (40.0, 40.0)));
    undo(&mut app);
    assert!(diagonal(&app, (0.0, 0.0), (40.0, 40.0)));
}

#[test]
fn mountain_and_depth_divide_at_the_water_level_in_one_undo() {
    let (mut app, top) = app();
    // No level, or Reverse: refused, nothing changes.
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" COLORS MOUNTAINDEPTH"#);
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" COLORS MOUNTAINDEPTH ZERO 11.3 REVERSE YES"#);
    assert!(ranges_of(&app, top).is_empty());
    run(&mut app, r#"SURFACEELEVATIONS SURFACE "Top" COLORS MOUNTAINDEPTH ZERO 11.3 EVERY 0.5 FADE YES"#);
    let got = ranges_of(&app, top);
    assert!(got.len() <= 63 && got.len() > 8, "{}", got.len());
    let cut = got.iter().position(|r| r.min_elevation == 11.3).expect("a range starts at the level");
    assert_eq!(got[cut - 1].max_elevation, 11.3);
    // White just under the level, green just over it.
    let white = got[cut - 1].color();
    assert_eq!(white, Some(document::types::Color::Rgb { r: 255, g: 255, b: 255 }), "{white:?}");
    assert_ne!(got[cut].color(), white);
    undo(&mut app);
    assert!(ranges_of(&app, top).is_empty());
}
