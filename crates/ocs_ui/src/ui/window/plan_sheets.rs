//! The Plan Sheets window (PLANSHEETS): the settings of a set of sheets, for a
//! new set or for one made before, and the number of sheets they take.
//!
//! The fields hold what was typed. [`State::request`] reads them with the
//! rules of the command's prompts; `app::commands::plan_sheets_window` makes
//! the sheets.

mod title_blocks;

use glam::DVec2;
use iced::widget::{column, container, row, scrollable, text, text_input, Space};
use iced::{Element, Fill, Length, Theme};

use crate::entities::common::format_length;
use crate::modules::layout::plan_sheets::{
    gap_in, read_distance, shown, Drawing, Grid, Margins, Request, Settings, TitleBlock,
};
use crate::t;
use crate::tf;
use crate::ui::message::Message;
use crate::ui::modal::ModalSizing;
use crate::ui::style::form;
use crate::ui::style::panel_look as pl;
use ocs_model::catalog::paper_catalog::{self, Orientation, PaperUnits};

pub use title_blocks::Choice;
use title_blocks::TitleBlocks;

#[derive(Debug, Clone)]
pub enum PlanSheetsMsg {
    /// A set to change, or none for a new one.
    Set(Option<String>),
    Name(String),
    PickArea,
    /// A paper of the catalogue, by its text in the list.
    Paper(String),
    Width(String),
    Height(String),
    Turn,
    Scale(String),
    /// The left, right, top or bottom margin, counted from 0.
    Margin(usize, String),
    Overlap(String),
    ViewTemplate(Option<i64>),
    TitleBlock(Option<TitleBlock>),
    Apply,
}

pub struct State {
    drawing: Drawing,
    /// The set being changed.
    changing: Option<String>,
    name: String,
    /// The area, its turn and the view template. The rest is read from the
    /// fields.
    settings: Settings,
    /// The unit of the chosen paper, and of the plain numbers in the fields.
    units: PaperUnits,
    width: String,
    height: String,
    scale: String,
    /// Left, right, top and bottom.
    margins: [String; 4],
    overlap: String,
    title_blocks: TitleBlocks,
    /// Why the sheets were not made.
    pub error: Option<String>,
}

impl State {
    pub fn new(drawing: Drawing) -> Self {
        let settings = drawing.new_settings();
        let mut state = Self {
            units: drawing.units_of(&settings),
            settings,
            drawing,
            changing: None,
            name: String::new(),
            width: String::new(),
            height: String::new(),
            scale: String::new(),
            margins: Default::default(),
            overlap: String::new(),
            title_blocks: TitleBlocks::default(),
            error: None,
        };
        state.choose_set(None);
        state
    }

    /// The plugins that offer title blocks, as (id, name).
    pub fn offered_by(mut self, plugins: Vec<(String, String)>) -> Self {
        self.title_blocks.set_sources(plugins);
        self
    }

    /// The paper to ask the plugins about, when they were not asked about it.
    pub fn paper_to_ask(&mut self) -> Option<DVec2> {
        let paper = self.paper()?;
        self.title_blocks.wants(paper).then_some(paper)
    }

    /// `plugin` was asked and will answer.
    pub fn waits_for(&mut self, plugin: &str) {
        self.title_blocks.waits_for(plugin);
    }

    /// Takes what `plugin` has for `paper`, or None when it failed.
    pub fn title_blocks_of(&mut self, plugin: &str, paper: DVec2, found: Option<Vec<Choice>>) {
        let Some(margins) = self.title_blocks.answered(plugin, paper, found) else {
            return;
        };
        // They follow the title block to another paper, but one that the user
        // typed since stays. A set made before shows its own.
        let Some(before) = self.title_blocks.applied else {
            return;
        };
        for (side, field) in self.margins.iter_mut().enumerate() {
            if *field == shown(self.units, before[side]) {
                *field = shown(self.units, margins[side]);
            }
        }
        self.title_blocks.applied = Some(margins);
    }

    /// Goes on without the plugins that have not answered.
    pub fn stop_waiting(&mut self) {
        self.title_blocks.stop_waiting();
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn choose_set(&mut self, set: Option<&str>) {
        let found = set.and_then(|set| self.drawing.set_named(set)).cloned();
        let (name, changing, mut settings) = match found {
            Some((set, settings)) => (set.clone(), Some(set), settings),
            None => (
                self.drawing.default_name(),
                None,
                self.drawing.new_settings(),
            ),
        };
        // An area picked for a new set stays when no set was chosen in between.
        if changing.is_none() && self.changing.is_none() {
            (settings.centre, settings.size) = (self.settings.centre, self.settings.size);
        }
        self.name = name;
        self.changing = changing;
        self.units = self.drawing.units_of(&settings);
        self.show_paper(settings.paper);
        self.scale.clone_from(&settings.scale);
        self.margins = settings.margins.sides().map(|side| shown(self.units, side));
        self.overlap = shown(self.units, settings.overlap);
        self.title_blocks.pick(settings.title_block.clone());
        // The margins of a set are its own.
        self.title_blocks.applied = None;
        self.settings = settings;
    }

    fn show_paper(&mut self, paper: DVec2) {
        self.width = shown(self.units, paper.x);
        self.height = shown(self.units, paper.y);
    }

    /// Goes to a paper in `units`: the fields keep their lengths. In a new set
    /// the usual margin becomes the usual one of that unit.
    fn set_units(&mut self, units: PaperUnits) {
        let from = std::mem::replace(&mut self.units, units);
        if from == units {
            return;
        }
        let new_set = self.changing.is_none();
        // What does not read as a distance stays for the user to correct.
        let change = |field: &mut String, gap: bool| {
            if let Some(mm) = read_distance(from, field) {
                *field = shown(units, if gap { gap_in(mm, from, units) } else { mm });
            }
        };
        change(&mut self.width, false);
        change(&mut self.height, false);
        for field in self.margins.iter_mut().chain([&mut self.overlap]) {
            change(field, new_set);
        }
    }

    /// Changes the unit when `side` of the paper was typed with another one.
    fn typed_paper(&mut self, side: &str) {
        if let Some(units) = PaperUnits::named_in(side) {
            self.set_units(units);
        }
    }

    /// Takes the area picked in a plan view turned by `twist`.
    pub fn set_area(&mut self, centre: DVec2, size: DVec2, twist: f64) {
        self.settings.centre = centre;
        self.settings.size = size;
        self.settings.twist = twist;
        self.error = None;
    }

    /// Carries out what only changes the fields.
    pub fn edit(&mut self, message: PlanSheetsMsg) {
        self.error = None;
        match message {
            PlanSheetsMsg::Set(set) => self.choose_set(set.as_deref()),
            PlanSheetsMsg::Name(name) => self.name = name,
            PlanSheetsMsg::Paper(name) => {
                let portrait = self
                    .paper()
                    .map_or(self.settings.paper.x < self.settings.paper.y, |paper| {
                        paper.x < paper.y
                    });
                let orientation = if portrait {
                    Orientation::Portrait
                } else {
                    Orientation::Landscape
                };
                let paper = paper_catalog::catalog()
                    .iter()
                    .find(|paper| paper.display() == name);
                if let Some(paper) = paper {
                    self.set_units(paper.units);
                    self.show_paper(paper.sheet_mm(orientation).into());
                }
            }
            PlanSheetsMsg::Width(value) => {
                self.typed_paper(&value);
                self.width = value;
            }
            PlanSheetsMsg::Height(value) => {
                self.typed_paper(&value);
                self.height = value;
            }
            PlanSheetsMsg::Turn => std::mem::swap(&mut self.width, &mut self.height),
            PlanSheetsMsg::Scale(value) => self.scale = value,
            PlanSheetsMsg::Margin(side, value) => {
                if let Some(margin) = self.margins.get_mut(side) {
                    *margin = value;
                }
            }
            PlanSheetsMsg::Overlap(value) => self.overlap = value,
            PlanSheetsMsg::ViewTemplate(id) => {
                self.settings.view_template = id;
                // The sheets are laid out for one scale: take the template's.
                let scale = self
                    .drawing
                    .view_templates
                    .iter()
                    .find(|template| Some(template.id) == id)
                    .and_then(|template| template.scale.clone());
                if let Some(scale) = scale {
                    self.scale = scale;
                }
            }
            PlanSheetsMsg::TitleBlock(block) => {
                if let Some(margins) = self.title_blocks.pick(block) {
                    self.margins = margins.map(|side| shown(self.units, side));
                }
            }
            PlanSheetsMsg::PickArea | PlanSheetsMsg::Apply => {}
        }
    }

    fn paper(&self) -> Option<DVec2> {
        let side = |value| read_distance(self.units, value).filter(|value| *value > 0.0);
        Some(DVec2::new(side(&self.width)?, side(&self.height)?))
    }

    /// The set to make and its sheets, or what is missing or wrong.
    pub fn request(&self) -> Result<(Request, Grid), String> {
        let set = match &self.changing {
            Some(set) => set.clone(),
            None => {
                let name = self.name.trim();
                if name.is_empty() {
                    return Err(t!("Enter a name for the set.").into_owned());
                }
                if let Some(problem) = self.drawing.name_problem(name) {
                    return Err(problem);
                }
                name.to_string()
            }
        };
        if self.settings.size.min_element() < 1e-6 {
            return Err(t!("Pick the plan area in the drawing.").into_owned());
        }
        let Some(paper) = self.paper() else {
            let paper = format!("{},{}", self.width.trim(), self.height.trim());
            return Err(tf!("PLANSHEETS: \"{}\" is not a paper size.", paper).into_owned());
        };
        if self.scale.trim().is_empty() {
            return Err(t!("Enter a scale, such as 1:75.").into_owned());
        }
        let Some((scale, factor)) = self.drawing.read_scale(&self.scale) else {
            return Err(tf!("PLANSHEETS: \"{}\" is not a scale.", self.scale.trim()).into_owned());
        };
        let distance = |value: &str| {
            read_distance(self.units, value).ok_or_else(|| {
                tf!(
                    "PLANSHEETS: \"{}\" is not a distance on the paper.",
                    value.trim()
                )
                .into_owned()
            })
        };
        let [left, right, top, bottom] = &self.margins;
        let settings = Settings {
            paper,
            margins: Margins {
                left: distance(left)?,
                right: distance(right)?,
                top: distance(top)?,
                bottom: distance(bottom)?,
            },
            overlap: distance(&self.overlap)?,
            scale,
            factor,
            title_block: self.title_blocks.chosen(),
            ..self.settings.clone()
        };
        let grid = settings.grid().map_err(|error| error.message())?;
        if self.title_blocks.is_waiting() {
            return Err(t!("The title blocks are being read.").into_owned());
        }
        let request = Request {
            set,
            settings,
            change: self.changing.is_some(),
        };
        Ok((request, grid))
    }
}

fn msg(message: PlanSheetsMsg) -> Message {
    Message::PlanSheets(message)
}

/// `error` without the name of the command, which the window has already.
fn without_command(error: &str) -> String {
    let mut rest = error
        .strip_prefix("PLANSHEETS:")
        .unwrap_or(error)
        .trim_start()
        .chars();
    let first = rest.next().into_iter().flat_map(char::to_uppercase);
    first.chain(rest.clone()).collect()
}

fn muted(_: &Theme) -> text::Style {
    text::Style {
        color: Some(pl::MUTED()),
    }
}

fn field<'a>(label: impl Into<String>, control: Element<'a, Message>) -> Element<'a, Message> {
    row![text(label.into()).size(11).style(muted).width(110), control]
        .spacing(8)
        .align_y(iced::Center)
        .into()
}

fn list<'a, T: Clone + PartialEq + 'a>(
    options: Vec<(T, String)>,
    picked: Option<T>,
    send: fn(T) -> PlanSheetsMsg,
) -> Element<'a, Message> {
    let picked = picked.and_then(|picked| options.iter().find(|(own, _)| *own == picked).cloned());
    crate::ui::dropdown_list::pick_list(picked, options, |(_, name): &(T, String)| name.clone())
        .on_select(move |(own, _)| msg(send(own)))
        .text_size(12)
        .padding([5, 8])
        .width(Fill)
        .style(pl::choice_style)
        .menu_style(pl::choice_menu)
        .into()
}

pub fn view<'a>(state: &'a State, sizing: ModalSizing) -> Element<'a, Message> {
    let mut set = column![].spacing(6);
    if !state.drawing.sets.is_empty() {
        let mut options = vec![(None, t!("New set").into_owned())];
        options.extend(
            state
                .drawing
                .sets
                .iter()
                .map(|(set, _)| (Some(set.clone()), set.clone())),
        );
        set = set.push(field(
            t!("Set of sheets"),
            list(options, Some(state.changing.clone()), PlanSheetsMsg::Set),
        ));
    }
    if state.changing.is_none() {
        set = set.push(field(
            t!("Name"),
            text_input("", &state.name)
                .on_input(|name| msg(PlanSheetsMsg::Name(name)))
                .size(12)
                .padding([3, 6])
                .style(pl::input_style)
                .into(),
        ));
    }
    let size = state.settings.size;
    let area = if size.min_element() < 1e-6 {
        t!("Not picked").into_owned()
    } else {
        format!("{} × {}", format_length(size.x), format_length(size.y))
    };
    set = set.push(field(
        t!("Plan area"),
        row![
            text(area).size(12).width(Fill),
            pl::secondary_button(t!("Pick area"), Some(msg(PlanSheetsMsg::PickArea))),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into(),
    ));

    let sheet = paper_fields(state);

    let view = viewport_fields(state);

    let request = state.request();
    let ready = request.is_ok();
    let result = match (&state.error, request) {
        (Some(error), _) => Err(error.clone()),
        (None, Ok((_, grid))) => Ok(tf!(
            "Sheets: {} ({} across, {} down)",
            grid.centres.len(),
            grid.columns,
            grid.rows
        )
        .into_owned()),
        (None, Err(error)) => Err(error),
    };
    let result = match result {
        Ok(count) => text(count).size(12),
        Err(error) => text(without_command(&error)).size(12).style(muted),
    };

    let actions = row![
        Space::new().width(Fill),
        pl::primary_button(
            if state.changing.is_some() {
                t!("Change")
            } else {
                t!("Create")
            },
            form::on_enter_maybe(ready.then(|| msg(PlanSheetsMsg::Apply))),
        ),
        pl::secondary_button(t!("Cancel"), Some(Message::CloseModal)),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let body = scrollable(
        column![
            pl::group(t!("Set of sheets"), set),
            pl::group(t!("Paper"), sheet),
            pl::group(t!("Viewport"), view),
        ]
        .spacing(14),
    )
    // Beside the groups, not over them.
    .spacing(6)
    .height(sizing.height);
    container(
        column![body, container(result).height(32), actions]
            .spacing(12)
            .padding([16, 20]),
    )
    .width(sizing.width)
    .height(sizing.height)
    .style(pl::window)
    .into()
}

fn distance(
    units: PaperUnits,
    value: &str,
    send: fn(String) -> PlanSheetsMsg,
) -> Element<'_, Message> {
    row![
        pl::number_checked(
            text_input("", value)
                .on_input(move |value| msg(send(value)))
                .size(12)
                .padding([3, 6])
                .width(Length::Fixed(90.0)),
            value,
            units.entry_kind(),
            pl::input_style,
        ),
        text(units.short_label()).size(11).style(muted),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// The sheet's size, title block and margins.
fn paper_fields(state: &State) -> iced::widget::Column<'_, Message> {
    let units = state.units;
    let papers: Vec<(String, String)> = paper_catalog::catalog()
        .iter()
        .map(|paper| (paper.display(), paper.display()))
        .collect();
    let paper = state.paper().and_then(|paper| {
        let (short, long) = (paper.min_element(), paper.max_element());
        paper_catalog::match_dimensions_mm(short, long).map(|paper| paper.display())
    });
    let [left, right, top, bottom] = &state.margins;
    let mut sheet = column![
        field(t!("Paper size"), list(papers, paper, PlanSheetsMsg::Paper)),
        field(
            t!("Width"),
            row![
                distance(units, &state.width, PlanSheetsMsg::Width),
                Space::new().width(Fill),
                pl::secondary_button(t!("Turn"), Some(msg(PlanSheetsMsg::Turn))),
            ]
            .align_y(iced::Center)
            .into(),
        ),
        field(t!("Height"), distance(units, &state.height, PlanSheetsMsg::Height)),
    ]
    .spacing(6);
    if let Some(options) = state.title_blocks.options() {
        let chosen = Some(state.title_blocks.chosen());
        sheet = sheet.push(field(
            t!("Title block"),
            list(options, chosen, PlanSheetsMsg::TitleBlock),
        ));
    }
    if let Some(notice) = state.title_blocks.notice() {
        sheet = sheet.push(text(notice).size(11).style(muted));
    }
    let margins = column![
        field(
            t!("Left margin"),
            distance(units, left, |value| PlanSheetsMsg::Margin(0, value))
        ),
        field(
            t!("Right margin"),
            distance(units, right, |value| PlanSheetsMsg::Margin(1, value))
        ),
        field(
            t!("Top margin"),
            distance(units, top, |value| PlanSheetsMsg::Margin(2, value))
        ),
        field(
            t!("Bottom margin"),
            distance(units, bottom, |value| PlanSheetsMsg::Margin(3, value))
        ),
        field(
            t!("Overlap of the views"),
            distance(units, &state.overlap, PlanSheetsMsg::Overlap)
        ),
    ]
    .spacing(6);
    sheet.push(margins)
}

fn viewport_fields(state: &State) -> iced::widget::Column<'_, Message> {
    let scales: Vec<(String, String)> = state
        .drawing
        .scales
        .iter()
        .map(|(name, _)| (name.clone(), name.clone()))
        .collect();
    let mut view = column![field(
        t!("Scale"),
        row![
            text_input("1:75", &state.scale)
                .on_input(|scale| msg(PlanSheetsMsg::Scale(scale)))
                .size(12)
                .padding([3, 6])
                .style(pl::input_style)
                .width(Length::Fixed(90.0)),
            list(scales, Some(state.scale.clone()), PlanSheetsMsg::Scale),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into(),
    )]
    .spacing(6);
    if !state.drawing.view_templates.is_empty() {
        let mut options = vec![(None, t!("None").into_owned())];
        options.extend(
            state
                .drawing
                .view_templates
                .iter()
                .map(|template| (Some(template.id), template.name.clone())),
        );
        view = view.push(field(
            t!("View template"),
            list(
                options,
                Some(state.settings.view_template),
                PlanSheetsMsg::ViewTemplate,
            ),
        ));
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::layout::plan_sheets::Drawing;

    const A3: DVec2 = DVec2::new(420.0, 297.0);
    const A1: DVec2 = DVec2::new(841.0, 594.0);

    fn plugins(ids: &[&str]) -> Vec<(String, String)> {
        ids.iter()
            .map(|id| (id.to_string(), id.to_uppercase()))
            .collect()
    }

    /// The window on a new set of A3 sheets that is ready to be made, with
    /// title blocks from `plugins`.
    fn window(ids: &[&str]) -> State {
        let drawing = Drawing {
            sets: Vec::new(),
            pages: Vec::new(),
            scales: vec![("1:1".into(), 1.0)],
            sheet_unit: 1.0,
            inches: false,
            twist: 0.0,
            view_templates: Vec::new(),
        };
        of(drawing, ids)
    }

    fn of(drawing: Drawing, ids: &[&str]) -> State {
        let mut state = State::new(drawing).offered_by(plugins(ids));
        state.set_area(DVec2::ZERO, DVec2::new(700.0, 500.0), 0.0);
        state.edit(PlanSheetsMsg::Scale("1:1".into()));
        paper(&mut state, A3);
        state
    }

    fn paper(state: &mut State, size: DVec2) {
        state.edit(PlanSheetsMsg::Width(size.x.to_string()));
        state.edit(PlanSheetsMsg::Height(size.y.to_string()));
    }

    fn choice(id: &str, margins: [f64; 4]) -> Choice {
        Choice {
            id: id.into(),
            label: format!("Office {id}"),
            margins,
        }
    }

    fn block(plugin: &str, id: &str) -> TitleBlock {
        TitleBlock {
            plugin: plugin.into(),
            id: id.into(),
        }
    }

    fn pick(state: &mut State, plugin: &str, id: &str) {
        state.edit(PlanSheetsMsg::TitleBlock(Some(block(plugin, id))));
    }

    /// Asks about the paper in the fields, and `plugin` answers with `found`.
    fn answer(state: &mut State, plugin: &str, found: Option<Vec<Choice>>) {
        let paper = state.paper_to_ask().expect("a new paper");
        state.waits_for(plugin);
        state.title_blocks_of(plugin, paper, found);
    }

    fn margins(state: &State) -> [f64; 4] {
        state.request().expect("ready").0.settings.margins.sides()
    }

    fn chosen(state: &State) -> Option<TitleBlock> {
        state.request().expect("ready").0.settings.title_block
    }

    fn rows(state: &State) -> Vec<String> {
        let options = state.title_blocks.options().expect("a field");
        options.into_iter().map(|(_, text)| text).collect()
    }

    const FREE: [f64; 4] = [25.0, 15.0, 15.0, 60.0];

    #[test]
    fn without_a_plugin_there_is_no_field_and_no_question() {
        let mut state = window(&[]);
        assert_eq!(state.title_blocks.options(), None);
        assert_eq!(state.title_blocks.notice(), None);
        assert_eq!(state.paper_to_ask(), None);
        assert_eq!(chosen(&state), None);
    }

    #[test]
    fn a_title_block_sets_the_margins_and_none_leaves_them() {
        let mut state = window(&["one"]);
        assert_eq!(rows(&state), ["None"]);
        answer(&mut state, "one", Some(vec![choice("a3", FREE)]));
        assert_eq!(rows(&state), ["None", "Office a3 (ONE)"]);
        assert_eq!(chosen(&state), None);
        pick(&mut state, "one", "a3");
        assert_eq!(margins(&state), FREE);
        assert_eq!(chosen(&state), Some(block("one", "a3")));
        state.edit(PlanSheetsMsg::TitleBlock(None));
        assert_eq!(margins(&state), FREE);
        assert_eq!(chosen(&state), None);
    }

    #[test]
    fn the_margins_are_in_the_unit_of_the_paper() {
        let mut state = window(&["one"]);
        state.edit(PlanSheetsMsg::Width("17in".into()));
        state.edit(PlanSheetsMsg::Height("11in".into()));
        let sides = [25.4, 12.7, 12.7, 50.8];
        answer(&mut state, "one", Some(vec![choice("b", sides)]));
        pick(&mut state, "one", "b");
        assert_eq!(state.margins, ["1", "0.5", "0.5", "2"]);
        assert_eq!(margins(&state), sides);
    }

    #[test]
    fn a_typed_margin_stays_and_the_others_follow_the_title_block() {
        let mut state = window(&["one"]);
        answer(&mut state, "one", Some(vec![choice("x", FREE)]));
        pick(&mut state, "one", "x");
        state.edit(PlanSheetsMsg::Margin(0, "30".into()));
        assert_eq!(margins(&state), [30.0, 15.0, 15.0, 60.0]);
        paper(&mut state, A1);
        let larger = [40.0, 20.0, 20.0, 90.0];
        answer(&mut state, "one", Some(vec![choice("x", larger)]));
        assert_eq!(margins(&state), [30.0, 20.0, 20.0, 90.0]);
        // Twice, as it follows from what it put there last.
        paper(&mut state, A3);
        answer(&mut state, "one", Some(vec![choice("x", FREE)]));
        assert_eq!(margins(&state), [30.0, 15.0, 15.0, 60.0]);
    }

    #[test]
    fn two_plugins_with_the_same_id_are_two_choices() {
        let mut state = window(&["one", "two"]);
        let paper = state.paper_to_ask().unwrap();
        for (plugin, sides) in [("one", FREE), ("two", [12.0; 4])] {
            state.waits_for(plugin);
            state.title_blocks_of(plugin, paper, Some(vec![choice("a", sides)]));
        }
        assert_eq!(rows(&state), ["None", "Office a (ONE)", "Office a (TWO)"]);
        pick(&mut state, "two", "a");
        assert_eq!(chosen(&state), Some(block("two", "a")));
        assert_eq!(margins(&state), [12.0; 4]);
    }

    /// While a width is typed the paper is another one for a moment.
    #[test]
    fn a_title_block_that_does_not_fit_the_paper_comes_back_with_the_paper() {
        let mut state = window(&["one"]);
        answer(&mut state, "one", Some(vec![choice("a3", FREE)]));
        pick(&mut state, "one", "a3");
        paper(&mut state, A1);
        answer(&mut state, "one", Some(Vec::new()));
        assert_eq!(chosen(&state), None);
        assert_eq!(rows(&state), ["None"]);
        assert_eq!(margins(&state), FREE);
        let notice = state.title_blocks.notice().unwrap();
        assert!(notice.contains("does not fit"), "{notice}");
        paper(&mut state, A3);
        answer(&mut state, "one", Some(vec![choice("a3", FREE)]));
        assert_eq!(chosen(&state), Some(block("one", "a3")));
        assert_eq!(state.title_blocks.notice(), None);
    }

    /// A set of before with a title block and margins that the user typed.
    fn with_set(ids: &[&str]) -> State {
        let made = window(&[]).request().unwrap().0.settings;
        let settings = Settings {
            title_block: Some(block("one", "a3")),
            margins: Margins::from([30.0, 15.0, 15.0, 60.0]),
            ..made
        };
        let mut state = of(
            Drawing {
                sets: vec![("Site".into(), settings)],
                pages: Vec::new(),
                scales: vec![("1:1".into(), 1.0)],
                sheet_unit: 1.0,
                inches: false,
                twist: 0.0,
                view_templates: Vec::new(),
            },
            ids,
        );
        state.edit(PlanSheetsMsg::Set(Some("Site".into())));
        state
    }

    #[test]
    fn a_set_shows_its_title_block_and_its_own_margins() {
        let mut state = with_set(&["one"]);
        answer(&mut state, "one", Some(vec![choice("a3", FREE)]));
        assert_eq!(rows(&state), ["None", "Office a3 (ONE)"]);
        assert_eq!(chosen(&state), Some(block("one", "a3")));
        assert_eq!(margins(&state), [30.0, 15.0, 15.0, 60.0]);
        // A new set after it starts without one.
        state.edit(PlanSheetsMsg::Set(None));
        assert_eq!(state.title_blocks.chosen(), None);
    }

    #[test]
    fn a_set_keeps_the_title_block_of_a_plugin_that_is_gone() {
        for ids in [&[][..], &["two"]] {
            let state = with_set(ids);
            let notice = state.title_blocks.notice().unwrap();
            assert!(notice.contains("\"one\"") && notice.contains("not loaded"));
            assert_eq!(rows(&state), ["None", "a3 (one)"]);
            assert_eq!(chosen(&state), Some(block("one", "a3")));
            assert_eq!(margins(&state), [30.0, 15.0, 15.0, 60.0]);
        }
    }

    #[test]
    fn the_sheets_wait_for_the_plugin_of_the_picked_title_block_only() {
        let mut state = window(&["one", "two"]);
        let paper_now = state.paper_to_ask().unwrap();
        state.waits_for("one");
        state.waits_for("two");
        assert!(state.request().is_ok(), "nothing is picked");
        state.title_blocks_of("one", paper_now, Some(vec![choice("a3", FREE)]));
        pick(&mut state, "one", "a3");
        assert!(state.request().is_ok(), "the other one is slow");

        paper(&mut state, A1);
        let paper_now = state.paper_to_ask().unwrap();
        state.waits_for("one");
        let error = state.request().unwrap_err();
        assert!(error.contains("being read"), "{error}");
        state.stop_waiting();
        assert_eq!(chosen(&state), Some(block("one", "a3")), "it is not known");
        // Its answer is too late for the list.
        state.title_blocks_of("one", paper_now, Some(Vec::new()));
        assert_eq!(chosen(&state), Some(block("one", "a3")));
    }

    #[test]
    fn an_answer_for_another_paper_is_not_taken() {
        let mut state = window(&["one"]);
        let old = state.paper_to_ask().unwrap();
        state.waits_for("one");
        assert_eq!(state.paper_to_ask(), None, "asked once");
        paper(&mut state, A1);
        assert_eq!(state.paper_to_ask(), Some(A1));
        state.waits_for("one");
        state.title_blocks_of("one", old, Some(vec![choice("a3", FREE)]));
        assert_eq!(rows(&state), ["None"]);
        state.title_blocks_of("one", A1, None);
        assert_eq!(rows(&state), ["None"]);
        // A width that does not read is no paper to ask about.
        state.edit(PlanSheetsMsg::Width("wide".into()));
        assert_eq!(state.paper_to_ask(), None);
    }

    #[test]
    fn a_message_of_the_command_reads_as_a_sentence_in_the_window() {
        for (error, shown) in [
            ("PLANSHEETS: the margins leave", "The margins leave"),
            ("PLANSHEETS: \"x\" is not", "\"x\" is not"),
            ("Enter a name.", "Enter a name."),
            ("", ""),
        ] {
            assert_eq!(without_command(error), shown);
        }
    }
}
