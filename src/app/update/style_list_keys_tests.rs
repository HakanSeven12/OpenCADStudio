//! Up and Down in the lists of the style managers and of the Scale List.

use crate::app::{ArrowKey, Message, ModalKind, OpenCADStudio, StyleKind};
use crate::ui::list_keys::ListView;
use crate::ui::messages::StyleRenameMsg;
use crate::ui::style::dimstyle::{DsMsg, OVERRIDES};
use crate::ui::style::mleaderstyle::{MLeaderMsg, MlsMsg};
use crate::ui::style::mlstyle::MlMsg;
use crate::ui::style::scale_manager::{ScaleManagerMsg, ScaleRenameMsg};
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::style::textstyle::TextStyleMsg;
use ArrowKey::{Down, Up};

const WINDOWS: [ModalKind; 6] = [
    ModalKind::TextStyle,
    ModalKind::DimStyle,
    ModalKind::TableStyle,
    ModalKind::MLeaderStyle,
    ModalKind::MlStyle,
    ModalKind::ScaleManager,
];

fn arrow(app: &mut OpenCADStudio, direction: ArrowKey) {
    let _ = app.update(Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    });
}

/// A drawing with the styles Alpha, Beta and Gamma of each kind and the
/// window `kind` open.
fn open(kind: ModalKind) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for name in ["Beta", "Gamma", "Alpha"] {
        for command in ["STYLE", "TABLESTYLE", "MLEADERSTYLE", "MLSTYLE"] {
            let _ = app.run_command_line(&format!("{command} NEW {name}"));
        }
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let mut style = document::tables::DimStyle::new(name);
        style.handle = doc.allocate_handle();
        doc.dim_styles.add(style).unwrap();
    }
    let _ = app.update(match kind {
        ModalKind::TextStyle => Message::TextStyle(TextStyleMsg::DialogOpen),
        ModalKind::DimStyle => Message::DimStyleDlg(DsMsg::Open),
        ModalKind::TableStyle => Message::TableStyle(TableStyleMsg::DialogOpen),
        ModalKind::MLeaderStyle => Message::MLeader(MLeaderMsg::StyleDialogOpen),
        ModalKind::MlStyle => Message::Ml(MlMsg::StyleDialogOpen),
        _ => Message::ScaleManager(ScaleManagerMsg::Open),
    });
    assert_eq!(app.active_modal, Some(kind));
    app
}

fn click(app: &mut OpenCADStudio, kind: ModalKind, name: &str) {
    let name = name.to_string();
    let _ = app.update(match kind {
        ModalKind::TextStyle => Message::TextStyle(TextStyleMsg::DialogSelect(name)),
        ModalKind::DimStyle => Message::DimStyleDlg(DsMsg::Select(name)),
        ModalKind::TableStyle => Message::TableStyle(TableStyleMsg::DialogSelect(name)),
        ModalKind::MLeaderStyle => Message::MLeaderStyleDlg(MlsMsg::Select(name)),
        ModalKind::MlStyle => Message::Ml(MlMsg::StyleDialogSelect(name)),
        _ => Message::ScaleManager(ScaleManagerMsg::Select(name)),
    });
}

fn selected(app: &OpenCADStudio, kind: ModalKind) -> String {
    match kind {
        ModalKind::TextStyle => app.text_style_manager.textstyle_selected.clone(),
        ModalKind::DimStyle if app.style_dialogs.dsd.overrides_selected => OVERRIDES.into(),
        ModalKind::DimStyle => app.style_dialogs.dimstyle_selected.clone(),
        ModalKind::TableStyle => app.table_style_manager.tablestyle_selected.clone(),
        ModalKind::MLeaderStyle => app.style_dialogs.mleaderstyle_selected.clone(),
        ModalKind::MlStyle => app.style_dialogs.mlstyle_selected.clone(),
        _ => app.scale_list.scale_manager_selected.clone(),
    }
}

fn rows(app: &OpenCADStudio, kind: ModalKind) -> Vec<String> {
    app.style_list_rows(kind).expect("the window has a list").0
}

/// Where the list is scrolled, as the keys know it.
fn offset(app: &OpenCADStudio, kind: ModalKind) -> f32 {
    app.style_manager.list_keys[&kind].view.unwrap().offset
}

#[test]
fn up_and_down_step_through_each_list_and_stop_at_the_ends() {
    for kind in WINDOWS {
        let mut app = open(kind);
        let rows = rows(&app, kind);
        assert!(rows.len() >= 4, "{kind:?}: {rows:?}");
        click(&mut app, kind, &rows[0]);
        arrow(&mut app, Up);
        assert_eq!(selected(&app, kind), rows[0], "{kind:?}: the first row");
        for row in &rows[1..] {
            arrow(&mut app, Down);
            assert_eq!(&selected(&app, kind), row, "{kind:?}");
        }
        arrow(&mut app, Down);
        let last = rows.len() - 1;
        assert_eq!(selected(&app, kind), rows[last], "{kind:?}: the last row");
        arrow(&mut app, Up);
        assert_eq!(selected(&app, kind), rows[last - 1], "{kind:?}");
    }
}

#[test]
fn without_a_click_in_the_list_the_arrows_do_nothing() {
    for kind in WINDOWS {
        let mut app = open(kind);
        let before = selected(&app, kind);
        arrow(&mut app, Down);
        arrow(&mut app, Up);
        arrow(&mut app, Up);
        assert_eq!(selected(&app, kind), before, "{kind:?}");
    }
}

#[test]
fn typing_in_a_field_takes_the_keys_from_the_list() {
    let value = || "1".to_string();
    let typed = [
        (
            ModalKind::TextStyle,
            Message::TextStyle(TextStyleMsg::Sample(value())),
        ),
        (
            ModalKind::DimStyle,
            Message::DimStyleDlg(DsMsg::Text("dimasz", value())),
        ),
        (
            ModalKind::TableStyle,
            Message::TableStyle(TableStyleMsg::CellEdit {
                field: "height",
                value: value(),
            }),
        ),
        (
            ModalKind::MLeaderStyle,
            Message::MLeader(MLeaderMsg::StyleEdit {
                field: "text_height",
                value: value(),
            }),
        ),
        (
            ModalKind::MlStyle,
            Message::Ml(MlMsg::StyleEdit {
                field: "description",
                value: value(),
            }),
        ),
    ];
    for (kind, message) in typed {
        let mut app = open(kind);
        let rows = rows(&app, kind);
        click(&mut app, kind, &rows[0]);
        let _ = app.update(message);
        arrow(&mut app, Down);
        assert_eq!(selected(&app, kind), rows[0], "{kind:?}");
    }
}

#[test]
fn the_list_scrolls_to_the_row_that_a_key_reaches() {
    for kind in WINDOWS {
        let mut app = open(kind);
        let rows = rows(&app, kind);
        click(&mut app, kind, &rows[0]);
        // Rows 22 tall, 1 apart; two of them show.
        let view = ListView {
            offset: 0.0,
            height: 45.0,
            content: rows.len() as f32 * 23.0 - 1.0,
        };
        let _ = app.update(Message::StyleListScrolled(kind, view));
        arrow(&mut app, Down);
        assert_eq!(offset(&app, kind), 0.0, "{kind:?}: the second row shows");
        arrow(&mut app, Down);
        assert_eq!(offset(&app, kind), 23.0, "{kind:?}: the third row");
        arrow(&mut app, Up);
        arrow(&mut app, Up);
        assert_eq!(offset(&app, kind), 0.0, "{kind:?}: back at the top");
    }
}

#[test]
fn a_window_opened_again_waits_for_a_click() {
    for kind in WINDOWS {
        let mut app = open(kind);
        let rows = rows(&app, kind);
        click(&mut app, kind, &rows[1]);
        app.close_active_modal();
        assert!(!app.style_manager.list_keys.contains_key(&kind), "{kind:?}");
    }
}

#[test]
fn the_filters_hide_rows_from_the_arrows() {
    // No object uses a multileader style: only the list without the filter
    // has rows.
    let kind = ModalKind::MLeaderStyle;
    let mut app = open(kind);
    click(&mut app, kind, "Alpha");
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::ListFilter(true)));
    assert!(rows(&app, kind).is_empty());
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), "Alpha");

    // A style in use stays: a text uses Gamma, and Standard is current.
    let kind = ModalKind::TextStyle;
    let mut app = open(kind);
    app.close_active_modal();
    let mut text = document::entities::Text::with_value("A", document::types::Vector3::ZERO);
    text.style = "Gamma".into();
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .add_entity(document::entities::EntityType::Text(Box::new(text)))
        .unwrap();
    let _ = app.update(Message::TextStyle(TextStyleMsg::DialogOpen));
    click(&mut app, kind, "Gamma");
    let _ = app.update(Message::TextStyle(TextStyleMsg::InUseFilter(true)));
    assert_eq!(rows(&app, kind), ["Gamma", "Standard"]);
    arrow(&mut app, Up);
    assert_eq!(selected(&app, kind), "Gamma", "Alpha and Beta are hidden");
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), "Standard");
}

#[test]
fn the_dimension_list_steps_through_overrides_and_family_members() {
    let kind = ModalKind::DimStyle;
    let mut app = open(kind);
    app.close_active_modal();
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let doc = &mut scene.session.document;
    let mut member = document::tables::DimStyle::new("Beta$0");
    member.handle = doc.allocate_handle();
    doc.dim_styles.add(member).unwrap();
    doc.header.current_dimstyle_name = "Beta".into();
    scene.annotation_edits.dim_overrides = Some((
        "Beta".into(),
        vec![(41, document::xdata::XDataValue::Real(5.0))],
    ));
    let _ = app.update(Message::DimStyleDlg(DsMsg::Open));
    click(&mut app, kind, "Alpha");
    // A new drawing has the style Annotative too.
    for expected in ["Annotative", "Beta", OVERRIDES, "Beta$0", "Gamma"] {
        arrow(&mut app, Down);
        assert_eq!(selected(&app, kind), expected);
    }
    for expected in ["Beta$0", OVERRIDES, "Beta", "Annotative", "Alpha"] {
        arrow(&mut app, Up);
        assert_eq!(selected(&app, kind), expected);
    }
}

#[test]
fn the_list_waits_while_a_name_or_a_card_is_open() {
    // A style being renamed in the list.
    let kind = ModalKind::MlStyle;
    let mut app = open(kind);
    let first = rows(&app, kind)[0].clone();
    click(&mut app, kind, &first);
    let _ = app.update(Message::StyleRename(StyleRenameMsg::Start(
        StyleKind::MLine,
        first.clone(),
    )));
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), first, "a name field is open");

    // The New card of the multileader and the dimension styles.
    let kind = ModalKind::MLeaderStyle;
    let mut app = open(kind);
    click(&mut app, kind, "Alpha");
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::New));
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), "Alpha", "the New card is open");
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::CreateCancel));
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), "Beta", "the card closed");

    let kind = ModalKind::DimStyle;
    let mut app = open(kind);
    click(&mut app, kind, "Alpha");
    let _ = app.update(Message::DimStyleDlg(DsMsg::New));
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), "Alpha", "the New card is open");

    // The Edit card of the Scale List.
    let kind = ModalKind::ScaleManager;
    let mut app = open(kind);
    let first = rows(&app, kind)[0].clone();
    click(&mut app, kind, &first);
    let _ = app.update(Message::ScaleRename(ScaleRenameMsg::Start(first.clone())));
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), first, "the Edit card is open");
}

#[test]
fn a_text_style_with_a_change_asks_before_an_arrow_leaves_it() {
    let kind = ModalKind::TextStyle;
    let mut app = open(kind);
    click(&mut app, kind, "Alpha");
    let _ = app.update(Message::TextStyle(TextStyleMsg::Toggle("backward")));
    let view = ListView {
        offset: 0.0,
        height: 10.0,
        content: 91.0,
    };
    let _ = app.update(Message::StyleListScrolled(kind, view));
    arrow(&mut app, Down);
    assert_eq!(selected(&app, kind), "Alpha");
    assert!(app.text_style_manager.textstyle_card.is_some(), "it asks");
    assert_eq!(offset(&app, kind), 0.0, "the list stays on Alpha");
}

#[test]
fn an_arrow_in_the_scale_list_picks_one_scale() {
    let kind = ModalKind::ScaleManager;
    let mut app = open(kind);
    let rows = rows(&app, kind);
    click(&mut app, kind, &rows[0]);
    app.keys.shift_down = true;
    click(&mut app, kind, &rows[2]);
    app.keys.shift_down = false;
    assert_eq!(app.scale_list.scale_manager_multi.len(), 3);
    arrow(&mut app, Down);
    assert_eq!(app.scale_list.scale_manager_multi, [rows[1].clone()]);
    // With Ctrl held a click adds a row; an arrow still picks one alone.
    app.keys.ctrl_down = true;
    arrow(&mut app, Down);
    assert_eq!(app.scale_list.scale_manager_multi, [rows[2].clone()]);
}

/// The drawn window, run with a click on the row `name` and a turn of the
/// wheel over it.
#[test]
fn a_click_on_a_row_and_its_scroll_reach_the_keys() {
    for kind in [
        ModalKind::TableStyle,
        ModalKind::MlStyle,
        ModalKind::DimStyle,
        ModalKind::MLeaderStyle,
        ModalKind::ScaleManager,
    ] {
        let mut app = open(kind);
        let row = rows(&app, kind)[1].clone();
        let messages: Vec<Message> = {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(1280.0, 800.0),
                app.view_main(),
            );
            assert!(
                ui.find(crate::ui::style::style_manager::list_id(kind))
                    .is_ok(),
                "{kind:?}: the list has the id that the keys scroll it by"
            );
            ui.click(row.as_str()).expect("the row");
            ui.into_messages().collect()
        };
        for message in messages {
            let _ = app.update_root(message);
        }
        assert_eq!(selected(&app, kind), row, "{kind:?}");
        assert!(app.style_manager.list_keys[&kind].active, "{kind:?}");
    }
}
