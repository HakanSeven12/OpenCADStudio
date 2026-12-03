//! The user's commands in Customize User Interface: their list, and the
//! fields of the picked one. A change shows on its buttons at once; a name
//! takes effect once it can be used.

use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button};
use crate::ui::style::{chrome, kit_metrics as km};
use crate::ui::user_commands::{self, UserCommand};
use iced::widget::{button, column, container, row, text, text_editor, text_input, Space};
use iced::{Background, Border, Element, Length, Theme};

use super::ribbon_customize::{empty_note, tool, well, Msg as WindowMsg};

#[derive(Debug, Clone, Default)]
pub struct State {
    /// The commands are shown in place of the panels.
    pub shown: bool,
    pub selected: Option<usize>,
    /// The name as typed; the command keeps its own until this can be used.
    pub name: String,
    /// Why the typed name cannot be used.
    pub name_error: Option<String>,
    pub sequence: text_editor::Content,
    /// Why the last picture was not taken.
    pub picture_error: Option<String>,
}

impl State {
    /// Show `command`, the one at `index`, in the fields.
    pub fn pick(&mut self, index: usize, command: &UserCommand) {
        self.selected = Some(index);
        self.name = command.name.clone();
        self.name_error = None;
        self.sequence = text_editor::Content::with_text(&command.sequence);
        self.picture_error = None;
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Show the commands (`true`) or the panels.
    Show(bool),
    Select(usize),
    New,
    Delete,
    /// Move the picked command up (`true`) or down.
    Move(bool),
    Name(String),
    Label(String),
    Tooltip(String),
    Sequence(text_editor::Action),
    /// Pick a file for the picture.
    Browse,
    /// The file picked: its bytes, or why it could not be read. `None` when
    /// the picker was dismissed.
    Picked(Option<Result<Vec<u8>, String>>),
    /// Take the picture off.
    Clear,
    /// Close the window and run the picked command once.
    Test,
}

/// The box with the lines of the picked command.
pub const SEQUENCE_ID: &str = "user-command-sequence";

fn msg(m: Msg) -> Message {
    Message::RibbonCustomize(WindowMsg::Own(m))
}

/// As high as the buttons under the list, so that the boxes on both sides
/// end at the same height.
fn beside_toolbar<'a>() -> Element<'a, Message> {
    Space::new().height(Length::Fixed(km::TOOL_H)).into()
}

fn label<'a>(name: String) -> Element<'a, Message> {
    text(name).size(12).style(muted_style).into()
}

fn error_line<'a>(error: Option<String>) -> Element<'a, Message> {
    // Without an error it takes no room, but stays in the widget tree: the
    // field being typed in keeps the keyboard when one comes.
    let height = if error.is_some() { 16.0 } else { 0.0 };
    container(
        text(error.unwrap_or_default())
            .size(11)
            .wrapping(text::Wrapping::None)
            .style(|theme: &Theme| text::Style {
                color: Some(theme.palette().danger.base.color),
            }),
    )
    .height(Length::Fixed(height))
    .clip(true)
    .into()
}

/// The list. `taken`: for each command, what else answers to its name.
pub(super) fn list<'a>(
    state: &State,
    commands: &[UserCommand],
    taken: &[Option<String>],
) -> Element<'a, Message> {
    if commands.is_empty() {
        return empty_note(crate::tr!("user-commands", "none"));
    }
    let mut rows = column![];
    for (index, command) in commands.iter().enumerate() {
        let name = match taken.get(index) {
            Some(Some(_)) => format!("⚠ {}", command.name),
            _ => command.name.clone(),
        };
        let mut cells = Vec::new();
        if let Some(icon) = user_commands::face(&command.name)
            .and_then(|(_, art)| user_commands::element(art, km::ROW_ICON, 1.0))
        {
            cells.push((
                container(icon)
                    .center_y(Length::Fill)
                    .padding([0, 4])
                    .into(),
                Length::Fixed(km::ROW_ICON + 8.0),
            ));
        }
        cells.push((kit::text_cell(name, false), Length::Fill));
        rows = rows.push(
            kit::list_row(cells)
                .selected(state.selected == Some(index))
                .on_press(msg(Msg::Select(index)))
                .view(),
        );
    }
    kit::scroll_area(container(rows).padding(iced::Padding::ZERO.top(2.0)))
}

/// The buttons under the list.
pub(super) fn toolbar<'a>(state: &State, count: usize) -> Element<'a, Message> {
    let picked = state.selected.filter(|index| *index < count);
    let own = |m: Msg| WindowMsg::Own(m);
    row![
        Space::new().width(Length::Fill),
        tool(
            crate::ui::icons::TRI_UP,
            crate::tr!("ribbon-customize", "move-up"),
            picked
                .filter(|index| *index > 0)
                .map(|_| own(Msg::Move(true))),
        ),
        tool(
            crate::ui::icons::TRI_DOWN,
            crate::tr!("ribbon-customize", "move-down"),
            picked
                .filter(|index| index + 1 < count)
                .map(|_| own(Msg::Move(false))),
        ),
        tool(
            crate::ui::icons::TRASH,
            crate::tr!("user-commands", "delete"),
            picked.map(|_| own(Msg::Delete)),
        ),
    ]
    .spacing(2)
    .align_y(iced::Center)
    .into()
}

fn field<'a>(value: &str, hint: &str, change: fn(String) -> Msg) -> Element<'a, Message> {
    text_input(hint, value)
        .on_input(move |typed| msg(change(typed)))
        .size(12)
        .padding([4, 8])
        .into()
}

/// The picture: what a large button shows, Browse / Clear, and which file
/// is good enough.
fn picture<'a>(command: &UserCommand) -> Element<'a, Message> {
    let shown = user_commands::face(&command.name)
        .and_then(|(_, art)| user_commands::element(art, 32.0, 1.0))
        .unwrap_or_else(|| Space::new().into());
    let small_button = |name: String, m: Option<Msg>| {
        button(text(name).size(12).wrapping(text::Wrapping::None))
            .on_press_maybe(m.map(msg))
            .padding([4, 8])
            .style(button_style(false))
    };
    row![
        container(shown)
            .center(40.0)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::surface(theme))),
                border: Border {
                    color: chrome::border(theme),
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }),
        column![
            row![
                small_button(crate::tr!("user-commands", "browse"), Some(Msg::Browse)),
                small_button(
                    crate::tr!("user-commands", "clear"),
                    command.icon.is_some().then_some(Msg::Clear)
                ),
            ]
            .spacing(4),
            text(crate::tr!("user-commands", "picture-hint"))
                .size(11)
                .style(muted_style),
        ]
        .spacing(4)
        .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .width(Length::Fill)
    .into()
}

/// The fields of the picked command. `taken`: what else answers to its name.
pub(super) fn editor<'a>(
    state: &'a State,
    command: &'a UserCommand,
    taken: Option<String>,
    height: Length,
) -> Element<'a, Message> {
    let sequence = text_editor(&state.sequence)
        .on_action(|action| msg(Msg::Sequence(action)))
        .placeholder("ZOOM
E")
        .size(12)
        .padding([4, 8])
        .height(height)
        .style(|theme: &Theme, status| {
            let palette = theme.palette();
            text_editor::Style {
                background: Background::Color(chrome::surface(theme)),
                border: Border {
                    color: match status {
                        text_editor::Status::Focused { .. } => palette.primary.base.color,
                        _ => chrome::border(theme),
                    },
                    width: 1.0,
                    radius: 3.0.into(),
                },
                placeholder: crate::ui::style::readable::hint_text(theme),
                value: palette.background.base.text,
                selection: palette.primary.base.color.scale_alpha(0.5),
            }
        });
    let test: Element<'a, Message> = if taken.is_none() {
        dialog_button(crate::tr!("user-commands", "test"), msg(Msg::Test), false).into()
    } else {
        Space::new().into()
    };
    column![
        column![
            row![
                column![
                    label(crate::tr!("user-commands", "name")),
                    field(&state.name, "", Msg::Name)
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    label(crate::tr!("user-commands", "label")),
                    field(&command.label, &command.name, Msg::Label)
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(8),
            error_line(state.name_error.clone().or(taken)),
        ],
        column![
            label(crate::tr!("user-commands", "tooltip")),
            field(&command.tooltip, "", Msg::Tooltip),
        ]
        .spacing(4),
        column![label(crate::tr!("user-commands", "picture")), picture(command)].spacing(4),
        error_line(state.picture_error.clone()),
        row![
            label(crate::tr!("user-commands", "sequence")),
            Space::new().width(Length::Fill),
            test,
        ]
        .align_y(iced::Center),
        // Above the box, so it stays while the box is being filled.
        text(crate::tr!("user-commands", "sequence-help"))
            .size(11)
            .style(muted_style),
        container(sequence).id(SEQUENCE_ID),
        beside_toolbar(),
    ]
    .spacing(6)
    .width(Length::Fill)
    .into()
}

/// The right side while no command is picked.
pub(super) fn nothing_picked<'a>(height: Length) -> Element<'a, Message> {
    column![
        container(label(crate::tr!("user-commands", "sequence")))
            .height(Length::Fixed(km::TOOL_H))
            .align_y(iced::Center),
        well(empty_note(crate::tr!("user-commands", "pick")), height),
        beside_toolbar(),
    ]
    .spacing(6)
    .width(Length::Fill)
    .into()
}
