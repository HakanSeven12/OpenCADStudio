//! The question a drawing with a large surface asks as it opens: draw its
//! large surfaces with less detail, or keep their full detail.

use iced::widget::{Space, button, column, row, text};
use iced::{Element, Fill};

use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::button_style;

/// The window's state: the large surfaces' names and "do not ask again".
#[derive(Debug, Clone)]
pub struct SurfaceDetail {
    pub surfaces: Vec<String>,
    pub dont_ask: bool,
}

#[derive(Debug, Clone)]
pub enum SurfaceDetailMsg {
    Reduce,
    Keep,
    DontAsk(bool),
}

fn msg(message: SurfaceDetailMsg) -> Message {
    Message::SurfaceDetail(message)
}

/// One choice: a title and the line under it, the whole a button.
fn choice<'a>(title: String, line: String, m: SurfaceDetailMsg) -> Element<'a, Message> {
    button(column![text(title).size(12).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }), text(line).size(11).style(muted_style)].spacing(3))
        .on_press(msg(m))
        .style(button_style(false))
        .padding([8, 12])
        .width(Fill)
        .into()
}

pub fn view<'a>(state: &'a SurfaceDetail, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    column![
        row![
            crate::ui::icons::themed_primary(crate::ui::icons::MESH, 24.0),
            column![
                text(t!("This drawing has large surfaces")).size(13).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
                text(format!("{} {}", t!("Drawing them with less detail keeps the view quick:"), state.surfaces.join(", "))).size(11).style(muted_style),
            ]
            .spacing(4),
        ]
        .spacing(12),
        choice(t!("Draw with less detail").into_owned(), t!("Fewer contours show; their data does not change.").into_owned(), SurfaceDetailMsg::Reduce),
        choice(t!("Keep full detail").into_owned(), t!("Every contour shows, as the surface's style sets.").into_owned(), SurfaceDetailMsg::Keep),
        row![
            iced::widget::checkbox(state.dont_ask)
                .label(t!("Do not ask again"))
                .on_toggle(|on| msg(SurfaceDetailMsg::DontAsk(on)))
                .size(13)
                .text_size(11),
            Space::new().width(Fill),
        ],
    ]
    .spacing(10)
    .padding([12, 14])
    .width(sizing.width)
    .into()
}
