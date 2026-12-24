use crate::ui::message::Message;
use crate::scene::WireModel;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{hdivider, vsep};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Element, Fill, Length, Theme};
use crate::ui::messages::BlockEditMsg;

pub struct State {
    pub document_id: u64,
    pub name: String,
    pub existing_names: Vec<String>,
    pub preview: Vec<WireModel>,
    pub description: String,
    pub error: Option<String>,
    /// Up and Down in the block list.
    pub list_keys: crate::ui::list_keys::ListKeys,
}

impl State {
    /// The row the list shows as selected: the block the name field names.
    pub fn selected(&self) -> Option<usize> {
        let name = self.name.trim();
        self.existing_names
            .iter()
            .position(|listed| listed.eq_ignore_ascii_case(name))
    }
}

/// The id of the block list, to scroll it to the row an arrow key reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("block-edit-picker-list")
}

fn list_item_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        if selected {
            button::primary(theme, status)
        } else {
            button::subtle(theme, status)
        }
    }
}

pub fn view(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    // An empty name is a refusal the operator has to be able to ask for: with
    // the button disabled, `OK` would do nothing at all and the field would
    // look broken rather than short.
    let can_apply = state.error.is_none();

    // ── Left: Block name field and list of existing blocks ─────────────────────
    let name_input = text_input(crate::t!("Block name").as_ref(), &state.name)
        .on_input(|v0| Message::BlockEdit(BlockEditMsg::PickerName(v0)))
        .on_submit_maybe(can_apply.then_some(Message::BlockEdit(BlockEditMsg::PickerApply)))
        .style(crate::ui::style::form::field_style);

    let selected = state.selected();
    let list_items: Vec<Element<'_, Message>> = state
        .existing_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let is_sel = selected == Some(index);
            button(text(name.clone()).size(12))
                .on_press(Message::BlockEdit(BlockEditMsg::PickerSelect(name.clone())))
                .style(list_item_style(is_sel))
                .padding([4, 8])
                .width(Fill)
                .into()
        })
        .collect();

    let list = scrollable(column(list_items).spacing(2))
        .id(list_id())
        .on_scroll(|viewport| {
            Message::BlockEdit(BlockEditMsg::PickerListScrolled(
                crate::ui::list_keys::ListView::from_viewport(viewport),
            ))
        })
        .height(Fill);
    let list_scrollable = container(list)
        .style(container::bordered_box)
        .padding(2)
        .height(Fill);

    let left_col = column![
        text(crate::t!("Block to create or edit").into_owned()).size(12),
        name_input,
        list_scrollable,
    ]
    .spacing(8)
    .width(Length::Fixed(240.0))
    .height(Fill);

    // ── Right: Preview and Description ─────────────────────────────────────────
    let preview_box = column![
        text(crate::t!("Preview").into_owned()).size(12),
        container(super::block_palette::preview_canvas(&state.preview, 150.0))
            .style(container::bordered_box)
            .width(Fill)
            .height(Length::Fixed(150.0)),
    ]
    .spacing(4);

    let desc_text = if state.description.is_empty() {
        crate::t!("(No description)").into_owned()
    } else {
        state.description.clone()
    };

    let desc_box = column![
        text(crate::t!("Description").into_owned()).size(12),
        container(scrollable(text(desc_text).size(11).style(muted_style)).height(Fill))
            .style(container::bordered_box)
            .padding(6)
            .width(Fill)
            .height(Fill),
    ]
    .spacing(4)
    .height(Fill);

    let right_col = column![preview_box, desc_box]
        .spacing(8)
        .width(Fill)
        .height(Fill);

    // ── Body ───────────────────────────────────────────────────────────────────
    let body = row![left_col, vsep(sizing.height), right_col]
        .spacing(12)
        .height(Fill);

    // ── Bottom: Error message and OK / Cancel buttons ───────────────────────────
    let error_text = text(state.error.clone().unwrap_or_default())
        .size(11)
        .style(text::danger);

    let buttons = row![
        error_text,
        Space::new().width(Fill),
        button(text(crate::t!("OK").into_owned()))
            .on_press_maybe(crate::ui::style::form::on_enter_maybe(
                can_apply.then_some(Message::BlockEdit(BlockEditMsg::PickerApply)),
            ))
            .style(button::primary),
        button(text(crate::t!("Cancel").into_owned())).on_press(Message::CloseModal),
    ]
    .spacing(8)
    .align_y(iced::Center);

    container(column![body, hdivider(sizing.width), buttons].spacing(10))
        .padding(16)
        .width(sizing.width)
        .height(sizing.height)
        .into()
}
