use crate::ui::message::Message;
use crate::scene::auto_constrain::AutoConstrainSettings;
use crate::ui::style::form::dialog_button;
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Element, Fill};

pub fn view_window<'a>(
    settings: &'a AutoConstrainSettings,
    selected_row: usize,
    distance_input: &'a str,
    angle_input: &'a str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let heading = row![
        text(crate::t!("Priority")).width(70),
        text(crate::t!("Constraint Type")).width(Fill),
        text(crate::t!("Apply")).width(60),
    ]
    .spacing(8);

    let mut list = column![heading].spacing(3);
    for (index, kind) in settings.priority.iter().copied().enumerate() {
        let enabled = settings.enabled.contains(&kind);
        let label = row![
            text(format!("{}", index + 1)).width(70),
            text(crate::t!(kind.label())).width(Fill),
            checkbox(enabled)
                .on_toggle(move |_| Message::AutoConstrain(AutoConstrainMsg::ToggleKind(kind)))
                .width(60),
        ]
        .spacing(8)
        .align_y(iced::Center);
        list = list.push(
            button(label)
                .on_press(Message::AutoConstrain(AutoConstrainMsg::SelectRow(index)))
                .style(if selected_row == index {
                    button::primary
                } else {
                    button::text
                })
                .width(Fill)
                .padding([5, 8]),
        );
    }

    let reorder = column![
        button(text(crate::t!("Move Up")))
            .on_press_maybe((selected_row > 0).then_some(Message::AutoConstrain(AutoConstrainMsg::MoveUp)))
            .width(Fill),
        button(text(crate::t!("Move Down")))
            .on_press_maybe(
                (selected_row + 1 < settings.priority.len())
                    .then_some(Message::AutoConstrain(AutoConstrainMsg::MoveDown))
            )
            .width(Fill),
        Space::new().height(8),
        button(text(crate::t!("Select All")))
            .on_press(Message::AutoConstrain(AutoConstrainMsg::SelectAll))
            .width(Fill),
        button(text(crate::t!("Clear All")))
            .on_press(Message::AutoConstrain(AutoConstrainMsg::ClearAll))
            .width(Fill),
        button(text(crate::t!("Reset")))
            .on_press(Message::AutoConstrain(AutoConstrainMsg::Reset))
            .width(Fill),
    ]
    .spacing(6)
    .width(125);

    let types = row![
        container(scrollable(list).height(260))
            .padding(6)
            .width(Fill),
        reorder
    ]
    .spacing(12);

    let conditions = column![
        checkbox(settings.tangent_must_share_point)
            .label(crate::t!(
                "Tangent objects must share an intersection point"
            ))
            .on_toggle(|_| Message::AutoConstrain(AutoConstrainMsg::ToggleTangentPoint)),
        checkbox(settings.perpendicular_must_intersect)
            .label(crate::t!(
                "Perpendicular objects must share an intersection point"
            ))
            .on_toggle(|_| Message::AutoConstrain(AutoConstrainMsg::TogglePerpendicularIntersection)),
    ]
    .spacing(8);

    let tolerances = column![
        text(crate::t!("Tolerances")).size(14),
        row![
            text(crate::t!("Distance")).width(130),
            crate::ui::style::panel_look::number_checked(
                text_input("0.05", distance_input)
                    .on_input(|v0| Message::AutoConstrain(AutoConstrainMsg::DistanceChanged(v0)))
                    .width(150),
                distance_input,
                crate::entities::entry::LENGTH,
                text_input::default,
            ),
        ]
        .align_y(iced::Center),
        row![
            text(crate::t!("Angle")).width(130),
            crate::ui::style::panel_look::number_checked(
                text_input("1", angle_input)
                    .on_input(|v0| Message::AutoConstrain(AutoConstrainMsg::AngleChanged(v0)))
                    .width(150),
                angle_input,
                crate::entities::entry::EntryKind::Angle,
                text_input::default,
            ),
            text("°"),
        ]
        .align_y(iced::Center),
    ]
    .spacing(7);

    let actions = row![
        Space::new().width(Fill),
        dialog_button(crate::t!("OK"), Message::AutoConstrain(AutoConstrainMsg::Ok), true),
        dialog_button(crate::t!("Apply"), Message::AutoConstrain(AutoConstrainMsg::Apply), false),
        dialog_button(crate::t!("Cancel"), Message::AutoConstrain(AutoConstrainMsg::Cancel), false),
    ]
    .spacing(8)
    .align_y(iced::Center);

    container(
        column![
            text(crate::t!("Auto Constrain")).size(16),
            types,
            conditions,
            tolerances,
            Space::new().height(Fill),
            actions,
        ]
        .spacing(14)
        .width(sizing.width)
        .height(sizing.height),
    )
    .padding([14, 16])
    .width(sizing.width)
    .height(sizing.height)
    .style(container::rounded_box)
    .into()
}

/// The AutoConstrain settings: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum AutoConstrainMsg {
    SelectRow(usize),
    ToggleKind(crate::scene::auto_constrain::AutoConstraintKind),
    MoveUp,
    MoveDown,
    SelectAll,
    ClearAll,
    Reset,
    ToggleTangentPoint,
    TogglePerpendicularIntersection,
    DistanceChanged(String),
    AngleChanged(String),
    Apply,
    Ok,
    Cancel,
}
