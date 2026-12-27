//! What the title block wizard holds, and what each control does to it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use iced::widget::image::Handle as Picture;
use ocs_model::catalog::paper_catalog::{self, Orientation, PaperUnits};
use ocs_model::title_block::block::Logo;
use ocs_model::title_block::change::{change, Change, Join, Values};
use ocs_model::title_block::edit::Direction;
use ocs_model::title_block::layout::{layout, Layout};
use ocs_model::title_block::{
    Align, Axis, Content, Design, Field, Sheet, Source, Style, MOST_REVISIONS,
};

use super::{lost_lines, name_problem, shared_values, Block, Drawing};
use crate::entities::entry::{EntryKind, LengthBase};
use crate::io::title_block_logo::LogoFile;
use crate::{t, tf};

pub const LAST_STEP: usize = 4;

/// A number with a box of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Number {
    Width,
    Height,
    Left,
    Right,
    Top,
    Bottom,
    AreaWidth,
    AreaHeight,
    TextHeight,
    Share,
}

/// What a design starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    New,
    Change(String),
    Copy(String),
    Library(String),
}

/// What is in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Value,
    Text,
    Logo,
    Revisions,
    Empty,
}

#[derive(Clone, Debug)]
pub enum TitleBlockMsg {
    Step(usize),
    Start(Start),
    /// A title block of the library was read.
    Loaded(String, Result<Box<Block>, String>),
    Paper(String),
    Turn,
    Number(Number, String),
    Weight(i16),
    Style(Style),
    Select(u32),
    Swap(u32, u32),
    Move(Direction),
    Split(Axis),
    Add,
    Remove,
    More(bool),
    Kind(Kind),
    Label(String),
    Tag(String),
    Text(iced::widget::text_editor::Action),
    Lines(u8),
    Align(Align),
    Source(Source),
    Property(String),
    TextStyle(String),
    PickLogo,
    LogoRead(Option<Result<Box<LogoFile>, String>>),
    RemoveLogo,
    Name(String),
    ToDrawing(bool),
    ToLibrary(bool),
    PickFolder,
    FolderPicked(Option<PathBuf>),
    Replace(bool),
    Place(bool),
    Join(String, String),
    AcceptLoss(bool),
    Finish,
}

/// What Finish does.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildRequest {
    pub name: String,
    pub design: Design,
    pub logo: Option<Logo>,
    /// The block is in the drawing and its sheets follow.
    pub change: bool,
    pub to_drawing: bool,
    /// The folder to save it in.
    pub library: Option<PathBuf>,
    /// The values chosen for properties that sheets had their own of.
    pub shared: Vec<(String, String)>,
}

pub struct State {
    pub(super) drawing: Drawing,
    pub(super) start: Start,
    /// The library file to start from is being read.
    loading: bool,
    pub design: Design,
    pub(super) logo: Option<Logo>,
    pub(super) picture: Option<Picture>,
    pub(super) note: Option<String>,
    pub(super) step: usize,
    pub(super) selected: u32,
    pub(super) more: bool,
    /// The number being typed.
    pub(super) typed: Option<(Number, String)>,
    /// The words of the selected fixed text.
    pub(super) words: iced::widget::text_editor::Content,
    /// The cells whose names follow their labels.
    auto: BTreeSet<u32>,
    /// The cells are not those of the style any more.
    touched: bool,
    pub(super) name: String,
    pub(super) to_drawing: bool,
    pub(super) to_library: bool,
    pub(super) replace: bool,
    pub(super) place: bool,
    joined: Vec<(String, String)>,
    pub(super) accept_loss: bool,
    /// Why the last action did nothing.
    pub error: Option<String>,
}

fn new_design(inches: bool) -> Design {
    let units = if inches {
        PaperUnits::Inches
    } else {
        PaperUnits::Millimeters
    };
    let (short, long) = if inches { (22.0, 34.0) } else { (297.0, 420.0) };
    let papers = paper_catalog::catalog();
    let paper = papers
        .iter()
        .find(|paper| paper.units == units && (paper.width, paper.height) == (short, long))
        .unwrap_or(&papers[0]);
    let id = ocs_session::view_templates::new_id();
    Design::start(
        format!("{id:x}"),
        Sheet::new(paper, Orientation::Landscape),
        Style::BottomStrip,
    )
}

/// `label` as the name of a value: capitals, without spaces.
fn tag_of(label: &str) -> String {
    let words: Vec<String> = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_uppercase)
        .collect();
    words.join("_")
}

impl State {
    pub fn new(drawing: Drawing) -> Self {
        let mut state = Self {
            design: new_design(drawing.inches),
            start: Start::New,
            loading: false,
            logo: None,
            picture: None,
            note: None,
            step: 0,
            selected: 1,
            more: false,
            typed: None,
            words: iced::widget::text_editor::Content::new(),
            auto: BTreeSet::new(),
            touched: false,
            name: String::new(),
            to_drawing: true,
            to_library: false,
            replace: false,
            place: true,
            joined: Vec::new(),
            accept_loss: false,
            error: None,
            drawing,
        };
        state.name = state.free_name();
        state
    }

    /// The wizard for a change of block `name`.
    pub fn change(drawing: Drawing, name: &str) -> Self {
        let mut state = Self::new(drawing);
        state.begin(Start::Change(name.to_string()));
        state
    }

    fn free_name(&self) -> String {
        Drawing::free_name(&t!("Title block"), &self.drawing.block_names)
    }

    /// The block whose sheets follow.
    pub(super) fn changed(&self) -> Option<&Block> {
        match &self.start {
            Start::Change(name) => self.drawing.block(name),
            _ => None,
        }
    }

    /// The names of the sheets with the changed block, and their values.
    pub(super) fn sheets(&self) -> Vec<(String, Values)> {
        let Some(block) = self.changed() else {
            return Vec::new();
        };
        self.drawing.uses(&block.name)
    }

    /// The paper stays: the block is on sheets of its size.
    pub fn locked(&self) -> bool {
        !self.sheets().is_empty()
    }

    fn take(&mut self, block: &Block) {
        self.design = block.design.clone();
        self.logo.clone_from(&block.logo);
        self.picture = None;
        self.note = None;
        self.touched = true;
        self.auto.clear();
        self.joined.clear();
        self.accept_loss = false;
        self.typed = None;
        self.select_first();
    }

    fn select_first(&mut self) {
        let first = self.design.cells().first().map_or(0, |cell| cell.id);
        self.select(first);
    }

    fn select(&mut self, id: u32) {
        self.selected = id;
        let words = match self.content() {
            Some(Content::Text { text, .. }) => text.as_str(),
            _ => "",
        };
        self.words = iced::widget::text_editor::Content::with_text(words);
    }

    /// Starts from `start`. A library file is read first.
    fn begin(&mut self, start: Start) {
        let copied = match &start {
            Start::New => {
                self.design = new_design(self.drawing.inches);
                self.logo = None;
                self.picture = None;
                self.note = None;
                self.touched = false;
                self.auto.clear();
                self.name = self.free_name();
                self.typed = None;
                self.select_first();
                None
            }
            Start::Change(name) | Start::Copy(name) => {
                let Some(block) = self.drawing.block(name).cloned() else {
                    return;
                };
                self.take(&block);
                self.name.clone_from(&block.name);
                matches!(start, Start::Copy(_)).then_some(block.name)
            }
            Start::Library(_) => None,
        };
        if let Some(name) = copied {
            self.name = Drawing::free_name(&name, &self.drawing.block_names);
            self.design.id = new_design(false).id;
        }
        self.loading = matches!(start, Start::Library(_));
        self.start = start;
    }

    pub(super) fn content(&self) -> Option<&Content> {
        self.design.cell(self.selected).map(|cell| &cell.content)
    }

    fn field_mut(&mut self) -> Option<&mut Field> {
        match &mut self.design.cell_mut(self.selected)?.content {
            Content::Field(field) => Some(field),
            _ => None,
        }
    }

    /// The text in the box of `number`.
    pub fn shown(&self, number: Number) -> String {
        if let Some((_, typed)) = self.typed.as_ref().filter(|(own, _)| *own == number) {
            return typed.clone();
        }
        // The weight of a cell is found in its parts, which takes `&mut`.
        let value = match number {
            Number::Share => self.design.clone().weight(self.selected).unwrap_or(1.0),
            _ => State::number_of(&self.design, self.selected, number),
        };
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }

    fn number_of(design: &Design, selected: u32, number: Number) -> f64 {
        let sheet = &design.sheet;
        match number {
            Number::Width => sheet.width,
            Number::Height => sheet.height,
            Number::Left => sheet.left,
            Number::Right => sheet.right,
            Number::Top => sheet.top,
            Number::Bottom => sheet.bottom,
            Number::AreaWidth => design.area.0,
            Number::AreaHeight => design.area.1,
            Number::TextHeight => match design.cell(selected).map(|cell| &cell.content) {
                Some(Content::Field(field)) => field.height,
                Some(Content::Text { height, .. }) => *height,
                _ => 0.0,
            },
            Number::Share => 1.0,
        }
    }

    /// How the box of `number` reads: sizes are in the units of the paper.
    pub(super) fn entry_kind(&self, number: Number) -> EntryKind {
        match number {
            Number::Share => EntryKind::Scalar,
            _ => EntryKind::Length(LengthBase::Fixed(self.design.sheet.units.to_mm(1.0))),
        }
    }

    fn read(&self, number: Number, text: &str) -> Option<f64> {
        let value =
            crate::entities::entry::parse_entry(text.trim(), self.entry_kind(number)).ok()?;
        let good = match number {
            Number::Width | Number::Height => value > 0.0 && value < 100_000.0,
            Number::Left | Number::Right | Number::Top | Number::Bottom => value >= 0.0,
            Number::Share => (0.1..=20.0).contains(&value),
            _ => value > 0.0,
        };
        (value.is_finite() && good).then_some(value)
    }

    fn set_number(&mut self, number: Number, value: f64) {
        let mut sheet = self.design.sheet.clone();
        match number {
            Number::Width => sheet.width = value,
            Number::Height => sheet.height = value,
            Number::Left => sheet.left = value,
            Number::Right => sheet.right = value,
            Number::Top => sheet.top = value,
            Number::Bottom => sheet.bottom = value,
            Number::AreaWidth => self.design.area.0 = value,
            Number::AreaHeight => self.design.area.1 = value,
            Number::TextHeight => match self
                .design
                .cell_mut(self.selected)
                .map(|cell| &mut cell.content)
            {
                Some(Content::Field(field)) => field.height = value,
                Some(Content::Text { height, .. }) => *height = value,
                _ => {}
            },
            Number::Share => {
                self.design.set_weight(self.selected, value);
            }
        }
        self.touched |= matches!(
            number,
            Number::AreaWidth | Number::AreaHeight | Number::TextHeight | Number::Share
        );
        self.go_to(sheet);
    }

    /// Goes to `sheet`; a design as its style made it is made for it again.
    fn go_to(&mut self, sheet: Sheet) {
        if sheet == self.design.sheet || self.locked() {
            return;
        }
        self.design.set_sheet(sheet);
        if !self.touched {
            self.design.restart(self.design.style);
            self.select_first();
        }
    }

    pub(super) fn paper(&self) -> Option<String> {
        let (w, h) = self.design.sheet.size_mm();
        paper_catalog::match_dimensions_mm(w.min(h), w.max(h)).map(|paper| paper.display())
    }

    fn choose_paper(&mut self, name: &str) {
        let old = self.design.sheet.clone();
        let papers = paper_catalog::catalog();
        let Some(paper) = papers.iter().find(|paper| paper.display() == name) else {
            return;
        };
        let orientation = if old.width < old.height {
            Orientation::Portrait
        } else {
            Orientation::Landscape
        };
        let mut sheet = Sheet::new(paper, orientation);
        sheet.weight = old.weight;
        // Margins that were typed stay; those the program chose fit the units.
        let edges = |sheet: &Sheet| [sheet.left, sheet.right, sheet.top, sheet.bottom];
        let usual = papers
            .iter()
            .find(|paper| paper.units == old.units)
            .map(|paper| edges(&Sheet::new(paper, orientation)));
        if usual != Some(edges(&old)) {
            let to = |edge: f64| sheet.units.from_mm(old.units.to_mm(edge));
            let [left, right, top, bottom] = edges(&old).map(to);
            (sheet.left, sheet.right, sheet.top, sheet.bottom) = (left, right, top, bottom);
        }
        self.go_to(sheet);
    }

    pub(super) fn kind(&self) -> Kind {
        match self.content() {
            Some(Content::Field(_)) => Kind::Value,
            Some(Content::Text { .. }) => Kind::Text,
            Some(Content::Logo) => Kind::Logo,
            Some(Content::Revisions { .. }) => Kind::Revisions,
            Some(Content::Empty) | None => Kind::Empty,
        }
    }

    /// The kinds the selected cell can have: a design has one logo and one
    /// table of revisions.
    pub(super) fn kinds(&self) -> Vec<Kind> {
        let elsewhere = |own: fn(&Content) -> bool| {
            self.design
                .cells()
                .iter()
                .any(|cell| cell.id != self.selected && own(&cell.content))
        };
        let mut kinds = vec![Kind::Value, Kind::Text];
        if !elsewhere(|own| matches!(own, Content::Logo)) {
            kinds.push(Kind::Logo);
        }
        if !elsewhere(|own| matches!(own, Content::Revisions { .. })) {
            kinds.push(Kind::Revisions);
        }
        kinds.push(Kind::Empty);
        kinds
    }

    fn set_kind(&mut self, kind: Kind) {
        if kind == self.kind() || !self.kinds().contains(&kind) {
            return;
        }
        let height = self.design.sheet.units.from_mm(2.5);
        let label = t!("Value").to_uppercase();
        let content = match kind {
            Kind::Value => Content::Field(Field {
                tag: self.design.free_tag(&tag_of(&label), self.selected),
                label,
                lines: 1,
                height,
                align: Align::Left,
                source: Source::Sheet,
            }),
            Kind::Text => Content::Text {
                text: t!("Text").into_owned(),
                height,
                align: Align::Center,
            },
            Kind::Logo => Content::Logo,
            Kind::Revisions => Content::revisions(),
            Kind::Empty => Content::Empty,
        };
        if let Some(id) = self.design.replace(self.selected, content) {
            if kind == Kind::Value {
                self.auto.insert(id);
            }
            self.touched = true;
            self.select(id);
        }
    }

    /// Carries out what only changes the wizard.
    pub fn edit(&mut self, message: TitleBlockMsg) {
        use TitleBlockMsg as M;
        // The design that comes would take the place of an edit.
        if self.loading && !matches!(message, M::Start(_) | M::Loaded(..)) {
            return;
        }
        self.error = None;
        if !matches!(message, M::Number(..)) {
            self.typed = None;
        }
        // What a change loses is asked again after another edit.
        if !matches!(message, M::AcceptLoss(_) | M::Step(_) | M::Join(..)) {
            self.accept_loss = false;
        }
        match message {
            M::Step(step) => {
                if step <= self.step || self.step_problem(self.step).is_none() {
                    self.step = step.min(LAST_STEP);
                }
            }
            M::Start(start) => self.begin(start),
            M::Loaded(name, result) => {
                if !self.loading || self.start != Start::Library(name.clone()) {
                    return;
                }
                self.loading = false;
                match result {
                    Ok(block) => {
                        self.take(&block);
                        self.name = Drawing::free_name(&name, &self.drawing.block_names);
                    }
                    Err(error) => {
                        self.begin(Start::New);
                        self.error = Some(error);
                    }
                }
            }
            M::Paper(name) => self.choose_paper(&name),
            M::Turn => {
                let mut sheet = self.design.sheet.clone();
                std::mem::swap(&mut sheet.width, &mut sheet.height);
                self.go_to(sheet);
            }
            M::Number(number, text) => {
                if let Some(value) = self.read(number, &text) {
                    self.set_number(number, value);
                }
                self.typed = Some((number, text));
            }
            M::Weight(weight) => self.design.sheet.weight = weight,
            M::Style(style) => {
                if style != self.design.style {
                    self.design.restart(style);
                    self.touched = false;
                    self.auto.clear();
                    self.select_first();
                }
            }
            M::Select(id) => self.select(id),
            M::Swap(a, b) => {
                if self.design.swap(a, b) {
                    self.touched = true;
                    self.select(a);
                }
            }
            M::Move(to) => self.touched |= self.design.move_cell(self.selected, to),
            M::Split(axis) => {
                let new = self.design.split_cell(self.selected, axis);
                self.added(new);
            }
            M::Add => {
                let new = self.design.add_cell(self.selected);
                self.added(new);
            }
            M::Remove => {
                if self.design.remove_cell(self.selected) {
                    self.touched = true;
                    self.select_first();
                } else {
                    self.error = Some(t!("The last cell stays.").into_owned());
                }
            }
            M::More(more) => self.more = more,
            M::Kind(kind) => self.set_kind(kind),
            M::Label(label) => {
                let id = self.selected;
                let tag = tag_of(&label);
                let auto = self.auto.contains(&id) && !tag.is_empty();
                let tag = auto.then(|| self.design.free_tag(&tag, id));
                self.with_field(|field| {
                    field.label = label;
                    if let Some(tag) = tag {
                        field.tag = tag;
                    }
                });
            }
            M::Tag(tag) => {
                self.auto.remove(&self.selected);
                self.with_field(|field| field.tag = tag.to_uppercase());
            }
            M::Text(action) => {
                self.words.perform(action);
                let words = self.words.text();
                if let Some(Content::Text { text, .. }) = self
                    .design
                    .cell_mut(self.selected)
                    .map(|cell| &mut cell.content)
                {
                    *text = words.trim_end().to_string();
                    self.touched = true;
                }
            }
            M::Lines(lines) => {
                if let Some(Content::Revisions { rows, .. }) = self
                    .design
                    .cell_mut(self.selected)
                    .map(|cell| &mut cell.content)
                {
                    *rows = lines.clamp(1, MOST_REVISIONS);
                    self.touched = true;
                } else {
                    self.with_field(|field| field.lines = lines.clamp(1, 4));
                }
            }
            M::Align(to) => {
                if let Some(Content::Text { align, .. }) = self
                    .design
                    .cell_mut(self.selected)
                    .map(|cell| &mut cell.content)
                {
                    *align = to;
                    self.touched = true;
                } else {
                    self.with_field(|field| field.align = to);
                }
            }
            M::Source(source) => self.with_field(|field| {
                field.source = match source {
                    // The label is a good first name.
                    Source::Shared(name) if name.is_empty() => {
                        Source::Shared(field.label.trim().to_string())
                    }
                    source => source,
                }
            }),
            M::Property(name) => self.with_field(|field| field.source = Source::Shared(name)),
            M::TextStyle(style) => self.design.text_style = style,
            M::LogoRead(None) => {}
            M::LogoRead(Some(Ok(file))) => {
                self.logo = Some(file.logo);
                self.picture = Some(Picture::from_bytes(file.preview));
                self.note = file.note;
            }
            M::LogoRead(Some(Err(error))) => self.error = Some(error),
            M::RemoveLogo => {
                self.logo = None;
                self.picture = None;
                self.note = None;
            }
            M::Name(name) => {
                self.name = name;
                self.replace = false;
            }
            M::ToDrawing(on) => self.to_drawing = on,
            M::ToLibrary(on) => self.to_library = on,
            M::Replace(on) => self.replace = on,
            M::Place(on) => self.place = on,
            M::Join(property, value) => {
                self.joined.retain(|(own, _)| *own != property);
                self.joined.push((property, value));
            }
            M::AcceptLoss(on) => self.accept_loss = on,
            M::PickLogo | M::PickFolder | M::FolderPicked(_) | M::Finish => {}
        }
    }

    fn with_field(&mut self, edit: impl FnOnce(&mut Field)) {
        if let Some(field) = self.field_mut() {
            edit(field);
            self.touched = true;
        }
    }

    fn added(&mut self, new: Option<u32>) {
        match new {
            Some(id) => {
                self.touched = true;
                self.select(id);
            }
            None => self.error = Some(t!("The title block has too many cells.").into_owned()),
        }
    }

    /// Takes a new look at the library folder.
    pub fn set_library(&mut self, folder: Option<PathBuf>, files: Vec<String>) {
        self.to_library = folder.is_some();
        self.drawing.library = folder;
        self.drawing.files = files;
        self.replace = false;
    }

    /// Selects the cell a problem is in.
    pub(super) fn problem_cell(&self) -> Option<u32> {
        layout(&self.design).err()?.cell(&self.design)
    }

    /// Why `step` cannot be left.
    pub fn step_problem(&self, step: usize) -> Option<String> {
        if self.loading {
            return Some(t!("The title block is being read.").into_owned());
        }
        if let Some((number, text)) = &self.typed {
            if self.read(*number, text).is_none() {
                return Some(tf!("\"{}\" is not a size.", text.trim()).into_owned());
            }
        }
        if let Err(error) = layout(&self.design) {
            return Some(error.message());
        }
        if let (2.., Some(name)) = (step, self.nameless()) {
            return Some(name);
        }
        None
    }

    fn nameless(&self) -> Option<String> {
        let bad = self.design.cells().iter().any(|cell| {
            matches!(&cell.content, Content::Field(Field { source: Source::Shared(name), .. })
                if name.trim().is_empty())
        });
        bad.then(|| t!("Give each value that is the same on every sheet a name.").into_owned())
    }

    /// The design with the names as the drawing keeps them.
    fn finished(&self) -> Design {
        let mut design = self.design.clone();
        design.trim_names();
        design
    }

    pub(super) fn sheet_change(&self) -> Option<(Change, Vec<(String, Values)>)> {
        let old = layout(&self.changed()?.design).ok()?;
        let new: Layout = layout(&self.finished()).ok()?;
        Some((change(&old, &new), self.sheets()))
    }

    /// The values to choose from, with the one chosen.
    pub(super) fn joins(&self) -> Vec<(Join, Option<String>)> {
        let Some((change, sheets)) = self.sheet_change() else {
            return Vec::new();
        };
        self.drawing.chosen(&change, &sheets, &self.joined)
    }

    /// The values that go, as "Sheet: name: value".
    pub fn losses(&self) -> Vec<String> {
        self.sheet_change()
            .map_or(Vec::new(), |(change, sheets)| lost_lines(&change, &sheets))
    }

    pub fn wants_place(&self) -> bool {
        self.to_drawing && self.place && !self.locked()
    }

    /// What Finish does, or what is missing.
    pub fn request(&self) -> Result<BuildRequest, String> {
        if let Some(problem) = self.step_problem(LAST_STEP) {
            return Err(problem);
        }
        let change = self.changed().is_some();
        let to_drawing = self.to_drawing || change;
        let name = self.name.trim().to_string();
        if let Some(problem) = name_problem(&name) {
            // A block that is there has its name already.
            if !change || self.to_library {
                return Err(problem);
            }
        }
        if !to_drawing && !self.to_library {
            return Err(t!("Choose where to keep the title block.").into_owned());
        }
        if to_drawing && !change && self.drawing.is_taken(&name) {
            return Err(
                tf!("Block \"{}\" is in the drawing. Use another name.", name).into_owned(),
            );
        }
        let library = match (self.to_library, &self.drawing.library) {
            (true, None) => return Err(t!("Choose the folder of the library.").into_owned()),
            (true, Some(_)) if self.drawing.has_file(&name) && !self.replace => {
                return Err(t!("The library has a file with this name.").into_owned());
            }
            (true, Some(folder)) => Some(folder.clone()),
            (false, _) => None,
        };
        if !self.losses().is_empty() && !self.accept_loss {
            return Err(t!("Confirm that the values listed here can be removed.").into_owned());
        }
        let shared = shared_values(self.joins())?;
        let mut design = self.finished();
        design.edition = format!("{:x}", ocs_session::view_templates::new_id());
        Ok(BuildRequest {
            name,
            design,
            logo: self.logo.clone(),
            change,
            to_drawing,
            library,
            shared,
        })
    }
}
