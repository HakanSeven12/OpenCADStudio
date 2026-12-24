//! The Keynotes palette (KEYNOTE): the drawing's keynote list, the notes
//! placed from it and the legends. `app::commands::keynotes` handles it.

use iced::widget::{checkbox, column, container, row, text_input, Space};
use iced::{Element, Fill, Length};
use ocs_session::keynotes::Keynote;

use super::named_selections::shown_rows;
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{kit_metrics as km, text as ui_text};

/// What the palette sends.
#[derive(Debug, Clone)]
pub enum KeynotesMsg {
    Search(String),
    Pick(String),
    /// Place a tag of the picked note.
    Place,
    New,
    Edit,
    EditKey(String),
    EditText(String),
    EditSubmit,
    EditCancel,
    NotUsed,
    Delete,
    Convert,
    Legend,
    Import,
    Export,
    /// The selected tags show the note's text, or its key only.
    ShowText(bool),
    Qualifier(String),
    QualifierSubmit,
    Scrolled { offset: f32, height: f32 },
    ImportPicked(Option<String>),
    ExportPicked(String, Option<std::path::PathBuf>),
}

/// The note being written: a new one, or the one under `old`.
#[derive(Debug, Clone, Default)]
pub struct Edit {
    pub old: Option<String>,
    pub key: String,
    pub text: String,
}

/// The selected tags, as the palette's last band edits them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectedTags {
    pub count: usize,
    pub with_text: bool,
    pub qualifier: String,
}

#[derive(Debug, Default)]
pub struct KeynotesPalette {
    pub show: bool,
    pub search: String,
    pub picked: Option<String>,
    pub edit: Option<Edit>,
    pub scroll: (f32, f32),
    /// The notes with the number of their tags.
    pub rows: Vec<(Keynote, usize)>,
    pub tags: SelectedTags,
    /// The drawing (tab, edit and geometry revision) the rows are of, and the
    /// selection the tags are of.
    pub rows_key: Option<(u64, u64, u64)>,
    pub tags_key: Option<(u64, u64, u64, u64)>,
}

impl KeynotesPalette {
    /// The rows the search leaves: every word of it in the key or the text.
    pub fn found(&self) -> Vec<&(Keynote, usize)> {
        let words: Vec<String> = self.search.split_whitespace().map(str::to_lowercase).collect();
        let matches = |note: &Keynote| {
            let line = format!("{} {}", note.key, note.text).to_lowercase();
            words.iter().all(|word| line.contains(word.as_str()))
        };
        self.rows.iter().filter(|(note, _)| words.is_empty() || matches(note)).collect()
    }
}

fn msg(message: KeynotesMsg) -> Message {
    Message::Keynotes(message)
}

fn tool<'a>(label: std::borrow::Cow<'_, str>, message: Option<KeynotesMsg>) -> Element<'a, Message> {
    kit::text_button(label.into_owned(), message.map(msg), false)
}

fn field<'a>(hint: &str, value: &str, send: fn(String) -> KeynotesMsg, submit: KeynotesMsg) -> Element<'a, Message> {
    text_input(hint, value)
        .on_input(move |text| msg(send(text)))
        .on_submit(msg(submit))
        .size(ui_text::UI)
        .width(Fill)
        .into()
}

fn tools<'a>(buttons: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    row(buttons).push(Space::new().width(Fill)).spacing(km::TOOL_GAP).align_y(iced::Center).into()
}

pub fn view<'a>(palette: &'a KeynotesPalette, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    use KeynotesMsg as M;
    let title_bar = crate::ui::dock::title_bar(PanelId::Keynotes, crate::t!("Keynotes").into_owned(), chrome);
    let picked = |message: M| palette.picked.is_some().then_some(message);
    let some = |message: M| (!palette.rows.is_empty()).then_some(message);
    let mut body = column![kit::band(
        column![
            tools(vec![
                tool(crate::t!("Place"), picked(M::Place)),
                tool(crate::t!("New"), Some(M::New)),
                tool(crate::t!("Edit"), picked(M::Edit)),
                tool(crate::t!("Not used"), picked(M::NotUsed)),
                tool(crate::t!("Delete"), picked(M::Delete)),
            ]),
            tools(vec![
                tool(crate::t!("Legend"), some(M::Legend)),
                tool(crate::t!("Convert Leaders"), Some(M::Convert)),
                tool(crate::t!("Import"), Some(M::Import)),
                tool(crate::t!("Export"), some(M::Export)),
            ]),
            kit::search_field(crate::t!("Search").as_ref(), &palette.search, |text| msg(M::Search(text))),
        ]
        .spacing(km::TOOL_GAP)
    )];
    if let Some(edit) = &palette.edit {
        body = body.push(kit::band(
            column![
                field(crate::t!("Key").as_ref(), &edit.key, M::EditKey, M::EditSubmit),
                field(crate::t!("Text").as_ref(), &edit.text, M::EditText, M::EditSubmit),
                tools(vec![
                    kit::text_button(crate::t!("Save").into_owned(), Some(msg(M::EditSubmit)), true),
                    tool(crate::t!("Cancel"), Some(M::EditCancel)),
                ]),
            ]
            .spacing(km::TOOL_GAP),
        ));
    }
    if palette.rows.is_empty() {
        body = body.push(kit::empty_state(crate::t!("No keynotes. Click New, or import a list.")));
    } else {
        let list = kit::scroll_area_reporting(list_view(palette), |viewport| {
            msg(M::Scrolled { offset: viewport.absolute_offset().y, height: viewport.bounds().height })
        });
        body = body.push(container(list).height(Fill));
    }
    if palette.tags.count > 0 {
        body = body.push(kit::band(
            column![
                checkbox(palette.tags.with_text)
                    .label(crate::t!("Show text").into_owned())
                    .on_toggle(|on| msg(M::ShowText(on)))
                    .size(13)
                    .text_size(11),
                field(crate::t!("Qualifier").as_ref(), &palette.tags.qualifier, M::Qualifier, M::QualifierSubmit),
            ]
            .spacing(km::TOOL_GAP),
        ));
    }
    kit::palette(title_bar, body, width)
}

/// The notes in view, with spacers for those above and below.
fn list_view(palette: &KeynotesPalette) -> Element<'_, Message> {
    let found = palette.found();
    let (offset, height) = palette.scroll;
    let shown = shown_rows(found.len(), offset, height);
    let mut list = column![Space::new().height(shown.start as f32 * km::ROW_H)];
    for (note, tags) in &found[shown.clone()] {
        let picked = palette.picked.as_ref().is_some_and(|key| key.eq_ignore_ascii_case(&note.key));
        let text = if note.not_used { crate::t!("Not used").into_owned() } else { note.text.clone() };
        let count = if *tags > 0 { tags.to_string() } else { String::new() };
        list = list.push(
            kit::list_row(vec![
                (kit::name_text(note.key.clone()), Length::FillPortion(2)),
                (kit::value_text(text, note.not_used), Length::FillPortion(5)),
                (kit::value_text(count, true), Length::Fixed(32.0)),
            ])
            .selected(picked)
            .on_press(msg(KeynotesMsg::Pick(note.key.clone())))
            .on_double_click(msg(KeynotesMsg::Place))
            .view(),
        );
    }
    list.push(Space::new().height((found.len() - shown.end) as f32 * km::ROW_H)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_words_in_the_key_and_the_text() {
        let row = |key: &str, text: &str| (Keynote { key: key.into(), text: text.into(), not_used: false }, 0);
        let mut palette = KeynotesPalette {
            rows: vec![row("09 29 00.A", "Gypsum board"), row("09 22 16", "Metal stud")],
            ..Default::default()
        };
        assert_eq!(palette.found().len(), 2);
        palette.search = "09 BOARD".into();
        assert_eq!(palette.found().iter().map(|(note, _)| note.key.as_str()).collect::<Vec<_>>(), ["09 29 00.A"]);
    }
}
