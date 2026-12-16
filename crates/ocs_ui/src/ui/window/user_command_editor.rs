//! The user's commands in Customize User Interface: their list, and the
//! fields of the picked one. A change shows on its buttons at once; a name
//! takes effect once it can be used.

use crate::ui::message::Message;
use crate::ui::ribbon::CustomPanel;
use crate::ui::user_commands::{self, UserCommand};
use iced::widget::{column, container, row, text, text_editor, Space};
use iced::{Alignment, Element, Font, Length};

use super::cui_look as t;
use super::ribbon_customize::{side_list, List, Msg as WindowMsg};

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
    /// The search over the list: only commands whose name or label holds
    /// it are shown.
    pub filter: String,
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
    /// A copy of the picked command under a free name, picked.
    Duplicate,
    Delete,
    /// The search over the list was typed in.
    Filter(String),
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

fn error_line<'a>(error: Option<String>) -> Element<'a, Message> {
    // Without an error it takes no room, but stays in the widget tree: the
    // field being typed in keeps the keyboard when one comes.
    // It brings its own gap above it: the column it sits in has none.
    let height = if error.is_some() { 20.0 } else { 0.0 };
    container(
        text(error.unwrap_or_default())
            .size(12)
            .wrapping(text::Wrapping::None)
            .color(t::DANGER()),
    )
    .height(Length::Fixed(height))
    .padding(iced::Padding {
        top: 4.0,
        ..Default::default()
    })
    .clip(true)
    .into()
}

/// The commands the search `filter` shows, in the order of the list.
pub fn shown(commands: &[UserCommand], filter: &str) -> Vec<usize> {
    (0..commands.len())
        .filter(|&index| matches(&commands[index], filter))
        .collect()
}

/// Whether `command` shows for the search `filter`: by name or label.
fn matches(command: &UserCommand, filter: &str) -> bool {
    let filter = filter.trim().to_lowercase();
    filter.is_empty()
        || command.name.to_lowercase().contains(&filter)
        || command.label.to_lowercase().contains(&filter)
}

/// The picture of the user's command `name` at `size`, or the image mark.
fn picture_of<'a>(name: &str, size: f32) -> Element<'a, Message> {
    t::picture(user_commands::picture_of(name, size), size)
}

/// The list with "+ New" and the search over it and its buttons under it.
/// `taken`: for each command, what else answers to its name.
pub(super) fn list<'a>(
    state: &State,
    commands: &[UserCommand],
    taken: &[Option<String>],
) -> Element<'a, Message> {
    let count = commands.len();
    let picked = state.selected.filter(|index| *index < count);
    let list = shown(commands, &state.filter)
        .into_iter()
        .map(|index| (index, &commands[index]))
        .fold(column![].spacing(2), |col, (index, command)| {
            let name = match taken.get(index) {
                Some(Some(_)) => format!("⚠ {}", command.name),
                _ => command.name.clone(),
            };
            col.push(t::list_item(
                Some(picture_of(&command.name, 18.0)),
                name,
                Some(command.label.clone()),
                None,
                picked == Some(index),
                msg(Msg::Select(index)),
            ))
        });
    side_list(
        crate::tr!("ribbon-customize", "commands"),
        (crate::tr!("ribbon-customize", "new"), msg(Msg::New)),
        Some(t::search(
            &crate::tr!("user-commands", "search"),
            &state.filter,
            |typed| msg(Msg::Filter(typed)),
        )),
        (list.into(), List::MyCommands),
        vec![
            t::tool_button(
                t::art::COPY,
                crate::tr!("user-commands", "duplicate"),
                picked.map(|_| msg(Msg::Duplicate)),
                false,
            ),
            t::tool_button(
                t::art::TRASH,
                crate::tr!("ribbon-customize", "delete"),
                picked.map(|_| {
                    Message::RibbonCustomize(WindowMsg::AskDelete(
                        super::ribbon_customize::Doomed::Command,
                    ))
                }),
                true,
            ),
        ],
    )
}

/// Where the command shows: the panels that hold it.
fn on_panels(command: &UserCommand, panels: &[CustomPanel]) -> String {
    let holding: Vec<&str> = panels
        .iter()
        .filter(|panel| {
            panel
                .commands
                .iter()
                .any(|held| held.trim().eq_ignore_ascii_case(&command.name))
        })
        .map(|panel| panel.title.as_str())
        .collect();
    if holding.is_empty() {
        crate::tr!("user-commands", "no-panel")
    } else {
        crate::tr!("user-commands", "on-panels", panels = holding.join(", "))
    }
}

/// The fields of the picked command. `taken`: what else answers to its
/// name; `panels`: the user's panels, to tell which hold it.
pub(super) fn editor<'a>(
    state: &'a State,
    command: &'a UserCommand,
    taken: Option<String>,
    panels: &[CustomPanel],
) -> Element<'a, Message> {
    let picture = column![
        container(picture_of(&command.name, 40.0))
            .center_x(88)
            .center_y(88)
            .style(t::well_style),
        row![
            t::secondary_button(
                crate::tr!("user-commands", "browse"),
                Some(msg(Msg::Browse))
            ),
            t::tool_button(
                t::art::TRASH,
                crate::tr!("user-commands", "clear"),
                command.icon.is_some().then(|| msg(Msg::Clear)),
                true,
            ),
        ]
        .spacing(2)
        .align_y(Alignment::Center),
    ]
    .spacing(6)
    .align_x(Alignment::Center);
    let fields = column![
        row![
            t::field(
                crate::tr!("user-commands", "name"),
                Some(crate::tr!("user-commands", "name-help")),
                t::input("", &state.name, |typed| msg(Msg::Name(typed))),
            ),
            t::field(
                crate::tr!("user-commands", "label"),
                Some(crate::tr!("user-commands", "label-help")),
                t::input(&command.name, &command.label, |typed| msg(Msg::Label(typed))),
            ),
        ]
        .spacing(16),
        error_line(state.name_error.clone().or(taken.clone())),
        Space::new().height(Length::Fixed(10.0)),
        t::field(
            crate::tr!("user-commands", "tooltip"),
            None,
            t::input(
                &crate::tr!("user-commands", "tooltip-placeholder"),
                &command.tooltip,
                |typed| msg(Msg::Tooltip(typed)),
            ),
        ),
        Space::new().height(Length::Fixed(10.0)),
        text(on_panels(command, panels)).size(12).color(t::MUTED()),
        error_line(state.picture_error.clone()),
    ];
    let sequence = text_editor(&state.sequence)
        .on_action(|action| msg(Msg::Sequence(action)))
        .placeholder("ZOOM\nE")
        .font(Font::MONOSPACE)
        .size(13)
        .padding([8, 10])
        .height(Length::Fill)
        .style(t::editor);
    column![
        row![
            column![
                t::label_help(
                    crate::tr!("user-commands", "picture"),
                    Some(crate::tr!("user-commands", "picture-hint")),
                ),
                picture
            ]
            .spacing(4),
            fields
        ]
        .spacing(20),
        t::label_help(
            crate::tr!("user-commands", "sequence"),
            Some(crate::tr!("user-commands", "sequence-help")),
        ),
        container(sequence).id(SEQUENCE_ID).height(Length::Fill),
        row![
            Space::new().width(Length::Fill),
            t::tool_button(
                t::art::PLAY,
                crate::tr!("user-commands", "test"),
                taken.is_none().then(|| msg(Msg::Test)),
                false,
            ),
        ],
    ]
    .spacing(10)
    .into()
}

/// The right side while no command is picked.
pub(super) fn nothing_picked<'a>() -> Element<'a, Message> {
    t::empty(crate::tr!("user-commands", "pick"))
}
