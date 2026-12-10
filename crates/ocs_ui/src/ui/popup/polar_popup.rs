//! Polar-tracking angle status menu.

use crate::t;
use iced::widget::{button, container, row, text, text_input};
use iced::{Element, Fill, Length};

use crate::ui::message::Message;
use crate::ui::statusbar::status_menu::Entry;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::PolarCustomMsg;
use crate::ui::window::drafting_settings::DraftingMsg;

/// Angle increments offered in the picker, in degrees. Matches the common
/// drafting set and adds the fine 1° step requested in #264.
const PRESETS: &[f32] = &[90.0, 45.0, 30.0, 22.5, 18.0, 15.0, 10.0, 5.0, 1.0];

/// Format an angle without a trailing `.0` (so `22.5°` but `15°`).
pub fn angle_label(deg: f32) -> String {
    if (deg.fract()).abs() < 1e-3 {
        format!("{:.0}°", deg)
    } else {
        format!("{deg}°")
    }
}

pub fn menu_entries<'a>(current: f32, custom: &'a str) -> Vec<Entry<'a>> {
    let mut entries: Vec<Entry<'a>> = PRESETS
        .iter()
        .map(|&deg| {
            let active = (current - deg).abs() < 1e-3;
            Entry::close(angle_row(deg, active))
        })
        .collect();

    // Free-entry custom angle: type a value and press Enter to apply.
    // In degrees; the box shows the check of the shared number field.
    let custom_field = crate::ui::style::panel_look::number_checked(
        text_input(t!("Custom…").as_ref(), custom)
            .on_input(|v0| Message::PolarCustom(PolarCustomMsg::Input(v0)))
            .on_submit(Message::PolarCustom(PolarCustomMsg::SubmitPolarCustom))
            .size(11)
            .padding([2, 6])
            .width(Length::Fixed(58.0)),
        custom,
        crate::entities::entry::EntryKind::Angle,
        text_input::default,
    );
    let custom_row = container(
        row![custom_field, text("°").size(11),]
            .spacing(4)
            .align_y(iced::Center),
    )
    .padding([5, 10]);
    entries.push(Entry::stay(custom_row));
    entries.push(Entry::close(crate::ui::kit::menu::entry(
        crate::ui::kit::menu::Item::new(
            t!("Tracking Settings..."),
            Message::Drafting(DraftingMsg::OpenDraftingSettings(
                crate::ui::window::drafting_settings::DraftingSettingsTab::PolarTracking,
            )),
        ),
    )));
    entries
}

fn angle_row<'a>(deg: f32, active: bool) -> Element<'a, Message> {
    let check = crate::ui::icons::themed_check_cell(active);

    let lbl = text(angle_label(deg)).size(11);

    let content = row![check, lbl].spacing(6).align_y(iced::Center);

    button(content)
        .on_press(Message::StatusBar(StatusBarMsg::SetPolarAngle(deg)))
        .style(button::subtle)
        .width(Fill)
        .padding([4, 10])
        .into()
}
