//! How the title block wizard looks: the steps, the picture and the controls
//! of the step.

use iced::widget::{column, container, row, scrollable, text, text_editor, Space};
use iced::{Element, Fill, Length};
use ocs_model::catalog::paper_catalog::{self, PaperUnits};
use ocs_model::title_block::edit::Direction;
use ocs_model::title_block::{Align, Axis, Content, Field, Source, Style, MOST_REVISIONS};

use super::preview::Preview;
use super::wizard::{Kind, Number, Start, State, TitleBlockMsg, LAST_STEP};
use super::{check, danger, field, input, list, muted, value_questions};
use crate::t;
use crate::tf;
use crate::ui::message::Message;
use crate::ui::modal::ModalSizing;
use crate::ui::style::form;
use crate::ui::style::panel_look as pl;

/// The lineweights of the border, in hundredths of a millimetre.
const WEIGHTS: [i16; 7] = [25, 35, 50, 70, 100, 140, 200];

fn msg(message: TitleBlockMsg) -> Message {
    Message::TitleBlock(message)
}

fn button<'a>(label: impl Into<String>, message: Option<TitleBlockMsg>) -> Element<'a, Message> {
    pl::secondary_button(label.into(), message.map(msg))
}

fn note<'a>(words: impl Into<String>) -> Element<'a, Message> {
    text(words.into()).size(11).style(muted).into()
}

/// Two controls side by side.
fn pair<'a>(a: Element<'a, Message>, b: Element<'a, Message>) -> Element<'a, Message> {
    row![container(a).width(Fill), container(b).width(Fill)]
        .spacing(16)
        .into()
}

impl State {
    fn number_box(&self, label: impl Into<String>, number: Number) -> Element<'_, Message> {
        let shown = self.shown(number);
        let unit = match (number, self.design.sheet.units) {
            (Number::Share, _) => "",
            (_, PaperUnits::Millimeters) => "mm",
            (_, PaperUnits::Inches) => "in",
        };
        let control = pl::number_checked(
            input(&shown, move |value| {
                msg(TitleBlockMsg::Number(number, value))
            })
            .width(Length::Fixed(80.0)),
            &shown,
            self.entry_kind(number),
            pl::input_style,
        );
        field(
            label,
            row![control, text(unit).size(11).style(muted)]
                .spacing(6)
                .align_y(iced::Center),
        )
    }

    fn start_page(&self) -> Option<Element<'_, Message>> {
        let drawing = &self.drawing;
        if drawing.blocks.is_empty() && drawing.files.is_empty() {
            return None;
        }
        let mut options = vec![(Start::New, t!("New title block").into_owned())];
        for block in &drawing.blocks {
            let name = &block.name;
            options.push((
                Start::Change(name.clone()),
                tf!("Change \"{}\"", name).into_owned(),
            ));
            options.push((
                Start::Copy(name.clone()),
                tf!("Copy of \"{}\"", name).into_owned(),
            ));
        }
        options.extend(drawing.files.iter().map(|file| {
            (
                Start::Library(file.clone()),
                tf!("Library: \"{}\"", file).into_owned(),
            )
        }));
        Some(field(
            t!("Start from"),
            list(options, Some(self.start.clone()), |start| {
                msg(TitleBlockMsg::Start(start))
            }),
        ))
    }

    fn sheet_page(&self) -> Element<'_, Message> {
        let mut page = column![].spacing(8);
        if let Some(start) = self.start_page() {
            page = page.push(start);
        }
        if self.locked() {
            return page
                .push(note(tf!(
                    "The title block is in use (sheets: {}), so its paper stays. For another paper, start from a copy.",
                    self.sheets().len()
                )))
                .into();
        }
        let papers = paper_catalog::catalog()
            .iter()
            .map(|paper| (paper.display(), paper.display()))
            .collect();
        page.push(pair(
            field(
                t!("Paper size"),
                list(papers, self.paper(), |paper| {
                    msg(TitleBlockMsg::Paper(paper))
                }),
            ),
            row![
                button(t!("Turn"), Some(TitleBlockMsg::Turn)),
                note(t!("Changes between landscape and portrait.")),
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into(),
        ))
        .push(pair(
            self.number_box(t!("Width"), Number::Width),
            self.number_box(t!("Height"), Number::Height),
        ))
        .push(pair(
            self.number_box(t!("Left margin"), Number::Left),
            self.number_box(t!("Right margin"), Number::Right),
        ))
        .push(pair(
            self.number_box(t!("Top margin"), Number::Top),
            self.number_box(t!("Bottom margin"), Number::Bottom),
        ))
        .into()
    }

    fn style_page(&self) -> Element<'_, Message> {
        let mut choices = row![].spacing(10);
        for style in Style::ALL {
            let (name, about) = match style {
                Style::BottomStrip => (
                    t!("Bottom strip"),
                    t!("Along the lower edge. For wide drawings."),
                ),
                Style::RightStrip => (
                    t!("Right strip"),
                    t!("Along the right edge. For tall drawings."),
                ),
                Style::CornerBlock => (
                    t!("Corner block"),
                    t!("In the lower right corner. The most room."),
                ),
            };
            choices = choices.push(
                container(pl::list_item(
                    None,
                    name.into_owned(),
                    Some(about.into_owned()),
                    None,
                    style == self.design.style,
                    msg(TitleBlockMsg::Style(style)),
                ))
                .width(Fill),
            );
        }
        let mut sizes = row![].spacing(16);
        if self.design.style != Style::RightStrip {
            sizes = sizes.push(
                container(self.number_box(t!("Block height"), Number::AreaHeight)).width(Fill),
            );
        }
        if self.design.style != Style::BottomStrip {
            sizes = sizes
                .push(container(self.number_box(t!("Block width"), Number::AreaWidth)).width(Fill));
        }
        let weights = WEIGHTS
            .iter()
            .map(|weight| (*weight, format!("{:.2} mm", f64::from(*weight) / 100.0)))
            .collect();
        column![
            choices,
            note(t!("Another style starts with its own cells.")),
            sizes,
            pair(
                field(
                    t!("Border line"),
                    list(weights, Some(self.design.sheet.weight), |weight| {
                        msg(TitleBlockMsg::Weight(weight))
                    }),
                ),
                Space::new().into(),
            ),
        ]
        .spacing(10)
        .into()
    }

    fn cells_page(&self) -> Element<'_, Message> {
        let arrows = row![
            text(t!("Move")).size(11).style(muted),
            button("←", Some(TitleBlockMsg::Move(Direction::Left))),
            button("→", Some(TitleBlockMsg::Move(Direction::Right))),
            button("↑", Some(TitleBlockMsg::Move(Direction::Up))),
            button("↓", Some(TitleBlockMsg::Move(Direction::Down))),
            Space::new().width(10),
            button(
                t!("Split side by side"),
                Some(TitleBlockMsg::Split(Axis::Row))
            ),
            button(
                t!("Split in two rows"),
                Some(TitleBlockMsg::Split(Axis::Column))
            ),
            button(t!("Add"), Some(TitleBlockMsg::Add)),
            button(t!("Remove"), Some(TitleBlockMsg::Remove)),
        ]
        .spacing(6)
        .align_y(iced::Center);
        let kinds = self
            .kinds()
            .into_iter()
            .map(|kind| {
                let name = match kind {
                    Kind::Value => t!("Value"),
                    Kind::Text => t!("Fixed text"),
                    Kind::Logo => t!("Logo"),
                    Kind::Revisions => t!("Revisions"),
                    Kind::Empty => t!("Empty"),
                };
                (kind, name.into_owned())
            })
            .collect();
        let kind = field(
            t!("The cell has"),
            list(kinds, Some(self.kind()), |kind| {
                msg(TitleBlockMsg::Kind(kind))
            }),
        );
        let share = self.number_box(t!("Share of the row"), Number::Share);
        let mut page = column![
            note(t!(
                "Click a cell to change it. Drag it onto another cell to change their places."
            )),
            arrows,
        ]
        .spacing(8);
        page = match self.content() {
            Some(Content::Field(own)) => self.value_controls(page, kind, own),
            Some(Content::Text { align, .. }) => page
                .push(pair(
                    kind,
                    self.number_box(t!("Text height"), Number::TextHeight),
                ))
                .push(pair(
                    text_editor(&self.words)
                        .on_action(|action| msg(TitleBlockMsg::Text(action)))
                        .size(12)
                        .padding([6, 8])
                        .height(Length::Fixed(64.0))
                        .style(pl::editor)
                        .into(),
                    align_choice(*align),
                )),
            Some(Content::Revisions { rows, .. }) => page.push(pair(
                kind,
                field(
                    t!("Rows"),
                    list(numbers(MOST_REVISIONS), Some(*rows), |rows| {
                        msg(TitleBlockMsg::Lines(rows))
                    }),
                ),
            )),
            _ => page.push(pair(kind, Space::new().into())),
        };
        let mut more = row![].spacing(16);
        if self.more {
            more = more.push(container(share).width(Fill));
            if let Some(Content::Field(own)) = self.content() {
                more = more.push(
                    container(field(
                        t!("Short name"),
                        input(&own.tag, |tag| msg(TitleBlockMsg::Tag(tag))),
                    ))
                    .width(Fill),
                );
            }
        }
        page = page.push(check(
            t!("More settings"),
            self.more,
            Some(|on| msg(TitleBlockMsg::More(on))),
        ));
        if self.more {
            let styles = self
                .drawing
                .text_styles
                .iter()
                .map(|style| (style.clone(), style.clone()))
                .collect();
            page = page.push(more).push(pair(
                field(
                    t!("Text style"),
                    list(styles, Some(self.design.text_style.clone()), |style| {
                        msg(TitleBlockMsg::TextStyle(style))
                    }),
                ),
                Space::new().into(),
            ));
        }
        page.into()
    }

    fn value_controls<'a>(
        &'a self,
        page: iced::widget::Column<'a, Message>,
        kind: Element<'a, Message>,
        own: &'a Field,
    ) -> iced::widget::Column<'a, Message> {
        let shared = match &own.source {
            Source::Shared(name) => Source::Shared(name.clone()),
            _ => Source::Shared(String::new()),
        };
        let sources = [
            (Source::Sheet, t!("Different on each sheet")),
            (shared, t!("Same on every sheet")),
            (Source::LayoutName, t!("Filled in: name of the sheet")),
            (Source::FileName, t!("Filled in: name of the file")),
            (Source::PlotDate, t!("Filled in: date of the plot")),
            (Source::SaveDate, t!("Filled in: date of the last save")),
            (Source::Scale, t!("Filled in: scale of the sheet")),
        ]
        .map(|(source, name)| (source, name.into_owned()));
        let source = field(
            t!("Value"),
            list(sources.to_vec(), Some(own.source.clone()), |source| {
                msg(TitleBlockMsg::Source(source))
            }),
        );
        let beside = match &own.source {
            Source::Shared(name) => field(
                t!("Name of the value"),
                input(name, |name| msg(TitleBlockMsg::Property(name))),
            ),
            _ => Space::new().into(),
        };
        page.push(pair(
            kind,
            field(
                t!("Label"),
                input(&own.label, |label| msg(TitleBlockMsg::Label(label))),
            ),
        ))
        .push(pair(source, beside))
        .push(pair(
            self.number_box(t!("Text height"), Number::TextHeight),
            align_choice(own.align),
        ))
        .push(pair(
            field(
                t!("Lines"),
                list(numbers(4), Some(own.lines), |lines| {
                    msg(TitleBlockMsg::Lines(lines))
                }),
            ),
            Space::new().into(),
        ))
    }

    fn logo_page(&self) -> Element<'_, Message> {
        let cell = self
            .design
            .cells()
            .iter()
            .any(|cell| cell.content == Content::Logo);
        let mut page = column![note(t!(
            "Choose an SVG, PNG or JPEG file. It is kept in the drawing. You can go on without one."
        ))]
        .spacing(10);
        if !cell {
            page = page.push(note(t!(
                "No cell has a logo. Go back to the cells and give one a logo."
            )));
        }
        let choose = if self.logo.is_some() {
            t!("Choose another file")
        } else {
            t!("Choose a file")
        };
        page = page.push(
            row![
                button(choose, cell.then_some(TitleBlockMsg::PickLogo)),
                button(
                    t!("Remove the logo"),
                    self.logo.is_some().then_some(TitleBlockMsg::RemoveLogo)
                ),
            ]
            .spacing(8),
        );
        if let Some(words) = &self.note {
            page = page.push(note(words.clone()));
        }
        page.into()
    }

    fn finish_page(&self) -> Element<'_, Message> {
        let changed = self.changed();
        let mut page = column![].spacing(8);
        let sheets = self.sheets();
        match changed {
            Some(block) => {
                page = page.push(
                    text(tf!(
                        "\"{}\" changes in this drawing. Sheets that follow: {}",
                        block.name,
                        sheets.len()
                    ))
                    .size(12),
                );
                if block.by_hand {
                    page = page.push(
                        text(t!(
                            "Someone changed this block without the wizard. Those changes will be lost."
                        ))
                        .size(12)
                        .style(danger),
                    );
                }
            }
            None => {
                page = page
                    .push(field(
                        t!("Name"),
                        input(&self.name, |name| msg(TitleBlockMsg::Name(name))),
                    ))
                    .push(check(
                        t!("Keep it in this drawing"),
                        self.to_drawing,
                        Some(|on| msg(TitleBlockMsg::ToDrawing(on))),
                    ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folder = self.drawing.library.as_ref().map_or_else(
                || t!("No folder chosen").into_owned(),
                |folder| folder.display().to_string(),
            );
            page = page.push(
                row![
                    check(
                        t!("Save it in the library"),
                        self.to_library,
                        Some(|on| msg(TitleBlockMsg::ToLibrary(on))),
                    ),
                    text(folder).size(11).style(muted),
                    button(t!("Choose a folder"), Some(TitleBlockMsg::PickFolder)),
                ]
                .spacing(8)
                .align_y(iced::Center),
            );
            if self.to_library && self.drawing.has_file(self.name.trim()) {
                page = page.push(check(
                    tf!("Replace the file \"{}\"", self.name.trim()),
                    self.replace,
                    Some(|on| msg(TitleBlockMsg::Replace(on))),
                ));
            }
        }
        if !self.locked() {
            page = page.push(check(
                t!("Put it on a sheet next"),
                self.place && self.to_drawing,
                self.to_drawing
                    .then_some(|on| msg(TitleBlockMsg::Place(on))),
            ));
        }
        for part in value_questions(
            self.joins(),
            self.losses(),
            self.accept_loss,
            |property, value| msg(TitleBlockMsg::Join(property, value)),
            |on| msg(TitleBlockMsg::AcceptLoss(on)),
        ) {
            page = page.push(part);
        }
        page.into()
    }
}

fn numbers(most: u8) -> Vec<(u8, String)> {
    (1..=most).map(|n| (n, n.to_string())).collect()
}

fn align_choice<'a>(align: Align) -> Element<'a, Message> {
    let options = [
        (Align::Left, t!("Left")),
        (Align::Center, t!("Center")),
        (Align::Right, t!("Right")),
    ]
    .map(|(align, name)| (align, name.into_owned()));
    field(
        t!("Alignment"),
        list(options.to_vec(), Some(align), |align| {
            msg(TitleBlockMsg::Align(align))
        }),
    )
}

pub fn view(state: &State, sizing: ModalSizing) -> Element<'_, Message> {
    let names = [
        t!("Sheet"),
        t!("Style"),
        t!("Cells"),
        t!("Logo"),
        t!("Finish"),
    ];
    let mut steps = row![].spacing(4);
    for (n, name) in names.into_iter().enumerate() {
        steps = steps.push(
            container(pl::list_item(
                None,
                format!("{}  {name}", n + 1),
                None,
                None,
                n == state.step,
                msg(TitleBlockMsg::Step(n)),
            ))
            .width(Fill),
        );
    }
    let cells = state.step == 2;
    let preview = Preview {
        design: &state.design,
        picture: state.picture.as_ref(),
        has_logo: state.logo.is_some(),
        selected: cells.then_some(state.selected),
        problem: state.problem_cell(),
        near: cells,
        values: None,
    };
    let page = match state.step {
        0 => state.sheet_page(),
        1 => state.style_page(),
        2 => state.cells_page(),
        3 => state.logo_page(),
        _ => state.finish_page(),
    };
    let last = state.step == LAST_STEP;
    let problem = match &state.error {
        Some(error) => Some(error.clone()),
        None if last => state.request().err(),
        None => state.step_problem(state.step),
    };
    let ready = if last {
        state.request().is_ok()
    } else {
        state.step_problem(state.step).is_none()
    };
    let next = if last {
        pl::primary_button(
            t!("Finish"),
            form::on_enter_maybe(ready.then(|| msg(TitleBlockMsg::Finish))),
        )
    } else {
        pl::primary_button(
            t!("Next"),
            form::on_enter_maybe(ready.then(|| msg(TitleBlockMsg::Step(state.step + 1)))),
        )
    };
    let actions = row![
        container(text(problem.unwrap_or_default()).size(12).style(danger)).width(Fill),
        button(
            t!("Back"),
            state.step.checked_sub(1).map(TitleBlockMsg::Step),
        ),
        next,
        pl::secondary_button(t!("Cancel"), Some(Message::CloseModal)),
    ]
    .spacing(8)
    .align_y(iced::Center);
    container(
        column![
            steps,
            container(preview.view())
                // Keeps the picture off the frame.
                .padding(1)
                .width(Fill)
                .height(Fill)
                .style(pl::well_style),
            container(scrollable(container(page).padding([0, 8]).width(Fill)).spacing(4))
                .height(Length::Fixed(300.0)),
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
