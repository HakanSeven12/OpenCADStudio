//! The surface list a Create Points > Surface command opens when Enter is
//! pressed at its surface prompt: the drawing's surfaces, one picked. Create
//! Surface from Point Cloud lists the drawing's point clouds in it.

use iced::widget::{Space, button, column, container, row, text};
use iced::{Background, Border, Element, Fill, Theme};

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt};
use crate::ui::window::pdf_dialogs::card;

/// The window's state: the surfaces and the one picked.
#[derive(Debug, Clone)]
pub struct SurfaceList {
    pub names: Vec<String>,
    pub picked: usize,
    /// Listing point clouds: their handles, by the names' order.
    pub clouds: Option<Vec<u64>>,
    /// Up and Down in the list, which does not scroll.
    pub list_keys: crate::ui::list_keys::ListKeys,
}

#[derive(Debug, Clone)]
pub enum SurfaceListMsg {
    Pick(usize),
    /// Pick the surface in the drawing instead.
    FromDrawing,
    Ok,
    Help,
    Cancel,
}

fn msg(message: SurfaceListMsg) -> Message {
    Message::SurfaceList(message)
}

pub fn view<'a>(state: &'a SurfaceList, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let badge = container(crate::ui::icons::themed_primary(crate::ui::icons::MESH, 18.0))
        .width(34)
        .height(34)
        .center_x(34)
        .center_y(34)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().primary.base.color.scale_alpha(0.13))),
            border: Border { radius: 17.0.into(), ..Default::default() },
            ..Default::default()
        });
    let clouds = state.clouds.is_some();
    let (title, line, card_title) = match clouds {
        true => (t!("Select Point Cloud"), t!("The surface takes the points of the cloud picked."), t!("Point clouds")),
        false => (t!("Select a Surface"), t!("The points take their elevation from the surface picked."), t!("Surfaces")),
    };
    let heading = row![
        badge,
        column![
            text(title).size(13).font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            }),
            text(line)
                .size(11)
                .style(muted_style),
        ]
        .spacing(3),
    ]
    .spacing(10)
    .align_y(iced::Center);
    let mut list = column![].spacing(2);
    // Measured: the cloud list has a Description column; a point cloud has
    // no description, so every row shows the column's placeholder.
    if clouds {
        list = list.push(
            row![text(t!("Name")).size(11).style(muted_style).width(Fill), text(t!("Description")).size(11).style(muted_style).width(140)]
                .spacing(8)
                .padding([0, 10]),
        );
    }
    for (k, name) in state.names.iter().enumerate() {
        let label: Element<'a, Message> = match clouds {
            true => row![
                text(name.as_str()).size(12).width(Fill).wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                text(format!("<{}>", t!("Description"))).size(12).width(140),
            ]
            .spacing(8)
            .into(),
            false => text(name.as_str()).size(12).into(),
        };
        list = list.push(
            button(label)
                .on_press(msg(SurfaceListMsg::Pick(k)))
                .style(button_style(k == state.picked))
                .padding([5, 10])
                .width(Fill),
        );
    }
    column![
        heading,
        card(card_title.into_owned(), list),
        row![
            Space::new().width(Fill),
            button(text(t!("Pick in drawing")).size(11))
                .on_press(msg(SurfaceListMsg::FromDrawing))
                .style(button_style(false))
                .padding([4, 10]),
        ],
        row![
            button(text("?").size(12))
                .on_press(msg(SurfaceListMsg::Help))
                .style(button_style(false))
                .padding([5, 11]),
            Space::new().width(Fill),
            dialog_button(
                t!("Cancel"),
                if clouds {
                    msg(SurfaceListMsg::Cancel)
                } else {
                    Message::CloseModal
                },
                false
            ),
            dialog_button_styled_opt(
                t!("OK"),
                Some(crate::ui::style::form::on_enter(msg(SurfaceListMsg::Ok))),
                button::primary
            ),
        ]
        .spacing(6)
        .align_y(iced::Center),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}
