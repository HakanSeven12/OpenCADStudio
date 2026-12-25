use crate::ui::message::Message;
use crate::ui::prefs::BLOCK_DISPLAY_VARIABLES;
use crate::ui::prefs::BlockEditorPreferences;
use iced::{
    Element, Fill,
    widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input},
};

#[derive(Clone, Debug)]
pub struct State {
    pub values: Vec<String>,
    pub constraint_colors: [String; 4],
    pub error: Option<String>,
}

impl State {
    pub fn new(prefs: &BlockEditorPreferences) -> Self {
        Self {
            values: BLOCK_DISPLAY_VARIABLES
                .iter()
                .map(|(name, _)| prefs.display_variable(name).unwrap())
                .collect(),
            constraint_colors: prefs.constraint_colors.clone(),
            error: None,
        }
    }
}

pub fn view_window(state: &State) -> Element<'_, Message> {
    let mut fields = column![].spacing(12);
    for (index, ((name, label), value)) in BLOCK_DISPLAY_VARIABLES
        .iter()
        .zip(&state.values)
        .enumerate()
    {
        if matches!(
            *name,
            "BPTEXTHORIZONTAL"
                | "BDEPENDENCYHIGHLIGHT"
                | "BTMARKDISPLAY"
                | "GRIPTIPS"
                | "BACTIONBARMODE"
        ) {
            fields = fields.push(checkbox(value == "1").label(crate::t!(*label)).on_toggle(
                move |value| Message::BlockEditorSettings(BlockEditorSettingsMsg::Input(index, u8::from(value).to_string())),
            ));
        } else {
            fields = fields.push(
                row![
                    text(crate::t!(*label)).width(240),
                    text_input(name, value)
                        .on_input(move |value| Message::BlockEditorSettings(BlockEditorSettingsMsg::Input(index, value)))
                ]
                .spacing(12)
                .align_y(iced::Center),
            );
        }
    }
    for (index, label) in [
        "Unconstrained color",
        "Partially constrained color",
        "Fully constrained color",
        "Over-constrained color",
    ]
    .into_iter()
    .enumerate()
    {
        fields = fields.push(
            row![
                text(crate::t!(label)).width(240),
                text_input("1–255 or RGB:r,g,b", &state.constraint_colors[index])
                    .on_input(move |value| Message::BlockEditorSettings(BlockEditorSettingsMsg::BlockConstraintColorInput(index, value)))
            ]
            .spacing(12)
            .align_y(iced::Center),
        );
    }
    let mut body = column![scrollable(fields).height(430), text(crate::t!("Colors: BYLAYER, BYBLOCK, 1–255, or RGB:r,g,b. Constraint colors require an index or RGB value. Fonts: family, file, or primary,bigfont.")).size(12)].spacing(12);
    if let Some(error) = &state.error {
        body = body.push(text(error).style(iced::widget::text::danger));
    }
    body = body.push(
        row![
            button(text(crate::t!("Reset to Defaults")))
                .on_press(Message::BlockEditorSettings(BlockEditorSettingsMsg::Reset)),
            Space::new().width(Fill),
            button(text(crate::t!("Cancel"))).on_press(Message::CloseModal),
            button(text(crate::t!("Apply"))).on_press(crate::ui::style::form::on_enter(
                Message::BlockEditorSettings(BlockEditorSettingsMsg::Apply)
            )),
        ]
        .spacing(8),
    );
    container(body).padding(18).width(670).into()
}

/// The Block Editor Settings dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockEditorSettingsMsg {
    Input(usize, String),
    BlockConstraintColorInput(usize, String),
    ToggleBlockConstraintStatus,
    Reset,
    Apply,
}
