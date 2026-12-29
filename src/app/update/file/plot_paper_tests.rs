use super::*;

use crate::app::{Message, OpenCADStudio};
use crate::ui::window::plot::PlotDlgMsg;
use crate::ui::messages::LayoutMsg;

mod geopdf;
mod typed_units;

/// A Model plot resolves top-level fills against the white sheet, not the
/// dark screen: colour 7 and ByBlock fills used to plot white, and a
/// hatch background colour was left out of the plot. (#2001)
#[test]
fn colour_7_and_byblock_hatches_plot_dark_from_model() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, HatchPattern, PolylineEdge};
    use document::types::{Color, Vector2};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let colors = [Color::ByLayer, Color::Index(7), Color::ByBlock];
    for (k, color) in colors.into_iter().enumerate() {
        let x = k as f64 * 20.0;
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 10.0], [x, 10.0]]
                .into_iter()
                .map(|p| Vector2::new(p[0], p[1]))
                .collect(),
            true,
        )));
        let mut hatch = if k == 2 {
            Hatch::with_pattern(HatchPattern::new("ANSI31"))
        } else {
            Hatch::solid()
        };
        hatch.common.color = color;
        hatch.paths.push(path);
        if k == 2 {
            crate::entities::hatch::set_background_color(&mut hatch, &Color::Index(1));
        }
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Hatch(Box::new(hatch)));
    }
    let page = app.layout_plot_page();
    let colors: Vec<_> = page.content.hatches.iter().map(|h| h.color).collect();
    assert_eq!(colors.len(), 4, "{colors:?}");
    let red = colors.iter().filter(|c| c[..3] == [1.0, 0.0, 0.0]).count();
    let black = colors.iter().filter(|c| c[..3] == [0.0; 3]).count();
    assert_eq!((red, black), (1, 3), "{colors:?}");
}

/// A colour 7 fill inside a block plots dark too (#5813).
#[test]
fn a_colour_7_hatch_in_a_block_plots_dark_from_model() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    use document::types::{Color, Vector2};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let square = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        square.into_iter().map(|p| Vector2::new(p[0], p[1])).collect(),
        true,
    )));
    let mut hatch = Hatch::solid();
    hatch.common.color = Color::Index(7);
    hatch.paths.push(path);
    let scene = &mut app.tabs[i].scene;
    let hatch = vec![document::EntityType::Hatch(Box::new(hatch))];
    scene.define_block_raw("DOT", document::types::Vector3::ZERO, hatch);
    let insert = document::entities::Insert::new("DOT", document::types::Vector3::ZERO);
    scene.add_entity(document::EntityType::Insert(Box::new(insert)));
    let page = app.layout_plot_page();
    let colors: Vec<_> = page.content.hatches.iter().map(|h| h.color).collect();
    assert_eq!(colors.len(), 1, "{colors:?}");
    assert_eq!(colors[0][..3], [0.0; 3], "{colors:?}");
}

/// Solids draw on screen as GPU meshes and a thickened wide polyline's band
/// is a fill: both must reach model and layout plots (#1904, #1882).
#[test]
fn solids_and_thick_band_fills_reach_model_and_layout_plots() {
    use document::entities::{LwPolyline, LwVertex, Solid3D};
    use document::types::Vector2;
    use document::EntityType;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let base = crate::scene::model::solid_model::box_solid([0.0, 0.0, 2.5], 10.0, 10.0, 5.0)
        .expect("kernel box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&base).expect("sat");
    let mut solid = Solid3D::new();
    solid.set_sat_document(&sat);
    let solid = app.tabs[i].scene.add_entity(EntityType::Solid3D(Box::new(solid)));
    let mut band = LwPolyline::new();
    band.vertices = vec![
        LwVertex::new(Vector2::new(-20.0, 0.0)),
        LwVertex::new(Vector2::new(20.0, 0.0)),
    ];
    band.constant_width = 2.0;
    band.thickness = 3.0;
    let band = app.tabs[i].scene.add_entity(EntityType::LwPolyline(band));

    let check = |app: &OpenCADStudio, space: &str| {
        let page = app.layout_plot_page();
        let named = |handle: document::Handle| {
            let name = handle.value().to_string();
            page.content
                .wires
                .iter()
                .filter(move |wire| wire.name == name)
        };
        assert!(
            named(solid).any(|wire| wire.points.iter().any(|p| p[0].is_finite())),
            "{space}: the solid plots no edges"
        );
        assert!(
            named(band).any(|wire| !wire.fill_tris.is_empty()),
            "{space}: the thickened band plots no fill"
        );
    };
    check(&app, "model");
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let _ = app.run_command_line("MSPACE");
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("PSPACE");
    check(&app, "layout");
}

/// The mark of the geographic location and the camera glyph of a saved
/// perspective view help on screen; neither is part of the plotted drawing.
#[test]
fn the_location_mark_and_camera_glyphs_stay_off_the_plot() {
    use document::entities::Line;
    use document::objects::{GeoData, ObjectType};
    use document::types::Vector3;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let line = scene.add_entity(document::EntityType::Line(Line::from_points(
        Vector3::new(-20.0, 0.0, 0.0),
        Vector3::new(20.0, 10.0, 0.0),
    )));
    let document = &mut scene.session.document;
    let mut geo = GeoData::default();
    geo.handle = document.allocate_handle();
    document.objects.insert(geo.handle, ObjectType::GeoData(Box::new(geo)));
    document.header.camera_display = true;
    let mut view = document::tables::View::new("Camera1");
    view.perspective = true;
    view.direction = Vector3::new(0.0, -10.0, 5.0);
    document.views.add(view).unwrap();
    scene.bump_geometry();

    let helper = |name: &str| name.starts_with("geomarker-") || name.starts_with("camera-");
    let on_screen = app.tabs[i].scene.scene_markers();
    assert_eq!(on_screen.iter().filter(|wire| helper(wire.name.as_str())).count(), 2);

    let check = |app: &OpenCADStudio, space: &str| {
        let page = app.layout_plot_page();
        let names: Vec<&str> = page.content.wires.iter().map(|wire| wire.name.as_str()).collect();
        assert!(names.contains(&line.value().to_string().as_str()), "{space}: {names:?}");
        assert!(!names.iter().any(|name| helper(name)), "{space}: {names:?}");
    };
    check(&app, "model");
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let _ = app.run_command_line("MSPACE");
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("PSPACE");
    check(&app, "layout");
}

/// A hidden-line plot drops the edges of a solid that a nearer solid covers
/// and keeps the nearer solid's own edges (#3970 binned the faces).
#[test]
fn hidden_line_plot_hides_the_edges_of_a_covered_solid() {
    use document::entities::{Solid3D, ViewportRenderMode};
    use document::EntityType;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut add_box = |center: [f64; 3], side: f64, height: f64| {
        let body = crate::scene::model::solid_model::box_solid(center, side, side, height)
            .expect("kernel box");
        let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
        let mut solid = Solid3D::new();
        solid.set_sat_document(&sat);
        app.tabs[i].scene.add_entity(EntityType::Solid3D(Box::new(solid)))
    };
    let near = add_box([0.0, 0.0, 10.0], 20.0, 4.0);
    let far = add_box([0.0, 0.0, 2.5], 10.0, 5.0);
    let content =
        plot_scene_content(&app.tabs[i].scene, false, Some(ViewportRenderMode::HiddenLine));
    let finite = |handle: document::Handle| {
        let name = handle.value().to_string();
        content
            .wires
            .iter()
            .filter(|wire| wire.name == name)
            .flat_map(|wire| wire.points.iter())
            .filter(|p| p[0].is_finite())
            .count()
    };
    assert!(finite(near) > 0, "the nearer solid lost its edges");
    assert_eq!(finite(far), 0, "the covered solid's edges plot through");
}

/// A drawing on `Layout1` whose page setup names its sheet the way a
/// Windows printer driver does — a bare `A4` with landscape dimensions.
fn app_with_printer_named_sheet() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let i = app.active_tab;
    // Millimetre drawing units, so a ratio plots as written; the metre
    // case has its own test.
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    let mut ps = app.tabs[i]
        .scene
        .session.plot_settings_for("Layout1")
        .expect("a fresh layout carries plot settings");
    ps.paper_size = "A4".into();
    ps.paper_width = 297.0;
    ps.paper_height = 210.0;
    // Such drivers spell the orientation in the dimensions, not the rotation.
    ps.rotation = document::objects::PlotRotation::None;
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &ps));
    app
}

fn layout_paper(app: &OpenCADStudio) -> (String, f64, f64) {
    let ps = layout_settings(app);
    (ps.paper_size, ps.paper_width, ps.paper_height)
}

/// Print All Options with "Save changes to layout" writes the page of a
/// layout that was never opened; the save keeps that page.
#[test]
fn a_dialog_page_written_to_an_unopened_layout_survives_a_save() {
    use document::objects::ObjectType;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    assert!(app.tabs[i].scene.layout_setup.unopened_layouts.contains("Layout1"));
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    app.apply_dialog_to_named_layout("Layout1");

    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("page.dxf").to_string_lossy().to_string();
    let saved = app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
    assert_eq!(saved["ok"], true, "the save reported success: {saved}");
    let mut reopened = OpenCADStudio::new_for_test();
    let opened = reopened.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
    assert_eq!(opened["ok"], true, "the open reported success: {opened}");
    let i = reopened.active_tab;
    let paper = reopened.tabs[i]
        .scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::Layout(layout) if layout.name == "Layout1" => {
                Some((layout.paper_width, layout.paper_height))
            }
            _ => None,
        });
    assert_eq!(paper, Some((297.0, 420.0)));
}

fn layout_settings(app: &OpenCADStudio) -> document::objects::PlotSettings {
    app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("Layout1")
        .unwrap()
}

fn layout_rotation(app: &OpenCADStudio) -> document::objects::PlotRotation {
    layout_settings(app).rotation
}

/// Store the drawing's plot settings for `Layout1` after `edit` touched them.
fn edit_layout_settings(
    app: &mut OpenCADStudio,
    edit: impl FnOnce(&mut document::objects::PlotSettings),
) {
    let i = app.active_tab;
    let mut ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    edit(&mut ps);
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &ps));
}

#[test]
fn a_new_drawing_starts_with_a_compatible_default_layout() {
    use document::objects::{PlotRotation, PlotType, ScaledType};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let ps = layout_settings(&app);
    assert_eq!(ps.paper_size, "ISO_A4_(210.00_x_297.00_MM)");
    assert_eq!((ps.paper_width, ps.paper_height), (210.0, 297.0));
    assert_eq!(ps.rotation, PlotRotation::Degrees90);
    assert_eq!(ps.printer_name, "none_device");
    assert_eq!(ps.plot_type, PlotType::Layout);
    assert_eq!(ps.scale_type, ScaledType::OneToOne);
    assert!(ps.flags.use_standard_scale && ps.flags.print_lineweights);
    // Shaded viewports plot at the normal resolution, not as a draft.
    assert_eq!(ps.shade_plot_resolution, document::objects::ShadePlotResolutionLevel::Normal);
    // The sheet on screen is the landscape A4 the rotation describes.
    let ((x0, y0), (x1, y1)) = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    assert_eq!((x1 - x0, y1 - y0), (297.0, 210.0));
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.orientation, "Landscape");
    assert!(!app.plot_ui.plot_dialog.upside_down);
    assert_eq!(app.plot_ui.plot_dialog.quality, "Normal");
}

#[test]
fn orientation_is_stored_as_a_rotation_of_the_medium() {
    use crate::ui::window::plot::PlotFlag;
    use document::objects::PlotRotation as R;
    // A newly picked sheet is the catalogue's portrait medium…
    let portrait_medium = [
        ("Portrait", false, R::None),
        ("Landscape", false, R::Degrees90),
        ("Portrait", true, R::Degrees180),
        ("Landscape", true, R::Degrees270),
    ];
    // …while the drawing's own landscape `A4` medium is kept, so the
    // same choices rotate relative to it.
    let landscape_medium = [
        ("Landscape", false, R::None),
        ("Portrait", false, R::Degrees90),
        ("Landscape", true, R::Degrees180),
        ("Portrait", true, R::Degrees270),
    ];
    for (pick_a3, cases) in [(true, portrait_medium), (false, landscape_medium)] {
        for (orientation, upside_down, rotation) in cases {
            let mut app = app_with_printer_named_sheet();
            let _ = app.on_plot_dialog_open();
            if pick_a3 {
                let a3 = "ISO_A3_(297.00_x_420.00_MM)";
                let _ = app.on_plot_dlg(PlotDlgMsg::Paper(a3.into()));
            }
            let _ = app.on_plot_dlg(PlotDlgMsg::Orientation(orientation.into()));
            if upside_down {
                let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::UpsideDown));
            }
            let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
            let ps = layout_settings(&app);
            let medium = if pick_a3 {
                (297.0, 420.0)
            } else {
                (297.0, 210.0)
            };
            assert_eq!((ps.paper_width, ps.paper_height), medium, "{orientation}");
            assert_eq!(
                ps.rotation, rotation,
                "{orientation} upside-down={upside_down}"
            );
            // The next dialog reads the same choices back out of the rotation.
            let _ = app.on_plot_dialog_open();
            assert_eq!(app.plot_ui.plot_dialog.orientation, orientation);
            assert_eq!(app.plot_ui.plot_dialog.upside_down, upside_down);
            let sheet = super::plot_dialog_sheet_mm(&app.plot_ui.plot_dialog);
            let long_side = medium.0.max(medium.1);
            assert_eq!(sheet.0 > sheet.1, orientation == "Landscape", "{sheet:?}");
            assert_eq!(sheet.0.max(sheet.1), long_side);
        }
    }
}

#[test]
fn standard_scales_are_written_by_code_and_others_as_ratios() {
    use document::objects::ScaledType;
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
        crate::ui::window::plot::PlotFlag::FitToPaper,
    ));
    assert!(!app.plot_ui.plot_dialog.fit_to_paper);
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:100".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.scale_type, ScaledType::OneToHundred);
    assert!(
        !ps.flags.use_standard_scale,
        "the bit stays clear, as the source application writes it"
    );
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 100.0));
    // The stored factor follows the millimetre convention: ratio × 25.4.
    assert!((ps.standard_scale_factor - 0.254).abs() < 1e-12);
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:100");
    // A ratio the format has no code for is a custom scale, spelled as the ratio.
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:3".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.scale_type, ScaledType::CustomScale);
    assert!(!ps.flags.use_standard_scale);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 3.0));
    // …and survives a reopen even though the drawing's scale list lacks it.
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:3");
    assert!((super::plot_dialog_scale_factor(&app.plot_ui.plot_dialog) - 1.0 / 3.0).abs() < 1e-12);
    // Fit to paper is its own scale type and carries the bit; a Layout
    // plot goes back to the 1:1 the dialog holds it at.
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
        crate::ui::window::plot::PlotFlag::FitToPaper,
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.scale_type, ScaledType::ScaleToFit);
    assert!(ps.flags.use_standard_scale);
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.scale_type, ScaledType::OneToOne);
    assert!(!ps.flags.use_standard_scale);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 1.0));
    assert!((ps.standard_scale_factor - 25.4).abs() < 1e-12);
}

#[test]
fn a_metre_drawing_stores_the_millimetres_it_really_plots_per_unit() {
    use document::objects::ScaledType;
    let mut app = app_with_printer_named_sheet();
    // Insertion units: metres. "1:100" then plots 10 mm per drawing unit.
    app.tabs[app.active_tab]
        .scene
        .session.document
        .header
        .insertion_units = 6;
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
        crate::ui::window::plot::PlotFlag::FitToPaper,
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:100".into()));
    assert!((super::plot_dialog_scale_factor(&app.plot_ui.plot_dialog) - 10.0).abs() < 1e-9);
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(
        ps.scale_type,
        ScaledType::CustomScale,
        "not the format's 1:100"
    );
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (10.0, 1.0));
    assert!((ps.standard_scale_factor - 254.0).abs() < 1e-9);
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:100");
}

#[test]
fn metre_model_a3_layout_uses_millimetre_paper_space() {
    use document::objects::{PlotPaperUnits, PlotType, ScaledType};

    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 6; // Metres.
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Orientation("Landscape".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);

    let ps = layout_settings(&app);
    assert_eq!(ps.plot_type, PlotType::Layout);
    assert_eq!(ps.paper_units, PlotPaperUnits::Millimeters);
    assert_eq!(ps.scale_type, ScaledType::OneToOne);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 1.0));
    assert!((app.tabs[i].scene.paper_space_unit_factor() - 1.0).abs() < 1e-12);

    let ((x0, y0), (x1, y1)) = app.tabs[i].scene.paper_limits().unwrap();
    assert!(((x1 - x0) - 420.0).abs() < 1e-9);
    assert!(((y1 - y0) - 297.0).abs() < 1e-9);
    assert_eq!(app.tabs[i].scene.session.document.header.insertion_units, 6);
}

#[test]
fn landscape_letter_at_one_to_one_in_an_inch_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 1;
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("Letter_(8.50_x_11.00_Inches)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Orientation("Landscape".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);

    let check_sheet = |app: &OpenCADStudio| {
        let ((x0, y0), (x1, y1)) = app.tabs[app.active_tab].scene.paper_limits().unwrap();
        let (w, h) = (x1 - x0, y1 - y0);
        assert!(
            (w - 11.0).abs() < 1e-9 && (h - 8.5).abs() < 1e-9,
            "{w} x {h}"
        );
        let ps = layout_settings(app);
        assert_eq!(ps.paper_units, document::objects::PlotPaperUnits::Inches);
        assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 1.0));
        assert!((ps.paper_width - 215.9).abs() < 1e-9);
        assert!((ps.paper_height - 279.4).abs() < 1e-9);
    };
    check_sheet(&app);
    let d = &app.plot_ui.plot_dialog;
    assert_eq!(d.custom_scale_paper, "1");
    assert_eq!(d.custom_scale_drawing, "1");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("11 × 8.5 in"));
    assert!((app.layout_plot_page().scale - 25.4).abs() < 1e-5);

    let dir = tempfile::tempdir().unwrap();
    // The PDF still measures 11 by 8.5 inches, in points (72 per inch).
    let pdf = dir.path().join("letter.pdf");
    app.export_pdf_direct(&pdf, false).unwrap();
    let doc = lopdf::Document::load(pdf).unwrap();
    let page = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
    let bounds = page.get(b"MediaBox").unwrap().as_array().unwrap();
    assert!((bounds[2].as_float().unwrap() - 792.0).abs() < 0.01);
    assert!((bounds[3].as_float().unwrap() - 612.0).abs() < 0.01);

    let path = dir.path().join("letter.dxf");
    let saved = app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
    assert_eq!(saved["ok"], true, "{saved}");
    let mut reopened = OpenCADStudio::new_for_test();
    let opened = reopened.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
    assert_eq!(opened["ok"], true, "{opened}");
    let _ = reopened.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    check_sheet(&reopened);
}

/// One inch of paper space (or of the model) at 1:1 is 25.4 mm on the page,
/// whichever area is plotted.
#[test]
fn an_inch_drawing_plots_its_extents_and_window_in_inches() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 1;
    for layout in ["Model", "Layout1"] {
        let _ = app.update(Message::Layout(LayoutMsg::Switch(layout.into())));
        let drawn = app.automation_op(r#"{"op":"run","cmd":"LINE 1,1 5,4 "}"#);
        assert_eq!(drawn["ok"], true, "{drawn}");
        let _ = app.on_plot_dialog_open();
        let _ = app.on_plot_dlg(PlotDlgMsg::Paper("Letter_(8.50_x_11.00_Inches)".into()));
        let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
        let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
        if app.plot_ui.plot_dialog.fit_to_paper {
            let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
                crate::ui::window::plot::PlotFlag::FitToPaper,
            ));
        }
        let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:1".into()));
        let window = app.area_plot_job((1.0, 1.0, 5.0, 4.0)).unwrap();
        assert!((window.scale - 25.4).abs() < 1e-4, "{layout} window {}", window.scale);
        if layout != "Model" {
            let extents = app.layout_plot_page_for("Extents");
            assert!((extents.scale - 25.4).abs() < 1e-4, "{layout} extents {}", extents.scale);
        }
        // Half size halves it.
        let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:2".into()));
        let window = app.area_plot_job((1.0, 1.0, 5.0, 4.0)).unwrap();
        assert!((window.scale - 12.7).abs() < 1e-4, "{layout} window {}", window.scale);
    }
}

/// The sheet of a metre drawing is in millimetres: on another paper it plots
/// at 1:1, not a thousand times larger.
#[test]
fn a_metre_drawings_sheet_keeps_its_size_on_another_paper() {
    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    assert!(!app.plot_ui.plot_dialog.fit_to_paper);
    let page = app.layout_plot_page_for("Layout");
    assert!((page.scale - 1.0).abs() < 1e-6, "{}", page.scale);
}

#[test]
fn reapplying_an_inch_page_repairs_the_old_one_to_one_scale() {
    use document::objects::{PlotPaperUnits, ScaledType};

    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 1;
    edit_layout_settings(&mut app, |ps| {
        ps.paper_units = PlotPaperUnits::Inches;
        ps.flags.use_standard_scale = false;
        ps.scale_type = ScaledType::OneToOne;
        ps.scale_numerator = 1.0;
        ps.scale_denominator = 25.4;
    });
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    assert_eq!(layout_settings(&app).scale_denominator, 1.0);
}

#[test]
fn inch_sheets_keep_their_scale_even_in_a_metric_drawing() {
    use document::objects::{PlotPaperUnits, ScaledType};

    for (standard, scale, denominator) in [
        (true, ScaledType::OneToOne, 1.0),
        (false, ScaledType::CustomScale, 2.0),
    ] {
        let mut app = app_with_printer_named_sheet();
        edit_layout_settings(&mut app, |ps| {
            ps.paper_units = PlotPaperUnits::Inches;
            ps.flags.use_standard_scale = standard;
            ps.scale_type = scale;
            ps.scale_numerator = 1.0;
            ps.scale_denominator = denominator;
        });
        let _ = app.on_plot_dialog_open();
        let _ = app.on_plot_dlg(PlotDlgMsg::Paper("Letter_(8.50_x_11.00_Inches)".into()));
        assert_eq!(
            app.plot_ui.plot_dialog.custom_scale_drawing,
            denominator.to_string()
        );
        let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
        assert_eq!(layout_settings(&app).scale_denominator, denominator);
    }
}

#[test]
fn metre_model_inch_page_still_uses_millimetre_paper_space() {
    use document::objects::{PlotPaperUnits, PlotType};

    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 6; // Metres.
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);

    let ps = layout_settings(&app);
    assert_eq!(ps.plot_type, PlotType::Layout);
    assert_eq!(ps.paper_units, PlotPaperUnits::Inches);
    assert!((ps.scale_numerator - 1.0).abs() < 1e-12);
    assert!((ps.scale_denominator - 25.4).abs() < 1e-12);
    assert!((app.tabs[i].scene.paper_space_unit_factor() - 1.0).abs() < 1e-12);
    let ((x0, y0), (x1, y1)) = app.tabs[i].scene.paper_limits().unwrap();
    assert!(((x1 - x0) - 297.0).abs() < 1e-9);
    assert!(((y1 - y0) - 210.0).abs() < 1e-9);
    assert_eq!(app.tabs[i].scene.session.document.header.insertion_units, 6);
}

#[test]
fn an_inch_layout_keeps_its_unit_and_converts_the_scale() {
    use document::objects::{PlotPaperUnits, ScaledType};
    let mut app = app_with_printer_named_sheet();
    edit_layout_settings(&mut app, |ps| ps.paper_units = PlotPaperUnits::Inches);
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
        crate::ui::window::plot::PlotFlag::FitToPaper,
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:100".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(
        ps.paper_units,
        PlotPaperUnits::Inches,
        "the layout's unit is not ours to change"
    );
    // 1 mm = 100 units is 1 inch = 2540 units on an inch page setup; the
    // standard code still names the choice, as the source application does.
    assert_eq!(ps.scale_type, ScaledType::OneToHundred);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 2540.0));
    assert!((ps.standard_scale_factor - 1.0 / 2540.0).abs() < 1e-15);
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:100");
    // A layout plot keeps the paper space in millimetres: "1:1" is
    // `1 in = 25.4 units`.
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.scale_type, ScaledType::OneToOne);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 25.4));
    assert!((ps.standard_scale_factor - 1.0 / 25.4).abs() < 1e-15);
}

#[test]
fn a_named_setup_and_the_layout_settings_are_written_alike() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
        crate::ui::window::plot::PlotFlag::FitToPaper,
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:50".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(
        crate::ui::window::plot::PlotFlag::UpsideDown,
    ));
    let named = app.dialog_to_plotsettings();
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let layout = layout_settings(&app);
    assert_eq!(layout.paper_size, named.paper_size);
    assert_eq!(layout.printer_name, named.printer_name);
    assert_eq!(layout.margins, named.margins);
    assert_eq!(
        (layout.paper_width, layout.paper_height),
        (named.paper_width, named.paper_height)
    );
    assert_eq!(layout.rotation, named.rotation);
    assert_eq!(layout.plot_type, named.plot_type);
    assert_eq!(
        (layout.origin_x, layout.origin_y),
        (named.origin_x, named.origin_y)
    );
    assert_eq!(layout.scale_type, named.scale_type);
    assert_eq!(
        (layout.scale_numerator, layout.scale_denominator),
        (named.scale_numerator, named.scale_denominator)
    );
    assert_eq!(layout.standard_scale_factor, named.standard_scale_factor);
    assert_eq!(layout.flags, named.flags);
    assert_eq!(layout.shade_plot_mode, named.shade_plot_mode);
    assert_eq!(layout.shade_plot_resolution, named.shade_plot_resolution);
    assert_eq!(named.rotation, document::objects::PlotRotation::Degrees270);
    assert_eq!(named.scale_type, document::objects::ScaledType::OneToFifty);
}

#[test]
fn flags_the_dialog_does_not_edit_survive_a_round_trip() {
    let mut app = app_with_printer_named_sheet();
    edit_layout_settings(&mut app, |ps| {
        ps.flags.plot_viewport_borders = true;
        ps.flags.update_paper = true;
        ps.flags.zoom_to_paper_on_update = true;
        ps.flags.unknown_bits = 0x8000;
        ps.paper_image_origin_x = 3.5;
    });
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert!(ps.flags.plot_viewport_borders);
    assert!(ps.flags.update_paper && ps.flags.zoom_to_paper_on_update);
    assert_eq!(ps.flags.unknown_bits, 0x8000);
    assert_eq!(ps.paper_image_origin_x, 3.5);
}

/// The dialog's quality picker stands for several stored levels: applying
/// another paper used to turn a custom 1200 dpi into 600.
#[test]
fn a_custom_shade_plot_resolution_survives_the_dialog() {
    use document::objects::ShadePlotResolutionLevel as Level;
    let mut app = app_with_printer_named_sheet();
    for (level, dpi) in [(Level::Custom, 1200), (Level::Maximum, 300), (Level::Preview, 300)] {
        edit_layout_settings(&mut app, |ps| {
            ps.shade_plot_resolution = level;
            ps.shade_plot_dpi = dpi;
        });
        // Reopened for the same layout it would show the last choices again.
        app.plot_ui.plot_prev_context = None;
        let _ = app.on_plot_dialog_open();
        let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
        let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
        let ps = layout_settings(&app);
        assert_eq!((ps.shade_plot_resolution, ps.shade_plot_dpi), (level, dpi));
    }
    // Another quality is a new choice.
    app.plot_ui.plot_dialog.quality = "Low".into();
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    assert_eq!(layout_settings(&app).shade_plot_resolution, Level::Draft);
}

/// `Layout1` with a content viewport on layer `VPB`, plotted with the page
/// setup's plot-viewport-borders flag off (the reference default).
fn border_plotted(vpb_plots: bool) -> bool {
    let mut app = app_with_printer_named_sheet();
    edit_layout_settings(&mut app, |ps| ps.flags.plot_viewport_borders = false);
    assert!(!layout_settings(&app).flags.plot_viewport_borders);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let mut layer = document::tables::Layer::new("VPB");
    layer.is_plottable = vpb_plots;
    scene.session.document.layers.add(layer).unwrap();
    let mut viewport = document::entities::Viewport::new();
    viewport.center = document::types::Vector3::new(150.0, 105.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 80.0;
    viewport.id = 2;
    viewport.status = document::entities::ViewportStatusFlags::default_on();
    viewport.common.layer = "VPB".into();
    let handle = scene
        .session.document
        .add_entity_to_layout(
            document::EntityType::Viewport(Box::new(viewport)),
            "Layout1",
        )
        .unwrap();
    scene.notify_viewport_changed(handle);
    scene.bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
    let content = super::plot_scene_content(scene, false, None);
    let name = handle.value().to_string();
    content
        .wires
        .iter()
        .any(|wire| wire.name == name && wire.points.iter().any(|p| p[0].is_finite()))
}

#[test]
fn viewport_border_plots_with_the_page_setup_flag_off() {
    assert!(
        border_plotted(true),
        "border of a plotting layer was dropped"
    );
}

#[test]
fn viewport_border_on_a_no_plot_layer_stays_off_the_plot() {
    assert!(
        !border_plotted(false),
        "border of a no-plot layer was plotted"
    );
}

/// Give `Layout1` these stored margins and rotation, then a LIMMIN that does
/// not match them (as after a device change).
fn layout_with_margins_and_stale_limmin(
    margins: (f64, f64, f64, f64),
    rotation: document::objects::PlotRotation,
) -> OpenCADStudio {
    let mut app = app_with_printer_named_sheet();
    edit_layout_settings(&mut app, |ps| {
        ps.paper_size = "ISO_A4_(210.00_x_297.00_MM)".into();
        ps.paper_width = 210.0;
        ps.paper_height = 297.0;
        ps.rotation = rotation;
        ps.margins =
            document::objects::PaperMargin::new(margins.0, margins.1, margins.2, margins.3);
    });
    let i = app.active_tab;
    for object in app.tabs[i].scene.session.document.objects.values_mut() {
        if let document::objects::ObjectType::Layout(layout) = object {
            if layout.name == "Layout1" {
                layout.min_limits = (-20.0, -7.5);
            }
        }
    }
    app.tabs[i].scene.epochs.geometry_epoch += 1;
    app
}

/// Full-bleed sheet (no margins) with a LIMMIN left over from a device
/// that had them: paper (0,0) is the sheet corner, so a point at paper
/// (50,40) plots at 50,40 mm, as in the reference application.
#[test]
fn layout_plot_origin_ignores_a_stale_limmin() {
    use document::objects::PlotRotation;
    let mut app =
        layout_with_margins_and_stale_limmin((0.0, 0.0, 0.0, 0.0), PlotRotation::Degrees90);
    let ((x0, y0), (x1, y1)) = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    assert!(x0.abs() < 1e-9 && y0.abs() < 1e-9, "sheet origin {x0} {y0}");
    assert!(
        (x1 - 297.0).abs() < 1e-9 && (y1 - 210.0).abs() < 1e-9,
        "{x1} {y1}"
    );
    let _ = app.on_plot_dialog_open();
    let page = app.layout_plot_page_for("Layout");
    let scale = page.scale as f64;
    let at = (
        (50.0 + page.offset_x) * scale,
        (40.0 + page.offset_y) * scale,
    );
    assert!(
        (at.0 - 50.0).abs() < 1e-6 && (at.1 - 40.0).abs() < 1e-6,
        "paper (50,40) plots at {at:?}"
    );
}

#[test]
fn layout_plot_moves_the_content_and_keeps_the_printable_clip_on_the_sheet() {
    use document::objects::PlotRotation;

    let mut app =
        layout_with_margins_and_stale_limmin((5.0, 7.0, 11.0, 13.0), PlotRotation::None);
    edit_layout_settings(&mut app, |ps| {
        ps.origin_x = 7.0;
        ps.origin_y = -10.0;
    });
    let _ = app.on_plot_dialog_open();
    let page = app.layout_plot_page_for("Layout");
    assert_eq!((page.offset_x, page.offset_y), (12.0, -3.0));
    assert_eq!(page.clip, Some((5.0, 7.0, 194.0, 277.0)));
    let saved = app.dialog_to_plotsettings();
    assert_eq!((saved.origin_x, saved.origin_y), (7.0, -10.0));
}

/// With margins the sheet starts at minus the margins as they land on the
/// turned medium, at every rotation; LIMMIN plays no part.
#[test]
fn layout_sheet_origin_follows_the_rotated_margins() {
    use document::objects::PlotRotation;
    let margins = (5.0, 10.0, 15.0, 20.0); // left, bottom, right, top of the medium
    for (rotation, expected) in [
        (PlotRotation::None, (-5.0, -10.0)),
        (PlotRotation::Degrees90, (-20.0, -5.0)),
        (PlotRotation::Degrees180, (-15.0, -20.0)),
        (PlotRotation::Degrees270, (-10.0, -15.0)),
    ] {
        let app = layout_with_margins_and_stale_limmin(margins, rotation);
        let scene = &app.tabs[app.active_tab].scene;
        let ((x0, y0), _) = scene.paper_limits().unwrap();
        assert!(
            (x0 - expected.0).abs() < 1e-9 && (y0 - expected.1).abs() < 1e-9,
            "{rotation:?}: sheet origin {x0} {y0}, expected {expected:?}"
        );
        // The printable area starts at paper (0,0).
        let ((px, py), _) = scene.printable_area_limits().unwrap();
        assert!(
            px.abs() < 1e-9 && py.abs() < 1e-9,
            "{rotation:?}: printable {px} {py}"
        );
    }
}

/// A layout whose paper image origin (DXF 148/149) is not zero has its
/// printable corner at minus that origin: a sheet border drawn there
/// plots at the paper corner instead of shifted by it (#2864).
#[test]
fn layout_sheet_origin_follows_the_paper_image_origin() {
    use document::objects::PlotRotation;
    let mut app =
        layout_with_margins_and_stale_limmin((2.0, 3.0, 0.0, 0.0), PlotRotation::None);
    let i = app.active_tab;
    for object in app.tabs[i].scene.session.document.objects.values_mut() {
        if let document::objects::ObjectType::Layout(layout) = object {
            if layout.name == "Layout1" {
                layout.paper_image_origin_x = -40.0;
                layout.paper_image_origin_y = -25.0;
            }
        }
    }
    app.tabs[i].scene.epochs.geometry_epoch += 1;
    let ((x0, y0), _) = app.tabs[i].scene.paper_limits().unwrap();
    assert!(
        (x0 - 38.0).abs() < 1e-9 && (y0 - 22.0).abs() < 1e-9,
        "sheet origin {x0} {y0}"
    );
    let ((px, py), _) = app.tabs[i].scene.printable_area_limits().unwrap();
    assert!(
        (px - 40.0).abs() < 1e-9 && (py - 25.0).abs() < 1e-9,
        "{px} {py}"
    );
    let _ = app.on_plot_dialog_open();
    let page = app.layout_plot_page_for("Layout");
    let scale = page.scale as f64;
    let at = (
        (40.0 + page.offset_x) * scale,
        (25.0 + page.offset_y) * scale,
    );
    assert!(
        (at.0 - 2.0).abs() < 1e-6 && (at.1 - 3.0).abs() < 1e-6,
        "printable corner plots at {at:?}"
    );
}

/// Open the metric page-setup fixture written by the commercial
/// application (see `tests/fixtures/plot/README.md`).
#[cfg(not(target_arch = "wasm32"))]
fn app_with_fixture() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/plot/page-setups-metric.dxf"
    );
    // json! escapes the path: a Windows CARGO_MANIFEST_DIR carries
    // backslashes, and a raw format! would put invalid \X escapes in the
    // JSON string.
    let reply = app.automation_op(&serde_json::json!({"op": "open", "path": path}).to_string());
    assert_eq!(reply["ok"], true, "{reply}");
    app
}

/// The page-setup fields the file format stores, minus handles.
fn stored_fields(ps: &document::objects::PlotSettings) -> String {
    format!(
        "{} | {} | {:?} | {:.6} {:.6} | {:.6} {:.6} {:.6} {:.6} | {:.6} {:.6} | {} {} \
         | {:.6} / {:.6} | {:.9} | {:?} | {:?} | {:?} {:?} {}",
        ps.printer_name,
        ps.paper_size,
        ps.paper_units,
        ps.paper_width,
        ps.paper_height,
        ps.margins.left,
        ps.margins.bottom,
        ps.margins.right,
        ps.margins.top,
        ps.origin_x,
        ps.origin_y,
        ps.rotation.to_code(),
        ps.plot_type.to_code(),
        ps.scale_numerator,
        ps.scale_denominator,
        ps.standard_scale_factor,
        ps.scale_type,
        ps.flags,
        ps.shade_plot_mode,
        ps.shade_plot_resolution,
        ps.shade_plot_dpi
    )
}

/// Every layout of the fixture survives "open the dialog, apply" without
/// a single stored field changing — the dialog reads the source
/// application's conventions and writes them back the same way.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn fixture_page_setups_round_trip_through_the_dialog_unchanged() {
    use document::objects::{PlotRotation, ScaledType};
    let mut app = app_with_fixture();
    let a3_medium = (297.0106506347656, 419.9889831542968);
    let arch_d_medium = (914.4000244140626, 609.5999755859375);
    let expectations = [
        ("A4 1-100", PlotRotation::None, (297.0, 210.0), true),
        ("A3 - plotter", PlotRotation::Degrees90, a3_medium, false),
        ("ARCH D - PLOTTER", PlotRotation::None, arch_d_medium, true),
    ];
    for (layout, rotation, medium, pdf) in expectations {
        let orientation = "Landscape";
        let _ = app.update(Message::Layout(LayoutMsg::Switch(layout.into())));
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.plot_settings_for(layout).unwrap();
        assert_eq!(before.rotation, rotation, "{layout}");
        assert_eq!(
            (before.paper_width, before.paper_height),
            medium,
            "{layout}"
        );
        assert_eq!(before.scale_type, ScaledType::OneToOne, "{layout}");
        let _ = app.on_plot_dialog_open();
        let d = &app.plot_ui.plot_dialog;
        assert_eq!(d.orientation, orientation, "{layout}");
        assert!(!d.upside_down);
        assert_eq!(d.area, "Layout");
        assert_eq!(d.scale, "1:1", "{layout}: a 1:1 plot in either paper unit");
        assert_eq!(d.to_file, pdf, "{layout}");
        assert_eq!(
            super::plot_dialog_sheet_mm(d).0 > super::plot_dialog_sheet_mm(d).1,
            true
        );
        assert!(
            d.lineweights && d.apply_plot_styles && d.paperspace_last,
            "{layout}"
        );
        let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
        let after = app.tabs[i].scene.session.plot_settings_for(layout).unwrap();
        assert_eq!(stored_fields(&after), stored_fields(&before), "{layout}");
    }
    // The system printer's sheet keeps its driver's margins and lands on
    // the layout the way the source application places it: the medium's
    // top margin on the left, its left margin at the bottom.
    let _ = app.update(Message::Layout(LayoutMsg::Switch("A3 - plotter".into())));
    let ((x0, y0), (x1, y1)) = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    assert!((x0 + 20.02365112304687).abs() < 1e-9 && (y0 + 4.995333194732666).abs() < 1e-9);
    assert!((x1 - 399.96533203125).abs() < 1e-6 && (y1 - 292.015317440033).abs() < 1e-6);
}

/// Picking a new sheet on the fixture's PDF layout writes our canonical
/// portrait medium with the orientation in the rotation and the PDF
/// driver's margins for that medium.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn fixture_pdf_layout_takes_a_new_sheet_in_canonical_form() {
    use document::objects::{PaperMargin, PlotRotation};
    let mut app = app_with_fixture();
    let _ = app.update(Message::Layout(LayoutMsg::Switch("A4 1-100".into())));
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("A4 1-100")
        .unwrap();
    assert_eq!(ps.printer_name, "DWG To PDF.pc3");
    assert_eq!(ps.paper_size, "ISO_A3_(297.00_x_420.00_MM)");
    assert_eq!((ps.paper_width, ps.paper_height), (297.0, 420.0));
    assert_eq!(ps.rotation, PlotRotation::Degrees90);
    assert_eq!(ps.margins, PaperMargin::new(5.0, 17.0, 6.0, 18.0));
    // The sheet sits at minus its displayed margins: top on the left,
    // left at the bottom.
    let ((x0, y0), _) = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    assert!(
        (x0 + 18.0).abs() < 1e-9 && (y0 + 5.0).abs() < 1e-9,
        "{x0} {y0}"
    );
}

#[test]
fn hide_paperspace_objects_is_its_own_flag() {
    use crate::ui::window::plot::PlotFlag;
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    assert!(!app.plot_ui.plot_dialog.hide_paperspace);
    // Shade plot "Hidden Line" is a shade mode, not this flag.
    let _ = app.on_plot_dlg(PlotDlgMsg::Shade("Hidden Line".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    assert!(!layout_settings(&app).flags.plot_hidden);
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::HidePaperspace));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    assert!(layout_settings(&app).flags.plot_hidden);
    let _ = app.on_plot_dialog_open();
    assert!(app.plot_ui.plot_dialog.hide_paperspace);
}

#[test]
fn switching_the_page_setup_unit_respells_offsets_and_keeps_the_output() {
    use crate::ui::window::plot::PlotFlag;
    use document::objects::{PlotPaperUnits, ScaledType};
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let sheet_before = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::FitToPaper));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::Center));
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetX("25.4".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:100".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
    let d = &app.plot_ui.plot_dialog;
    assert_eq!(d.offset_x, "1", "25.4 mm is 1 inch");
    assert_eq!(
        (
            d.custom_scale_paper.as_str(),
            d.custom_scale_drawing.as_str()
        ),
        ("1", "2540")
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.paper_units, PlotPaperUnits::Inches);
    assert!(
        (ps.origin_x - 25.4).abs() < 1e-9,
        "the file keeps millimetres"
    );
    assert_eq!(ps.scale_type, ScaledType::OneToHundred);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 2540.0));
    // Back to millimetres: the same physical setup, spelled in mm.
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Millimeters".into()));
    assert_eq!(app.plot_ui.plot_dialog.offset_x, "25.4");
    assert_eq!(app.plot_ui.plot_dialog.custom_scale_drawing, "100");
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Layout".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    // An inch page setup over the millimetre paper space leaves the
    // sheet where it was.
    let ps = layout_settings(&app);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 25.4));
    let sheet_after = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    let size = |((x0, y0), (x1, y1)): ((f64, f64), (f64, f64))| (x1 - x0, y1 - y0);
    let (before, after) = (size(sheet_before), size(sheet_after));
    assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
}

/// The sheet a window plot leaves on the layout is the page that plot
/// makes: page (0, 0) and (width, height) taken back to paper space.
fn page_of_window_plot(app: &OpenCADStudio) -> ((f64, f64), (f64, f64)) {
    let job = app.window_plot_job().expect("a window plot job");
    let scale = f64::from(job.scale);
    (
        (-job.offset_x, -job.offset_y),
        (
            job.paper_w / scale - job.offset_x,
            job.paper_h / scale - job.offset_y,
        ),
    )
}

#[test]
fn a_fitted_window_plot_leaves_the_sheet_it_plotted() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Window".into()));
    // A window away from the sheet's centre, smaller than the sheet.
    app.plot_ui.plot_window = Some((20.0, 120.0, 170.0, 200.0));
    app.plot_ui.plot_dialog.window = app.plot_ui.plot_window;
    app.plot_ui.plot_dialog.fit_to_paper = true;
    app.plot_ui.plot_dialog.center = true;
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    assert_eq!(
        layout_settings(&app).scale_type,
        document::objects::ScaledType::ScaleToFit
    );
    let ((px0, py0), (px1, py1)) = page_of_window_plot(&app);
    let ((sx0, sy0), (sx1, sy1)) = app.tabs[app.active_tab].scene.paper_limits().unwrap();
    // The plot job carries its scale as f32, so the far corner of the page
    // it made is only as exact as that.
    let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
    assert!(
        near(sx0, px0) && near(sy0, py0) && near(sx1, px1) && near(sy1, py1),
        "the sheet ({sx0:.9}, {sy0:.9})-({sx1:.9}, {sy1:.9}) must be the page the \
         plot made ({px0:.9}, {py0:.9})-({px1:.9}, {py1:.9})"
    );
}

#[test]
fn custom_scale_fields_follow_and_drive_the_picker() {
    use crate::ui::window::plot::PlotFlag;
    use document::objects::ScaledType;
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::FitToPaper));
    let _ = app.on_plot_dlg(PlotDlgMsg::Scale("1:100".into()));
    let d = &app.plot_ui.plot_dialog;
    assert_eq!(
        (
            d.custom_scale_paper.as_str(),
            d.custom_scale_drawing.as_str()
        ),
        ("1", "100")
    );
    // A typed ratio the list knows is picked under its name…
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScalePaper("2".into()));
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:50");
    // …one it does not know becomes a ratio entry of its own.
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScaleDrawing("6".into()));
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:3");
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = layout_settings(&app);
    assert_eq!(ps.scale_type, ScaledType::CustomScale);
    assert_eq!((ps.scale_numerator, ps.scale_denominator), (1.0, 3.0));
    // Half-typed or nonsense values leave the scale alone.
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScaleDrawing("".into()));
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:3");
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScaleDrawing("-4".into()));
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:3");
}

#[test]
fn the_plot_origin_counts_from_the_printable_corner_unless_plotoffset_says_edge() {
    use crate::ui::window::plot::PlotFlag;
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::Center));
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetX("10".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetY("20".into()));
    // The PDF driver's margins on the drawing's landscape A4 medium:
    // 5 left, 17 bottom.
    assert_eq!(app.dialog_plot_origin_mm(), (15.0, 37.0));
    let _ = app.run_command_line("PLOTOFFSET 1");
    assert_eq!(app.dialog_plot_origin_mm(), (10.0, 20.0));
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
    let (x, y) = app.dialog_plot_origin_mm();
    assert!((x - 10.0).abs() < 1e-4, "unit change keeps the distance");
    assert!((y - 20.0).abs() < 1e-4);
}

#[test]
fn sending_a_plot_saves_the_dialog_into_the_layout_when_asked() {
    use crate::ui::window::plot::PlotFlag;
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    assert!(
        app.plot_ui.plot_dialog.save_to_layout,
        "on by default, as expected of a page setup"
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    // A preview never writes the layout.
    let _ = app.on_plot_dlg(PlotDlgMsg::Preview);
    assert_eq!(layout_paper(&app).0, "A4");
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Commit);
    assert_eq!(layout_paper(&app).0, "ISO_A3_(297.00_x_420.00_MM)");
    // Switched off, a plot leaves the layout alone.
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Flag(PlotFlag::SaveToLayout));
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A2_(420.00_x_594.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::Commit);
    assert_eq!(layout_paper(&app).0, "ISO_A3_(297.00_x_420.00_MM)");
}

#[test]
fn paperupdate_decides_what_happens_to_an_unsupported_sheet() {
    use crate::io::paper_catalog::{resolve, Margins};
    use crate::output::plot_device::{PrinterCapabilities, PrinterMedia};
    let a3 = resolve("ISO_A3_(297.00_x_420.00_MM)").unwrap();
    let media = PrinterMedia {
        paper: a3.clone(),
        margins: Margins::uniform(3.0),
        borderless: false,
    };
    let caps = std::sync::Arc::new(PrinterCapabilities {
        media: vec![media],
        default_paper: Some(a3),
    });
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer("OCS Test Printer".into()));
    // PAPERUPDATE 0: the sheet is kept and the mismatch reported.
    let media = |caps| PlotDlgMsg::PrinterMedia("OCS Test Printer".into(), Some(caps));
    let _ = app.on_plot_dlg(media(caps.clone()));
    assert_eq!(app.plot_ui.plot_dialog.paper, "ISO_A4_(210.00_x_297.00_MM)");
    let last = app
        .command_line
        .history
        .last()
        .map(|line| line.text.clone());
    assert!(
        last.as_deref().unwrap_or("").contains("PAPERUPDATE = 0"),
        "{last:?}"
    );
    // PAPERUPDATE 1: the printer's default sheet takes over, in the
    // dialog's orientation.
    let _ = app.run_command_line("PAPERUPDATE 1");
    let _ = app.on_plot_dlg(media(caps));
    assert_eq!(app.plot_ui.plot_dialog.paper, "ISO_A3_(297.00_x_420.00_MM)");
    assert_eq!(
        super::plot_dialog_sheet_mm(&app.plot_ui.plot_dialog),
        (420.0, 297.0)
    );
}

#[test]
fn scale_names_parse_to_their_ratios() {
    use crate::scene::Scene;
    assert_eq!(Scene::parse_scale_name_ratio("1:250"), Some((1.0, 250.0)));
    assert_eq!(Scene::parse_scale_name_ratio("2:1"), Some((2.0, 1.0)));
    assert_eq!(
        Scene::parse_scale_name_ratio("1/8\" = 1'-0\""),
        Some((0.125, 12.0))
    );
    assert_eq!(
        Scene::parse_scale_name_ratio("3/32\" = 1'-0\""),
        Some((0.09375, 12.0))
    );
    assert_eq!(
        Scene::parse_scale_name_ratio("1'-0\" = 1'-0\""),
        Some((12.0, 12.0))
    );
    assert_eq!(
        Scene::parse_scale_name_ratio("6\" = 1'-0\""),
        Some((6.0, 12.0))
    );
    assert_eq!(Scene::parse_scale_name_ratio("Fit"), None);
    assert_eq!(Scene::parse_scale_name_ratio("1:0"), None);
    assert_eq!(super::ratio_scale_name(0.004), "1:250");
    assert_eq!(super::ratio_scale_name(25.4), "25.4:1");
    assert_eq!(super::ratio_scale_name(1.0 / 3.0), "1:3");
}

#[test]
fn dialog_shows_the_catalogue_sheet_for_a_driver_name() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.paper, "ISO_A4_(210.00_x_297.00_MM)");
    assert_eq!(app.plot_ui.plot_dialog.orientation, "Landscape");
    assert_eq!(
        super::plot_dialog_sheet_mm(&app.plot_ui.plot_dialog),
        (297.0, 210.0)
    );
}

#[test]
fn applying_an_unchanged_sheet_keeps_the_drawing_media_name() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let (name, w, h) = layout_paper(&app);
    assert_eq!(
        name, "A4",
        "the driver's own spelling must survive the dialog"
    );
    // …and so must the driver's landscape medium: unrotated, as stored.
    assert_eq!((w, h), (297.0, 210.0));
    assert_eq!(layout_rotation(&app), document::objects::PlotRotation::None);
}

#[test]
fn picking_another_sheet_writes_the_canonical_name() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    assert_eq!(
        super::plot_dialog_sheet_mm(&app.plot_ui.plot_dialog),
        (420.0, 297.0)
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let (name, w, h) = layout_paper(&app);
    assert_eq!(name, "ISO_A3_(297.00_x_420.00_MM)");
    assert_eq!((w, h), (297.0, 420.0));
    assert_eq!(
        layout_rotation(&app),
        document::objects::PlotRotation::Degrees90
    );
    // The next dialog remembers the sheet the user chose.
    assert_eq!(app.plot_ui.plot_paper.canonical, "ISO_A3_(297.00_x_420.00_MM)");
}

#[test]
fn pdf_output_is_stored_as_the_source_app_pdf_driver() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("Layout1")
        .unwrap();
    assert_eq!(ps.printer_name, "DWG To PDF.pc3");
    // A changed device takes the PDF driver's printable area for the sheet.
    assert_eq!(
        ps.margins,
        document::objects::PaperMargin::new(5.0, 17.0, 6.0, 18.0)
    );
}

#[test]
fn svg_device_is_session_state_and_stores_as_pdf() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    // The SVG device behaves like file output…
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_SVG.into()));
    assert!(app.plot_ui.plot_dialog.to_file);
    assert!(app.plot_ui.plot_dialog.file_svg);
    // …but switching back to PDF (or a printer) clears it.
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    assert!(app.plot_ui.plot_dialog.to_file);
    assert!(!app.plot_ui.plot_dialog.file_svg);
    // The drawing never learns about SVG: page setups only know printers
    // and PDF drivers, so an SVG plot stores the PDF driver spelling.
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_SVG.into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("Layout1")
        .unwrap();
    assert_eq!(ps.printer_name, "DWG To PDF.pc3");
}


#[test]
fn legacy_pdf_label_is_upgraded_on_save() {
    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    let mut ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    ps.printer_name = "Save to PDF file…".into();
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &ps));
    let _ = app.on_plot_dialog_open();
    assert!(
        app.plot_ui.plot_dialog.to_file,
        "the legacy label still means PDF output"
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    assert_eq!(ps.printer_name, "DWG To PDF.pc3");
}

#[test]
fn a_plotter_configuration_from_source_app_is_preserved_with_its_margins() {
    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    let mut ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    ps.printer_name = "DWF6 ePlot.pc3".into();
    ps.paper_size = "ISO_A4_(210.00_x_297.00_MM)".into();
    ps.margins = document::objects::PaperMargin::new(5.793749, 17.793753, 5.793744, 17.793747);
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &ps));
    let _ = app.on_plot_dialog_open();
    assert!(
        app.plot_ui.plot_dialog.to_file,
        "an unknown plotter plots to PDF here"
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let after = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    assert_eq!(after.printer_name, "DWF6 ePlot.pc3");
    assert_eq!(
        after.margins, ps.margins,
        "the source application's driver margins survive an unchanged setup"
    );
}

#[test]
fn changing_the_sheet_updates_the_printable_area() {
    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    let mut ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    ps.printer_name = "DWG To PDF.pc3".into();
    ps.paper_size = "ISO_A4_(210.00_x_297.00_MM)".into();
    ps.margins = document::objects::PaperMargin::new(5.0, 17.0, 6.0, 18.0);
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &ps));
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper(
        "ISO_full_bleed_A4_(210.00_x_297.00_MM)".into(),
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    assert_eq!(ps.paper_size, "ISO_full_bleed_A4_(210.00_x_297.00_MM)");
    assert_eq!(
        ps.margins,
        document::objects::PaperMargin::new(0.0, 1.0, 0.0, 1.0)
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A3_(297.00_x_420.00_MM)".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    assert_eq!(
        ps.margins,
        document::objects::PaperMargin::new(5.0, 17.0, 6.0, 18.0)
    );
    assert_eq!((ps.paper_width, ps.paper_height), (297.0, 420.0));
}

#[test]
fn a_selected_printer_is_stored_by_name() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer("OCS Test Printer".into()));
    assert!(!app.plot_ui.plot_dialog.to_file);
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("Layout1")
        .unwrap();
    assert_eq!(ps.printer_name, "OCS Test Printer");
    // Reopening resolves the stored name back to the same printer.
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.printer.as_deref(), Some("OCS Test Printer"));
    // A media answer for a printer that is no longer selected is ignored.
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    let caps = std::sync::Arc::new(crate::output::plot_device::PrinterCapabilities::default());
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterMedia(
        "OCS Test Printer".into(),
        Some(caps),
    ));
    assert!(app.plot_ui.plot_dialog.printer_media.is_none());
}

#[test]
fn a_custom_sheet_is_added_selected_persisted_and_written_with_its_margins() {
    use crate::ui::window::plot::{CustomPaperMsg as C, MarginSide};
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    let custom = |m: C| PlotDlgMsg::CustomPaper(m);
    let _ = app.on_plot_dlg(custom(C::Open));
    // Seeded from the selected ISO A4 on the PDF driver, nameless.
    let draft = app.plot_ui.plot_dialog.custom_editor.clone().expect("editor open");
    assert_eq!(
        (draft.width.as_str(), draft.height.as_str()),
        ("210", "297")
    );
    assert_eq!(draft.margins, ["5", "17", "6", "18"]);
    assert!(draft.name.is_empty());
    let _ = app.on_plot_dlg(custom(C::Name("Roll 24".into())));
    let _ = app.on_plot_dlg(custom(C::Width("1500".into())));
    let _ = app.on_plot_dlg(custom(C::Height("609.6".into())));
    let _ = app.on_plot_dlg(custom(C::Margin(MarginSide::Left, "3".into())));
    let _ = app.on_plot_dlg(custom(C::Margin(MarginSide::Top, "4".into())));
    let _ = app.on_plot_dlg(custom(C::Add));
    assert!(
        app.plot_ui.plot_dialog.custom_editor.is_none(),
        "Add closes the editor"
    );
    assert_eq!(app.plot_ui.plot_dialog.paper, "Roll_24_(609.60_x_1500.00_MM)");
    assert_eq!(
        super::plot_dialog_sheet_mm(&app.plot_ui.plot_dialog),
        (1500.0, 609.6)
    );
    assert_eq!(
        app.current_config().plot.custom_papers.len(),
        1,
        "persisted in the plot config"
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let ps = app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("Layout1")
        .unwrap();
    assert_eq!(ps.paper_size, "Roll_24_(609.60_x_1500.00_MM)");
    assert_eq!((ps.paper_width, ps.paper_height), (609.6, 1500.0));
    assert_eq!(ps.rotation, document::objects::PlotRotation::Degrees90);
    assert_eq!(
        ps.margins,
        document::objects::PaperMargin::new(3.0, 17.0, 6.0, 4.0)
    );
    // Re-adding the same size replaces the definition instead of duplicating it.
    let _ = app.on_plot_dlg(custom(C::Open));
    assert_eq!(
        app.plot_ui.plot_dialog
            .custom_editor
            .as_ref()
            .map(|d| d.name.as_str()),
        Some("Roll 24")
    );
    let _ = app.on_plot_dlg(custom(C::Margin(MarginSide::Left, "9".into())));
    let _ = app.on_plot_dlg(custom(C::Add));
    assert_eq!(app.plot_ui.plot_dialog.custom_papers.len(), 1);
    assert_eq!(app.plot_ui.plot_dialog.custom_papers[0].margins.left, 9.0);
    // Remove drops the definition; the sheet itself stays selectable.
    let _ = app.on_plot_dlg(custom(C::Remove));
    assert!(app.plot_ui.plot_dialog.custom_papers.is_empty());
    assert_eq!(app.plot_ui.plot_dialog.paper, "Roll_24_(609.60_x_1500.00_MM)");
}

#[test]
fn an_invalid_custom_sheet_is_refused_with_a_reason() {
    use crate::ui::window::plot::{CustomPaperError, CustomPaperMsg as C};
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomPaper(C::Open));
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomPaper(C::Width("-5".into())));
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomPaper(C::Add));
    let draft = app
        .plot_ui.plot_dialog
        .custom_editor
        .as_ref()
        .expect("editor stays open");
    assert_eq!(draft.error, Some(CustomPaperError::Size));
    assert!(app.plot_ui.plot_dialog.custom_papers.is_empty());
    // Typing again clears the message.
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomPaper(C::Width("500".into())));
    assert!(app
        .plot_ui.plot_dialog
        .custom_editor
        .as_ref()
        .unwrap()
        .error
        .is_none());
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomPaper(C::Cancel));
    assert!(app.plot_ui.plot_dialog.custom_editor.is_none());
}

// The driver-options editor is the CUPS flow; on Windows
// PrinterProperties routes to the system preferences dialog instead, so
// the editor under test never opens there.
#[cfg(not(target_os = "windows"))]
#[test]
fn driver_options_are_edited_remembered_and_sent_with_the_job() {
    use crate::output::print_to_printer::parse_lpoptions;
    const LPOPTIONS: &str = "MediaType/Media Type: *Stationery Photographic\n\
ColorModel/Print Color Mode: *RGB Gray\n\
cupsPrintQuality/Print Quality: *Normal High\n";
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer("OCS Test Printer".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterProperties);
    let draft = app
        .plot_ui.plot_dialog
        .printer_editor
        .as_ref()
        .expect("editor opens");
    assert_eq!(draft.printer, "OCS Test Printer");
    assert!(draft.options.is_none(), "options load in the background");
    // An answer for another printer is ignored; the right one fills the editor.
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsLoaded(
        "Other".into(),
        Ok(parse_lpoptions(LPOPTIONS)),
    ));
    assert!(app
        .plot_ui.plot_dialog
        .printer_editor
        .as_ref()
        .unwrap()
        .options
        .is_none());
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsLoaded(
        "OCS Test Printer".into(),
        Ok(parse_lpoptions(LPOPTIONS)),
    ));
    let draft = app.plot_ui.plot_dialog.printer_editor.as_ref().unwrap();
    assert_eq!(draft.options.as_ref().map(|o| o.len()), Some(3));
    assert_eq!(draft.choices["ColorModel"], "RGB");
    assert!(draft.overrides().is_empty(), "defaults are not overrides");
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionSet(
        "ColorModel".into(),
        "Gray".into(),
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionSet(
        "cupsPrintQuality".into(),
        "High".into(),
    ));
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsApply);
    assert!(
        app.plot_ui.plot_dialog.printer_editor.is_none(),
        "Apply closes the editor"
    );
    let remembered = &app.plot_ui.plot_dialog.driver_options["OCS Test Printer"];
    assert_eq!(remembered.len(), 2);
    assert_eq!(remembered["ColorModel"], "Gray");
    // The job carries exactly those overrides…
    let opts = app.plot_print_options(&app.plot_ui.plot_dialog);
    assert_eq!(
        opts.driver_options,
        vec![
            ("ColorModel".to_string(), "Gray".to_string()),
            ("cupsPrintQuality".to_string(), "High".to_string())
        ]
    );
    // …they survive in the config, and another printer gets none of them.
    assert_eq!(app.current_config().plot.driver_options.len(), 1);
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer("Another".into()));
    assert!(app
        .plot_print_options(&app.plot_ui.plot_dialog)
        .driver_options
        .is_empty());
    // Reopening the editor starts from the remembered choices; Reset then
    // Apply forgets them.
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer("OCS Test Printer".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterProperties);
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsLoaded(
        "OCS Test Printer".into(),
        Ok(parse_lpoptions(LPOPTIONS)),
    ));
    assert_eq!(
        app.plot_ui.plot_dialog.printer_editor.as_ref().unwrap().choices["ColorModel"],
        "Gray"
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsReset);
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsApply);
    assert!(app
        .plot_ui.plot_dialog
        .driver_options
        .get("OCS Test Printer")
        .is_none());
    // A failed listing is reported inside the editor, not lost.
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterProperties);
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsLoaded(
        "OCS Test Printer".into(),
        Err("no cups".into()),
    ));
    assert_eq!(
        app.plot_ui.plot_dialog
            .printer_editor
            .as_ref()
            .unwrap()
            .error
            .as_deref(),
        Some("no cups")
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::PrinterOptionsCancel);
    assert!(app.plot_ui.plot_dialog.printer_editor.is_none());
}

#[test]
fn an_unknown_sheet_from_a_drawing_keeps_its_own_dimensions() {
    let mut app = app_with_printer_named_sheet();
    let i = app.active_tab;
    let mut ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    ps.paper_size = "Roll_24_(609.60_x_1500.00_MM)".into();
    ps.paper_width = 1500.0;
    ps.paper_height = 609.6;
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &ps));
    let _ = app.on_plot_dialog_open();
    assert_eq!(app.plot_ui.plot_dialog.paper, "Roll_24_(609.60_x_1500.00_MM)");
    assert_eq!(
        super::plot_dialog_sheet_mm(&app.plot_ui.plot_dialog),
        (1500.0, 609.6)
    );
    let _ = app.on_plot_dlg(PlotDlgMsg::SetCurrent);
    let (name, w, h) = layout_paper(&app);
    assert_eq!(name, "Roll_24_(609.60_x_1500.00_MM)");
    // The drawing's own landscape medium stays as it was stored.
    assert_eq!((w, h), (1500.0, 609.6));
    assert_eq!(layout_rotation(&app), document::objects::PlotRotation::None);
}

#[test]
fn direct_model_preview_normalizes_inherited_paper_layout_scale() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let from = Vector3::new(10_000.0, 10_000.0, 0.0);
    let to = Vector3::new(20_000.0, 20_000.0, 0.0);
    app.tabs[i]
        .scene
        .add_entity(document::EntityType::Line(Line::from_points(from, to)));
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));

    // A saved paper setup uses the paper-only Layout area and a fixed 1:1
    // scale. Direct PREVIEW inherits those fields after switching to Model.
    app.plot_ui.plot_dialog.area = "Layout".into();
    app.plot_ui.plot_dialog.paper_space = true;
    app.plot_ui.plot_dialog.fit_to_paper = false;
    app.plot_ui.plot_dialog.scale = "1:1".into();
    app.plot_ui.plot_dialog.center = true;
    app.plot_ui.plot_dialog.paper_width_mm = 210.0;
    app.plot_ui.plot_dialog.paper_height_mm = 297.0;
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Model".into())));

    app.refresh_current_plot_context();
    assert_eq!(app.plot_ui.plot_dialog.area, "Extents");
    assert!(app.plot_ui.plot_dialog.fit_to_paper);
    assert!(!app.plot_ui.plot_dialog.paper_space);

    let page = app.direct_plot_page().expect("model line plots");
    let map = |point: Vector3| {
        (
            (point.x + page.offset_x) * page.scale as f64,
            (point.y + page.offset_y) * page.scale as f64,
        )
    };
    for point in [from, to] {
        let (x, y) = map(point);
        assert!(
            x >= 0.0 && x <= page.paper_w && y >= 0.0 && y <= page.paper_h,
            "fitted model endpoint ({x}, {y}) is outside {} x {} at scale {}",
            page.paper_w,
            page.paper_h,
            page.scale
        );
    }
}

#[test]
fn direct_model_preview_keeps_an_explicit_non_fit_extents_scale() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.plot_ui.plot_dialog.area = "Extents".into();
    app.plot_ui.plot_dialog.fit_to_paper = false;
    app.plot_ui.plot_dialog.scale = "1:100".into();
    app.plot_ui.plot_dialog.center = false;
    app.plot_ui.plot_dialog.offset_x = "12.0".into();

    app.refresh_current_plot_context();

    assert!(!app.plot_ui.plot_dialog.fit_to_paper);
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:100");
    assert!(!app.plot_ui.plot_dialog.center);
    assert_eq!(app.plot_ui.plot_dialog.offset_x, "12.0");
}

/// A page setup that fits a window to the paper fills the printable area
/// exactly, as the commercial application plots it: a window the size of a
/// sheet without margins plots 1:1 (a title block drawn at 1:1 on a
/// full-bleed sheet), and margins shrink the fit to what is left.
#[test]
fn a_fitted_window_fills_the_printable_area_exactly() {
    let fitted_scale = |margins: (f64, f64, f64, f64)| {
        let mut app = app_with_printer_named_sheet();
        edit_layout_settings(&mut app, |ps| {
            ps.margins =
                document::objects::PaperMargin::new(margins.0, margins.1, margins.2, margins.3);
        });
        let _ = app.on_plot_dialog_open();
        let _ = app.on_plot_dlg(PlotDlgMsg::Area("Window".into()));
        app.plot_ui.plot_window = Some((0.0, 0.0, 297.0, 210.0));
        app.plot_ui.plot_dialog.window = app.plot_ui.plot_window;
        app.plot_ui.plot_dialog.fit_to_paper = true;
        app.plot_ui.plot_dialog.center = true;
        f64::from(app.window_plot_job().expect("a window plot job").scale)
    };
    let full = fitted_scale((0.0, 0.0, 0.0, 0.0));
    assert!(
        (full - 1.0).abs() < 1e-6,
        "a full-bleed window plots 1:1, got {full}"
    );
    let inset = fitted_scale((5.0, 17.0, 6.0, 18.0));
    let expected = (286.0_f64 / 297.0).min(175.0 / 210.0);
    assert!(
        (inset - expected).abs() < 1e-6,
        "fit {inset}, printable area gives {expected}"
    );
}

/// A sheet set by size alone (a plug-in's new layout) names no medium and no
/// device and has no margins. Exporting it to PDF took the margins of the
/// plain sheet, and the layout's content moved against the paper by them.
#[test]
fn exporting_a_sheet_without_margins_leaves_the_layout_in_place() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let mut stored = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    stored.paper_size.clear();
    stored.printer_name.clear();
    stored.paper_width = 420.0;
    stored.paper_height = 297.0;
    stored.rotation = document::objects::PlotRotation::None;
    stored.margins = document::objects::PaperMargin::new(0.0, 0.0, 0.0, 0.0);
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &stored));
    let _ = app.on_plot_dialog_open();
    app.plot_ui.plot_dialog.printer_media = None;
    let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
    // What Export writes into the layout ("Save changes to layout").
    app.apply_dialog_to_layout();
    let saved = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    assert_eq!(
        saved.margins,
        document::objects::PaperMargin::new(0.0, 0.0, 0.0, 0.0),
        "{} on {}",
        saved.paper_size,
        saved.printer_name
    );
    // Another sheet picked there does take its own margins.
    let _ = app.on_plot_dlg(PlotDlgMsg::Paper("ISO_A4_(210.00_x_297.00_MM)".into()));
    app.apply_dialog_to_layout();
    let saved = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    assert_eq!(saved.paper_size, "ISO_A4_(210.00_x_297.00_MM)");
    assert!(saved.margins.left > 0.0, "{:?}", saved.margins);
}

/// A viewport that plots shaded as it displays is listed for the raster
/// plot, and its model content leaves the vector plot when a raster stands
/// in for it; a wireframe viewport keeps plotting as vectors.
#[test]
fn a_shaded_viewport_plots_as_its_raster_instead_of_vector_triangles() {
    use document::entities::{Solid3D, ViewportRenderMode};
    use document::EntityType;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let body = crate::scene::model::solid_model::box_solid([0.0, 0.0, 5.0], 20.0, 20.0, 10.0)
        .expect("kernel box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.set_sat_document(&sat);
    let solid = app.tabs[i].scene.add_entity(EntityType::Solid3D(Box::new(solid)));
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let scene = &mut app.tabs[i].scene;
    let mut add_viewport = |center: [f64; 2], size: [f64; 2], id: i16, mode: ViewportRenderMode| {
        let mut viewport = document::entities::Viewport::new();
        viewport.center = document::types::Vector3::new(center[0], center[1], 0.0);
        viewport.width = size[0];
        viewport.height = size[1];
        viewport.id = id;
        viewport.status = document::entities::ViewportStatusFlags::default_on();
        viewport.view_height = 60.0;
        viewport.render_mode = mode;
        viewport.shade_plot_mode = 0;
        let handle = scene
            .session
            .document
            .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
            .unwrap();
        scene.notify_viewport_changed(handle);
        scene.bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
        handle
    };
    let shaded = add_viewport([150.0, 105.0], [100.0, 80.0], 2, ViewportRenderMode::GouraudShadedWithEdges);
    let _wire = add_viewport([40.0, 40.0], [40.0, 40.0], 3, ViewportRenderMode::Wireframe2D);
    let scene = &app.tabs[i].scene;

    let listed = scene.shaded_plot_viewports(None);
    assert_eq!(listed, vec![(shaded, [100.0, 65.0, 200.0, 145.0])]);
    assert!(
        scene.shaded_plot_viewports(Some(ViewportRenderMode::Wireframe2D)).is_empty(),
        "a plot forced to wireframe has nothing to rasterize"
    );

    let name = solid.value().to_string();
    let solid_wires = |content: &crate::output::pdf_export::PlotContent| {
        content.wires.iter().filter(|wire| wire.wire.name == name).count()
    };
    let vector = super::plot_scene_content(scene, false, None);
    let image = crate::scene::model::image_model::ImageModel::from_rgba_rect(
        vec![255; 4],
        1,
        1,
        [100.0, 65.0, 200.0, 145.0],
    )
    .expect("one pixel");
    let raster = super::plot_scene_content_with_rasters(
        scene,
        false,
        None,
        vec![crate::app::control::ShadedViewportPlot {
            handle: shaded,
            image: crate::scene::PlotImage {
                image,
                clips: Vec::new(),
                raster_fade: 0,
                region_adjustments: None,
                underlay_page: None,
            },
            edges: Vec::new(),
        }],
    );
    assert_eq!(raster.images.len(), vector.images.len() + 1, "the raster joins the images");
    assert!(solid_wires(&raster) > 0, "the wireframe viewport still plots the solid");
    assert!(
        solid_wires(&raster) < solid_wires(&vector),
        "the shaded viewport's triangles stayed in the vector plot"
    );
}

#[test]
fn an_rgba_rect_image_spans_its_rectangle_and_refuses_a_wrong_size() {
    use crate::scene::model::image_model::ImageModel;
    let image = ImageModel::from_rgba_rect(vec![0; 2 * 3 * 4], 2, 3, [10.0, 20.0, 30.0, 50.0])
        .expect("matching size");
    assert_eq!(image.corners[0], [10.0, 20.0, 0.0]);
    assert_eq!(image.corners[2], [30.0, 50.0, 0.0]);
    assert_eq!(image.verts.len(), 6);
    assert!(ImageModel::from_rgba_rect(vec![0; 5], 2, 3, [0.0, 0.0, 1.0, 1.0]).is_none());
}

#[test]
fn the_plot_quality_picks_the_shaded_viewport_resolution() {
    use crate::app::control::shade_plot_dpi;
    use document::objects::{PlotSettings, ShadePlotResolutionLevel};
    assert_eq!(shade_plot_dpi("Low", None), 150.0);
    assert_eq!(shade_plot_dpi("Normal", None), 300.0);
    assert_eq!(shade_plot_dpi("High", None), 600.0);
    let mut custom = PlotSettings::default();
    custom.shade_plot_resolution = ShadePlotResolutionLevel::Custom;
    custom.shade_plot_dpi = 450;
    assert_eq!(shade_plot_dpi("High", Some(&custom)), 450.0);
    assert_eq!(shade_plot_dpi("Normal", Some(&custom)), 300.0);
    custom.shade_plot_dpi = 5000;
    assert_eq!(shade_plot_dpi("High", Some(&custom)), 1200.0);
}

#[test]
fn the_raster_edge_band_is_painted_and_the_inside_kept() {
    let (w, h) = (10u32, 8u32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    crate::app::control::paint_raster_edges(&mut pixels, w, h, 2, [255; 4]);
    let at = |x: u32, y: u32| pixels[((y * w + x) * 4) as usize];
    assert_eq!(at(0, 0), 255);
    assert_eq!(at(1, 4), 255);
    assert_eq!(at(9, 7), 255);
    assert_eq!(at(8, 4), 255);
    assert_eq!(at(2, 2), 0);
    assert_eq!(at(7, 5), 0);
}

/// A layout with a 20 × 20 × 10 box seen at an angle through one
/// shaded-with-edges viewport, and that viewport.
fn shaded_box_sheet(mode: document::entities::ViewportRenderMode) -> (OpenCADStudio, document::Handle) {
    shaded_box_sheet_of(mode, None)
}

/// As `shaded_box_sheet`, the box made of `material`.
fn shaded_box_sheet_of(
    mode: document::entities::ViewportRenderMode,
    material: Option<document::objects::Material>,
) -> (OpenCADStudio, document::Handle) {
    use document::entities::Solid3D;
    use document::EntityType;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let body = crate::scene::model::solid_model::box_solid([0.0, 0.0, 5.0], 20.0, 20.0, 10.0)
        .expect("kernel box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.set_sat_document(&sat);
    if let Some(mut material) = material {
        let document = &mut app.tabs[i].scene.session.document;
        material.handle = document.allocate_handle();
        solid.common.material_flags = 3;
        solid.common.material_handle = Some(material.handle);
        document.objects.insert(
            material.handle,
            document::objects::ObjectType::Material(Box::new(material)),
        );
    }
    app.tabs[i].scene.add_entity(EntityType::Solid3D(Box::new(solid)));
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let scene = &mut app.tabs[i].scene;
    let mut viewport = document::entities::Viewport::new();
    viewport.center = document::types::Vector3::new(150.0, 105.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 80.0;
    viewport.id = 2;
    viewport.status = document::entities::ViewportStatusFlags::default_on();
    viewport.view_target = document::types::Vector3::new(0.0, 0.0, 5.0);
    // Not an isometric: there the hidden corner falls on the near one.
    let (dx, dy, dz) = (1.0f64, -2.0, 1.5);
    let length = (dx * dx + dy * dy + dz * dz).sqrt();
    viewport.view_direction = document::types::Vector3::new(dx / length, dy / length, dz / length);
    viewport.view_height = 60.0;
    viewport.render_mode = mode;
    viewport.shade_plot_mode = 0;
    let handle = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
        .unwrap();
    scene.notify_viewport_changed(handle);
    scene.bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
    (app, handle)
}

/// Distance on the sheet from `point` to the nearest segment of `wires`.
fn nearest_edge(wires: &[crate::scene::WireModel], point: [f64; 2]) -> f64 {
    let mut best = f64::INFINITY;
    for wire in wires {
        let points: Vec<[f64; 2]> = (0..wire.points.len())
            .map(|i| {
                let low = wire.points_low.get(i).unwrap_or([0.0; 3]);
                [
                    f64::from(wire.points[i][0]) + f64::from(low[0]),
                    f64::from(wire.points[i][1]) + f64::from(low[1]),
                ]
            })
            .collect();
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if !(a[0].is_finite() && b[0].is_finite()) {
                continue;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length2 = dx * dx + dy * dy;
            let t = if length2 > 0.0 {
                (((point[0] - a[0]) * dx + (point[1] - a[1]) * dy) / length2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            best = best.min((point[0] - a[0] - t * dx).hypot(point[1] - a[1] - t * dy));
        }
    }
    best
}

/// The midpoints of the box's twelve edges on the sheet, the three that
/// meet at its far bottom corner (hidden from this view) last.
fn box_edge_midpoints(app: &OpenCADStudio, viewport: document::Handle) -> Vec<[f64; 2]> {
    let scene = &app.tabs[app.active_tab].scene;
    let found = scene.shaded_plot_edges(viewport).expect("viewport edges");
    let rect = [100.0, 65.0, 200.0, 145.0];
    let projection = crate::scene::plot_edges::EdgeProjection::new(&found.camera, rect, 1.0, rect[3]);
    let corner = |x: f64, y: f64, z: f64| glam::DVec3::new(x, y, z);
    // The view looks from +x, -y, +z: the corner (-10, 10, 0) is hidden.
    let visible = [
        (corner(-10.0, -10.0, 10.0), corner(10.0, -10.0, 10.0)),
        (corner(10.0, -10.0, 10.0), corner(10.0, 10.0, 10.0)),
        (corner(10.0, 10.0, 10.0), corner(-10.0, 10.0, 10.0)),
        (corner(-10.0, 10.0, 10.0), corner(-10.0, -10.0, 10.0)),
        (corner(-10.0, -10.0, 0.0), corner(-10.0, -10.0, 10.0)),
        (corner(10.0, -10.0, 0.0), corner(10.0, -10.0, 10.0)),
        (corner(10.0, 10.0, 0.0), corner(10.0, 10.0, 10.0)),
        (corner(-10.0, -10.0, 0.0), corner(10.0, -10.0, 0.0)),
        (corner(10.0, -10.0, 0.0), corner(10.0, 10.0, 0.0)),
    ];
    let hidden = [
        (corner(-10.0, 10.0, 0.0), corner(10.0, 10.0, 0.0)),
        (corner(-10.0, 10.0, 0.0), corner(-10.0, -10.0, 0.0)),
        (corner(-10.0, 10.0, 0.0), corner(-10.0, 10.0, 10.0)),
    ];
    visible
        .iter()
        .chain(&hidden)
        .map(|(a, b)| {
            let at = projection.project((*a + *b) * 0.5).expect("in the viewport");
            projection.paper(at.x, at.y)
        })
        .collect()
}

/// A shaded box plots its visible edges as vectors over its raster, and
/// the edges behind its faces stay out: the depth of the render that drew
/// the image hides them. Needs a GPU (a software one will do).
#[test]
fn a_shaded_box_plots_its_visible_edges_as_vectors_and_not_the_hidden_ones() {
    use document::entities::ViewportRenderMode;
    let (app, viewport) = shaded_box_sheet(ViewportRenderMode::GouraudShadedWithEdges);
    let scene = &app.tabs[app.active_tab].scene;
    let rasters = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, true);
    if rasters.is_empty() {
        eprintln!("no GPU: the shaded viewport is not rasterized, nothing to check");
        return;
    }
    assert_eq!(rasters.len(), 1);
    let edges = &rasters[0].edges;
    if !crate::app::control::gpu_reads_mesh_depth() {
        assert!(edges.is_empty(), "no depth to hide the edges by, the raster plots alone");
        eprintln!("the GPU does not read back depth (GL): no vector edges to check");
        return;
    }
    assert!(!edges.is_empty(), "the box plots vector edges over its raster");
    let midpoints = box_edge_midpoints(&app, viewport);
    let (visible, hidden) = midpoints.split_at(9);
    for (k, point) in visible.iter().enumerate() {
        let distance = nearest_edge(edges, *point);
        assert!(distance < 0.3, "visible edge {k} at {point:?} is {distance} mm from any vector");
    }
    for (k, point) in hidden.iter().enumerate() {
        let distance = nearest_edge(edges, *point);
        assert!(distance > 1.0, "hidden edge {k} at {point:?} plotted ({distance} mm away)");
    }
    // The edges lie over the image in the plot.
    let content = super::plot_scene_content_with_rasters(scene, false, None, rasters);
    let image_depth = content.images.last().expect("the raster").image.draw_depth;
    assert!(content
        .wires
        .iter()
        .filter(|wire| wire.wire.points.len() >= 2 && wire.draw_depth == image_depth)
        .count()
        >= 1);

    // With the option off the raster plots alone, as before.
    let alone = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, false);
    assert!(alone[0].edges.is_empty());
}

/// A 3-D face between the viewer and the box hides the edges of the box in the
/// plot, as it covers them in the image.
#[test]
fn a_face_in_front_of_a_shaded_box_hides_its_plotted_edges() {
    use document::entities::ViewportRenderMode;
    let (mut app, viewport) = shaded_box_sheet(ViewportRenderMode::GouraudShadedWithEdges);
    let toward = glam::DVec3::new(1.0, -2.0, 1.5).normalize();
    let across = toward.cross(glam::DVec3::Z).normalize();
    let (middle, up) = (glam::DVec3::new(0.0, 0.0, 5.0) + toward * 40.0, across.cross(toward));
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(right, high)| {
        let at = middle + (across * right + up * high) * 25.0;
        document::types::Vector3::new(at.x, at.y, at.z)
    });
    let face = document::entities::Face3D::new(corners[0], corners[1], corners[2], corners[3]);
    let scene = &mut app.tabs[app.active_tab].scene;
    let handle = scene
        .session
        .document
        .add_entity_to_layout(document::EntityType::Face3D(Box::new(face)), "Model")
        .expect("the face");
    scene.bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
    let scene = &app.tabs[app.active_tab].scene;
    let rasters = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, true);
    if rasters.is_empty() || !crate::app::control::gpu_reads_mesh_depth() {
        eprintln!("no GPU that reads back depth: no vector edges to check");
        return;
    }
    for (k, point) in box_edge_midpoints(&app, viewport).iter().enumerate() {
        let distance = nearest_edge(&rasters[0].edges, *point);
        assert!(distance > 1.0, "edge {k} plots through the face, {distance} mm away");
    }
}

/// Where no depth can hide the edges, as in the X-Ray style with its
/// see-through faces, the image keeps its own edges: it is the one plotted
/// with the option off.
#[test]
fn a_see_through_shaded_viewport_keeps_the_edges_of_its_image() {
    use document::entities::ViewportRenderMode;
    use document::objects::ObjectType;
    let (mut app, viewport) = shaded_box_sheet(ViewportRenderMode::GouraudShadedWithEdges);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let x_ray = scene
        .session
        .document
        .objects
        .iter()
        .find_map(|(handle, object)| match object {
            ObjectType::VisualStyle(style) if style.description == "X-Ray" => Some(*handle),
            _ => None,
        })
        .expect("the X-Ray style of a new drawing");
    if let Some(document::EntityType::Viewport(value)) = scene.session.document.get_entity_mut(viewport) {
        value.visual_style_handle = x_ray;
    }
    scene.notify_viewport_changed(viewport);
    let scene = &app.tabs[i].scene;
    let asked = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, true);
    if asked.is_empty() {
        eprintln!("no GPU: the shaded viewport is not rasterized, nothing to check");
        return;
    }
    assert!(asked[0].edges.is_empty(), "see-through faces hide no edges");
    let off = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, false);
    assert!(
        asked[0].image.image.pixels == off[0].image.image.pixels,
        "the image lost its own edges"
    );
}

/// A box has flat faces, so flat and smooth shading light it the same: the
/// faces turned to the viewer are not left dark by a normal pointing away.
#[test]
fn a_flat_shaded_box_is_lit_like_a_smooth_shaded_one() {
    use document::entities::ViewportRenderMode;
    let brightness = |mode| {
        // A material lights one side of a face only, so it tells which way the
        // face is taken to look. It has a colour of its own: the default one
        // is black on paper, lit or not.
        let mut material = document::objects::Material::new();
        material.diffuse_color.flag = 1;
        material.diffuse_color.rgb = Some(0x00c0_c0c0);
        assert!(!material.two_sided_material);
        let (app, _) = shaded_box_sheet_of(mode, Some(material));
        let scene = &app.tabs[app.active_tab].scene;
        let rasters = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, false);
        rasters.first().map(|raster| raster.image.image.pixels.clone())
    };
    let (Some(flat), Some(smooth)) = (
        brightness(ViewportRenderMode::FlatShaded),
        brightness(ViewportRenderMode::GouraudShaded),
    ) else {
        eprintln!("no GPU: the shaded viewport is not rasterized, nothing to check");
        return;
    };
    assert_eq!(flat.len(), smooth.len());
    // Three faces show, each in its shade.
    let mut shades = std::collections::BTreeMap::new();
    for pixel in smooth.chunks_exact(4) {
        *shades.entry([pixel[0], pixel[1], pixel[2]]).or_insert(0usize) += 1;
    }
    shades.retain(|rgb, count| *rgb != [255; 3] && *count > 1000);
    assert!(shades.len() >= 3, "{shades:?}");
    let different = flat
        .chunks_exact(4)
        .zip(smooth.chunks_exact(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 12))
        .count();
    // The pixels along the edges between two faces may differ.
    let share = different as f64 / (flat.len() / 4) as f64;
    assert!(share < 0.01, "{:.1} % of the picture differs", share * 100.0);
}

/// A shaded style without edges plots none: the edges follow the screen.
#[test]
fn a_shaded_viewport_without_edges_plots_no_vector_edges() {
    use document::entities::ViewportRenderMode;
    let (app, _) = shaded_box_sheet(ViewportRenderMode::GouraudShaded);
    let scene = &app.tabs[app.active_tab].scene;
    let rasters = crate::app::control::shaded_viewport_rasters(scene, None, false, 150.0, true);
    if let Some(raster) = rasters.first() {
        assert!(raster.edges.is_empty());
    }
}

/// A room of 60 by 40, 40 high, seen isometrically from the south-west.
fn isometric_room() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for cmd in [
        "LINE 0,0 60,0 60,40 0,40 0,0 ",
        "LINE 0,0,40 60,0,40 60,40,40 0,40,40 0,0,40 ",
        "LINE 0,0,0 0,0,40 ",
        "LINE 60,0,0 60,0,40 ",
        "LINE 60,40,0 60,40,40 ",
        "LINE 0,40,0 0,40,40 ",
        "VIEW SWISO",
        "ZOOM E",
    ] {
        let done = app.automation_op(&serde_json::json!({"op": "run", "cmd": cmd}).to_string());
        assert_eq!(done["ok"], true, "{cmd}: {done}");
    }
    let _ = app.on_plot_dialog_open();
    let dialog = &mut app.plot_ui.plot_dialog;
    (dialog.fit_to_paper, dialog.center, dialog.upside_down) = (true, true, false);
    app
}

/// How wide and high the room is seen: 100 / √2 across, and up 100 / √6 of the floor
/// and 80 / √6 of the walls.
fn room_size() -> glam::DVec2 {
    glam::DVec2::new(100.0 / 2f64.sqrt(), 180.0 / 6f64.sqrt())
}

/// Where the plot `page` puts a point of the drawing, in mm.
fn on_page(app: &OpenCADStudio, page: &PdfPageInput, at: glam::DVec3) -> glam::DVec2 {
    let view = app.model_plot_view();
    let from = view.camera.as_ref().map_or(glam::DVec2::ZERO, |camera| view.place(camera.target));
    let offset = glam::DVec2::new(page.offset_x, page.offset_y);
    (view.place(at) - from + offset) * f64::from(page.scale)
}

/// Wide and high, what a page draws in drawing units.
fn drawn_size(page: &PdfPageInput) -> glam::DVec2 {
    let (x0, y0, x1, y1) = plot::plot_content_extents(&page.content).expect("something drawn");
    glam::DVec2::new(x1 - x0, y1 - y0)
}

/// The Model tab plotted in plan whatever it showed. From the side it plots as it is
/// seen, whole, in a window and as the screen shows it; from above, as before.
#[test]
fn an_isometric_view_of_the_model_plots_as_it_is_seen() {
    let mut app = isometric_room();
    for page in [app.extents_plot_job(), app.limits_plot_job(), app.display_plot_job()] {
        let page = page.expect("a page");
        let size = drawn_size(&page);
        assert!((size - room_size()).abs().max_element() < 1e-3, "{size}");
        for at in [glam::DVec3::ZERO, glam::DVec3::new(60.0, 40.0, 40.0)] {
            let at = on_page(&app, &page, at);
            let paper = glam::DVec2::new(page.paper_w, page.paper_h) + 1e-3;
            assert!(at.min_element() > -1e-3 && at.cmplt(paper).all(), "{at}");
        }
        // A wall stands on the page.
        let foot = on_page(&app, &page, glam::DVec3::ZERO);
        let top = on_page(&app, &page, glam::DVec3::new(0.0, 0.0, 40.0));
        assert!((top.x - foot.x).abs() < 1e-3 && top.y > foot.y + 10.0, "{foot} {top}");
    }

    // A window about the front wall, which stays there when the view is panned.
    let view = app.model_plot_view();
    let (low, high) = (view.place(glam::DVec3::ZERO), view.place(glam::DVec3::new(60.0, 0.0, 40.0)));
    let window = (low.x, low.y, high.x, high.y);
    let corner = |app: &OpenCADStudio| {
        let page = app.area_plot_job(window).expect("a page");
        let (x, y, w, h) = page.clip.expect("the window");
        assert!((f64::from(w) - (high.x - low.x)).abs() < 1e-3, "{w}");
        assert!((f64::from(h) - (high.y - low.y)).abs() < 1e-3, "{h}");
        let at = on_page(app, &page, glam::DVec3::ZERO) / f64::from(page.scale);
        at - glam::DVec2::new(x.into(), y.into())
    };
    assert!(corner(&app).length() < 1e-3, "{}", corner(&app));
    let i = app.active_tab;
    app.tabs[i].scene.view_state.camera.borrow_mut().target += glam::DVec3::new(500.0, -300.0, 20.0);
    assert!(corner(&app).length() < 1e-2, "{}", corner(&app));

    let _ = app.automation_op(r#"{"op":"run","cmd":"VIEW TOP"}"#);
    let page = app.extents_plot_job().expect("a page");
    assert_eq!(plot::plot_content_extents(&page.content), Some((0.0, 0.0, 60.0, 40.0)));
}

/// A saved view plots the way it is saved, whatever the screen shows.
#[test]
fn a_saved_isometric_view_plots_from_a_plan() {
    let mut app = isometric_room();
    let i = app.active_tab;
    let vector = document::types::Vector3::new;
    let mut view = document::tables::View::new("ISO");
    view.target = vector(30.0, 20.0, 20.0);
    view.direction = vector(-1.0, -1.0, 1.0);
    (view.width, view.height) = (200.0, 150.0);
    app.tabs[i].scene.session.document.views.add_or_replace(view);
    for screen in ["VIEW SWISO", "VIEW TOP", "PERSPECTIVE 1"] {
        let _ = app.automation_op(&serde_json::json!({"op": "run", "cmd": screen}).to_string());
        let page = app.named_view_plot_job("ISO").expect("a page");
        let size = drawn_size(&page);
        assert!((size - room_size()).abs().max_element() < 1e-3, "{screen}: {size}");
        let (_, _, width, height) = page.clip.expect("the view");
        assert!((width - 200.0).abs() < 1e-3 && (height - 150.0).abs() < 1e-3, "{width} {height}");
    }
}

/// A sheet that plots by its display takes the camera for its own page. The Model tab
/// after it plots what it shows all the same.
#[test]
fn the_model_tab_keeps_its_view_after_a_sheet() {
    use document::objects::PlotType;
    let mut app = isometric_room();
    let i = app.active_tab;
    let pages = [("Layout1", PlotType::LastScreenDisplay), ("Model", PlotType::Extents)];
    let pages = pages.map(|(layout, area)| {
        let mut settings = app.tabs[i].scene.session.plot_settings_for(layout).expect("a layout");
        settings.plot_type = area;
        (layout.to_string(), Some(settings.into()))
    });
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let pages = app.plot_layout_pages(&pages).expect("two pages");
    let size = drawn_size(&pages[1]);
    assert!((size - room_size()).abs().max_element() < 1e-3, "{size}");
}

/// Construction lines have no end. They plot, and count for no extents.
#[test]
fn construction_lines_leave_the_extents_of_an_isometric_view() {
    let mut app = isometric_room();
    let _ = app.automation_op(r#"{"op":"run","cmd":"XLINE 0,0 10,0 "}"#);
    let page = app.extents_plot_job().expect("a page");
    let (_, _, width, height) = page.clip.expect("the room");
    let off = (glam::DVec2::new(width.into(), height.into()) - room_size()).abs();
    assert!(off.max_element() < 1e-2, "{width} {height}");
    assert!(drawn_size(&page).x > 1000.0, "{}", drawn_size(&page));
}

/// From among the objects a perspective plots what it sees: what is beside the eye
/// or behind it would take no end of paper.
#[test]
fn the_extents_of_a_perspective_from_inside_are_its_display() {
    let app = isometric_room();
    let i = app.active_tab;
    {
        let mut camera = app.tabs[i].scene.view_state.camera.borrow_mut();
        camera.projection = crate::scene::view::camera::Projection::Perspective;
        (camera.target, camera.distance) = (glam::DVec3::new(30.0, 20.0, 20.0), 10.0);
    }
    let pages = [app.extents_plot_job(), app.display_plot_job()].map(|page| page.expect("a page"));
    assert_eq!(pages[0].clip, pages[1].clip);
    let ends = pages[0].content.wires.iter().flat_map(|wire| wire.points.iter());
    assert!(ends.filter(|end| end[0].is_finite()).count() > 4, "nothing drawn");
}

/// In perspective what is nearer plots larger, where the view shows it.
#[test]
fn a_perspective_of_the_model_plots_as_it_is_seen() {
    let app = isometric_room();
    let i = app.active_tab;
    app.tabs[i].scene.view_state.camera.borrow_mut().projection =
        crate::scene::view::camera::Projection::Perspective;
    let page = app.extents_plot_job().expect("a page");
    let wall = |x: f64, y: f64| {
        [0.0, 40.0].map(|z| on_page(&app, &page, glam::DVec3::new(x, y, z)) / f64::from(page.scale))
    };
    let drawn: Vec<glam::DVec2> = page
        .content
        .wires
        .iter()
        .flat_map(|wire| wire.points.iter())
        .filter(|p| p[0].is_finite())
        .map(|p| glam::DVec2::new(f64::from(p[0]) + page.offset_x, f64::from(p[1]) + page.offset_y))
        .collect();
    let (near, far) = (wall(0.0, 0.0), wall(60.0, 40.0));
    for end in near.into_iter().chain(far) {
        assert!(drawn.iter().any(|at| at.distance(end) < 1e-2), "nothing drawn at {end}");
    }
    assert!(near[0].distance(near[1]) > 1.1 * far[0].distance(far[1]), "{near:?} {far:?}");
}

/// A plug-in that sets the page of its sheet again after a plot (it brings the
/// sheet up to date) meets a device but still no medium. The next plot gave the
/// sheet that device's margins and moved everything on it against the paper.
#[test]
fn a_sheet_a_plugin_sets_again_after_a_plot_keeps_its_place_on_the_paper() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let set_page = |app: &mut OpenCADStudio| {
        crate::app::plugin_host::HostSession::new(app, i)
            .layout_operation(Op::LayoutSetPage {
                name: "Layout1".to_owned(),
                paper_size: Some([297.0, 420.0]),
                rotation: Some(0),
                scale: Some([1.0, 1.0]),
            })
            .unwrap();
    };
    let plot = |app: &mut OpenCADStudio| {
        let _ = app.on_plot_dialog_open();
        app.plot_ui.plot_dialog.printer_media = None;
        let _ = app.on_plot_dlg(PlotDlgMsg::Printer(crate::ui::window::plot::OUT_PDF.into()));
        app.apply_dialog_to_layout();
    };
    let starts_at = |app: &OpenCADStudio| app.tabs[i].scene.paper_limits().unwrap().0;
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    for _ in 0..2 {
        set_page(&mut app);
        plot(&mut app);
        assert_eq!(starts_at(&app), (0.0, 0.0));
    }
    // A sheet that an earlier version left with margins comes back too.
    let mut moved = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
    moved.margins = document::objects::PaperMargin::new(5.8, 17.8, 5.8, 17.8);
    assert!(app.tabs[i].scene.set_layout_plot_settings("Layout1", &moved));
    set_page(&mut app);
    assert_eq!(starts_at(&app), (0.0, 0.0));
}
