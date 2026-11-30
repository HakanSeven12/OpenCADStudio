use super::status_menu::{self, Entry};
use crate::ui::message::Message;
use crate::input::spacemouse::{NavigationMode, Preferences, Status};
use iced::widget::{button, row, text};
use iced::Element;
use crate::ui::messages::SpaceMouseMsg;

pub fn view(
    preferences: Preferences,
    status: Status,
    paused: bool,
    label: String,
    sheet: bool,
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
    for mode in NavigationMode::ALL {
        entries.push(Entry::close(entry(
            Item::new(crate::t!(mode.label()), Message::SpaceMouse(SpaceMouseMsg::Mode(mode)))
                .mark(Mark::Radio(mode == preferences.mode)),
        )));
    }
    if sheet {
        entries.push(Entry::stay(entry(Item::Heading(
            crate::t!("Paper sheets keep rotation locked.").into_owned(),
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
