use crate::app::OpenCADStudio;
use crate::command::CmdResult;
use crate::ui::dock::PanelId;
use crate::ui::message::Message;
use crate::ui::window::quick_profile::QuickProfileMsg;
use document::entities::Polyline3D;
use document::types::Vector3;
use document::{EntityType, Handle};

/// A new drawing at survey coordinates with a surface rising at 5 % to a
/// ridge at E 500,040 and falling at 10 % after it, and a 3D kerb line
/// across it at E 500,020.
fn app() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let (e, n) = (500_000.0, 6_000_000.0);
    let z = |x: f64| if x <= 40.0 { 10.0 + 0.05 * x } else { 12.0 - 0.1 * (x - 40.0) };
    let v: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (100.0, 0.0), (0.0, 100.0), (40.0, 100.0), (100.0, 100.0)].iter().map(|&(x, y)| Vector3::new(e + x, n + y, z(x))).collect();
    document::classes::aec::civil::add_tin_surface_from_triangles(&mut app.tabs[i].scene.session.document, "Design", &v, &[[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]], &[false; 4], None).unwrap();
    let mut kerb = Polyline3D::new();
    kerb.add_vertex(Vector3::new(e + 20.0, n, 10.0));
    kerb.add_vertex(Vector3::new(e + 20.0, n + 100.0, 11.0));
    kerb.common.layer = "KERB".into();
    let kerb = app.tabs[i].scene.add_entity(EntityType::Polyline3D(Box::new(kerb)));
    app.tabs[i].dirty = false;
    (app, i, kerb)
}

/// What the drawing holds, to compare before and after.
fn drawing(app: &OpenCADStudio, i: usize) -> (Vec<String>, usize, bool) {
    let tab = &app.tabs[i];
    let entities = tab.scene.session.document.entities().map(|e| format!("{e:?}")).collect();
    (entities, tab.history.undo_stack.len(), tab.dirty)
}

/// Runs QUICKPROFILE and hands the command `pick`.
fn quick_profile(app: &mut OpenCADStudio, i: usize, pick: impl FnOnce(&mut dyn crate::command::CadCommand) -> CmdResult) {
    let _ = app.dispatch_command("QUICKPROFILE");
    let command = app.tabs[i].active_cmd.as_mut().expect("QUICKPROFILE runs");
    let result = pick(command.as_mut());
    let _ = app.apply_cmd_result(result);
}

#[test]
fn two_clicks_open_the_pallet_with_the_section_and_leave_the_drawing_alone() {
    // Closing lets go of the IFC files kept for every pallet.
    let _lock = crate::headless_ui_lock();
    let (mut app, i, _) = app();
    let before = drawing(&app, i);
    quick_profile(&mut app, i, |c| {
        let _ = c.on_entity_pick(Handle::NULL, glam::DVec3::new(500_010.0, 6_000_030.0, 0.0));
        c.on_point(glam::DVec3::new(500_090.0, 6_000_030.0, 0.0))
    });
    assert!(app.tabs[i].active_cmd.is_none());
    assert!(app.dock_panel_visible(PanelId::QuickProfile));
    let palette = &app.palettes.quick_profile;
    let section = &palette.profile(app.tabs[i].id).expect("a section").section;
    assert!((section.length - 80.0).abs() < 1e-9);
    assert_eq!(section.surfaces.len(), 1);
    let top = section.surfaces[0].runs[0].iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!((top - 12.0).abs() < 1e-6, "{top}");
    assert_eq!(section.crossings.len(), 1);
    assert_eq!(section.crossings[0].label, "KERB");
    assert!((section.crossings[0].chainage - 10.0).abs() < 1e-6);
    // The section line is drawn over the plan, at survey coordinates.
    assert!(!app.tabs[i].scene.previews.preview_wires.is_empty());

    // The cursor in the chart puts a marker on the plan.
    let wires = app.tabs[i].scene.previews.preview_wires.len();
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Cursor(Some(30.0))));
    assert_eq!(app.tabs[i].scene.previews.preview_wires.len(), wires + 2);
    // Ticks, exaggeration and grade style change only the pallet.
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Toggle(section_handle(&app))));
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Exaggeration("10".into())));
    assert_eq!(drawing(&app, i), before, "QUICKPROFILE changed the drawing");

    // Closing the pallet takes the preview away.
    let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::QuickProfile)));
    assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
    assert_eq!(drawing(&app, i), before);
}

fn section_handle(app: &OpenCADStudio) -> u64 {
    app.palettes.quick_profile.profiles[0].section.surfaces[0].handle.value()
}

#[test]
fn a_picked_line_is_the_section_and_is_not_its_own_crossing() {
    let (mut app, i, kerb) = app();
    let before = drawing(&app, i);
    quick_profile(&mut app, i, |c| c.on_entity_pick(kerb, glam::DVec3::ZERO));
    let section = &app.palettes.quick_profile.profile(app.tabs[i].id).expect("a section").section;
    assert!((section.length - 100.0).abs() < 1e-9);
    assert!(section.crossings.is_empty());
    // Along the kerb at E 500,020 the surface is level at 11.0.
    let run = &section.surfaces[0].runs[0];
    assert!(run.iter().all(|p| (p[1] - 11.0).abs() < 1e-6), "{run:?}");
    assert_eq!(drawing(&app, i), before);
}

/// Each QUICKPROFILE opens a tab; the plan shows the line of the one in
/// front, and closing the last tab closes the pallet.
#[test]
fn every_section_opens_a_tab_and_the_last_one_closed_closes_the_pallet() {
    // Closing lets go of the IFC files kept for every pallet.
    let _lock = crate::headless_ui_lock();
    let (mut app, i, kerb) = app();
    quick_profile(&mut app, i, |c| {
        let _ = c.on_entity_pick(Handle::NULL, glam::DVec3::new(500_010.0, 6_000_030.0, 0.0));
        c.on_point(glam::DVec3::new(500_090.0, 6_000_030.0, 0.0))
    });
    quick_profile(&mut app, i, |c| c.on_entity_pick(kerb, glam::DVec3::ZERO));
    let tab = app.tabs[i].id;
    let ids: Vec<u32> = app.palettes.quick_profile.profiles(tab).map(|p| p.id).collect();
    assert_eq!(ids.len(), 2);
    // The one in front has its line on the plan: the kerb, along E 500,020.
    let front = |app: &OpenCADStudio| app.palettes.quick_profile.profile(tab).map(|p| p.section.path[0][0]);
    assert_eq!(front(&app), Some(500_020.0));
    assert!(!app.tabs[i].scene.previews.preview_wires.is_empty());
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Select(ids[0])));
    assert_eq!(front(&app), Some(500_010.0));
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Close(ids[0])));
    assert_eq!(front(&app), Some(500_020.0));
    assert!(app.dock_panel_visible(PanelId::QuickProfile));
    assert!(!app.tabs[i].scene.previews.preview_wires.is_empty());
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Close(ids[1])));
    assert!(!app.dock_panel_visible(PanelId::QuickProfile));
    assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
}

/// The profile in front prints to a PDF of vectors and to a JPG picture.
#[test]
fn the_profile_in_front_prints_to_pdf_and_jpg() {
    use crate::ui::window::quick_profile::{Paper, PrintKind};
    let (mut app, i, _) = app();
    quick_profile(&mut app, i, |c| {
        let _ = c.on_entity_pick(Handle::NULL, glam::DVec3::new(500_010.0, 6_000_030.0, 0.0));
        c.on_point(glam::DVec3::new(500_090.0, 6_000_030.0, 0.0))
    });
    let pdf = app.quick_profile_print_bytes(PrintKind::Pdf).unwrap().unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let has = |bytes: &[u8], text: &[u8]| bytes.windows(text.len()).any(|w| w == text);
    assert!(has(&pdf, b"(Design) Tj") && has(&pdf, b"pview1"));
    let jpg = app.quick_profile_print_bytes(PrintKind::Jpg).unwrap().unwrap();
    let picture = image::load_from_memory_with_format(&jpg, image::ImageFormat::Jpeg).unwrap();
    assert_eq!((picture.width(), picture.height()), (1754, 1240));
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Paper(Paper::A3)));
    let picture = image::load_from_memory(&app.quick_profile_print_bytes(PrintKind::Jpg).unwrap().unwrap()).unwrap();
    assert_eq!(picture.width(), 2481);
}

/// Keep: a section along an alignment becomes a surface profile and a view
/// that draws it, in one undo step; a second Keep makes no second profile,
/// and a section along anything else is refused.
#[test]
fn a_section_along_an_alignment_is_kept_as_a_profile_and_its_view() {
    use document::entities::ExtendedEntityData;
    use document::types::Vector2;
    fn of_class<'a>(app: &'a OpenCADStudio, i: usize, class: &str) -> Vec<&'a document::classes::ToolsetEntity> {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    ExtendedEntityData::Civil(a) if a.dxf_name == class => Some(a),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }
    let (mut app, i, kerb) = app();
    quick_profile(&mut app, i, |c| c.on_entity_pick(kerb, glam::DVec3::ZERO));
    let _ = app.update(Message::QuickProfile(QuickProfileMsg::Keep));
    assert!(app.tabs[i].active_cmd.is_none(), "a polyline's section cannot be kept");

    let alignment = document::classes::aec::civil::add_alignment(&mut app.tabs[i].scene.session.document, "Road", &[Vector2::new(500_010.0, 6_000_030.0), Vector2::new(500_090.0, 6_000_030.0)], None).unwrap();
    quick_profile(&mut app, i, |c| c.on_entity_pick(alignment, glam::DVec3::ZERO));
    let keep = |app: &mut OpenCADStudio, y: f64| {
        let _ = app.update(Message::QuickProfile(QuickProfileMsg::Keep));
        for step in 0..2 {
            let command = app.tabs[i].active_cmd.as_mut().expect("Keep asks for the view's corner");
            let result = if step == 0 { command.on_point(glam::DVec3::new(500_000.0, y, 0.0)) } else { command.on_enter() };
            let _ = app.apply_cmd_result(result);
        }
        assert!(app.tabs[i].active_cmd.is_none());
    };
    keep(&mut app, 6_000_200.0);
    let profiles = of_class(&app, i, "AECC_PROFILE");
    assert_eq!(profiles.len(), 1);
    // The ridge at E 500,040, 30 m along, at 12.0; 7.0 at the end.
    let chain: Vec<[f64; 2]> = profiles[0].profile_surface_chain().iter().map(|p| [p.point.x, p.point.y]).collect();
    let near = |p: &[f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6;
    assert!(near(&chain[0], [0.0, 10.5]) && near(chain.last().unwrap(), [80.0, 7.0]), "{chain:?}");
    assert!(chain.iter().any(|p| near(p, [30.0, 12.0])), "{chain:?}");
    let views = of_class(&app, i, "AECC_PROFILE_VIEW");
    let frame = views[0].profile_view_frame().unwrap();
    assert_eq!((frame.station_min, frame.station_max), (0.0, 80.0));
    // The chart's exaggeration, 5 unless changed.
    assert_eq!(frame.vertical_scale, 5.0);
    assert!(frame.elevation_min <= 7.0 && frame.elevation_max >= 12.0);

    keep(&mut app, 6_000_600.0);
    assert_eq!(of_class(&app, i, "AECC_PROFILE").len(), 1, "the same profile is not made twice");
    assert_eq!(of_class(&app, i, "AECC_PROFILE_VIEW").len(), 2);

    // One undo for each Keep.
    app.undo_active_tab();
    assert_eq!((of_class(&app, i, "AECC_PROFILE").len(), of_class(&app, i, "AECC_PROFILE_VIEW").len()), (1, 1));
    app.undo_active_tab();
    assert_eq!((of_class(&app, i, "AECC_PROFILE").len(), of_class(&app, i, "AECC_PROFILE_VIEW").len()), (0, 0));
}
