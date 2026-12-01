
use crate::ui::messages::PointStyleMsg;

    use super::{Message, OpenCADStudio};
    use crate::app::ModalKind;

    fn open_with_values(mode: i16, size: f64) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs[app.active_tab]
            .scene
            .session.document
            .header
            .point_display_mode = mode;
        app.tabs[app.active_tab]
            .scene
            .session.document
            .header
            .point_display_size = size;
        app.begin_point_style_dialog();
        app
    }

    #[test]
    fn closing_point_style_discards_glyph_and_size_edits() {
        let mut app = open_with_values(2, 3.0);

        let _ = app.update(Message::PointStyle(PointStyleMsg::SetMode(3)));
        let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("8".into())));
        let _ = app.update(Message::PointStyle(PointStyleMsg::ApplySize));
        let _ = app.update(Message::CloseModal);

        let header = &app.tabs[app.active_tab].scene.session.document.header;
        assert_eq!(header.point_display_mode, 2);
        assert_eq!(header.point_display_size, 3.0);
    }

    #[test]
    fn invalid_point_size_is_reported_and_does_not_close_or_write() {
        let mut app = open_with_values(2, 3.0);
        let old_error_revision = app.command_line.error_revision;

        let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("abc".into())));
        let _ = app.update(Message::PointStyle(PointStyleMsg::ApplySize));

        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .header
                .point_display_size,
            3.0
        );
        assert_eq!(app.active_modal, Some(ModalKind::PointStyle));
        assert!(app.command_line.error_revision > old_error_revision);

        let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));
        assert_eq!(app.active_modal, Some(ModalKind::PointStyle));
        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .header
                .point_display_mode,
            2
        );
    }

    #[test]
    fn accepting_point_style_commits_both_values_as_one_undo_step() {
        let mut app = open_with_values(2, 3.0);
        let i = app.active_tab;
        let undo_depth = app.tabs[i].history.undo_stack.len();

        let _ = app.update(Message::PointStyle(PointStyleMsg::SetMode(35)));
        let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("8".into())));
        let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));

        let header = &app.tabs[i].scene.session.document.header;
        assert_eq!(header.point_display_mode, 35);
        assert_eq!(header.point_display_size, 8.0);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_depth + 1);
        assert!(app.tabs[i].dirty);
        assert_eq!(app.active_modal, None);
    }

    #[test]
    fn accepting_relative_point_size_preserves_the_relative_sign() {
        let mut app = open_with_values(2, 3.0);

        let _ = app.update(Message::PointStyle(PointStyleMsg::SizeRelative(true)));
        let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("5".into())));
        let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));

        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .header
                .point_display_size,
            -5.0
        );
    }

// ── Arrow keys in the glyph grid ─────────────────────────────────────
// The grid is four rows (no enclosure, circle 32, square 64, both 96)
// of five shapes (0 to 4).

fn key(app: &mut OpenCADStudio, name: &str) {
    use crate::ui::window::shortcuts::ShortcutMsg;
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(name.into())));
}

fn staged(app: &OpenCADStudio) -> Option<i16> {
    app.point_ui.point_mode_buf
}

#[test]
fn the_arrows_step_through_the_glyph_grid() {
    let mut app = open_with_values(0, 0.0);
    key(&mut app, "ARROWRIGHT");
    assert_eq!(staged(&app), Some(1));
    key(&mut app, "ARROWDOWN");
    assert_eq!(staged(&app), Some(33), "the circle row");
    key(&mut app, "ARROWLEFT");
    assert_eq!(staged(&app), Some(32));
    key(&mut app, "ARROWUP");
    assert_eq!(staged(&app), Some(0));
    assert_eq!(
        app.active_modal,
        Some(ModalKind::PointStyle),
        "the keys do not close it"
    );
}

#[test]
fn the_arrows_stop_at_the_row_ends() {
    let mut app = open_with_values(3, 0.0);
    key(&mut app, "ARROWRIGHT");
    assert_eq!(staged(&app), Some(4));
    key(&mut app, "ARROWRIGHT");
    assert_eq!(staged(&app), Some(4), "the last shape of the first row");
    let mut app = open_with_values(33, 0.0);
    key(&mut app, "ARROWLEFT");
    assert_eq!(staged(&app), Some(32));
    key(&mut app, "ARROWLEFT");
    assert_eq!(staged(&app), Some(32), "the first shape of the circle row");
}

#[test]
fn the_arrows_stop_at_the_top_and_the_bottom() {
    let mut app = open_with_values(34, 0.0);
    key(&mut app, "ARROWUP");
    assert_eq!(staged(&app), Some(2));
    key(&mut app, "ARROWUP");
    assert_eq!(staged(&app), Some(2), "the top row");
    let mut app = open_with_values(66, 0.0);
    key(&mut app, "ARROWDOWN");
    assert_eq!(staged(&app), Some(98));
    key(&mut app, "ARROWDOWN");
    assert_eq!(staged(&app), Some(98), "the bottom row");
}

#[test]
fn a_step_changes_the_drawing_only_at_ok() {
    let mut app = open_with_values(0, 0.0);
    key(&mut app, "ARROWRIGHT");
    let mode = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .header
            .point_display_mode
    };
    assert_eq!(mode(&app), 0, "staged, as a click");
    let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));
    assert_eq!(mode(&app), 1);
}

#[test]
fn typing_a_size_hands_the_arrows_to_the_field_until_a_cell_is_picked() {
    let mut app = open_with_values(0, 1.0);
    let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("2".into())));
    key(&mut app, "ARROWDOWN");
    assert_eq!(staged(&app), Some(0));
    let _ = app.update(Message::PointStyle(PointStyleMsg::SetMode(2)));
    key(&mut app, "ARROWDOWN");
    assert_eq!(staged(&app), Some(34));
}

#[test]
fn a_value_the_grid_does_not_show_starts_at_the_first_cell() {
    let mut app = open_with_values(5, 0.0);
    key(&mut app, "ARROWDOWN");
    assert_eq!(staged(&app), Some(0));
}

#[test]
fn the_arrow_key_message_of_a_frame_steps_too() {
    use crate::ui::messages::ArrowKey;
    let mut app = open_with_values(0, 0.0);
    let _ = app.update(Message::ArrowKeyPressed {
        direction: ArrowKey::Right,
        shortcut: String::new(),
        extend_selection: false,
    });
    assert_eq!(staged(&app), Some(1));
}
