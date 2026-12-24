use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;
use document::{Document, Handle};
use iced::{
    Element, Fill,
    widget::{Space, button, checkbox, column, container, row, scrollable, text},
};
use crate::ui::messages::BlockCycleMsg;

pub struct Row {
    pub handle: Handle,
    pub name: String,
    pub parameter_type: String,
    pub location: String,
    pub enabled: bool,
}

pub struct State {
    pub document: u64,
    pub definition: Handle,
    pub expected: Vec<(Handle, document::objects::ObjectType)>,
    pub rows: Vec<Row>,
    pub error: Option<String>,
    pub selected: Option<usize>,
    /// Up and Down in the grip list.
    pub list_keys: ListKeys,
}

/// The id of the grip list, to scroll it to the row an arrow key reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("block-cycle-list")
}

impl State {
    pub fn new(
        document: u64,
        definition: Handle,
        doc: &Document,
    ) -> Result<Self, &'static str> {
        let grips = crate::scene::block_grips::grips(doc, definition)?;
        let expected = grips
            .iter()
            .map(|g| (g.handle, doc.objects[&g.handle].clone()))
            .collect();
        let rows = grips
            .into_iter()
            .map(|g| Row {
                handle: g.handle,
                enabled: g.enabled,
                name: g.name,
                parameter_type: crate::t!(g.parameter_type).into_owned(),
                location: g.location,
            })
            .collect();
        Ok(Self {
            document,
            definition,
            expected,
            rows,
            error: None,
            selected: None,
            list_keys: ListKeys::default(),
        })
    }
}

pub fn view_window(state: &State) -> Element<'_, Message> {
    let header = row![
        text(crate::t!("Cycling")).width(70),
        text(crate::t!("Parameter name")).width(180),
        text(crate::t!("Type")).width(145),
        text(crate::t!("Location")).width(180),
    ]
    .spacing(8)
    .padding(6);
    let mut rows = column![header].spacing(2);
    for (index, grip) in state.rows.iter().enumerate() {
        let cells = row![
            checkbox(grip.enabled)
                .on_toggle(move |enabled| Message::BlockCycle(BlockCycleMsg::Enable(index, enabled)))
                .width(70),
            text(&grip.name).width(180),
            text(&grip.parameter_type).width(145),
            text(&grip.location).width(180),
        ]
        .spacing(8)
        .align_y(iced::Center);
        rows = rows.push(
            button(cells)
                .on_press(Message::BlockCycle(BlockCycleMsg::Select(index)))
                .padding(6)
                .style(if state.selected == Some(index) {
                    button::primary
                } else {
                    button::text
                }),
        );
    }
    let mut up = button(text(crate::t!("Move Up"))).width(Fill);
    let mut down = button(text(crate::t!("Move Down"))).width(Fill);
    let mut cycling = button(text(crate::t!("Cycling"))).width(Fill);
    if let Some(index) = state.selected.filter(|index| *index < state.rows.len()) {
        if index > 0 {
            up = up.on_press(Message::BlockCycle(BlockCycleMsg::Move(index, true)));
        }
        if index + 1 < state.rows.len() {
            down = down.on_press(Message::BlockCycle(BlockCycleMsg::Move(index, false)));
        }
        cycling = cycling.on_press(Message::BlockCycle(BlockCycleMsg::Enable(index, !state.rows[index].enabled)));
    }
    let list = scrollable(rows)
        .id(list_id())
        .on_scroll(|viewport| {
            Message::BlockCycle(BlockCycleMsg::ListScrolled(ListView::from_viewport(
                viewport,
            )))
        })
        .direction(scrollable::Direction::Both {
            vertical: scrollable::Scrollbar::default(),
            horizontal: scrollable::Scrollbar::default(),
        })
        .height(300)
        .width(Fill);
    let mut content = column![
        text(crate::t!("Grip cycling list")),
        row![
            container(list).style(container::bordered_box).width(Fill),
            column![up, down, cycling].spacing(6).width(115),
        ]
        .spacing(12),
    ]
    .spacing(8);
    if let Some(error) = &state.error {
        content = content.push(text(error).style(iced::widget::text::danger));
    }
    content = content.push(
        row![
            Space::new().width(Fill),
            button(text(crate::t!("Cancel"))).on_press(Message::CloseModal),
            button(text(crate::t!("Apply"))).on_press(crate::ui::style::form::on_enter(
                Message::BlockCycle(BlockCycleMsg::Apply)
            )),
        ]
        .spacing(8),
    );
    container(content).padding(18).width(820).into()
}
