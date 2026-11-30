use crate::app::{Message, OpenCADStudio};
use crate::ui::ribbon::RibbonMsg;
use crate::ui::messages::ShortcutsPanelMsg;

fn text_bounds(app: &OpenCADStudio, size: iced::Size, label: &str) -> iced::Rectangle {
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        size,
        app.view_main(),
    );
    ui.find(label.to_string())
        .unwrap_or_else(|_| panic!("{label} not found"))
        .visible_bounds()
        .unwrap_or_else(|| panic!("{label} not visible"))
}

/// Every label has the height of `one_line` and sits on its row.
fn assert_one_row(app: &OpenCADStudio, size: iced::Size, one_line: &str, labels: &[&str]) {
    let single = text_bounds(app, size, one_line);
    for label in labels {
        let at = text_bounds(app, size, label);
        assert!(
            (at.height - single.height).abs() < 0.5,
            "{label} wraps at {size:?}: {at:?} vs {one_line} {single:?}"
        );
        assert!(
            (at.y - single.y).abs() < 0.5,
            "{label} is not on the row of {one_line} at {size:?}: {at:?} vs {single:?}"
        );
    }
}

const SIZES: [iced::Size; 3] = [
    iced::Size::new(1280.0, 900.0),
    // The smallest window the app is used at.
    iced::Size::new(900.0, 600.0),
    // A small window or a high display scale: the dialog is capped by the
    // window, so only the labels themselves keep the footer on one row.
    iced::Size::new(640.0, 480.0),
];

#[test]
fn the_shortcuts_footer_is_one_row_at_the_default_and_the_smallest_size() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.update(Message::ShortcutsPanel(ShortcutsPanelMsg::Open));
    for size in SIZES {
        assert_one_row(
            &app,
            size,
            "Apply",
            &["Apply & Exit", "Reset to default", "Export...", "Import..."],
        );
    }
}

#[test]
fn the_customize_footer_is_one_row_at_the_default_and_the_smallest_size() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
    for size in SIZES {
        assert_one_row(&app, size, "Close", &["Keyboard Shortcuts…", "Export…", "Import…"]);
    }
}
