//! The servers that drawings may use without a question (#4852).

use super::{row_button, switch, AppPrefs, OptionsMsg, Section, Setting, CONTROL_WIDTH};
use crate::ui::message::Message;
use crate::ui::style::panel_look as pl;
use iced::widget::{column, row, text, text_input, Space};
use iced::{Alignment, Fill};

pub fn section<'a>(prefs: &AppPrefs) -> Section<'a> {
    let mut list = column![text(crate::t!("Allowed servers")).size(13)].spacing(6);
    if prefs.trusted_servers.is_empty() {
        list = list.push(
            text(crate::t!(
                "None. \"Always allow\" in the question adds a server here."
            ))
            .size(12)
            .color(pl::MUTED()),
        );
    }
    for server in &prefs.trusted_servers {
        list = list.push(
            row![
                text(server.clone()).size(13).width(Fill),
                row_button(
                    crate::t!("Remove"),
                    Some(Message::Options(OptionsMsg::RemoveServer(server.clone()))),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    let add =
        crate::servers::entry(&prefs.server_input).map(|_| Message::Options(OptionsMsg::AddServer));
    list = list.push(
        row![
            text_input(r"\\server, https://example.com", &prefs.server_input)
                .style(pl::input_style)
                .size(13)
                .padding([6, 10])
                .on_input(|text| Message::Options(OptionsMsg::ServerInputChanged(text)))
                .on_submit_maybe(add.clone())
                .width(CONTROL_WIDTH),
            row_button(crate::t!("Add"), add),
            Space::new().width(Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    Section::new(
        crate::t!("Files on a Server"),
        vec![
            Setting::new(
                crate::t!("Allow all servers without a question"),
                switch(prefs.allow_all_servers)
                    .on_toggle(|on| Message::Options(OptionsMsg::AllowAllServersChanged(on))),
            )
            .desc(crate::t!(
                "Off: a drawing asks before it loads files from a server. On: any drawing can contact any server, and a file server gets your sign-in."
            )),
            Setting::block(crate::t!("Allowed servers"), list),
        ],
    )
    .restores(super::OptionsSection::Servers)
}
