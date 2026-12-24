//! API v97: the wheel over a text field with steps.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::{Simulator, click};
use ocs_plugin_api::dialog::{PanelDef, PanelStyle};

/// The wheel changes a number only in the field that has the focus.
#[test]
fn the_wheel_steps_a_clicked_number_field() {
    use iced::mouse::{Event as Mouse, ScrollDelta};
    let turned = |style: PanelStyle, clicked: bool| {
        let def = PanelDef::new("map", "Map")
            .with_style(style)
            .with_control(DialogControl::Text {
                id: "fine".to_string(),
                label: "Resolution".to_string(),
                default: "0,1".to_string(),
            })
            .with_wheel_steps("fine", ["0,08", "0,1", "0,25", "0,5"]);
        let state = PluginPanelState::from_def(def);
        let view = state.view(1, 320.0, Chrome::default());
        let mut ui = Simulator::with_size(iced::Settings::default(), (320.0, 400.0), view);
        let field = ui.find("0,1").expect("field").visible_bounds().expect("field");
        ui.point_at(field.center());
        if clicked {
            ui.simulate(click());
        }
        let notch = |delta| iced::Event::Mouse(Mouse::WheelScrolled { delta });
        ui.simulate([
            notch(ScrollDelta::Lines { x: 0.0, y: 1.0 }),
            notch(ScrollDelta::Pixels { x: 0.0, y: 20.0 }),
            notch(ScrollDelta::Pixels { x: 0.0, y: 20.0 }),
        ]);
        ui.into_messages().map(|m| format!("{m:?}")).collect::<Vec<_>>()
    };
    let to = |text: &str| format!(r#"PluginPanel(TextChange("map", "fine", "{text}"))"#);
    for style in [PanelStyle::Palette, PanelStyle::Form] {
        assert_eq!(turned(style, true), [to("0,25"), to("0,5")]);
        assert!(turned(style, false).is_empty());
    }
}
