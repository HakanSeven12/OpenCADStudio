//! Review Note dialog: the conversation of a review note, a box for the next
//! entry, and the note's status.

use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, field_style};
use crate::ui::style::panel_look;
use iced::widget::{column, container, row, scrollable, text, text_editor, text_input, Space};
use iced::{Element, Fill, Length};

/// The note the dialog works on: one to place at a world point, or one in
/// the drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReviewNoteTarget {
    New([f64; 3]),
    Existing(document::Handle),
}

/// One entry of the conversation as the dialog shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryView {
    pub header: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub enum ReviewNoteMsg {
    Reply(text_editor::Action),
    Raw(text_editor::Action),
    Name(String),
    Commit,
    ToggleStatus,
    EditText(bool),
}

pub struct State {
    pub target: ReviewNoteTarget,
    pub entries: Vec<EntryView>,
    /// The conversation as edited in the dialog, and as the drawing has it.
    pub comment: String,
    pub saved_comment: String,
    pub status_resolved: bool,
    /// The status as the drawing has it, so a toggle back is no change.
    pub saved_resolved: bool,
    pub reply: text_editor::Content,
    /// The whole conversation as text, while "Edit text" is on.
    pub raw: Option<text_editor::Content>,
    /// The author's name, asked for when neither Options nor the computer
    /// gives one.
    pub name: Option<String>,
    pub error: Option<String>,
}

impl State {
    pub fn new(
        target: ReviewNoteTarget,
        comment: String,
        entries: Vec<EntryView>,
        resolved: bool,
        name_needed: bool,
    ) -> Self {
        Self {
            target,
            entries,
            comment: comment.clone(),
            saved_comment: comment,
            status_resolved: resolved,
            saved_resolved: resolved,
            reply: text_editor::Content::new(),
            raw: None,
            name: name_needed.then(String::new),
            error: None,
        }
    }
}

fn msg(m: ReviewNoteMsg) -> Message {
    Message::ReviewNote(m)
}

/// The entries, one block each: the header line, then the text.
pub fn entries_view(entries: &[EntryView]) -> Element<'_, Message> {
    column(entries.iter().map(|entry| {
        column![
            text(entry.header.as_str())
                .size(11)
                .color(panel_look::MUTED()),
            text(entry.body.as_str()).size(12).width(Fill),
        ]
        .spacing(2)
        .into()
    }))
    .spacing(10)
    .into()
}

pub fn view(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let existing = matches!(state.target, ReviewNoteTarget::Existing(_));
    let error: Element<'_, Message> = match &state.error {
        Some(message) => text(message.as_str()).size(12).style(text::danger).into(),
        None => Space::new().height(0).into(),
    };
    let mut body = column![].spacing(10);
    if let Some(raw) = &state.raw {
        body = body.push(
            text_editor(raw)
                .on_action(|action| msg(ReviewNoteMsg::Raw(action)))
                .size(12)
                .padding([8, 10])
                .height(Length::Fill)
                .style(panel_look::editor),
        );
    } else {
        if !state.entries.is_empty() {
            body = body.push(scrollable(entries_view(&state.entries)).height(Length::Fill));
        }
        if let Some(name) = &state.name {
            body = body
                .push(text(crate::tr!("review-note-dialog", "name-label")).size(12))
                .push(
                    text_input("", name)
                        .on_input(|value| msg(ReviewNoteMsg::Name(value)))
                        .style(field_style)
                        .size(12)
                        .width(Fill),
                );
        }
        let label = if existing {
            crate::tr!("review-note-dialog", "reply-label")
        } else {
            crate::tr!("review-note-dialog", "comment-label")
        };
        body = body.push(text(label).size(12)).push(
            text_editor(&state.reply)
                .on_action(|action| msg(ReviewNoteMsg::Reply(action)))
                .size(12)
                .padding([8, 10])
                .height(Length::Fixed(110.0))
                .style(panel_look::editor),
        );
    }

    let mut buttons = row![].spacing(8);
    if existing {
        let status = if state.status_resolved {
            crate::tr!("review-note-dialog", "reopen")
        } else {
            crate::tr!("review-note-dialog", "resolve")
        };
        let edit_text = if state.raw.is_some() {
            crate::tr!("review-note-dialog", "show-entries")
        } else {
            crate::tr!("review-note-dialog", "edit-text")
        };
        buttons = buttons
            .push(dialog_button(
                status,
                msg(ReviewNoteMsg::ToggleStatus),
                false,
            ))
            .push(dialog_button(
                edit_text,
                msg(ReviewNoteMsg::EditText(state.raw.is_none())),
                false,
            ));
    }
    buttons = buttons
        .push(Space::new().width(Fill))
        .push(dialog_button(
            match (existing, state.raw.is_some()) {
                (false, _) => crate::tr!("review-note-dialog", "ok"),
                (true, false) => crate::tr!("review-note-dialog", "reply"),
                (true, true) => crate::tr!("review-note-dialog", "save"),
            },
            msg(ReviewNoteMsg::Commit),
            true,
        ))
        .push(dialog_button(
            crate::tr!("review-note-dialog", "cancel"),
            Message::CloseModal,
            false,
        ));

    container(column![body.height(Length::Fill), error, buttons].spacing(10))
        .padding(16)
        .width(sizing.width)
        .height(sizing.height)
        .into()
}
