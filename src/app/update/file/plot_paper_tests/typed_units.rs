//! Typed values in the Plot and Page Setup dialog: an offset is a distance
//! on the sheet, in the dialog's paper unit; the custom scale and the copies
//! are numbers.

use super::*;

#[test]
fn an_offset_reads_as_a_distance_in_the_paper_unit() {
    let mut app = app_with_printer_named_sheet();
    // A metre drawing: a plain offset must stay in the paper unit.
    let tab = app.active_tab;
    app.tabs[tab].scene.session.document.header.insertion_units = 6;
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetX("1in".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetY("=10/4".into()));
    let (x, y) = app.dialog_plot_offsets_mm();
    assert!((x - 25.4).abs() < 1e-9, "1in is 25.4 mm, not {x}");
    assert!((y - 2.5).abs() < 1e-9, "=10/4 is 2.5 mm, not {y}");
    // A typed unit name is spelled as a number of the new unit, to six
    // decimals.
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetY("2cm".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::PaperUnits("Inches".into()));
    assert_eq!(app.plot_ui.plot_dialog.offset_x, "1");
    let (x, y) = app.dialog_plot_offsets_mm();
    assert!(
        (x - 25.4).abs() < 1e-9 && (y - 20.0).abs() < 1e-4,
        "{x}, {y}"
    );
    // In an inch page setup a plain number is inches.
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetX("=1/2".into()));
    assert!((app.dialog_plot_offsets_mm().0 - 12.7).abs() < 1e-9);
    let _ = app.on_plot_dlg(PlotDlgMsg::OffsetX("25.4mm".into()));
    assert!((app.dialog_plot_offsets_mm().0 - 25.4).abs() < 1e-9);
}

#[test]
fn the_custom_scale_and_the_copies_read_as_numbers() {
    let mut app = app_with_printer_named_sheet();
    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg(PlotDlgMsg::Area("Extents".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScalePaper("=1/2".into()));
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScaleDrawing("50".into()));
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:100");
    // A scale side is a factor: a unit name does not change the scale.
    let _ = app.on_plot_dlg(PlotDlgMsg::CustomScaleDrawing("2m".into()));
    assert_eq!(app.plot_ui.plot_dialog.scale, "1:100");
    let _ = app.on_plot_dlg(PlotDlgMsg::Copies("=2*3".into()));
    let copies = |app: &OpenCADStudio| app.plot_print_options(&app.plot_ui.plot_dialog).copies;
    assert_eq!(copies(&app), 6);
    let _ = app.on_plot_dlg(PlotDlgMsg::Copies("2.5".into()));
    assert_eq!(copies(&app), 1, "a fraction of a copy is refused");
}
