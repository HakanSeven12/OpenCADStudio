//! The window that keeps the title blocks of the drawing up to date
//! (TITLEBLOCKMANAGE): shared values, the values of each sheet, revisions and
//! the scale each sheet shows.

use std::collections::{BTreeMap, BTreeSet};

use document::Handle;
use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Element, Fill, Length};
use ocs_model::title_block::block::same;
use ocs_model::title_block::change::revisions_full;
use ocs_model::title_block::layout::Layout;
use ocs_model::title_block::{Source, REVISION_COLUMNS};

use super::{check, danger, field, input, list, muted, Drawing};
use crate::scene::title_block::TitleSheet;
use crate::ui::message::Message;
use crate::ui::modal::ModalSizing;
use crate::ui::style::form;
use crate::ui::style::panel_look as pl;
use crate::{t, tf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Shared,
    Sheets,
    Revisions,
}

#[derive(Clone, Debug)]
pub enum TitleSheetsMsg {
    Page(Page),
    Shared(String, String),
    Value(Handle, String, String),
    Revision(usize, String),
    Pick(Handle, bool),
    PickAll(bool),
    /// Writes the shared values and those of the sheets.
    Save,
    AddRevision,
    /// Makes the sheets show the scale of their viewports.
    CorrectScales,
    /// Opens the wizard for this block.
    Edit(String),
}

/// Shared values and values of sheets to write.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValuesRequest {
    pub shared: Vec<(String, String)>,
    pub sheets: Vec<(Handle, Vec<(String, String)>)>,
}

pub struct State {
    drawing: Drawing,
    parts: BTreeMap<String, Layout>,
    page: Page,
    shared: BTreeMap<String, String>,
    values: BTreeMap<(Handle, String), String>,
    pub revision: [String; 4],
    pub picked: BTreeSet<Handle>,
    /// What the last action did, or why it did nothing.
    pub notice: Option<Result<String, String>>,
}

impl State {
    pub fn new(drawing: Drawing) -> Self {
        let mut state = Self {
            parts: BTreeMap::new(),
            page: Page::Shared,
            shared: BTreeMap::new(),
            values: BTreeMap::new(),
            revision: Default::default(),
            picked: drawing.sheets.iter().map(|sheet| sheet.insert).collect(),
            notice: None,
            drawing: Drawing::default(),
        };
        state.set_drawing(drawing);
        state
    }

    /// Takes the drawing as it is after a change. What was typed is in it.
    pub fn set_drawing(&mut self, drawing: Drawing) {
        self.parts = drawing
            .blocks
            .iter()
            .filter_map(|block| Some((block.name.to_uppercase(), drawing.parts(&block.name)?)))
            .collect();
        self.drawing = drawing;
    }

    /// Forgets what was typed, once it is written.
    pub fn saved(&mut self) {
        self.shared.clear();
        self.values.clear();
    }

    pub fn sheets(&self) -> &[TitleSheet] {
        &self.drawing.sheets
    }

    fn parts(&self, sheet: &TitleSheet) -> Option<&Layout> {
        self.parts.get(&sheet.block.to_uppercase())
    }

    pub fn edit(&mut self, message: TitleSheetsMsg) {
        use TitleSheetsMsg as M;
        self.notice = None;
        match message {
            M::Page(page) => self.page = page,
            M::Shared(property, value) => {
                self.shared.insert(property, value);
            }
            M::Value(insert, tag, value) => {
                self.values.insert((insert, tag), value);
            }
            M::Revision(column, value) => {
                if let Some(own) = self.revision.get_mut(column) {
                    *own = value;
                }
            }
            M::Pick(insert, on) => {
                if on {
                    self.picked.insert(insert);
                } else {
                    self.picked.remove(&insert);
                }
            }
            M::PickAll(on) => {
                self.picked = match on {
                    true => self.drawing.sheets.iter().map(|own| own.insert).collect(),
                    false => BTreeSet::new(),
                };
            }
            M::Save | M::AddRevision | M::CorrectScales | M::Edit(_) => {}
        }
    }

    /// The shared values by property: what to ask for and the value.
    pub fn shared(&self) -> Vec<(String, String, String)> {
        let mut rows: Vec<(String, String, String)> = Vec::new();
        for value in self.parts.values().flat_map(|parts| &parts.values) {
            let Source::Shared(property) = &value.source else {
                continue;
            };
            if rows.iter().any(|(own, ..)| same(own, property)) {
                continue;
            }
            let typed = self.shared.get(property).cloned();
            let now = typed.unwrap_or_else(|| self.drawing.property(property).to_string());
            rows.push((property.clone(), value.prompt.clone(), now));
        }
        rows
    }

    /// The columns of the table: the tag and what it asks for.
    fn columns(&self) -> Vec<(String, String)> {
        let mut columns: Vec<(String, String)> = Vec::new();
        let used = self
            .drawing
            .sheets
            .iter()
            .filter_map(|sheet| self.parts(sheet));
        for value in used.flat_map(|parts| &parts.values) {
            let tag = value.tag.to_uppercase();
            let typed = value.source.is_typed() && !value.revision;
            if typed && !columns.iter().any(|(own, _)| *own == tag) {
                columns.push((tag, value.prompt.clone()));
            }
        }
        columns
    }

    fn value(&self, sheet: &TitleSheet, tag: &str) -> Option<String> {
        let parts = self.parts(sheet)?;
        let typed = parts
            .values
            .iter()
            .any(|value| value.source.is_typed() && value.tag.eq_ignore_ascii_case(tag));
        typed.then(|| {
            let own = self.values.get(&(sheet.insert, tag.to_string()));
            own.or_else(|| sheet.values.get(tag))
                .cloned()
                .unwrap_or_default()
        })
    }

    /// What was typed and is not in the drawing.
    pub fn values_request(&self) -> ValuesRequest {
        let mut sheets: BTreeMap<Handle, Vec<(String, String)>> = BTreeMap::new();
        for ((insert, tag), value) in &self.values {
            let sheet = self.drawing.sheets.iter().find(|own| own.insert == *insert);
            if sheet.is_some_and(|sheet| sheet.values.get(tag) != Some(value)) {
                let own = sheets.entry(*insert).or_default();
                own.push((tag.clone(), value.clone()));
            }
        }
        ValuesRequest {
            shared: self
                .shared
                .iter()
                .filter(|(property, value)| self.drawing.property(property) != *value)
                .map(|(property, value)| (property.clone(), value.clone()))
                .collect(),
            sheets: sheets.into_iter().collect(),
        }
    }

    /// Whether something typed is not in the drawing yet.
    pub fn unsaved(&self) -> bool {
        self.values_request() != ValuesRequest::default()
    }

    /// The sheets that show a wrong scale, with the one they show.
    pub fn wrong_scales(&self) -> Vec<(&TitleSheet, &str)> {
        self.drawing
            .sheets
            .iter()
            .filter_map(|sheet| Some((sheet, sheet.wrong_scale(self.parts(sheet)?)?)))
            .collect()
    }

    fn rows_of(&self, sheet: &TitleSheet) -> u8 {
        let block = self.drawing.block(&sheet.block);
        block.map_or(0, |block| block.design.revision_rows())
    }

    /// The picked sheets that have a table of revisions.
    pub fn revised(&self) -> Vec<Handle> {
        self.drawing
            .sheets
            .iter()
            .filter(|sheet| self.picked.contains(&sheet.insert) && self.rows_of(sheet) > 0)
            .map(|sheet| sheet.insert)
            .collect()
    }

    /// The picked sheets whose oldest revision goes.
    pub fn full(&self) -> Vec<&str> {
        self.drawing
            .sheets
            .iter()
            .filter(|sheet| {
                self.picked.contains(&sheet.insert)
                    && revisions_full(&sheet.values, self.rows_of(sheet))
            })
            .map(|sheet| sheet.layout.as_str())
            .collect()
    }

    fn can_revise(&self) -> bool {
        self.revision.iter().any(|text| !text.trim().is_empty()) && !self.revised().is_empty()
    }
}

fn msg(message: TitleSheetsMsg) -> Message {
    Message::TitleSheets(message)
}

fn note<'a>(words: impl Into<String>) -> Element<'a, Message> {
    text(words.into()).size(11).style(muted).into()
}

fn shared_page(state: &State) -> Element<'_, Message> {
    let mut page = column![note(t!("A change shows on every sheet."))].spacing(8);
    for (property, prompt, value) in state.shared() {
        page = page.push(field(
            prompt,
            input(&value, move |value| {
                msg(TitleSheetsMsg::Shared(property.clone(), value))
            }),
        ));
    }
    scrollable(container(page).padding([0, 8]).width(Fill))
        .height(Fill)
        .into()
}

fn sheets_page(state: &State) -> Element<'_, Message> {
    const CELL: f32 = 130.0;
    let head = |words: String| text(words).size(11).style(muted).width(Length::Fixed(CELL));
    let columns = state.columns();
    let mut heads = row![head(t!("Sheet").into_owned())].spacing(6);
    for (_, prompt) in &columns {
        heads = heads.push(head(prompt.clone()));
    }
    heads = heads.push(head(t!("Scale").into_owned()));
    let mut table = column![heads].spacing(6);
    let wrong = state.wrong_scales();
    for sheet in state.sheets() {
        let mut cells = row![text(sheet.layout.clone())
            .size(12)
            .width(Length::Fixed(CELL))]
        .spacing(6)
        .align_y(iced::Center);
        for (tag, _) in &columns {
            cells = cells.push(match state.value(sheet, tag) {
                Some(value) => {
                    let (insert, tag) = (sheet.insert, tag.clone());
                    Element::from(
                        input(&value, move |value| {
                            msg(TitleSheetsMsg::Value(insert, tag.clone(), value))
                        })
                        .width(Length::Fixed(CELL)),
                    )
                }
                None => Space::new().width(Length::Fixed(CELL)).into(),
            });
        }
        let bad = wrong.iter().find(|(own, _)| own.insert == sheet.insert);
        cells = cells.push(match (bad, &sheet.scale) {
            (Some((_, shown)), Some(right)) => text(tf!("Shows {}, is {}", shown, right))
                .size(12)
                .style(danger)
                .width(Length::Fixed(CELL * 1.5)),
            (_, scale) => text(scale.clone().unwrap_or_default())
                .size(12)
                .width(Length::Fixed(CELL * 1.5)),
        });
        table = table.push(cells);
    }
    let both = scrollable::Direction::Both {
        vertical: scrollable::Scrollbar::default(),
        horizontal: scrollable::Scrollbar::default(),
    };
    let mut page = column![scrollable(container(table).padding(iced::Padding {
        right: 14.0,
        bottom: 14.0,
        ..iced::Padding::ZERO
    }))
    .direction(both)
    .width(Fill)
    .height(Fill)]
    .spacing(8);
    if !wrong.is_empty() {
        page = page.push(
            row![
                text(tf!("Sheets with a wrong scale: {}", wrong.len()))
                    .size(12)
                    .style(danger),
                pl::secondary_button(
                    t!("Correct the scales"),
                    Some(msg(TitleSheetsMsg::CorrectScales)),
                ),
            ]
            .spacing(10)
            .align_y(iced::Center),
        );
    }
    page.into()
}

fn revisions_page(state: &State) -> Element<'_, Message> {
    let labels = [t!("Rev"), t!("Date"), t!("Description"), t!("By")];
    let mut form = column![].spacing(8);
    for (n, label) in labels.into_iter().enumerate().take(REVISION_COLUMNS.len()) {
        form = form.push(field(
            label,
            input(&state.revision[n], move |value| {
                msg(TitleSheetsMsg::Revision(n, value))
            }),
        ));
    }
    let mut sheets = column![].spacing(6);
    for sheet in state.sheets() {
        let insert = sheet.insert;
        let has = state.rows_of(sheet) > 0;
        sheets = sheets.push(check(
            sheet.layout.clone(),
            has && state.picked.contains(&insert),
            has.then_some(move |on| msg(TitleSheetsMsg::Pick(insert, on))),
        ));
    }
    let picks = row![
        pl::secondary_button(t!("All"), Some(msg(TitleSheetsMsg::PickAll(true)))),
        pl::secondary_button(t!("None"), Some(msg(TitleSheetsMsg::PickAll(false)))),
    ]
    .spacing(8);
    let full = state.full();
    let words = if full.is_empty() {
        String::new()
    } else {
        tf!(
            "The table is full, so the oldest revision is removed: {}",
            full.join(", ")
        )
        .into_owned()
    };
    row![
        column![
            form,
            text(words).size(12).style(danger),
            pl::primary_button(
                t!("Add the revision"),
                state.can_revise().then(|| msg(TitleSheetsMsg::AddRevision)),
            ),
        ]
        .spacing(12)
        .width(Length::FillPortion(1)),
        column![
            picks,
            scrollable(container(sheets).padding([0, 8]).width(Fill)).height(Fill)
        ]
        .spacing(8)
        .width(Length::FillPortion(1)),
    ]
    .spacing(20)
    .height(Fill)
    .into()
}

pub fn view(state: &State, sizing: ModalSizing) -> Element<'_, Message> {
    let mut pages = row![].spacing(4);
    for (page, name) in [
        (Page::Shared, t!("Same on every sheet")),
        (Page::Sheets, t!("Sheets")),
        (Page::Revisions, t!("Revisions")),
    ] {
        pages = pages.push(
            container(pl::list_item(
                None,
                name.into_owned(),
                None,
                None,
                page == state.page,
                msg(TitleSheetsMsg::Page(page)),
            ))
            .width(Fill),
        );
    }
    let body = if state.sheets().is_empty() {
        container(note(t!("No sheet has a title block yet.")))
            .height(Fill)
            .into()
    } else {
        match state.page {
            Page::Shared => shared_page(state),
            Page::Sheets => sheets_page(state),
            Page::Revisions => revisions_page(state),
        }
    };
    let blocks: Vec<(String, String)> = state
        .drawing
        .blocks
        .iter()
        .map(|block| (block.name.clone(), block.name.clone()))
        .collect();
    let change = field(
        t!("Change the design of"),
        list(blocks, None, |name| msg(TitleSheetsMsg::Edit(name))),
    );
    let notice = match &state.notice {
        Some(Ok(words)) => text(words.clone()).size(12).style(muted),
        Some(Err(words)) => text(words.clone()).size(12).style(danger),
        None => text(""),
    };
    let ready = state.unsaved();
    let actions = row![
        container(notice).width(Fill),
        pl::primary_button(
            t!("Save"),
            form::on_enter_maybe(ready.then(|| msg(TitleSheetsMsg::Save))),
        ),
        pl::secondary_button(t!("Close"), Some(Message::CloseModal)),
    ]
    .spacing(8)
    .align_y(iced::Center);
    container(
        column![
            pages,
            container(body).height(Fill),
            container(change).width(Length::Fixed(380.0)),
            actions
        ]
        .spacing(12)
        .padding([16, 20]),
    )
    .width(sizing.width)
    .height(sizing.height)
    .style(pl::window)
    .into()
}
