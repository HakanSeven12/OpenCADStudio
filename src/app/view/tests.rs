//! The view helpers and what the Start page paints.

use super::pointer::ViewportPointerState;
use super::start_page::{recent_context_menu, start_page_content};
use super::*;

/// One frame after a dialog closes the measured viewport can be a stale
/// sliver; the corner-anchored UCS icon would then sit at the top-left.
#[test]
fn a_sliver_viewport_in_a_large_window_is_implausible_for_the_ucs_icon() {
    let win = (1600.0, 900.0);
    assert!(implausible_vp_size((1600.0, 40.0), win));
    assert!(implausible_vp_size((30.0, 860.0), win));
    assert!(!implausible_vp_size((1600.0, 860.0), win));
    // A genuinely small window keeps its icon.
    assert!(!implausible_vp_size((200.0, 80.0), (300.0, 300.0)));
}

#[test]
fn the_recent_file_menu_clears_the_files_that_are_not_pinned() {
    let _one = crate::headless_ui_lock();
    for any_unpinned in [true, false] {
        let mut ui = iced_test::simulator(recent_context_menu("a.dwg".into(), true, any_unpinned));
        ui.click("Clear unpinned documents").expect("the row is shown");
        let cleared = ui
            .into_messages()
            .any(|m| matches!(m, Message::Recent(RecentMsg::ClearUnpinned)));
        assert_eq!(cleared, any_unpinned);
    }
}

/// A two-value list is a few characters wide, however large the canvas it
/// is painted over, and a longer line is what widens it — not the viewport.
#[test]
fn the_value_list_width_follows_the_lines_it_shows() {
    let narrow = super::table_popup_width("Distance1", &["5.0000".into(), "25.0000".into()]);
    assert!(
        narrow < 120.0,
        "a short list is not sized to the canvas: {narrow}"
    );
    let wide =
        super::table_popup_width("Distance1", &["5.0000, 25.0000, 45.0000, 65.0000".into()]);
    assert!(
        wide > narrow * 2.0,
        "a longer line widens the list: {narrow} → {wide}"
    );
    let headered = super::table_popup_width(
        "Distance1, Distance2, Distance3, Distance4",
        &["5.0".into()],
    );
    assert!(
        headered > narrow,
        "the header is one of the lines it shows: {narrow} → {headered}"
    );
}

/// The panel that actually paints for an open value list — heading, rows
/// and the chosen row's mark — takes the side of its grip that has room for
/// it and stays between the top of the canvas and the command line. A list
/// too tall for that band scrolls inside it instead of growing past both
/// edges, so its painted rectangle is the safe band at most.
#[test]
fn the_open_value_list_paints_beside_its_grip_inside_the_canvas() {
    let short = crate::app::visibility::TablePopup {
        insert_handle: document::Handle::new(1),
        header: "Distance1".into(),
        rows: vec!["5.0000".into(), "25.0000".into()],
        current: Some(1),
        lookup: false,
    };
    let tall = crate::app::visibility::TablePopup {
        insert_handle: document::Handle::new(1),
        header: "Distance1, Distance2".into(),
        rows: (0..40)
            .map(|row| format!("{row}: 5.0000, 25.0000"))
            .collect(),
        current: Some(7),
        lookup: false,
    };
    for (popup, anchor, on_the_right) in [
        (&short, iced::Point::new(60.0, 300.0), true),
        (&short, iced::Point::new(760.0, 300.0), false),
        (&tall, iced::Point::new(60.0, 300.0), true),
        (&tall, iced::Point::new(760.0, 300.0), false),
    ] {
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(800.0, 600.0),
            super::position_canvas_overlay_near_cursor(
                anchor,
                90.0,
                super::value_list_panel(popup),
            ),
        );
        let bounds = ui
            .find(iced::widget::Id::new("value-list"))
            .expect("the open value list is painted")
            .visible_bounds()
            .expect("the open value list is visible");
        let width = super::table_popup_width(&popup.header, &popup.rows) + 4.0;
        assert_eq!(
            bounds.width, width,
            "the panel is as wide as its own lines, not the canvas: {bounds:?}"
        );
        let expected_x = if on_the_right {
            anchor.x + 12.0
        } else {
            anchor.x - 12.0 - width
        };
        assert_eq!(
            bounds.x, expected_x,
            "the list takes the side of the grip that has room for it: {bounds:?}"
        );
        assert!(
            bounds.y >= 4.0 && bounds.y + bounds.height <= 506.0,
            "the list stays between the top edge and the command line: {bounds:?}"
        );
    }
}

/// The visibility dropdown draws its entries in one left-aligned column,
/// with a fixed leading slot for the tick of the state in use.
#[test]
fn visibility_popup_left_aligns_its_state_entries() {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;

    let mut app = crate::app::OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.block_dialogs.visibility_popup = Some(crate::app::visibility::VisibilityPopup {
        insert_handle: document::Handle::new(1),
        anchor: iced::Point::new(400.0, 300.0),
        items: vec!["VisibilityState0".into(), "WindowHidden".into()],
        current: Some(1),
    });

    let mut renderer = iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced_test::core::renderer::Headless>::new(
            iced_test::core::renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer");
    let mut ui = UserInterface::build(
        app.view_main(),
        iced::Size::new(1600.0, 900.0),
        Cache::default(),
        &mut renderer,
    );
    let mut left = Vec::new();
    for label in ["VisibilityState0", "WindowHidden"] {
        let mut find = Selector::find(label);
        ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
        let widget::operation::Outcome::Some(Some(target)) = widget::Operation::finish(&find)
        else {
            panic!("{label} is not drawn");
        };
        left.push(target.visible_bounds().expect("the entry is visible").x);
    }
    assert!(
        (left[0] - left[1]).abs() < 0.5,
        "entries of different lengths start on one column, not centred: {left:?}"
    );
}

#[test]
fn rapid_drawing_batched_pointer_events_keep_the_position_before_each_press() {
    use iced::mouse::{Button, Cursor, Event as Mouse};
    use iced::widget::canvas::Program;
    let bounds = iced::Rectangle {
        x: 100.0,
        y: 50.0,
        width: 800.0,
        height: 600.0,
    };
    // iced supplies this final position for EVERY event in the batch.
    let final_cursor = Cursor::Available(iced::Point::new(800.0, 500.0));
    let surface = ViewportPickSurface { follow_selection: false, paper: false };
    let mut viewport = ViewportPointerState::default();
    let mut pane = ViewportPointerState::default();
    for position in [
        iced::Point::new(150.0, 100.0),
        iced::Point::new(250.0, 200.0),
    ] {
        let event = iced::Event::Mouse(Mouse::CursorMoved { position });
        let expected = iced::Point::new(position.x - bounds.x, position.y - bounds.y);
        let (motion, _, _) = surface
            .update(&mut viewport, &event, bounds, final_cursor)
            .unwrap()
            .into_inner();
        assert!(matches!(motion, Some(Message::Viewport(ViewportMsg::Move(p))) if p == expected));
        let (motion, _, _) = PaneDragSurface(2)
            .update(&mut pane, &event, bounds, final_cursor)
            .unwrap()
            .into_inner();
        assert!(matches!(motion, Some(Message::Pane(PaneMsg::Move(2, p))) if p == expected));
        let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
        let (pick, _, status) = surface
            .update(&mut viewport, &press, bounds, final_cursor)
            .unwrap()
            .into_inner();
        assert!(matches!(pick, Some(Message::Viewport(ViewportMsg::LeftPressAt(p))) if p == expected));
        assert_eq!(status, iced::event::Status::Captured);
        let sheet = ViewportPickSurface { paper: true, ..surface };
        let (pick, _, status) = sheet.update(&mut viewport, &press, bounds, final_cursor)
            .unwrap()
            .into_inner();
        assert!(matches!(pick, Some(Message::Viewport(ViewportMsg::LayoutPressAt {
            position: local, window_position, ..
        })) if local == expected && window_position == position));
        assert_eq!(status, iced::event::Status::Captured);
        let (pick, _, status) = PaneDragSurface(2)
            .update(&mut pane, &press, bounds, final_cursor)
            .unwrap()
            .into_inner();
        assert!(matches!(pick, Some(Message::Pane(PaneMsg::PressAt(2, p))) if p == expected));
        assert_eq!(status, iced::event::Status::Captured);
    }
    // Menus above the viewport must still suppress underlying picks.
    let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
    for hidden in [
        Cursor::Unavailable,
        Cursor::Levitating(iced::Point::new(250.0, 200.0)),
    ] {
        assert!(surface
            .update(&mut viewport, &press, bounds, hidden)
            .is_none());
        assert!(PaneDragSurface(2)
            .update(&mut pane, &press, bounds, hidden)
            .is_none());
    }
}

#[test]
fn the_click_that_activates_the_application_does_nothing_in_the_drawing() {
    use crate::input::activation::record_press;
    use iced::mouse::{Button, Cursor, Event as Mouse};
    use iced::widget::canvas::Program;
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
    let over = Cursor::Available(iced::Point::new(150.0, 100.0));
    let outside = Cursor::Available(iced::Point::new(900.0, 100.0));
    let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
    let release = iced::Event::Mouse(Mouse::ButtonReleased(Button::Left));

    fn check(
        surface: &impl Program<Message, State = ViewportPointerState>,
        bounds: iced::Rectangle,
        steps: &[(&iced::Event, Cursor, bool, bool, bool)],
    ) {
        let mut state = ViewportPointerState::default();
        for (step, (event, cursor, activated, publishes, captures)) in steps.iter().enumerate()
        {
            record_press(*activated);
            let (message, status) = surface
                .update(&mut state, event, bounds, *cursor)
                .map(|action| {
                    let (message, _, status) = action.into_inner();
                    (message, status)
                })
                .unwrap_or((None, iced::event::Status::Ignored));
            assert_eq!(message.is_some(), *publishes, "step {step} publishes");
            assert_eq!(
                status == iced::event::Status::Captured,
                *captures,
                "step {step} captures"
            );
        }
    }
    let steps = [
        // The release goes with its press: alone it would still place a
        // hot grip. Both are captured, so the area around hears neither.
        (&press, over, true, false, true),
        (&release, over, true, false, true),
        // The next click works as usual.
        (&press, over, false, true, true),
        (&release, over, false, false, false),
        // Released past the edge, the click leaves nothing behind.
        (&press, over, true, false, true),
        (&release, outside, true, false, false),
        (&press, over, false, true, true),
        (&release, outside, false, true, false),
        // A button beside the drawing still takes the activating click.
        (&press, outside, true, false, false),
        (&release, over, true, false, false),
    ];
    check(&ViewportPickSurface { follow_selection: false, paper: false }, bounds, &steps);
    check(&PaneDragSurface(2), bounds, &steps);
    record_press(false);
}

#[test]
fn crosshair_background_paper_space() {
    let tab = crate::app::tab_document::DocumentTab::new_drawing(1);
    let bg = crosshair_background(&tab, true);
    assert_eq!(bg, tab.scene.view_state.paper_bg_color);
    assert!(crate::ui::style::common::canvas_is_light(bg));
}

#[test]
fn refedit_previews_follow_the_selected_level_and_count_follows_edits() {
    use crate::ui::window::refedit_dialog::RefEditDialogMsg;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    let insert = |name| EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO)));
    scene.define_block_raw("Inner", Vector3::ZERO, vec![line()]);
    scene.define_block_raw("Outer", Vector3::ZERO, vec![insert("Inner")]);
    let top = scene.add_entity(insert("Outer"));
    let _ = app.dispatch_command(&format!("REFEDIT_PICKED:0:{}:0:0:0", top.value()));
    let dialog = app.dialogs.refedit_dialog.as_ref().unwrap();
    assert_eq!(dialog.level, 1);
    assert!(dialog.levels[0].preview.wires().is_none());
    assert!(dialog.levels[1].preview.wires().is_some());
    let _ = app.update_refedit_dialog(RefEditDialogMsg::Level(0));
    let dialog = app.dialogs.refedit_dialog.as_ref().unwrap();
    assert!(dialog.levels[0].preview.wires().is_some());
    let _ = app.update_refedit_dialog(RefEditDialogMsg::Nested(false));
    let _ = app.update_refedit_dialog(RefEditDialogMsg::Ok);

    let tab = &mut app.tabs[i];
    let count = |tab: &DocumentTab| {
        refedit_working_set_count(tab.refedit_session.as_ref().unwrap(), tab)
    };
    assert_eq!(count(tab), 1);
    assert_eq!(count(tab), 1);
    let extra = tab.scene.add_entity(line());
    assert_eq!(count(tab), 2);
    tab.scene.erase_entities(&[extra]);
    assert_eq!(count(tab), 1);
}

/// The [+] step on the keep-recent-files box is built eagerly from an
/// uncapped user string (`RecentLimitInput` keeps every ASCII digit):
/// `18446744073709551615` parses to `usize::MAX`, and the plain
/// `shown + STEP` overflowed while the *widget was constructed* —
/// i.e. during `view()`, before any click. The [−] button next to it
/// already used `saturating_sub`.
#[test]
fn recent_limit_plus_step_survives_an_overflowing_input() {
    let _ = start_page_content(
        &StartPage {
            patrons: &[],
            videos: &[],
            videos_loading: false,
            video_thumbs: &std::collections::HashMap::new(),
            discussions: &[],
            discussions_loading: false,
            recents: &[],
            pinned: 0,
            thumbs: &std::collections::HashMap::new(),
            recent_limit: 50,
            recent_limit_input: "18446744073709551615",
            recent_view: super::super::RecentView::default(),
            action_width_out: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            active: super::super::StartSection::default(),
            templates: None,
            shown: StartPanels {
                recent: true,
                recent_centre: false,
                tutorials: true,
                discussions: true,
            },
        },
        800.0,
    );
}
