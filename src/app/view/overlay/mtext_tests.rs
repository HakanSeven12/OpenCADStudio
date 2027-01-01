use super::*;
use crate::app::mtext_editor::{EditorMenu, MTextEditorState, MTextFmt, ParaNumber};
use iced_test::simulator::{self, Simulator};
use crate::ui::messages::MTextMsg;

macro_rules! label {
    ($id:literal) => {
        crate::tr!("mtext-toolbar", $id)
    };
}

fn editor() -> MTextEditorState {
    MTextEditorState::new(glam::DVec3::ZERO, "Árvíz", 2.5, None)
}

fn overlay_sim(ed: &MTextEditorState, size: Size) -> Simulator<'_, Message> {
    Simulator::with_size(
        Default::default(),
        size,
        mtext_editor_overlay(
            ed,
            vec!["Standard".into()],
            Vector::ZERO,
            Vector::ZERO,
            None,
            true,
        ),
    )
}

fn bounds_of(ui: &mut Simulator<'_, Message>, label: impl Into<String>) -> Rectangle {
    let label = label.into();
    ui.find(label.clone())
        .unwrap_or_else(|_| panic!("{label} not found"))
        .visible_bounds()
        .unwrap_or_else(|| panic!("{label} not visible"))
}

/// The action a menu row runs: what its pick message carries.
fn picked(messages: impl Iterator<Item = Message>) -> Vec<Message> {
    messages
        .map(|m| match m {
            Message::MText(MTextMsg::MenuPick(inner)) => *inner,
            other => other,
        })
        .collect()
}

const MENUS: [(EditorMenu, &str); 8] = [
    (EditorMenu::Position, "position"),
    (EditorMenu::Background, "background"),
    (EditorMenu::More, "more"),
    (EditorMenu::Paragraph, "paragraph"),
    (EditorMenu::Columns, "columns"),
    (EditorMenu::Justify, "justification"),
    (EditorMenu::Symbols, "symbols"),
    (EditorMenu::Find, "find"),
];

fn menu_title(key: &str) -> String {
    match key {
        "more" => label!("more"),
        "paragraph" => label!("paragraph"),
        "columns" => label!("columns"),
        "justification" => label!("justification"),
        "symbols" => label!("symbols"),
        "position" => label!("position"),
        "background" => label!("background"),
        _ => label!("find"),
    }
}

#[test]
fn every_menu_opens_from_its_trigger_without_touching_the_text() {
    for (menu, key) in MENUS {
        let mut ed = editor();
        ed.sel = Some((1, 3));
        ed.caret = 3;
        let mut ui = overlay_sim(&ed, Size::new(1280., 720.));
        ui.click(menu_title(key)).unwrap();
        assert!(
            ui.into_messages()
                .any(|m| matches!(m, Message::MText(MTextMsg::Menu(Some(found))) if found == menu)),
            "{menu:?}"
        );
        assert_eq!(ed.content.text(), "Árvíz");
        assert_eq!((ed.sel, ed.caret), (Some((1, 3)), 3));
    }
}

/// A menu, the label pressed in it, and the check of the message it sends.
type MenuCase = (EditorMenu, String, fn(&Message) -> bool);

/// Every command of the old third and fourth rows and of the second row's
/// buttons is still one click away, now in a menu.
#[test]
fn every_former_toolbar_command_is_in_a_menu() {
    let rows: Vec<MenuCase> = vec![
        (EditorMenu::More, label!("superscript"), |m| {
            matches!(m, Message::MText(MTextMsg::Script(true)))
        }),
        (EditorMenu::More, label!("subscript"), |m| {
            matches!(m, Message::MText(MTextMsg::Script(false)))
        }),
        (EditorMenu::More, label!("stack"), |m| {
            matches!(m, Message::MText(MTextMsg::Stack))
        }),
        (EditorMenu::More, label!("uppercase"), |m| {
            matches!(m, Message::MText(MTextMsg::Fmt(MTextFmt::Uppercase)))
        }),
        (EditorMenu::More, label!("lowercase"), |m| {
            matches!(m, Message::MText(MTextMsg::Fmt(MTextFmt::Lowercase)))
        }),
        (EditorMenu::More, label!("clear"), |m| {
            matches!(m, Message::MText(MTextMsg::ClearFormatting))
        }),
        (
            EditorMenu::Paragraph,
            format!("{} 1.5", label!("line-spacing")),
            |m| matches!(m, Message::MText(MTextMsg::LineSpacing(f)) if *f == 1.5),
        ),
        (
            EditorMenu::Columns,
            label!("static"),
            |m| matches!(m, Message::MText(MTextMsg::ColumnMode(s)) if s == "Static"),
        ),
        (
            EditorMenu::Columns,
            label!("dynamic-manual"),
            |m| matches!(m, Message::MText(MTextMsg::ColumnMode(s)) if s == "Dynamic manual"),
        ),
        (EditorMenu::Columns, label!("reverse"), |m| {
            matches!(m, Message::MText(MTextMsg::ColumnFlowReversed(true)))
        }),
        (EditorMenu::Justify, t!("Middle Center").into_owned(), |m| {
            matches!(
                m,
                Message::MText(MTextMsg::Justify(document::entities::mtext::AttachmentPoint::MiddleCenter))
            )
        }),
        (
            EditorMenu::Symbols,
            label!("degree"),
            |m| matches!(m, Message::MText(MTextMsg::Insert(s)) if s == "°"),
        ),
        (
            EditorMenu::Symbols,
            label!("diameter"),
            |m| matches!(m, Message::MText(MTextMsg::Insert(s)) if s == "∅"),
        ),
        (EditorMenu::Find, label!("find-next"), |m| {
            matches!(m, Message::MText(MTextMsg::FindNext))
        }),
        (EditorMenu::Find, label!("replace"), |m| {
            matches!(m, Message::MText(MTextMsg::ReplaceNext))
        }),
        (EditorMenu::Find, label!("replace-all"), |m| {
            matches!(m, Message::MText(MTextMsg::ReplaceAll))
        }),
    ];
    for (menu, row, expected) in rows {
        let mut ed = editor();
        ed.menu = Some(menu);
        let mut ui = overlay_sim(&ed, Size::new(1280., 720.));
        ui.click(row.clone())
            .unwrap_or_else(|_| panic!("{row} not in {menu:?}"));
        let messages = picked(ui.into_messages());
        assert!(messages.iter().any(expected), "{row}: {messages:?}");
    }
}

/// The fields of the old rows take typing inside their menu.
#[test]
fn menu_fields_take_typing_and_keep_the_menu_open() {
    let cases: Vec<MenuCase> = vec![
        (
            EditorMenu::More,
            label!("tracking"),
            |m| matches!(m, Message::MText(MTextMsg::CharSpace(s)) if s.ends_with('7')),
        ),
        (
            EditorMenu::Paragraph,
            label!("first-indent"),
            |m| matches!(m, Message::MText(MTextMsg::ParagraphNumber(ParaNumber::FirstIndent, s)) if s.ends_with('7')),
        ),
        (
            EditorMenu::Paragraph,
            label!("space-after"),
            |m| matches!(m, Message::MText(MTextMsg::ParagraphNumber(ParaNumber::SpaceAfter, s)) if s.ends_with('7')),
        ),
        (
            EditorMenu::Columns,
            label!("count"),
            |m| matches!(m, Message::MText(MTextMsg::ColumnCount(s)) if s.ends_with('7')),
        ),
        (
            EditorMenu::Columns,
            label!("gutter"),
            |m| matches!(m, Message::MText(MTextMsg::ColumnGutter(s)) if s.ends_with('7')),
        ),
        (
            EditorMenu::Find,
            label!("find-what"),
            |m| matches!(m, Message::MText(MTextMsg::FindText(s)) if s.ends_with('7')),
        ),
    ];
    for (menu, name, expected) in cases {
        let mut ed = editor();
        ed.menu = Some(menu);
        let mut ui = overlay_sim(&ed, Size::new(1280., 720.));
        // The field sits to the right of its label, on the same row.
        let row = bounds_of(&mut ui, name.clone());
        ui.point_at(iced::Point::new(row.x + row.width + 40., row.center_y()));
        ui.simulate(simulator::click());
        ui.typewrite("7");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages.iter().any(expected), "{name}: {messages:?}");
        assert!(
            !messages
                .iter()
                .any(|m| matches!(m, Message::MText(MTextMsg::Menu(None)) | Message::MText(MTextMsg::MenuPick(_)))),
            "{name}: {messages:?}"
        );
    }
}

#[test]
fn every_popup_opens_under_its_own_trigger_inside_the_window() {
    for size in [Size::new(1280., 720.), Size::new(1100., 600.)] {
        for (menu, key) in MENUS {
            let mut ed = editor();
            ed.menu = Some(menu);
            let mut ui = overlay_sim(&ed, size);
            let trigger = bounds_of(&mut ui, menu_title(key));
            let first = match menu {
                EditorMenu::More => label!("superscript"),
                EditorMenu::Paragraph => label!("bullets"),
                EditorMenu::Columns => label!("no-columns"),
                EditorMenu::Justify => t!("Top Left").into_owned(),
                EditorMenu::Symbols => label!("degree"),
                EditorMenu::Find => label!("find-what"),
                EditorMenu::Fraction => unreachable!("opened from More"),
                EditorMenu::Style | EditorMenu::NewStyle => unreachable!("beside the Style list"),
                EditorMenu::Background => label!("use-mask"),
                EditorMenu::Position => label!("normal"),
            };
            let item = bounds_of(&mut ui, first);
            assert!(item.y >= trigger.y + trigger.height, "{menu:?} {size:?}");
            assert!(
                item.y < trigger.y + trigger.height + 80.,
                "{menu:?} {size:?}"
            );
            assert!(item.x >= 0. && item.x + item.width <= size.width);
            assert!(item.y + item.height <= size.height, "{menu:?} {size:?}");
        }
    }
}

#[test]
fn a_press_outside_closes_the_popup_once_and_is_consumed() {
    let mut ed = editor();
    ed.menu = Some(EditorMenu::Symbols);
    let mut ui = overlay_sim(&ed, Size::new(1280., 720.));
    let title = bounds_of(&mut ui, t!("Text Editor").into_owned());
    ui.point_at(iced::Point::new(title.x + 5., 700.));
    ui.simulate(simulator::click());
    let messages: Vec<_> = ui.into_messages().collect();
    assert_eq!(
        messages
            .iter()
            .filter(|m| matches!(m, Message::MText(MTextMsg::Menu(None))))
            .count(),
        1,
        "{messages:?}"
    );
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, Message::MText(MTextMsg::SelStart(_)))),
        "the caret must not move under a closing click: {messages:?}"
    );
}

#[test]
fn the_editor_keeps_its_minimum_size_inside_the_window() {
    let content = || {
        container(Space::new().width(10).height(10))
            .id(iced::widget::Id::new("probe"))
            .width(Fill)
            .height(Fill)
    };
    for (viewport, extra, expected) in [
        // Shrunk by the resize handle: held at the minimum.
        (
            Size::new(1280., 720.),
            Vector::new(-500., -500.),
            MTEXT_EDITOR_MIN_SIZE,
        ),
        // A window smaller than the minimum still caps it.
        (Size::new(600., 300.), Vector::ZERO, Size::new(600., 300.)),
    ] {
        let mut ui = Simulator::with_size(
            Default::default(),
            viewport,
            crate::ui::modal::intrinsic_with_min(
                Space::new().width(10).height(10),
                content(),
                Size::INFINITE,
                extra,
                MTEXT_EDITOR_MIN_SIZE,
            ),
        );
        let probe = ui
            .find(iced::widget::Id::new("probe"))
            .unwrap()
            .visible_bounds()
            .unwrap();
        assert_eq!(probe.size(), expected, "{viewport:?} {extra:?}");
    }
}

#[test]
fn escape_closes_an_open_menu_before_the_editor() {
    let mut app = crate::app::OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    app.open_mtext_editor(glam::DVec3::ZERO, None, "ab", 2.5, None);
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::Columns))));
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().menu,
        Some(EditorMenu::Columns)
    );
    let _ = app.on_command_escape();
    let ed = app.mtext_editor.as_ref().expect("the editor stays open");
    assert_eq!(ed.menu, None);
    assert_eq!(ed.content.text(), "ab");
    let _ = app.on_command_escape();
    assert!(app.mtext_editor.is_none());
}

#[test]
fn a_menu_action_closes_the_menu_and_acts() {
    let mut app = crate::app::OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    app.open_mtext_editor(glam::DVec3::ZERO, None, "ab", 2.5, None);
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::Symbols))));
    let _ = app.update(Message::MText(MTextMsg::MenuPick(Box::new(Message::MText(MTextMsg::Insert(
        "°".into(),
    ))))));
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!(ed.menu, None);
    assert_eq!(ed.content.text(), "ab°");
    // The same trigger again closes its menu; another one switches.
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::More))));
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::More))));
    assert_eq!(app.mtext_editor.as_ref().unwrap().menu, None);
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::More))));
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::Find))));
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().menu,
        Some(EditorMenu::Find)
    );
}

fn app_with(raw: &str) -> crate::app::OpenCADStudio {
    let mut app = crate::app::OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    app.open_mtext_editor(glam::DVec3::ZERO, None, raw, 2.5, None);
    app
}

fn mouse(event: iced::mouse::Event) -> Vec<Event> {
    vec![Event::Mouse(event)]
}

#[test]
fn the_ruler_handle_drags_the_box_width_and_the_band_is_not_text() {
    let mut app = app_with("");
    let ed = app.mtext_editor.as_mut().unwrap();
    ed.rect_width = 20.0;
    app.rebuild_mtext_preview();
    let ed = app.mtext_editor.as_ref().unwrap();
    let scale = ed.preview_scale();
    let mut ui = overlay_sim(ed, Size::new(1280., 720.));
    let view = ui
        .find(iced::widget::Id::new("mtext-editor-viewport"))
        .unwrap()
        .visible_bounds()
        .unwrap();
    // Inside the frame's padding: the empty text starts at the ruler's left end.
    let origin = view.x + 2. + MTEXT_PREVIEW_PAD;
    let handle = iced::Point::new(origin + 20.0 * scale, view.y + 2. + MTEXT_RULER_H * 0.5);
    ui.point_at(handle);
    ui.simulate(mouse(iced::mouse::Event::ButtonPressed(
        iced::mouse::Button::Left,
    )));
    let moved = iced::Point::new(handle.x + 5.0 * scale, handle.y);
    ui.point_at(moved);
    ui.simulate(mouse(iced::mouse::Event::CursorMoved { position: moved }));
    ui.simulate(mouse(iced::mouse::Event::ButtonReleased(
        iced::mouse::Button::Left,
    )));
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::MText(MTextMsg::BoxDrag(Some(w))) if (w - 25.0).abs() < 0.1)),
        "{messages:?}"
    );
    assert!(messages
        .iter()
        .any(|m| matches!(m, Message::MText(MTextMsg::BoxDrag(None)))));
    assert!(!messages
        .iter()
        .any(|m| matches!(m, Message::MText(MTextMsg::SelStart(_)))));
    // A press on the band away from the handle does not move the caret.
    let mut ui = overlay_sim(ed, Size::new(1280., 720.));
    ui.point_at(iced::Point::new(origin + 5.0 * scale, handle.y));
    ui.simulate(simulator::click());
    assert!(!ui
        .into_messages()
        .any(|m| matches!(m, Message::MText(MTextMsg::SelStart(_)) | Message::MText(MTextMsg::BoxDrag(_)))));
}

#[test]
fn a_ruler_drag_is_one_undo_step_and_the_field_takes_typing() {
    let mut app = app_with("ab");
    let before = app.mtext_editor.as_ref().unwrap().rect_width;
    for width in [Some(30.0), Some(31.5), Some(33.0), None] {
        let _ = app.update(Message::MText(MTextMsg::BoxDrag(width)));
    }
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!(ed.rect_width, 33.0);
    assert!(ed.keep_width);
    assert_eq!(
        ed.rect_width_field(),
        crate::entities::common::format_length(33.0)
    );
    app.mtext_undo();
    assert_eq!(app.mtext_editor.as_ref().unwrap().rect_width, before);
    // Typing: a valid width applies at once; a half-typed one is shown as typed.
    let _ = app.update(Message::MText(MTextMsg::RectWidthField("12.".into())));
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!(
        (ed.rect_width, ed.rect_width_field().as_str()),
        (12.0, "12.")
    );
    let _ = app.update(Message::MText(MTextMsg::RectWidthField("x".into())));
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!((ed.rect_width, ed.rect_width_field().as_str()), (12.0, "x"));
    assert_eq!(
        app.mtext_editor
            .as_ref()
            .unwrap()
            .build_mtext()
            .rectangle_width,
        12.0
    );
}

#[test]
fn the_status_bar_counts_and_carries_the_three_actions() {
    let app = app_with(r"ab\Pc\S1/2;");
    let ed = app.mtext_editor.as_ref().unwrap();
    let mut ui = overlay_sim(ed, Size::new(1280., 720.));
    let counts = crate::tr!("mtext-toolbar", "counts", characters = 6, paragraphs = 2);
    assert!(ui.find(counts).is_ok());
    for (label, expected) in [
        (t!("Cancel").into_owned(), "cancel"),
        (t!("Apply").into_owned(), "apply"),
        (t!("Close Text Editor").into_owned(), "ok"),
    ] {
        let mut ui = overlay_sim(ed, Size::new(1280., 720.));
        ui.click(label.clone()).unwrap();
        let messages: Vec<_> = ui.into_messages().collect();
        let found = messages.iter().any(|m| match expected {
            "cancel" => matches!(m, Message::MText(MTextMsg::Cancel)),
            "apply" => matches!(m, Message::MText(MTextMsg::Apply)),
            _ => matches!(m, Message::MText(MTextMsg::Ok)),
        });
        assert!(found, "{label}: {messages:?}");
    }
    // The actions sit under the text.
    let view = ui
        .find(iced::widget::Id::new("mtext-editor-viewport"))
        .unwrap()
        .visible_bounds()
        .unwrap();
    let apply = bounds_of(&mut ui, t!("Apply").into_owned());
    assert!(apply.y > view.y + view.height);
}

#[test]
fn a_selection_band_covers_descenders_without_reaching_the_next_line() {
    let glyph = |vis: usize, y: f32| crate::entities::text_support::GlyphBox {
        vis,
        xmin: vis as f32,
        xmax: vis as f32 + 1.0,
        ymin: y,
        ymax: y + 2.0,
        baseline: y,
        is_rtl: false,
        local: [0.0; 4],
    };
    let boxes = [glyph(0, 10.0), glyph(1, 6.0)];
    let (low, high) = line_band(&boxes, &boxes[0]);
    // Below the box for descenders, above it for accents.
    assert!(low < 10.0 && high > 12.0);
    // Never into the next line's half of the gap.
    assert!(low >= (8.0 + 10.0) * 0.5);
    let (low, high) = line_band(&boxes, &boxes[1]);
    assert!(high <= (8.0 + 10.0) * 0.5 && low < 6.0);
}

#[test]
fn a_narrow_editor_scrolls_the_second_row_to_its_last_menu() {
    let ed = editor();
    let mut ui = overlay_sim(&ed, Size::new(960., 600.));
    let strip = ui
        .find(iced::widget::Id::new("mtext-toolbar-2"))
        .unwrap()
        .visible_bounds()
        .unwrap();
    assert!(ui
        .find(label!("find"))
        .unwrap()
        .visible_bounds()
        .is_none_or(|b| b.x + b.width > strip.x + strip.width));
    ui.point_at(strip.center());
    ui.simulate([Event::Mouse(iced::mouse::Event::WheelScrolled {
        delta: iced::mouse::ScrollDelta::Pixels { x: -1000., y: 0. },
    })]);
    let find = bounds_of(&mut ui, label!("find"));
    assert!(find.x + find.width <= strip.x + strip.width + 1.);
}

#[test]
fn the_counts_read_one_character_and_one_paragraph_in_the_singular() {
    let one = crate::tr!("mtext-toolbar", "counts", characters = 1, paragraphs = 1);
    let more = crate::tr!("mtext-toolbar", "counts", characters = 2, paragraphs = 3);
    // Fluent isolates each placeable with FSI / PDI marks.
    let plain = |s: String| s.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(plain(one), "1 character · 1 paragraph");
    assert_eq!(plain(more), "2 characters · 3 paragraphs");
}

#[test]
fn the_editor_measures_its_own_size_not_the_window() {
    // The modal's natural size is its floor: it can grow from it but never
    // shrink below it, and it stops at the window edge when moved. A bar
    // asking for the whole window made the editor as wide as the window, so
    // it could neither be made narrower nor moved.
    let ed = editor();
    let width_in = |window: f32| {
        let mut ui = overlay_sim(&ed, Size::new(window, 900.));
        ui.find(iced::widget::Id::new("mtext-editor-viewport"))
            .unwrap()
            .visible_bounds()
            .unwrap()
            .width
    };
    let (narrow, wide) = (width_in(1770.), width_in(2400.));
    assert_eq!(narrow, wide, "the window's width leaked into the editor's");
    assert!(narrow < 1500., "{narrow}");
}

#[test]
fn the_style_menu_opens_under_the_style_list_and_picks_its_actions() {
    for size in [Size::new(1280., 720.), Size::new(1100., 600.)] {
        let mut ed = editor();
        ed.menu = Some(EditorMenu::Style);
        let mut ui = overlay_sim(&ed, size);
        let new = bounds_of(&mut ui, t!("New style from selection…").into_owned());
        let manager = bounds_of(&mut ui, t!("Text Style Manager…").into_owned());
        for item in [new, manager] {
            assert!(
                item.x >= 0. && item.x + item.width <= size.width,
                "{size:?}"
            );
            assert!(item.y + item.height <= size.height, "{size:?}");
        }
        ui.point_at(manager.center());
        ui.simulate(simulator::click());
        let messages = picked(ui.into_messages());
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Message::MText(MTextMsg::StyleManager))),
            "{messages:?}"
        );
    }
    let mut ed = editor();
    ed.menu = Some(EditorMenu::NewStyle);
    ed.new_style_name = "Notes (1)".into();
    let mut ui = overlay_sim(&ed, Size::new(1280., 720.));
    let create = bounds_of(&mut ui, t!("Create").into_owned());
    ui.point_at(create.center());
    ui.simulate(simulator::click());
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::MText(MTextMsg::NewStyleCreate))),
        "{messages:?}"
    );
}

fn preview_luminances(app: &crate::app::OpenCADStudio) -> Vec<f32> {
    let ed = app.mtext_editor.as_ref().unwrap();
    ed.preview_wires
        .iter()
        .map(|w| 0.299 * w.color[0] + 0.587 * w.color[1] + 0.114 * w.color[2])
        .collect()
}

#[test]
fn the_editor_text_is_dark_on_a_light_sheet_and_light_on_a_dark_model() {
    let mut app = app_with("Index J");
    let scene = &mut app.tabs[1].scene;
    scene.view_state.bg_color = [0.1, 0.1, 0.1, 1.0];
    scene.view_state.paper_bg_color = [1.0; 4];
    app.rebuild_mtext_preview();
    let model = preview_luminances(&app);
    assert!(!model.is_empty());
    assert!(
        model.iter().all(|&l| l > 0.5),
        "light text on the dark model: {model:?}"
    );

    let scene = &mut app.tabs[1].scene;
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    app.rebuild_mtext_preview();
    let sheet = preview_luminances(&app);
    assert!(!sheet.is_empty());
    assert!(
        sheet.iter().all(|&l| l < 0.5),
        "dark text on the white sheet: {sheet:?}"
    );
}

#[test]
fn inline_colour_seven_follows_the_background_and_other_colours_stay() {
    // \C7 is colour 7 (white on dark, black on light); \C1 stays red.
    let mut app = app_with("{\\C7;A}{\\C1;B}");
    let scene = &mut app.tabs[1].scene;
    scene.view_state.paper_bg_color = [1.0; 4];
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    app.rebuild_mtext_preview();
    let ed = app.mtext_editor.as_ref().unwrap();
    assert!(
        ed.preview_wires.iter().all(|w| w.color[..3] != [1.0; 3]),
        "no white stroke on the sheet"
    );
    assert!(
        ed.preview_wires
            .iter()
            .any(|w| w.color[0] > 0.8 && w.color[1] < 0.3),
        "the red letter keeps its colour"
    );
}

#[test]
fn truetype_letters_are_filled_and_dark_on_a_light_sheet() {
    let mut app = app_with("F");
    let scene = &mut app.tabs[1].scene;
    if let Some(style) = scene.session.document.text_styles.get_mut("Standard") {
        style.font_file = "arial.ttf".to_string();
        style.true_type_font = "Arial".to_string();
    }
    scene.view_state.paper_bg_color = [1.0; 4];
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    app.rebuild_mtext_preview();
    let fills = mtext_preview_fills(app.mtext_editor.as_ref().unwrap());
    assert!(
        fills.iter().any(|(tris, _)| tris.len() >= 3),
        "a TrueType letter brings its fill"
    );
    assert!(
        fills
            .iter()
            .all(|(_, c)| 0.299 * c.r + 0.587 * c.g + 0.114 * c.b < 0.5),
        "the fill is dark on the white sheet"
    );
}

/// A view turned -90° about Z shows the drawing's X up the screen; the
/// in-place editor (not WYSIWYG) still lays a level text across it, at the
/// same size, and a mirrored view stays mirrored.
#[test]
fn a_level_editor_frame_follows_the_screen_not_the_drawing() {
    // Turned: X up the screen (y down in pixels), Y to the left.
    let (x, y) = level_on_screen(Vector::new(0.0, -3.0), Vector::new(-3.0, 0.0));
    assert_eq!((x, y), (Vector::new(3.0, 0.0), Vector::new(0.0, -3.0)));
    // Not turned: unchanged.
    let (x, y) = level_on_screen(Vector::new(2.0, 0.0), Vector::new(0.0, -2.0));
    assert_eq!((x, y), (Vector::new(2.0, 0.0), Vector::new(0.0, -2.0)));
    // Mirrored: Y down the screen.
    let (_, y) = level_on_screen(Vector::new(2.0, 0.0), Vector::new(0.0, 2.0));
    assert_eq!(y, Vector::new(0.0, 2.0));
}
