//! API v56: the controls a dialog or panel opens disabled, and the hint an
//! empty text-entry control shows.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle};

fn text(id: &str, label: &str, default: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_string(),
        label: label.to_string(),
        default: default.to_string(),
    }
}

/// Clicks the field showing `shown`, types into it and returns whether a
/// text edit came out.
fn typing_edits(element: Element<'_, Message>, shown: &str) -> bool {
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), element);
    ui.click(shown).expect("the field");
    let _ = ui.typewrite("9");
    ui.into_messages().any(|m| {
        matches!(
            m,
            Message::PluginDialog(PluginDialogMsg::TextChange(..))
                | Message::PluginPanel(PluginPanelMsg::TextChange(..))
        )
    })
}

/// A control named in `disabled` opens disabled and takes no typing, its
/// neighbour does; an `Enabled(true)` update turns it on, and resetting
/// the dialog turns it off again.
#[test]
fn a_dialog_opens_the_named_controls_disabled() {
    let def = DialogDef::new("Pipe")
        .with_control(text("dn", "Sized DN", "DN 25"))
        .with_control(text("length", "Real length", "12.4"))
        .disabled("dn");
    let mut state = PluginDialogState::new(def);
    assert!(state.disabled_controls.contains("dn"));
    assert!(!typing_edits(state.view(), "DN 25"), "disabled");
    assert!(typing_edits(state.view(), "12.4"), "enabled");

    state.update_values(HashMap::from([(
        "dn".to_string(),
        DialogValue::Enabled(true),
    )]));
    assert!(typing_edits(state.view(), "DN 25"), "turned on");
    state.reset_values();
    assert!(
        state.disabled_controls.contains("dn"),
        "opens disabled again"
    );
}

/// Enter in a field named in `submits` reaches the plugin; in its neighbour
/// it is left to the dialog.
#[test]
fn enter_in_a_named_field_of_a_dialog_reaches_the_plugin() {
    let def = DialogDef::new("Place")
        .with_control(text("place", "Search", "Delft"))
        .with_control(text("scale", "Scale", "500"))
        .submits("place");
    let mut state = PluginDialogState::new(def);
    let enter = |shown: &str| {
        let settings = iced::Settings::default();
        let mut ui = Simulator::with_size(settings, (700.0, 400.0), state.view());
        ui.click(shown).expect("the field");
        let _ = ui.tap_key(iced::keyboard::key::Named::Enter);
        ui.into_messages()
            .filter_map(|m| match m {
                Message::PluginDialog(PluginDialogMsg::FieldSubmit(id)) => Some(id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(enter("Delft"), ["place"]);
    assert!(enter("500").is_empty());
    let told = state.edit(PluginDialogMsg::FieldSubmit("place".to_string()));
    let text = DialogValue::Text("Delft".to_string());
    assert!(matches!(told, Ok(Some((id, "submit", Some(value)))) if id == "place" && value == text));
}

/// A control named in `hidden` does not show until a `Visible(true)` update.
#[test]
fn a_dialog_opens_the_named_controls_hidden() {
    let shows = |state: &PluginDialogState| {
        let settings = iced::Settings::default();
        let mut ui = Simulator::with_size(settings, (700.0, 400.0), state.view());
        assert!(ui.find("12.4").is_ok(), "the other field shows");
        ui.find("DN 25").is_ok()
    };
    let def = DialogDef::new("Pipe")
        .with_control(text("dn", "Sized DN", "DN 25"))
        .with_control(text("length", "Real length", "12.4"))
        .hidden("dn");
    let mut state = PluginDialogState::new(def);
    assert!(!shows(&state));
    state.update_values(HashMap::from([(
        "dn".to_string(),
        DialogValue::Visible(true),
    )]));
    assert!(shows(&state));
}

/// An empty field shows its hint; the hint is not its value.
#[test]
fn an_empty_dialog_field_shows_its_hint() {
    let def = DialogDef::new("Pipe")
        .with_control(text("length", "Real length", ""))
        .placeholder("length", "Empty: the drawn length counts");
    let state = PluginDialogState::new(def);
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
    ui.find("Empty: the drawn length counts").expect("the hint");
    assert_eq!(
        state.text_values.get("length").map(String::as_str),
        Some("")
    );
}

/// A dock panel, in both styles, opens the named controls disabled and
/// shows the hint of an empty field.
#[test]
fn a_panel_opens_disabled_controls_and_shows_hints() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("pipe", "Pipe")
            .with_style(style)
            .with_control(text("dn", "Sized DN", "DN 25"))
            .with_control(text("length", "Real length", ""))
            .with_disabled("dn")
            .with_placeholder("length", "Empty: the drawn length counts");
        let state = PluginPanelState::from_def(def);
        assert!(state.disabled_controls.contains("dn"), "{style:?}");
        assert!(
            !typing_edits(state.view(1, 320.0, Chrome::default()), "DN 25"),
            "{style:?}"
        );
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 400.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.find("Empty: the drawn length counts").expect("the hint");
    }
}

/// API v59: a control with a tooltip, in a dialog and in both panel styles,
/// still shows and takes typing; its header shows in a table as before.
#[test]
fn a_control_with_a_tooltip_still_shows_and_edits() {
    let def = DialogDef::new("Pipe")
        .with_control(text("length", "Real length", "12.4"))
        .tooltip("length", "Measured on site");
    let state = PluginDialogState::new(def);
    assert!(typing_edits(state.view(), "12.4"));
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("pipe", "Pipe")
            .with_style(style)
            .with_control(text("length", "Real length", "12.4"))
            .with_tooltip("length", "Measured on site");
        let state = PluginPanelState::from_def(def);
        assert!(
            typing_edits(state.view(1, 320.0, Chrome::default()), "12.4"),
            "{style:?}"
        );
    }
}

fn object_list() -> DialogControl {
    DialogControl::ListBox {
        id: "objects".into(),
        label: String::new(),
        options: vec!["Roads".into(), "Paving".into(), "Kerbs".into()],
        default_selected: vec![0],
        multi_select: false,
        height: Some(110.0),
    }
}

fn clicked_row(element: Element<'_, Message>, label: &str) -> Option<usize> {
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), element);
    ui.click(label).expect("list row");
    ui.into_messages().find_map(|message| match message {
        Message::PluginDialog(PluginDialogMsg::ListSelect(_, index))
        | Message::PluginPanel(PluginPanelMsg::ListSelect(_, _, index)) => Some(index),
        _ => None,
    })
}

/// A right-click on a row is a message of its own; a disabled row has none
/// (#5762).
#[test]
fn a_right_click_names_the_row_it_hit() {
    use ocs_plugin_api::dialog::list_row_id;
    use iced::mouse::{Button, Event as MouseEvent};

    let right_clicked = |state: &PluginDialogState, label: &str| {
        let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
        let row = ui.find(label).expect("list row").visible_bounds().expect("visible row");
        ui.point_at(row.center());
        ui.simulate([
            iced::Event::Mouse(MouseEvent::ButtonPressed(Button::Right)),
            iced::Event::Mouse(MouseEvent::ButtonReleased(Button::Right)),
        ]);
        ui.into_messages()
            .filter_map(|message| match message {
                Message::PluginDialog(PluginDialogMsg::ListRightClick(id, index)) => Some((id, index)),
                Message::PluginDialog(PluginDialogMsg::ListSelect(..)) => panic!("a click"),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let def = DialogDef::new("Objects").with_control(object_list());
    let mut state = PluginDialogState::new(def);
    assert_eq!(right_clicked(&state, "Paving"), [("objects".to_string(), 1)]);
    state.update_values(HashMap::from([(list_row_id("objects", 1), DialogValue::Enabled(false))]));
    assert!(right_clicked(&state, "Paving").is_empty());
    assert_eq!(right_clicked(&state, "Kerbs"), [("objects".to_string(), 2)]);
}

/// A row of a tree is indented and has a triangle of its own, which also
/// works on a disabled row (#5762).
#[test]
fn the_triangle_of_a_tree_row_is_clicked_apart_from_the_row() {
    use ocs_plugin_api::dialog::{list_row_id, ListTreeRow};

    // What a click left of the label by `back` sends, and where the label is.
    let clicked = |state: &PluginDialogState, label: &str, back: f32| {
        let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
        let at = ui.find(label).expect("list row").visible_bounds().expect("visible row");
        ui.point_at(iced::Point::new(at.x - back, at.center_y()));
        ui.simulate(iced_test::simulator::click());
        let message = ui.into_messages().find_map(|message| match message {
            Message::PluginDialog(PluginDialogMsg::ListToggle(_, index)) => Some(("toggle", index)),
            Message::PluginDialog(PluginDialogMsg::ListSelect(_, index)) => Some(("change", index)),
            _ => None,
        });
        (message, at.x)
    };
    let tree = vec![
        ListTreeRow { depth: 0, expanded: Some(true) },
        ListTreeRow { depth: 1, expanded: Some(false) },
        ListTreeRow { depth: 1, expanded: None },
    ];
    let def = DialogDef::new("Objects").with_control(object_list()).list_tree("objects", tree);
    let mut state = PluginDialogState::new(def);
    let (triangle, inner) = clicked(&state, "Paving", 5.0);
    assert_eq!(triangle, Some(("toggle", 1)));
    let (row, _) = clicked(&state, "Paving", -5.0);
    assert_eq!(row, Some(("change", 1)));
    let (leaf, leaf_x) = clicked(&state, "Kerbs", 5.0);
    assert_eq!((leaf, leaf_x), (Some(("change", 2)), inner));
    assert!(clicked(&state, "Roads", -5.0).1 < inner);

    state.update_values(HashMap::from([(list_row_id("objects", 1), DialogValue::Enabled(false))]));
    assert_eq!(clicked(&state, "Paving", 5.0).0, Some(("toggle", 1)));
    assert_eq!(clicked(&state, "Paving", -5.0).0, None);

    state.update_values(HashMap::from([("objects:tree".to_string(), DialogValue::ListTree(vec![]))]));
    assert_eq!(clicked(&state, "Kerbs", -5.0).0, Some(("change", 2)));
}

#[test]
fn dialog_row_accents_change_and_reset_without_changing_clicks() {
    use ocs_plugin_api::dialog::list_row_id;

    let row = list_row_id("objects", 1);
    let def = DialogDef::new("Objects")
        .with_control(object_list())
        .row_color(row.clone(), [1, 2, 3]);
    let mut state = PluginDialogState::new(def);
    assert_eq!(clicked_row(state.view(), "Paving"), Some(1));
    for color in [Some([34, 120, 213]), None] {
        state.update_values(HashMap::from([(
            row.clone(),
            DialogValue::RowAccent(color),
        )]));
        assert_eq!(state.row_colors.get(&row).copied(), color);
        assert_eq!(clicked_row(state.view(), "Paving"), Some(1));
    }
    state.reset_values();
    assert_eq!(state.row_colors[&row], [1, 2, 3]);
}

#[test]
fn panel_row_accents_preserve_selection_and_disabled_rows() {
    use ocs_plugin_api::dialog::list_row_id;

    for style in [PanelStyle::Palette, PanelStyle::Form] {
        let row = list_row_id("objects", 1);
        let def = PanelDef::new("tree", "Objects")
            .with_style(style)
            .with_control(object_list())
            .with_row_color(row.clone(), [10, 20, 30])
            .with_disabled(row.clone());
        let mut state = PluginPanelState::from_def(def);
        let initial = state.snapshot(1);
        let view = |state: &PluginPanelState, label| {
            clicked_row(state.view(1, 320.0, Chrome::default()), label)
        };
        assert_eq!(view(&state, "Paving"), None);
        assert_eq!(view(&state, "Kerbs"), Some(2));
        state.update_values(HashMap::from([(row.clone(), DialogValue::Enabled(true))]));
        assert_eq!(state.row_colors[&row], [10, 20, 30]);
        assert_eq!(view(&state, "Paving"), Some(1));
        state.update_values(HashMap::from([(row.clone(), DialogValue::RowAccent(None))]));
        assert!(!state.row_colors.contains_key(&row));
        assert_eq!(state.snapshot(1).values, initial.values);
    }
}

#[test]
fn a_live_row_accent_appears_and_clears_in_both_panel_styles() {
    use iced::advanced::{layout::Limits, renderer::Headless, widget::Tree, Layout, Renderer};
    use ocs_plugin_api::dialog::list_row_id;

    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Default::default(),
        Some("tiny-skia"),
    ))
    .expect("software renderer");
    let rgb = [237, 93, 41];
    let row = list_row_id("objects", 1);
    let mut has_accent = |state: &PluginPanelState, theme: &Theme| {
        let mut panel = state.view(1, 320.0, Chrome::default());
        let mut tree = Tree::empty();
        tree.diff(panel.as_widget_mut());
        let size = iced::Size::new(320.0, 200.0);
        let bounds = iced::Rectangle::with_size(size);
        renderer.reset(bounds);
        let node = panel
            .as_widget_mut()
            .layout(&mut tree, &renderer, &Limits::new(size, size));
        panel.as_widget().draw(
            &tree,
            &mut renderer,
            theme,
            &Default::default(),
            Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
            &bounds,
        );
        renderer
            .screenshot(iced::Size::new(320, 200), 1.0, iced::Color::BLACK)
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == rgb)
    };
    for (style, theme) in [
        (PanelStyle::Palette, Theme::Dark),
        (PanelStyle::Form, Theme::Light),
    ] {
        let def = PanelDef::new("tree", "Objects")
            .with_style(style)
            .with_control(object_list());
        let mut state = PluginPanelState::from_def(def);
        assert!(!has_accent(&state, &theme));
        for color in [Some(rgb), None] {
            state.update_values(HashMap::from([(
                row.clone(),
                DialogValue::RowAccent(color),
            )]));
            assert_eq!(has_accent(&state, &theme), color.is_some(), "{style:?}");
        }
    }
}

/// API v119: a row opens in italics or turns to them live, plain and in a
/// tree, in dialogs and both panel styles, and a click still picks it.
#[test]
fn list_rows_turn_to_italics_and_back() {
    use ocs_plugin_api::dialog::{list_row_id, ListTreeRow};

    let row = list_row_id("objects", 1);
    let dialog = DialogDef::new("Objects").with_control(object_list()).italic_row(&row);
    let mut state = PluginDialogState::new(dialog);
    assert!(state.marks.is_italic(&row));
    state.update_values(HashMap::from([
        (row.clone(), DialogValue::RowAccent(Some([1, 2, 3]))),
        (format!("{row}:italic"), DialogValue::RowItalic(false)),
    ]));
    assert!(!state.marks.is_italic(&row) && state.row_colors.contains_key(&row));
    state.reset_values();
    assert!(state.marks.is_italic(&row));
    assert_eq!(clicked_row(state.view(), "Paving"), Some(1));

    for style in [PanelStyle::Palette, PanelStyle::Form] {
        for tree in [Vec::new(), vec![ListTreeRow::default(); 3]] {
            let def = PanelDef::new("tree", "Objects")
                .with_style(style)
                .with_control(object_list())
                .with_list_tree("objects", tree);
            let mut state = PluginPanelState::from_def(def);
            let upright = panel_picture(&state);
            state.update_values(HashMap::from([(row.clone(), DialogValue::RowItalic(true))]));
            assert!(upright != panel_picture(&state), "{style:?}");
            assert_eq!(clicked_row(state.view(1, 320.0, Chrome::default()), "Paving"), Some(1));
            state.update_values(HashMap::from([(row.clone(), DialogValue::RowItalic(false))]));
            assert!(upright == panel_picture(&state), "{style:?}");
        }
    }
}

/// API v120: a row has a tooltip of its own from the start or live, the other
/// rows keep the list's, and a click still picks the row (#6477).
#[test]
fn a_list_row_has_a_tooltip_of_its_own() {
    use ocs_plugin_api::dialog::{list_row_id, ListTreeRow};

    let row = list_row_id("objects", 1);
    for tree in [Vec::new(), vec![ListTreeRow::default(); 3]] {
        let def = DialogDef::new("Objects")
            .with_control(object_list())
            .list_tree("objects", tree)
            .tooltip("objects", "The standard")
            .tooltip(&row, "An object");
        let mut state = PluginDialogState::new(def);
        assert!(state.marks.tips_by_row("objects") && !state.marks.tips_by_row("object"));
        assert_eq!(clicked_row(state.view(), "Paving"), Some(1));
        state.update_values(HashMap::from([(row.clone(), DialogValue::RowTooltip(None))]));
        assert!(!state.marks.tips_by_row("objects"));
        let live = DialogValue::RowTooltip(Some("A group".into()));
        state.update_values(HashMap::from([(format!("{row}:tooltip"), live)]));
        assert!(state.marks.tips_by_row("objects"));
        assert_eq!(clicked_row(state.view(), "Paving"), Some(1));
    }
    let tip = |marks: &Marks, by_row, id: &str| {
        let shown: Element<'_, Message> = marks.tipped(by_row, id, "objects", iced::widget::text("x"));
        shown.as_widget().tag() != Element::<Message>::from(iced::widget::text("x")).as_widget().tag()
    };
    let marks = Marks::new(&[], &HashMap::from([(row.clone(), "An object".to_string())]));
    assert!(tip(&marks, true, &row) && !tip(&marks, true, "objects#0") && !tip(&marks, false, &row));
}

/// The pixels of a panel drawn without a window.
fn panel_picture(state: &PluginPanelState) -> Vec<u8> {
    use iced::advanced::{layout::Limits, renderer::Headless, widget::Tree, Layout, Renderer};
    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Default::default(),
        Some("tiny-skia"),
    ))
    .expect("software renderer");
    let mut panel = state.view(1, 320.0, Chrome::default());
    let mut tree = Tree::empty();
    tree.diff(panel.as_widget_mut());
    let size = iced::Size::new(320.0, 200.0);
    let bounds = iced::Rectangle::with_size(size);
    renderer.reset(bounds);
    let node = panel.as_widget_mut().layout(&mut tree, &renderer, &Limits::new(size, size));
    let away = iced::mouse::Cursor::Unavailable;
    let theme = Theme::Dark;
    panel.as_widget().draw(&tree, &mut renderer, &theme, &Default::default(), Layout::new(&node), away, &bounds);
    renderer.screenshot(iced::Size::new(320, 200), 1.0, iced::Color::BLACK)
}
