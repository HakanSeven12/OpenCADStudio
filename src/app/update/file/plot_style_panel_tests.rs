use super::*;

use crate::app::{Message, OpenCADStudio};
use crate::ui::window::plot::PlotMsg;

fn app_with_test_table() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let mut table = crate::io::plot_style::PlotStyleTable::identity("Test.ctb");
    table.aci_entries[1].screening = 65;
    app.plot_ui.plot_dialog.style_name = table.name.clone();
    app.plot_style_panel.active_plot_style = Some(table);
    app
}

#[test]
fn invalid_screening_keeps_last_valid_value_and_reports_error() {
    let mut app = app_with_test_table();

    let old_error_revision = app.command_line.error_revision;
    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf("200".into())));

    assert_eq!(
        app.plot_style_panel.active_plot_style.as_ref().unwrap().aci_entries[1].screening,
        65,
        "invalid input must not overwrite the last valid screening"
    );
    assert!(
        app.command_line.error_revision > old_error_revision,
        "invalid input should report feedback on the command line"
    );
}

#[test]
fn invalid_color_is_reported_without_changing_the_entry() {
    let mut app = app_with_test_table();
    let entry = &mut app.plot_style_panel.active_plot_style.as_mut().unwrap().aci_entries[1];
    entry.color = Some([12, 34, 56]);
    entry.lineweight = 4;
    app.plot_style_panel.ps_lineweight_buf = "5".into();
    app.plot_style_panel.ps_screening_buf = "70".into();
    let old_error_revision = app.command_line.error_revision;

    let _ = app.update(Message::Plot(PlotMsg::StylePanelColorBuf("#fff".into())));

    let entry = &app.plot_style_panel.active_plot_style.as_ref().unwrap().aci_entries[1];
    assert_eq!(entry.color, Some([12, 34, 56]));
    assert_eq!(entry.lineweight, 4);
    assert_eq!(entry.screening, 65);
    assert!(app.command_line.error_revision > old_error_revision);
}

#[test]
fn invalid_lineweight_is_reported_without_changing_the_entry() {
    let mut app = app_with_test_table();
    let entry = &mut app.plot_style_panel.active_plot_style.as_mut().unwrap().aci_entries[1];
    entry.color = Some([12, 34, 56]);
    entry.lineweight = 4;
    app.plot_style_panel.ps_color_buf = "#010203".into();
    app.plot_style_panel.ps_lineweight_buf = "200".into();
    app.plot_style_panel.ps_screening_buf = "70".into();
    let old_error_revision = app.command_line.error_revision;

    let _ = app.update(Message::Plot(PlotMsg::StylePanelLwBuf("200".into())));

    let entry = &app.plot_style_panel.active_plot_style.as_ref().unwrap().aci_entries[1];
    assert_eq!(entry.color, Some([12, 34, 56]));
    assert_eq!(entry.lineweight, 4);
    assert_eq!(entry.screening, 65);
    assert!(app.command_line.error_revision > old_error_revision);
}

#[test]
fn closing_plot_style_panel_restores_unsaved_table_edits() {
    let mut app = app_with_test_table();
    let _ = app.update(Message::Plot(PlotMsg::StylePanelOpen));

    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf("72".into())));
    assert_eq!(
        app.plot_style_panel.active_plot_style.as_ref().unwrap().aci_entries[1].screening,
        72
    );

    app.close_active_modal();

    assert_eq!(
        app.plot_style_panel.active_plot_style.as_ref().unwrap().aci_entries[1].screening,
        65,
        "closing without saving should restore the table from editor open"
    );
}

#[test]
fn closing_after_save_keeps_saved_table_and_discards_later_edits() {
    let mut app = app_with_test_table();
    let _ = app.update(Message::Plot(PlotMsg::StylePanelOpen));

    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf("72".into())));
    app.commit_plotstyle_panel_baseline();

    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf("80".into())));
    app.close_active_modal();

    assert_eq!(
        app.plot_style_panel.active_plot_style.as_ref().unwrap().aci_entries[1].screening,
        72,
        "closing should keep the last successfully saved table state"
    );
}

// ── Arrow keys in the ACI list ───────────────────────────────────────────

fn opened() -> OpenCADStudio {
    let mut app = app_with_test_table();
    let _ = app.update(Message::Plot(PlotMsg::StylePanelOpen));
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::Plotstyle));
    app
}

fn key(app: &mut OpenCADStudio, name: &str) {
    use crate::ui::window::shortcuts::ShortcutMsg;
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(name.into())));
}

#[test]
fn up_and_down_step_through_the_colors_and_the_fields_follow() {
    let mut app = opened();
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 1);
    key(&mut app, "ARROWDOWN");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 2);
    assert_eq!(app.plot_style_panel.ps_screening_buf, "100", "the fields show ACI 2");
    key(&mut app, "ARROWUP");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 1);
    assert_eq!(app.plot_style_panel.ps_screening_buf, "65", "the fields show ACI 1");
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::Plotstyle),
        "the keys do not close it"
    );
}

#[test]
fn the_arrows_stop_at_aci_1_and_aci_255() {
    let mut app = opened();
    key(&mut app, "ARROWDOWN");
    key(&mut app, "ARROWUP");
    key(&mut app, "ARROWUP");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 1);
    let _ = app.update(Message::Plot(PlotMsg::StylePanelSelectAci(254)));
    key(&mut app, "ARROWDOWN");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 255);
    key(&mut app, "ARROWDOWN");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 255);
}

#[test]
fn the_list_scrolls_only_when_the_color_leaves_the_view() {
    use crate::ui::list_keys::ListView;
    let mut app = opened();
    // Rows 22 tall with 1 between, showing four and a bit.
    let _ = app.update(Message::Plot(PlotMsg::StyleListScrolled(ListView {
        offset: 0.0,
        height: 100.0,
        content: 255.0 * 23.0 - 1.0,
    })));
    let offset = |app: &OpenCADStudio| app.plot_style_panel.plotstyle_list_view.unwrap().offset;
    for _ in 0..3 {
        key(&mut app, "ARROWDOWN");
    }
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 4);
    assert_eq!(offset(&app), 0.0, "ACI 4 is in view");
    key(&mut app, "ARROWDOWN");
    assert_eq!(offset(&app), 14.0, "just far enough for ACI 5");
}

#[test]
fn typing_in_a_field_hands_the_arrows_to_it_until_a_color_is_picked() {
    let mut app = opened();
    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf("70".into())));
    key(&mut app, "ARROWDOWN");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 1);
    let _ = app.update(Message::Plot(PlotMsg::StylePanelSelectAci(1)));
    key(&mut app, "ARROWDOWN");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 2);
}

#[test]
fn left_and_right_do_nothing_in_the_list() {
    let mut app = opened();
    key(&mut app, "ARROWRIGHT");
    key(&mut app, "ARROWLEFT");
    assert_eq!(app.plot_style_panel.plotstyle_panel_aci, 1);
}

/// Screening is a whole number of percent: arithmetic works, a fraction
/// does not.
#[test]
fn screening_takes_a_whole_number_with_arithmetic() {
    let mut app = app_with_test_table();
    let screening = |app: &OpenCADStudio| {
        app.plot_style_panel
            .active_plot_style
            .as_ref()
            .unwrap()
            .aci_entries[1]
            .screening
    };
    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf(
        "=100-30".into(),
    )));
    assert_eq!(screening(&app), 70);
    let _ = app.update(Message::Plot(PlotMsg::StylePanelScreenBuf("50.5".into())));
    assert_eq!(screening(&app), 70, "a fraction of a percent is refused");
}
