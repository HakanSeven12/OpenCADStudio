//! The question whether a drawing may use the servers that its references are
//! on (#4852). The drawing is open, and these references are not loaded yet.

use crate::ui::message::Message;
use crate::ui::style::form::dialog_button_styled;
use iced::widget::{button, column, container, row, text};
use iced::{Element, Theme};

/// An answer in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerMsg {
    /// Until the app closes.
    Allow,
    /// Also kept in the settings.
    AllowAlways,
    Refuse,
}

pub fn view_window<'a>(drawing: &str, servers: &[String]) -> Element<'a, Message> {
    let muted = |theme: &Theme| text::Style {
        color: Some(theme.palette().background.weak.text),
    };
    let always = if servers.len() == 1 {
        crate::t!("Always allow this server")
    } else {
        crate::t!("Always allow these servers")
    };
    let names = servers.join(", ");
    container(
        column![
            text(crate::tf!("\"{drawing}\" refers to files on {names}. Allow?").into_owned())
                .size(14),
            text(crate::t!(
                "The files are not loaded yet. Allow only servers that you know: a server can see that you opened this drawing, and a file server also gets your sign-in."
            ))
            .size(11)
            .style(muted),
            row![
                dialog_button_styled(
                    crate::t!("Don't allow"),
                    Message::Server(ServerMsg::Refuse),
                    button::secondary,
                ),
                dialog_button_styled(
                    always,
                    Message::Server(ServerMsg::AllowAlways),
                    button::secondary,
                ),
                dialog_button_styled(
                    crate::t!("Allow"),
                    Message::Server(ServerMsg::Allow),
                    button::primary,
                ),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .width(480),
    )
    .padding([12, 16])
    .into()
}
