//! API v57: a plugin's tab strip in a dialog and in both dock panel styles.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle};

fn page(id: &str, label: &str, default: &str) -> DialogControl {
    DialogControl::column(vec![DialogControl::Text {
        id: id.to_string(),
        label: label.to_string(),
        default: default.to_string(),
    }])
}

fn tabs() -> DialogControl {
    DialogControl::Tabs {
        id: "kind".to_string(),
        labels: vec!["Pipes".to_string(), "Valves".to_string()],
        pages: vec![
            page("pipe", "Pipe type", "Steel"),
            page("valve", "Valve type", "Ball"),
        ],
        default_index: 0,
    }
}

/// Only the selected tab's page shows; picking another tab reports a
/// "change" naming it and shows its page; every page's value comes back.
#[test]
fn a_dialog_shows_the_selected_tabs_page() {
    let mut state = PluginDialogState::new(DialogDef::new("Selection").with_control(tabs()));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
    ui.find("Pipe type").expect("the first page");
    assert!(ui.find("Valve type").is_err(), "the second page is hidden");
    ui.click("Valves").expect("the second tab");
    let picked: Vec<_> = ui.into_messages().collect();
    assert!(
        picked.iter().any(|m| matches!(
            m,
            Message::PluginDialog(PluginDialogMsg::ChoiceSelect(id, 1)) if id == "kind"
        )),
        "{picked:?}"
    );

    let event = state
        .edit(PluginDialogMsg::ChoiceSelect("kind".to_string(), 1))
        .expect("a dialog edit")
        .expect("an event");
    assert_eq!(
        event,
        (
            "kind".to_string(),
            "change",
            Some(DialogValue::Choice {
                index: 1,
                text: "Valves".to_string()
            })
        )
    );
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
    ui.find("Valve type").expect("the second page");
    assert!(ui.find("Pipe type").is_err(), "the first page is hidden");

    let values = state.collect_response_map();
    assert_eq!(
        values.get("pipe"),
        Some(&DialogValue::Text("Steel".to_string()))
    );
    assert_eq!(
        values.get("valve"),
        Some(&DialogValue::Text("Ball".to_string()))
    );
    assert_eq!(
        values.get("kind"),
        Some(&DialogValue::Choice {
            index: 1,
            text: "Valves".to_string()
        })
    );
}

/// A dock panel, in both styles, shows the selected tab's page and reads
/// the selection and every page's value into its snapshot.
#[test]
fn a_panel_shows_the_selected_tabs_page_and_snapshots_it() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("selection", "Selection")
            .with_style(style)
            .with_control(tabs());
        let state = PluginPanelState::from_def(def);
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 400.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.find("Pipe type").expect("the first page");
        assert!(
            ui.find("Valve type").is_err(),
            "{style:?}: the second page is hidden"
        );
        ui.click("Valves").expect("the second tab");
        assert!(
            ui.into_messages().any(|m| matches!(
                m,
                Message::PluginPanel(PluginPanelMsg::ChoiceSelect(_, id, 1, text))
                    if id == "kind" && text == "Valves"
            )),
            "{style:?}"
        );
        let snapshot = state.snapshot(1);
        assert!(
            snapshot.errors.is_empty(),
            "{style:?}: {:?}",
            snapshot.errors
        );
        assert_eq!(
            snapshot.values.get("kind"),
            Some(&DialogValue::Choice {
                index: 0,
                text: "Pipes".to_string()
            })
        );
        assert_eq!(
            snapshot.values.get("valve"),
            Some(&DialogValue::Text("Ball".to_string()))
        );
    }
}

/// The tabs of a disabled strip stay readable and report nothing.
#[test]
fn a_disabled_tab_strip_reports_nothing() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("selection", "Selection")
            .with_style(style)
            .with_control(tabs());
        let mut state = PluginPanelState::from_def(def);
        state.disabled_controls.insert("kind".to_string());
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 400.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.click("Valves").expect("the second tab");
        assert!(
            !ui.into_messages().any(|m| matches!(m, Message::PluginPanel(_))),
            "{style:?}"
        );
    }
}

/// The page of a palette that ends in tabs scrolls under them: the strip, what
/// stands above it and the page's search field stay where they are.
#[test]
fn a_long_page_scrolls_under_its_tabs() {
    let row = |at: usize| DialogControl::Label { id: format!("row{at}"), text: format!("Row {at}"), align_h: None };
    let label = |id: &str, text: &str| DialogControl::Label { id: id.into(), text: text.into(), align_h: None };
    let search = DialogControl::Text { id: "search".into(), label: String::new(), default: "road".into() };
    let layers = std::iter::once(search).chain((0..60).map(row)).collect();
    let def = PanelDef::new("map", "Map")
        .with_style(PanelStyle::Palette)
        .with_control(label("place", "Utrecht"))
        .with_control(DialogControl::Tabs {
            id: "pages".into(),
            labels: vec!["Add".into(), "Layers".into()],
            pages: vec![DialogControl::column(layers), page("name", "Name", "a")],
            default_index: 0,
        })
        .with_footer(label("says", "Ready"));
    let state = PluginPanelState::from_def(def);
    let size = (320.0, 400.0);
    let mut ui = Simulator::with_size(iced::Settings::default(), size, state.view(1, size.0, Chrome::default()));
    let kept = ["Utrecht", "Add", "Layers", "Ready"];
    let mut place = |text: &str| ui.find(text).ok().and_then(|found| found.visible_bounds()).map(|at| at.y);
    let before = kept.map(&mut place);
    assert!(before.iter().all(Option::is_some), "{before:?}");
    let row = place("Row 5").expect("a row in sight");
    ui.point_at(iced::Point::new(size.0 / 2.0, 300.0));
    let delta = iced::mouse::ScrollDelta::Pixels { x: 0.0, y: -80.0 };
    let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta })]);
    let mut place = |text: &str| ui.find(text).ok().and_then(|found| found.visible_bounds()).map(|at| at.y);
    assert_eq!(kept.map(&mut place), before);
    assert_eq!(place("Row 5"), Some(row - 80.0));
}
