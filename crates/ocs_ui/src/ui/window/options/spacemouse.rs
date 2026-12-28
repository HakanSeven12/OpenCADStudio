use crate::input::spacemouse::{NavigationMode, Preferences, Status};
use crate::ui::message::Message;
use crate::ui::messages::SpaceMouseMsg;
use crate::ui::style::settings::{
    row_button, slider_value, switch, value_text, Section, Setting, CONTROL_WIDTH,
};
use iced::widget::{button, column, row, text};
use iced::Fill;

pub const ICON: &[u8] = include_bytes!("../../../../../../assets/icons/ui/spacemouse.svg");

const LINUX_NOTE: &str = "Push to pan, lift or press to zoom; in 3D tilt to pitch and twist to turn about the pivot. Button 1 fits the view, button 2 returns to the top view. Axis sensitivity and inversion are set in spacenavd (spnavcfg or /etc/spnavrc).";

/// The SpaceMouse settings as a section of User Preferences.
pub fn view(
    preferences: Preferences,
    status: Status,
    paused: bool,
    details: bool,
    plan_locked: bool,
) -> Vec<Section<'static>> {
    let supported = cfg!(any(windows, target_os = "linux", target_os = "macos"));
    // Linux has no driver UI: the app maps every axis and the buttons itself.
    let linux = cfg!(target_os = "linux");
    let mut enabled = switch(preferences.enabled);
    if supported {
        enabled = enabled.on_toggle(|v0| Message::SpaceMouse(SpaceMouseMsg::Enabled(v0)));
    }
    let shown = if plan_locked {
        NavigationMode::TwoD
    } else {
        preferences.mode
    };
    let mode = crate::ui::dropdown_list::pick_list(Some(shown), NavigationMode::ALL, |mode| {
        crate::t!(mode.label()).into_owned()
    })
    .style(crate::ui::style::panel_look::choice_style)
    .menu_style(crate::ui::style::panel_look::choice_menu)
    .text_size(crate::ui::style::panel_look::CHOICE_TEXT)
    .padding(crate::ui::style::panel_look::CHOICE_PADDING)
    .width(CONTROL_WIDTH);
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
    let mut rows = vec![
        Setting::new(crate::t!("Enable SpaceMouse"), enabled),
        Setting::new(crate::t!("Status"), value_text(status_text)),
        Setting::new(crate::t!("Navigation"), mode).desc(if plan_locked {
            crate::t!("The 2D lock is on. Pick 3D to turn it off.").into_owned()
        } else {
            crate::t!(shown.description()).into_owned()
        }),
    ];
    if supported {
        rows.push(Setting::new(
            crate::t!("Zoom with lift and press in 2D"),
            switch(preferences.zoom).on_toggle(|v0| Message::SpaceMouse(SpaceMouseMsg::Zoom(v0))),
        ));
        rows.push(Setting::new(
            crate::t!("Reverse pan direction"),
            switch(preferences.pan_reversed)
                .on_toggle(|v0| Message::SpaceMouse(SpaceMouseMsg::PanReversed(v0))),
        ));
        rows.push(Setting::new(
            crate::t!("Pan speed"),
            slider_value(
                iced::widget::slider(10..=300, preferences.pan_speed.clamp(10, 300), |v0| {
                    Message::SpaceMouse(SpaceMouseMsg::PanSpeed(v0))
                }).style(crate::ui::style::panel_look::slider_style)
                .step(10),
                format!("{}%", preferences.pan_speed.clamp(10, 300)),
            ),
        ));
    }
    if paused {
        rows.push(Setting::new(
            crate::t!("Paused"),
            row_button(
                crate::t!("Resume SpaceMouse"),
                Some(Message::SpaceMouse(SpaceMouseMsg::Pause)),
            ),
        ));
    }
    rows.push(
        Setting::new(
            crate::t!("Driver"),
            row_button(
                crate::t!(if supported && !linux {
                    "Open 3Dconnexion settings…"
                } else {
                    "SpaceMouse information…"
                }),
                Some(Message::SpaceMouse(SpaceMouseMsg::DriverSettings)),
            ),
        )
        .desc(if linux {
            crate::t!(LINUX_NOTE)
        } else {
            crate::t!(
                "Configure 3D navigation, buttons, and radial menus in 3Dconnexion settings. The pan and zoom settings shown here apply while the cap is in 2D."
            )
        }),
    );
    use crate::ui::style::panel_look as pl;
    let mut block = column![button(
        row![
            pl::ui_icon(
                if details {
                    pl::art::DOWN
                } else {
                    pl::art::CHEVRON_RIGHT
                },
                12.0,
                pl::MUTED()
            ),
            text(crate::t!("Connection details")).size(12).color(pl::MUTED())
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .padding([4, 6])
    .on_press(Message::SpaceMouse(SpaceMouseMsg::Details))
    .style(pl::plain),]
    .spacing(6);
    if details {
        let detail = match status {
            Status::Unavailable(reason) => reason,
            Status::Unsupported => "This version supports SpaceMouse through 3DxWare on Windows and spacenavd on Linux. Other platforms do not yet have a device adapter.".into(),
            Status::Disconnected if linux => "spacenavd closed the connection. Open CAD Studio reconnects automatically.".into(),
            _ if linux => "Uses the spacenavd daemon. Navigation pauses while a dialog is open. Your selected navigation mode is saved across drawings and sessions.".into(),
            Status::Disconnected => "3DxWare is running. Connect a SpaceMouse; Open CAD Studio reconnects automatically.".into(),
            _ => "Uses the installed 3DxWare driver. Navigation pauses while a dialog is open. Your selected navigation mode is saved across drawings and sessions.".into(),
        };
        block = block.push(text(crate::t!(&detail).into_owned()).size(11).width(Fill));
    }
    rows.push(Setting::block(crate::t!("Connection details"), block));
    vec![Section::new(crate::t!("SpaceMouse"), rows)
        .restores(super::OptionsSection::SpaceMouse)]
}
