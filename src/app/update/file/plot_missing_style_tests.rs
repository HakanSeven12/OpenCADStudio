//! A plot style table that cannot be found must not stop a plot: the sheet is
//! plotted with object colours and lineweights and the user is told once which
//! table was missing.

use super::*;

const MISSING_CTB: &str = "no-such-table-for-test.ctb";

/// Name the missing table in the page setup of `layout`.
fn name_missing_table(app: &mut OpenCADStudio, layout: &str) {
    let i = app.active_tab;
    let mut setup = app.tabs[i]
        .scene
        .session
        .plot_settings_for(layout)
        .expect("layout must exist");
    setup.current_style_sheet = MISSING_CTB.into();
    setup.flags.plot_plot_styles = true;
    assert!(app.tabs[i].scene.set_layout_plot_settings(layout, &setup));
}

fn warning_count(app: &OpenCADStudio) -> usize {
    app.command_line
        .history_plain_text()
        .lines()
        .filter(|line| line.contains(MISSING_CTB))
        .count()
}

#[test]
fn print_all_plots_without_a_style_table_when_the_named_one_is_missing() {
    let mut app = OpenCADStudio::new_for_test();
    name_missing_table(&mut app, "Layout1");
    // Two sheets naming the same table: still one message.
    let sheets = vec![("Layout1".to_string(), None), ("Layout1".to_string(), None)];

    let pages = app
        .plot_layout_pages(&sheets)
        .expect("a missing plot style table must not stop the output");

    assert_eq!(pages.len(), 2);
    assert_eq!(warning_count(&app), 1, "{}", app.command_line.history_plain_text());
    assert!(
        app.command_line.last_error.is_none(),
        "a missing table is a warning, not an error"
    );
}

#[test]
fn single_layout_plot_goes_on_when_the_named_style_table_is_missing() {
    let mut app = OpenCADStudio::new_for_test();
    app.plot_ui.plot_dialog.style_name = MISSING_CTB.into();
    app.plot_ui.plot_dialog.apply_plot_styles = true;
    app.plot_ui.plot_dialog.style_missing = true;
    app.plot_ui.plot_dialog.area = "Layout".into();
    app.plot_ui.plot_dialog.to_file = true;
    app.active_modal = Some(crate::app::ModalKind::Plot);

    let _ = app.on_plot_dlg_commit(false);

    assert!(
        app.active_modal.is_none(),
        "the plot must proceed (the dialog closes), not stay open on an error"
    );
    assert_eq!(warning_count(&app), 1, "{}", app.command_line.history_plain_text());
    assert!(app.command_line.last_error.is_none());
    assert!(app.dialog_plot_style(&app.plot_ui.plot_dialog).is_none());
}
