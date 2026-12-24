//! The SECTIONVOLUMES panel: the alignment, the pairs of surfaces, where
//! the stations come from, the widths and the table's settings. Work out
//! shows the mass table here; Write puts the section lines and the table in
//! the drawing as one undo step.

use crate::modules::civil::section_volumes::{Request, Stations};
use crate::modules::civil::sections::job::Pair;
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, checkbox, column, container, pick_list, progress_bar, row, scrollable, text, text_input};
use iced::{Element, Fill};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct State {
    pub alignments: Vec<String>,
    pub alignment: Option<String>,
    pub surfaces: Vec<String>,
    /// FROM and TO of each pair.
    pub pairs: Vec<(Option<String>, Option<String>)>,
    /// The sample line groups of the drawing.
    pub groups: Vec<String>,
    pub use_group: bool,
    pub group: Option<String>,
    pub interval: String,
    pub start: String,
    pub end: String,
    pub extra: String,
    pub gap: String,
    pub key_points: bool,
    pub left: String,
    pub right: String,
    pub curve: bool,
    pub decimals: String,
    pub name: String,
    pub draw_table: bool,
    pub at_x: String,
    pub at_y: String,
    pub height: String,
    pub csv: String,
    /// The mass table worked out for `worked`, as text.
    pub report: Option<String>,
    /// The command line the shown table was worked out for.
    pub worked: Option<String>,
    pub error: Option<String>,
    pub running: Option<Running>,
}

#[derive(Clone, Debug)]
pub struct Running {
    /// Sections cut so far.
    pub done: Arc<AtomicUsize>,
    pub total: usize,
    pub started: iced::time::Instant,
}

impl Running {
    /// Work that ends at once shows no bar.
    pub fn shown(&self, now: iced::time::Instant) -> bool {
        now.saturating_duration_since(self.started) >= iced::time::Duration::from_millis(400)
    }
}

#[derive(Debug, Clone)]
pub enum SectionVolumesMsg {
    Alignment(String),
    Base(usize, String),
    Design(usize, String),
    AddPair,
    RemovePair(usize),
    UseGroup(bool),
    Group(String),
    Interval(String),
    Start(String),
    End(String),
    Extra(String),
    Gap(String),
    KeyPoints(bool),
    Left(String),
    Right(String),
    Curve(bool),
    Decimals(String),
    Name(String),
    DrawTable(bool),
    AtX(String),
    AtY(String),
    Height(String),
    Csv(String),
    /// Work the table out and show it.
    WorkOut,
    /// Write what was worked out into the drawing.
    Write,
    /// Stop the background work.
    Cancel,
    /// The background job of this number has finished.
    Done(u64),
}

/// A typed number; none for anything else.
fn value(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A typed number, none when the field is empty, an error when it is not a
/// number.
fn optional(text: &str, what: &str) -> Result<Option<f64>, String> {
    match text.trim() {
        "" => Ok(None),
        typed => value(typed).map(Some).ok_or_else(|| crate::tf!("{} is not a number.", what).into_owned()),
    }
}

impl State {
    pub fn update(&mut self, msg: SectionVolumesMsg) {
        use SectionVolumesMsg as M;
        self.error = None;
        match msg {
            M::Alignment(v) => self.alignment = Some(v),
            M::Base(k, v) => self.pairs.get_mut(k).into_iter().for_each(|p| p.0 = Some(v.clone())),
            M::Design(k, v) => self.pairs.get_mut(k).into_iter().for_each(|p| p.1 = Some(v.clone())),
            M::AddPair => self.pairs.push((None, None)),
            M::RemovePair(k) if k < self.pairs.len() && self.pairs.len() > 1 => {
                self.pairs.remove(k);
            }
            M::RemovePair(_) => {}
            M::UseGroup(v) => self.use_group = v,
            M::Group(v) => self.group = Some(v),
            M::Interval(v) => self.interval = v,
            M::Start(v) => self.start = v,
            M::End(v) => self.end = v,
            M::Extra(v) => self.extra = v,
            M::Gap(v) => self.gap = v,
            M::KeyPoints(v) => self.key_points = v,
            M::Left(v) => self.left = v,
            M::Right(v) => self.right = v,
            M::Curve(v) => self.curve = v,
            M::Decimals(v) => self.decimals = v,
            M::Name(v) => self.name = v,
            M::DrawTable(v) => self.draw_table = v,
            M::AtX(v) => self.at_x = v,
            M::AtY(v) => self.at_y = v,
            M::Height(v) => self.height = v,
            M::Csv(v) => self.csv = v,
            M::WorkOut | M::Write | M::Cancel | M::Done(_) => {}
        }
    }

    /// What Work out and Write run, or what is still needed.
    pub fn request(&self) -> Result<Request, String> {
        let alignment = self.alignment.clone().ok_or_else(|| t!("Choose the alignment.").into_owned())?;
        let mut pairs = Vec::new();
        for (base, design) in &self.pairs {
            match (base, design) {
                (Some(base), Some(design)) if base != design => pairs.push(Pair { base: base.clone(), design: design.clone() }),
                (Some(_), Some(_)) => return Err(t!("A pair compares two different surfaces.").into_owned()),
                _ => return Err(t!("Choose both surfaces of each pair.").into_owned()),
            }
        }
        if pairs.is_empty() {
            return Err(t!("Choose both surfaces of each pair.").into_owned());
        }
        let stations = match self.use_group {
            true => Stations::Group(self.group.clone().ok_or_else(|| t!("Choose the sample line group.").into_owned())?),
            false => {
                let interval = value(&self.interval).filter(|v| *v > 0.0).ok_or_else(|| t!("Type the interval between sections (more than zero).").into_owned())?;
                Stations::Interval { interval, start: optional(&self.start, &t!("Start chainage"))?, end: optional(&self.end, &t!("End chainage"))? }
            }
        };
        let width = |text: &str, what: &str| -> Result<Option<f64>, String> {
            match optional(text, what)? {
                Some(w) if w < 0.0 => Err(crate::tf!("{} is zero or more.", what).into_owned()),
                w => Ok(w),
            }
        };
        let (left, right) = (width(&self.left, &t!("Left width"))?, width(&self.right, &t!("Right width"))?);
        if !self.use_group && (left.is_none() || right.is_none()) {
            return Err(t!("Type the section widths left and right.").into_owned());
        }
        let extra = self.extra.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| value(t).ok_or_else(|| t!("The extra chainages are numbers with commas between.").into_owned())).collect::<Result<Vec<_>, _>>()?;
        let gap = optional(&self.gap, &t!("Smallest gap"))?.unwrap_or(0.0);
        if gap < 0.0 {
            return Err(t!("The smallest gap between sections must be zero or more.").into_owned());
        }
        let decimals = self.decimals.trim().parse::<usize>().ok().filter(|d| *d <= 6).ok_or_else(|| t!("Type the decimals of the table (0 to 6).").into_owned())?;
        let table = match self.draw_table {
            false => None,
            true => match (value(&self.at_x), value(&self.at_y), value(&self.height).filter(|h| *h > 0.0)) {
                (Some(x), Some(y), Some(h)) => Some(([x, y], h)),
                _ => return Err(t!("Type where the table goes (X and Y) and its text height.").into_owned()),
            },
        };
        let name = Some(self.name.trim().to_string()).filter(|n| !n.is_empty());
        let csv = Some(self.csv.trim().to_string()).filter(|c| !c.is_empty());
        Ok(Request { alignment, pairs, stations, key_points: self.key_points, extra, gap, left, right, curve: self.curve, decimals, name, table, csv, report_only: false })
    }

    /// What the table depends on: the request less where it is written.
    pub fn key(request: &Request) -> String {
        Request { table: None, csv: None, name: None, ..request.clone() }.line()
    }

    /// Whether the shown table is still the one the fields ask for.
    pub fn current(&self) -> bool {
        self.report.is_some() && self.worked.is_some() && self.request().ok().map(|r| State::key(&r)) == self.worked
    }
}

fn msg(m: SectionVolumesMsg) -> Message {
    Message::SectionVolumes(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use SectionVolumesMsg as M;
    let fixed = |w: f32| match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(w),
    };
    let wide = fixed(260.0);
    let label = |s: &'static str| text(t!(s)).size(12).width(130);
    let field = |placeholder: &'static str, value: &str, on: fn(String) -> SectionVolumesMsg| text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(wide);
    let line = |caption: &'static str, input: iced::widget::TextInput<'static, Message>| row![label(caption), input].spacing(8).align_y(iced::Center);
    let tick = |on: bool, caption: &'static str, set: fn(bool) -> SectionVolumesMsg| checkbox(on).label(t!(caption)).size(14).text_size(12).on_toggle(move |v| msg(set(v)));
    let choose = |caption: &'static str, chosen: Option<String>, list: Vec<String>, on: Box<dyn Fn(String) -> Message>| {
        row![label(caption), pick_list(chosen, list, |s: &String| s.clone()).on_select(on).placeholder(t!("Choose").into_owned()).text_size(12).width(wide)].spacing(8).align_y(iced::Center)
    };
    let busy = state.running.is_some();

    let mut page = column![choose("Alignment", state.alignment.clone(), state.alignments.clone(), Box::new(|v| msg(M::Alignment(v))))].spacing(8);
    for (k, (base, design)) in state.pairs.iter().enumerate() {
        let mut pair = row![
            text(crate::tf!("Pair {}", k + 1)).size(12).width(130),
            pick_list(base.clone(), state.surfaces.clone(), |s: &String| s.clone()).on_select(move |v| msg(M::Base(k, v))).placeholder(t!("From (base)").into_owned()).text_size(12).width(fixed(125.0)),
            pick_list(design.clone(), state.surfaces.clone(), |s: &String| s.clone()).on_select(move |v| msg(M::Design(k, v))).placeholder(t!("To (design)").into_owned()).text_size(12).width(fixed(125.0)),
        ]
        .spacing(8)
        .align_y(iced::Center);
        if state.pairs.len() > 1 {
            pair = pair.push(dialog_button(t!("Remove"), msg(M::RemovePair(k)), false));
        }
        page = page.push(pair);
    }
    page = page.push(row![dialog_button(t!("Add a pair"), msg(M::AddPair), false)]).push(text(t!("Fill is where To is above From.")).size(11).style(muted_style));
    page = page.push(tick(state.use_group, "Stations from a sample line group", M::UseGroup));
    if state.use_group {
        page = page.push(choose("Sample line group", state.group.clone(), state.groups.clone(), Box::new(|v| msg(M::Group(v)))));
        page = page.push(text(t!("The group gives the widths; typed widths stand instead.")).size(11).style(muted_style));
    } else {
        page = page.push(line("Interval", field("", &state.interval, M::Interval))).push(line("Start chainage", field("", &state.start, M::Start))).push(line("End chainage", field("", &state.end, M::End)));
    }
    page = page
        .push(tick(state.key_points, "Also at the alignment's key points", M::KeyPoints))
        .push(line("Extra chainages", field("", &state.extra, M::Extra)))
        .push(line("Smallest gap", field("", &state.gap, M::Gap)))
        .push(line("Left width", field("", &state.left, M::Left)))
        .push(line("Right width", field("", &state.right, M::Right)))
        .push(tick(state.curve, "Correct volumes on curves", M::Curve))
        .push(line("Decimals", field("", &state.decimals, M::Decimals)))
        .push(line("Name", field("", &state.name, M::Name)))
        .push(tick(state.draw_table, "Draw the table", M::DrawTable));
    if state.draw_table {
        page = page.push(line("Table X", field("", &state.at_x, M::AtX))).push(line("Table Y", field("", &state.at_y, M::AtY))).push(line("Text height", field("", &state.height, M::Height)));
    }
    page = page.push(line("CSV file", field("", &state.csv, M::Csv)));
    let request = state.request();
    if let Err(missing) = &request {
        page = page.push(text(missing.clone()).size(11).style(muted_style));
    }
    if let Some(error) = &state.error {
        page = page.push(text(error.as_str()).size(11).style(text::danger).width(fixed(440.0)));
    }
    if let Some(running) = state.running.as_ref().filter(|r| r.shown(iced::time::Instant::now())) {
        let done = running.done.load(Ordering::Relaxed).min(running.total);
        page = page.push(text(crate::tf!("Cutting section {} of {}…", done, running.total).into_owned()).size(12)).push(container(progress_bar(0.0..=running.total.max(1) as f32, done as f32).girth(iced::Length::Fixed(6.0))).width(wide));
    }
    if let Some(report) = state.report.as_ref().filter(|_| state.current()) {
        page = page.push(container(scrollable(text(report.as_str()).size(11).font(iced::Font::MONOSPACE)).direction(scrollable::Direction::Both { vertical: Default::default(), horizontal: Default::default() })).height(iced::Length::Fixed(220.0)).width(fixed(440.0)));
    }
    let ready = !busy && request.is_ok();
    page.push(
        row![
            match busy {
                true => dialog_button(t!("Cancel"), msg(M::Cancel), false),
                false => dialog_button(t!("Close"), Message::CloseModal, false),
            },
            dialog_button_styled_opt(
                t!("Work out"),
                ready.then_some(msg(M::WorkOut)),
                button::secondary
            ),
            dialog_button_styled_opt(
                t!("Write"),
                crate::ui::style::form::on_enter_maybe(
                    (ready && state.current()).then_some(msg(M::Write))
                ),
                button::primary
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> State {
        State {
            alignments: vec!["Road".into()],
            alignment: Some("Road".into()),
            surfaces: vec!["Ground".into(), "Design".into()],
            pairs: vec![(Some("Ground".into()), Some("Design".into()))],
            interval: "20".into(),
            left: "15".into(),
            right: "15".into(),
            decimals: "3".into(),
            ..State::default()
        }
    }

    #[test]
    fn work_out_waits_for_what_is_needed_and_says_what() {
        use SectionVolumesMsg as M;
        let mut s = panel();
        let r = s.request().unwrap();
        assert_eq!(r.stations, Stations::Interval { interval: 20.0, start: None, end: None });
        for (field, missing) in [(M::Interval(String::new()), "interval"), (M::Left(String::new()), "widths"), (M::Decimals(String::new()), "decimals")] {
            let mut t = s.clone();
            t.update(field);
            assert!(t.request().unwrap_err().contains(missing), "{missing}");
        }
        s.update(M::AddPair);
        assert!(s.request().is_err(), "the new pair is empty");
        s.update(M::RemovePair(1));
        s.update(M::DrawTable(true));
        assert!(s.request().is_err(), "a table needs its place");
        s.update(M::AtX("500000".into()));
        s.update(M::AtY("6900000".into()));
        s.update(M::Height("2".into()));
        assert_eq!(s.request().unwrap().table, Some(([500000.0, 6900000.0], 2.0)));
        // A group needs no interval or widths.
        s.update(M::UseGroup(true));
        s.update(M::Interval(String::new()));
        s.update(M::Left(String::new()));
        s.update(M::Right(String::new()));
        assert!(s.request().is_err());
        s.update(M::Group("SL Collection".into()));
        assert!(s.request().is_ok());
    }

    #[test]
    fn a_change_after_working_out_asks_for_it_again() {
        let mut s = panel();
        s.worked = Some(State::key(&s.request().unwrap()));
        s.report = Some("table".into());
        assert!(s.current());
        // Where it is written does not change the table.
        s.update(SectionVolumesMsg::Csv("t.csv".into()));
        assert!(s.current());
        s.update(SectionVolumesMsg::Left("16".into()));
        assert!(!s.current());
    }
}
