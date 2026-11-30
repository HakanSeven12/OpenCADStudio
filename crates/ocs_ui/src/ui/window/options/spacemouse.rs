use crate::ui::message::Message;
use crate::input::spacemouse::{NavigationMode, Preferences, Status};
use iced::widget::{Space, button, checkbox, column, container, pick_list, row, slider, text};
use iced::{Element, Fill};
use crate::ui::messages::SpaceMouseMsg;

pub const ICON: &[u8] = include_bytes!("../../../../../../assets/icons/ui/spacemouse.svg");

const LINUX_NOTE: &str = "Push to pan, lift or press to zoom; in 3D navigation tilt to pitch and twist to turn about the pivot. Button 1 fits the view, button 2 returns to the top view. Axis sensitivity and inversion are set in spacenavd (spnavcfg or /etc/spnavrc).";

pub fn view(
    preferences: Preferences,
    status: Status,
    paused: bool,
    details: bool,
) -> Element<'static, Message> {
    let supported = cfg!(any(windows, target_os = "linux"));
    // Linux has no driver UI: the app maps every axis and the buttons itself.
    let linux = cfg!(target_os = "linux");
    let mut enabled = checkbox(preferences.enabled).size(15);
    if supported {
        enabled = enabled.on_toggle(|v0| Message::SpaceMouse(SpaceMouseMsg::Enabled(v0)));
    }
    let mode = pick_list(Some(preferences.mode), NavigationMode::ALL, |mode| {
        crate::t!(mode.label()).into_owned()
    })
    .width(220);
    let mode = if supported {
        mode.on_select(|v0| Message::SpaceMouse(SpaceMouseMsg::Mode(v0)))
    } else {
        mode
    };
    let status_text = if !preferences.enabled {
        crate::t!("Disabled").into_owned()
    } else if paused {
        crate::t!("Paused").into_owned()
    } else {
        crate::t!(status.label()).into_owned()
    };
    let mut content = column![
        row![
            crate::ui::icons::themed(ICON, 22.),
            text(crate::t!("SpaceMouse")).size(15)
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![enabled, text(crate::t!("Enable SpaceMouse")).size(12)]
            .spacing(8)
            .align_y(iced::Center),
        row![
            text(crate::t!("Status")).size(12).width(150),
            text(status_text).size(12)
        ]
        .spacing(10),
        row![text(crate::t!("Navigation")).size(12).width(150), mode]
            .spacing(10)
            .align_y(iced::Center),
        text(crate::t!(preferences.mode.description()).into_owned())
            .size(11)
            .width(Fill),
    ]
    .spacing(12);
    if (preferences.mode != NavigationMode::Full3D || linux) && supported {
        content = content.push(
            row![
                checkbox(preferences.pan_reversed)
                    .size(15)
                    .on_toggle(|v0| Message::SpaceMouse(SpaceMouseMsg::PanReversed(v0))),
                text(crate::t!("Reverse pan direction")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
        content = content.push(
            row![
                text(crate::t!("Pan speed")).size(12).width(150),
                slider(
                    10..=300,
                    preferences.pan_speed.clamp(10, 300),
                    |v0| Message::SpaceMouse(SpaceMouseMsg::PanSpeed(v0))
                )
                .step(10)
                .width(160),
                text(format!("{}%", preferences.pan_speed.clamp(10, 300))).size(11),
            ]
            .spacing(10)
            .align_y(iced::Center),
        );
    }
    if paused {
        content = content.push(
            button(text(crate::t!("Resume SpaceMouse")).size(11))
                .on_press(Message::SpaceMouse(SpaceMouseMsg::Pause))
                .style(button::secondary),
        );
    }
    content = content.push(
        button(
            text(crate::t!(if supported && !linux {
                "Open 3Dconnexion settings…"
            } else {
                "SpaceMouse information…"
            }))
            .size(11),
        )
        .on_press(Message::SpaceMouse(SpaceMouseMsg::DriverSettings))
        .style(button::secondary)
        .padding([5, 10]),
    );
    content = content.push(
        text(if linux {
            crate::t!(LINUX_NOTE)
        } else {
            crate::t!(
                "Configure 3D navigation, buttons, and radial menus in 3Dconnexion settings. Pan only and Pan and zoom share the push/tilt mapping and pan settings shown here."
            )
        })
        .size(11)
        .width(Fill),
    );
    content = content.push(
        button(
            row![
                crate::ui::icons::themed_arrow_toggle(details, 9.),
                text(crate::t!("Connection details")).size(11)
            ]
            .spacing(6),
        )
        .on_press(Message::SpaceMouse(SpaceMouseMsg::Details))
        .style(button::text),
    );
    if details {
        let detail = match status {
            Status::Unavailable(reason) => reason,
            Status::Unsupported => "This version supports SpaceMouse through 3DxWare on Windows and spacenavd on Linux. Other platforms do not yet have a device adapter.".into(),
            Status::Disconnected if linux => "spacenavd closed the connection. Open CAD Studio reconnects automatically.".into(),
            _ if linux => "Uses the spacenavd daemon. Navigation pauses while a dialog is open. Your selected navigation mode is saved across drawings and sessions.".into(),
            Status::Disconnected => "3DxWare is running. Connect a SpaceMouse; Open CAD Studio reconnects automatically.".into(),
            _ => "Uses the installed 3DxWare driver. Navigation pauses while a dialog is open. Your selected navigation mode is saved across drawings and sessions.".into(),
        };
        content = content.push(text(crate::t!(&detail).into_owned()).size(11).width(Fill));
    }
    container(content.push(Space::new().height(8)))
        .width(Fill)
        .into()
}
