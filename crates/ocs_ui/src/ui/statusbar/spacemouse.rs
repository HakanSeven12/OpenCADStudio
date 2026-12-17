use super::status_menu::{self, Entry};
use crate::ui::message::Message;
use crate::input::spacemouse::{NavigationMode, Preferences, Status};
use iced::widget::{button, row, text};
use iced::Element;
use crate::ui::messages::SpaceMouseMsg;

/// Whether the menu marks and enables the row of `choice`. The dot is on what
/// the device does now (`mode`). Picking 3D turns the 2D lock off, but nothing
/// turns a paper sheet.
fn row_state(choice: NavigationMode, mode: NavigationMode, sheet: bool) -> (bool, bool) {
    (choice == mode, !sheet || choice == NavigationMode::TwoD)
}

pub fn view(
    preferences: Preferences,
    status: Status,
    paused: bool,
    label: String,
    mode: NavigationMode,
    sheet: bool,
    plan_locked: bool,
) -> Element<'static, Message> {
    let root = button(
        row![
            crate::ui::icons::themed(crate::ui::window::options::spacemouse::ICON, 15.),
            text(label).size(11),
            crate::ui::icons::themed_arrow_toggle(false, 8.)
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .padding([3, 6])
    .style(button::subtle);
    use crate::ui::kit::menu::{entry, Item, Mark};
    let mut entries = vec![Entry::stay(entry(Item::Heading(format!(
        "SpaceMouse · {}",
        crate::t!(status.label())
    ))))];
    for choice in NavigationMode::ALL {
        let (marked, enabled) = row_state(choice, mode, sheet);
        entries.push(Entry::close(entry(
            Item::new(
                crate::t!(choice.label()),
                Message::SpaceMouse(SpaceMouseMsg::Mode(choice)),
            )
            .mark(Mark::Radio(marked))
            .enabled(enabled),
        )));
    }
    entries.push(Entry::close(entry(
        Item::new(
            crate::t!("Zoom with lift and press in 2D"),
            Message::SpaceMouse(SpaceMouseMsg::Zoom(!preferences.zoom)),
        )
        .mark(Mark::Check(preferences.zoom)),
    )));
    if sheet {
        entries.push(Entry::stay(entry(Item::Heading(
            crate::t!("Paper sheets keep rotation locked.").into_owned(),
        ))));
    }
    if plan_locked {
        entries.push(Entry::stay(entry(Item::Heading(
            crate::t!("The 2D lock is on. Pick 3D to turn it off.").into_owned(),
        ))));
    }
    entries.push(Entry::stay(entry(Item::Separator)));
    entries.push(Entry::close(entry(Item::new(
        crate::t!(if paused {
            "Resume SpaceMouse"
        } else {
            "Pause SpaceMouse"
        }),
        Message::SpaceMouse(SpaceMouseMsg::Pause),
    ))));
    for (label, message) in [
        ("SpaceMouse preferences…", Message::SpaceMouse(SpaceMouseMsg::Preferences)),
        ("3Dconnexion settings…", Message::SpaceMouse(SpaceMouseMsg::DriverSettings)),
    ] {
        entries.push(Entry::close(entry(Item::new(crate::t!(label), message))));
    }
    status_menu::menu_bar(root, entries, 260.)
}
