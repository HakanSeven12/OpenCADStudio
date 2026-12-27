//! The window that puts a title block on a sheet and fills it in
//! (TITLEBLOCKPLACE).

use std::collections::BTreeMap;

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Element, Fill, Length};
use ocs_model::title_block::block::{same, same_block};
use ocs_model::title_block::change::{carry, replaced, Change, Join, Values};
use ocs_model::title_block::layout::{layout, Layout};
use ocs_model::title_block::{Design, Source};

use super::preview::Preview;
use super::wizard::BuildRequest;
use super::{
    check, danger, field, input, list, lost_lines, muted, shared_values, value_questions, Block,
    Drawing,
};
use crate::scene::title_block::TitleSheet;
use crate::ui::message::Message;
use crate::ui::modal::ModalSizing;
use crate::ui::style::form;
use crate::ui::style::panel_look as pl;
use crate::{t, tf};

/// A title block to place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Drawing(String),
    Library(String),
}

/// What to do with a library title block when the drawing has another one of
/// its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    UseDrawing,
    /// The sheets that have the old one follow.
    Update,
    NewName,
}

#[derive(Clone, Debug)]
pub enum TitlePlaceMsg {
    Choose(Choice),
    /// A title block of the library was read.
    Loaded(String, Result<Box<Block>, String>),
    Clash(Clash),
    /// A layout of the drawing, or none for a new one.
    Layout(Option<String>),
    Name(String),
    Page(bool),
    Value(String, String),
    Shared(String, String),
    /// The value of a property that sheets had their own of.
    Join(String, String),
    AcceptLoss(bool),
    Apply,
}

/// The block a title block comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// It is in the drawing.
    Drawing(String),
    /// Goes into the drawing under this name.
    New(String, Box<Block>),
    /// Takes the place of the one of its name.
    Update(Box<BuildRequest>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaceRequest {
    pub from: Origin,
    pub layout: String,
    pub new: bool,
    pub page: bool,
    pub values: Values,
    pub shared: Vec<(String, String)>,
}

pub struct State {
    drawing: Drawing,
    choice: Option<Choice>,
    loaded: Option<Block>,
    clash: Option<Clash>,
    layout: Option<String>,
    name: String,
    page: bool,
    values: Values,
    shared: BTreeMap<String, String>,
    joined: Vec<(String, String)>,
    accept_loss: bool,
    pub error: Option<String>,
}

/// A value to fill in: its key, what to ask for and what it is now.
type Row = (String, String, String);

impl State {
    /// `block` is the one to start with, and `current` the layout on screen.
    pub fn new(drawing: Drawing, block: Option<&str>, current: &str) -> Self {
        let choice = block
            .and_then(|name| drawing.block(name))
            .or(drawing.blocks.first())
            .map(|block| Choice::Drawing(block.name.clone()));
        let names: Vec<String> = drawing
            .layouts
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        Self {
            layout: names.iter().find(|name| *name == current).cloned(),
            name: Drawing::free_name(&t!("Sheet"), &names),
            choice,
            loaded: None,
            clash: None,
            page: true,
            values: Values::new(),
            shared: BTreeMap::new(),
            joined: Vec::new(),
            accept_loss: false,
            error: None,
            drawing,
        }
    }

    pub fn edit(&mut self, message: TitlePlaceMsg) {
        use TitlePlaceMsg as M;
        self.error = None;
        // What goes is asked again for another choice.
        if matches!(message, M::Choose(_) | M::Clash(_) | M::Layout(_)) {
            self.accept_loss = false;
        }
        match message {
            M::Choose(choice) => {
                self.choice = Some(choice);
                self.loaded = None;
                self.clash = None;
            }
            M::Loaded(name, result) => {
                if self.choice != Some(Choice::Library(name)) {
                    return;
                }
                match result {
                    Ok(block) => self.loaded = Some(*block),
                    Err(error) => {
                        self.choice = None;
                        self.error = Some(error);
                    }
                }
            }
            M::Clash(clash) => self.clash = Some(clash),
            M::Layout(layout) => {
                self.layout = layout;
                // The form shows what that sheet has.
                self.values.clear();
            }
            M::Name(name) => self.name = name,
            M::Page(page) => self.page = page,
            M::Value(tag, value) => {
                self.values.insert(tag, value);
            }
            M::Shared(property, value) => {
                self.shared.insert(property, value);
            }
            M::Join(property, value) => {
                self.joined.retain(|(own, _)| *own != property);
                self.joined.push((property, value));
            }
            M::AcceptLoss(on) => self.accept_loss = on,
            M::Apply => {}
        }
    }

    /// Whether the drawing has a different block with the name of the library
    /// one.
    fn clashes(&self) -> bool {
        self.loaded
            .as_ref()
            .is_some_and(|loaded| match self.drawing.block(&loaded.name) {
                Some(own) => {
                    (&own.design.id, &own.design.edition)
                        != (&loaded.design.id, &loaded.design.edition)
                }
                None => self.drawing.is_taken(&loaded.name),
            })
    }

    /// The design that goes on the sheet.
    fn design(&self) -> Option<&Design> {
        match (&self.choice, &self.loaded) {
            (Some(Choice::Drawing(name)), _) => Some(&self.drawing.block(name)?.design),
            (Some(Choice::Library(_)), Some(loaded)) => match self.clash {
                Some(Clash::UseDrawing) => Some(&self.drawing.block(&loaded.name)?.design),
                _ => Some(&loaded.design),
            },
            _ => None,
        }
    }

    fn parts(&self) -> Option<Layout> {
        layout(self.design()?).ok()
    }

    /// The page of the chosen layout is not that of the design.
    fn other_page(&self) -> bool {
        let page = self.layout.as_ref().and_then(|name| {
            let (_, page) = self.drawing.layouts.iter().find(|(own, _)| own == name)?;
            *page
        });
        match (self.design(), page) {
            (Some(design), Some(page)) => {
                let (w, h) = design.sheet.size_mm();
                !page.abs_diff_eq(glam::DVec2::new(w, h), 0.5)
            }
            (_, None) => self.layout.is_some(),
            (None, _) => false,
        }
    }

    /// The title block that is on the layout.
    fn present(&self) -> Option<&TitleSheet> {
        let name = self.layout.as_ref()?;
        let mut sheets = self.drawing.sheets.iter();
        sheets.find(|sheet| sheet.layout == *name)
    }

    /// The title block of the drawing that the library one takes the place
    /// of, on all sheets.
    fn updated(&self) -> Option<&Block> {
        let update = self.clashes() && self.clash == Some(Clash::Update);
        self.drawing
            .block(&self.loaded.as_ref().filter(|_| update)?.name)
    }

    fn update_change(&self) -> Option<(Change, Vec<(String, Values)>)> {
        let own = self.updated()?;
        let change = replaced(&layout(&own.design).ok()?, &self.parts()?);
        Some((change, self.drawing.uses(&own.name)))
    }

    fn joins(&self) -> Vec<(Join, Option<String>)> {
        self.update_change().map_or(Vec::new(), |(change, sheets)| {
            self.drawing.chosen(&change, &sheets, &self.joined)
        })
    }

    /// The typed values that have no place in the new title block.
    fn losses(&self) -> Vec<String> {
        let update = self.update_change();
        let mut lines = update.map_or(Vec::new(), |(change, sheets)| lost_lines(&change, &sheets));
        let updated = self.updated().map(|own| own.name.as_str());
        let present = self.present().filter(|sheet| {
            // Those of an updated one are in the list.
            !updated.is_some_and(|own| same_block(own, &sheet.block))
        });
        if let (Some(sheet), Some(new)) = (present, self.parts()) {
            if let Some(old) = self.drawing.parts(&sheet.block) {
                let (_, gone) = carry(&old, &new, &sheet.values);
                lines.extend(
                    gone.into_iter()
                        .map(|(prompt, value)| format!("{}: {prompt}: {value}", sheet.layout)),
                );
            }
        }
        lines
    }

    /// The values to type: those of the drawing, and those of the sheet.
    pub fn rows(&self) -> (Vec<Row>, Vec<Row>) {
        let (mut shared, mut own): (Vec<Row>, Vec<Row>) = Default::default();
        let Some(parts) = self.parts() else {
            return (shared, own);
        };
        for value in parts.values.iter().filter(|value| !value.revision) {
            match &value.source {
                Source::Shared(property) if !shared.iter().any(|row| same(&row.0, property)) => {
                    let typed = self.shared.get(property).cloned();
                    let now = typed.unwrap_or_else(|| self.drawing.property(property).to_string());
                    shared.push((property.clone(), value.prompt.clone(), now));
                }
                Source::Sheet => {
                    let tag = value.tag.to_uppercase();
                    let typed = self.values.get(&tag);
                    let now = typed.or_else(|| self.present()?.values.get(&tag));
                    let now = now.cloned().unwrap_or_default();
                    own.push((tag, value.prompt.clone(), now));
                }
                _ => {}
            }
        }
        (shared, own)
    }

    /// What the sheet gets, by tag.
    fn shown_values(&self) -> Values {
        let (shared, own) = self.rows();
        let mut values: Values = own
            .into_iter()
            .map(|(tag, _, value)| (tag, value))
            .collect();
        for value in self.parts().iter().flat_map(|parts| &parts.values) {
            let tag = value.tag.to_uppercase();
            match &value.source {
                Source::Shared(property) => {
                    if let Some(row) = shared.iter().find(|row| same(&row.0, property)) {
                        values.insert(tag, row.2.clone());
                    }
                }
                Source::LayoutName => {
                    let name = self.layout.as_ref().unwrap_or(&self.name);
                    values.insert(tag, name.clone());
                }
                _ => {}
            }
        }
        values
    }

    pub fn request(&self) -> Result<PlaceRequest, String> {
        let from = match (&self.choice, &self.loaded) {
            (None, _) => return Err(t!("Choose a title block.").into_owned()),
            (Some(Choice::Drawing(name)), _) => Origin::Drawing(name.clone()),
            (Some(Choice::Library(_)), None) => {
                return Err(t!("The title block is being read.").into_owned());
            }
            (Some(Choice::Library(_)), Some(loaded)) => {
                let name = loaded.name.clone();
                let ours = self.drawing.block(&name).is_some();
                match (self.clashes(), self.clash) {
                    (false, _) if ours => Origin::Drawing(name),
                    (false, _) => Origin::New(name, Box::new(loaded.clone())),
                    (true, None) => {
                        return Err(t!(
                            "Choose what to do with the other title block of this name."
                        )
                        .into_owned());
                    }
                    (true, Some(Clash::NewName)) => {
                        let name = Drawing::free_name(&name, &self.drawing.block_names);
                        Origin::New(name, Box::new(loaded.clone()))
                    }
                    (true, Some(Clash::Update)) if ours => Origin::Update(Box::new(BuildRequest {
                        name,
                        design: loaded.design.clone(),
                        logo: loaded.logo.clone(),
                        change: true,
                        to_drawing: true,
                        library: None,
                        shared: shared_values(self.joins())?,
                    })),
                    (true, _) => Origin::Drawing(name),
                }
            }
        };
        if let Some(Err(error)) = self.design().map(layout) {
            return Err(error.message());
        }
        let new = self.layout.is_none();
        let name = self.layout.clone().unwrap_or(self.name.trim().to_string());
        if new {
            let bad = name.is_empty()
                || name.chars().count() > 255
                || name
                    .chars()
                    .any(|c| "<>/\\\":;?*|=`,".contains(c) || c.is_control());
            if bad {
                return Err(t!("Enter a name for the sheet.").into_owned());
            }
            let taken = |own: &str| own.to_lowercase() == name.to_lowercase();
            if taken("Model") || self.drawing.layouts.iter().any(|(own, _)| taken(own)) {
                return Err(
                    tf!("The drawing has a sheet \"{}\". Use another name.", name).into_owned(),
                );
            }
        }
        if !self.losses().is_empty() && !self.accept_loss {
            return Err(t!("Confirm that the values listed here can be removed.").into_owned());
        }
        let (shared, own) = self.rows();
        Ok(PlaceRequest {
            from,
            layout: name,
            new,
            page: self.page && self.other_page(),
            values: own
                .into_iter()
                .map(|(tag, _, value)| (tag, value))
                .collect(),
            shared: shared
                .into_iter()
                .filter(|(property, _, value)| self.drawing.property(property) != value)
                .map(|(property, _, value)| (property, value))
                .collect(),
        })
    }
}

fn msg(message: TitlePlaceMsg) -> Message {
    Message::TitlePlace(message)
}

pub fn view(state: &State, sizing: ModalSizing) -> Element<'_, Message> {
    let drawing = &state.drawing;
    let mut blocks: Vec<(Choice, String)> = drawing
        .blocks
        .iter()
        .map(|block| (Choice::Drawing(block.name.clone()), block.name.clone()))
        .collect();
    blocks.extend(drawing.files.iter().map(|file| {
        let name = tf!("Library: \"{}\"", file).into_owned();
        (Choice::Library(file.clone()), name)
    }));
    let mut choose = column![field(
        t!("Title block"),
        list(blocks, state.choice.clone(), |choice| {
            msg(TitlePlaceMsg::Choose(choice))
        }),
    )]
    .spacing(8);
    if state.clashes() {
        let ours = state
            .loaded
            .as_ref()
            .is_some_and(|loaded| drawing.block(&loaded.name).is_some());
        let mut options = Vec::new();
        if ours {
            options.push((
                Clash::UseDrawing,
                t!("Use the one in the drawing").into_owned(),
            ));
            options.push((Clash::Update, t!("Replace it on all sheets").into_owned()));
        }
        options.push((
            Clash::NewName,
            t!("Keep both, with a new name").into_owned(),
        ));
        choose = choose
            .push(
                text(t!("The drawing has a different block with this name."))
                    .size(12)
                    .style(danger),
            )
            .push(field(
                t!("What to do"),
                list(options, state.clash, |clash| {
                    msg(TitlePlaceMsg::Clash(clash))
                }),
            ));
    }
    let mut layouts = vec![(None, t!("New sheet").into_owned())];
    layouts.extend(
        drawing
            .layouts
            .iter()
            .map(|(name, _)| (Some(name.clone()), name.clone())),
    );
    choose = choose.push(field(
        t!("Sheet"),
        list(layouts, Some(state.layout.clone()), |layout| {
            msg(TitlePlaceMsg::Layout(layout))
        }),
    ));
    if state.layout.is_none() {
        choose = choose.push(field(
            t!("Name"),
            input(&state.name, |name| msg(TitlePlaceMsg::Name(name))),
        ));
    } else {
        if state.present().is_some() {
            choose = choose.push(
                text(t!(
                    "It takes the place of the title block on this sheet. Values with the same name stay."
                ))
                .size(11)
                .style(muted),
            );
        }
        if state.other_page() {
            choose = choose.push(check(
                t!("Give the sheet the paper size of the title block"),
                state.page,
                Some(|on| msg(TitlePlaceMsg::Page(on))),
            ));
        }
    }

    for part in value_questions(
        state.joins(),
        state.losses(),
        state.accept_loss,
        |property, value| msg(TitlePlaceMsg::Join(property, value)),
        |on| msg(TitlePlaceMsg::AcceptLoss(on)),
    ) {
        choose = choose.push(part);
    }

    let (shared, own) = state.rows();
    let mut form = column![choose].spacing(14);
    if !shared.is_empty() {
        let mut rows = column![].spacing(6);
        for (property, prompt, value) in shared {
            rows = rows.push(field(
                prompt,
                input(&value, move |value| {
                    msg(TitlePlaceMsg::Shared(property.clone(), value))
                }),
            ));
        }
        form = form.push(pl::group(t!("Same on every sheet"), rows));
    }
    if !own.is_empty() {
        let mut rows = column![].spacing(6);
        for (tag, prompt, value) in own {
            rows = rows.push(field(
                prompt,
                input(&value, move |value| {
                    msg(TitlePlaceMsg::Value(tag.clone(), value))
                }),
            ));
        }
        form = form.push(pl::group(t!("On this sheet"), rows));
    }

    let mut picture: Element<'_, Message> = Space::new().into();
    // Shown as the sheet gets it.
    let shown = state.design();
    if let Some(design) = shown {
        picture = Preview {
            design,
            picture: None,
            has_logo: true,
            selected: None,
            problem: None,
            near: false,
            values: Some(state.shown_values()),
        }
        .view();
    }

    let request = state.request();
    let ready = request.is_ok();
    let problem = state.error.clone().or(request.err());
    let actions = row![
        container(text(problem.unwrap_or_default()).size(12).style(muted)).width(Fill),
        pl::primary_button(
            t!("Place"),
            form::on_enter_maybe(ready.then(|| msg(TitlePlaceMsg::Apply))),
        ),
        pl::secondary_button(t!("Cancel"), Some(Message::CloseModal)),
    ]
    .spacing(8)
    .align_y(iced::Center);
    container(
        column![
            row![
                scrollable(container(form).padding(iced::Padding::ZERO.right(8)))
                    .width(Length::FillPortion(1))
                    .height(Fill),
                container(picture)
                    // Keeps the picture off the frame.
                    .padding(1)
                    .width(Length::FillPortion(1))
                    .height(Fill)
                    .style(pl::well_style),
            ]
            .spacing(16)
            .height(Fill),
            actions,
        ]
        .spacing(12)
        .padding([16, 20]),
    )
    .width(sizing.width)
    .height(sizing.height)
    .style(pl::window)
    .into()
}
