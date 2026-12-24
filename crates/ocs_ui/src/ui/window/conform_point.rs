//! The CONFORMPOINT dialog (#4776): the design points and the shots (a
//! point group or a layer each), how they are paired and the search distance, the plan check
//! and its tolerance, an alignment for the chainage / offset check,
//! whether the level is checked and its tolerances, who reported it and
//! the report's file. OK runs the command line it makes
//! (`crate::modules::civil::conform_point`).

use crate::modules::civil::conform_point::{command_line, Check, Pair, Request, Source};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, checkbox, column, pick_list, row, text, text_input, Space};
use iced::{Element, Fill};

#[derive(Clone, Debug)]
pub struct State {
    /// The point groups and layers the points can come from: what the
    /// lists show, and what it is.
    pub sources: Vec<(String, Source)>,
    pub alignments: Vec<String>,
    /// The design points' source (its label).
    pub design: Option<String>,
    /// None: every point not among the design points.
    pub asbuilt: Option<String>,
    pub pair: Pair,
    /// Blank or 0: no limit.
    pub search: String,
    /// Nearest measured in 3D.
    pub three_d: bool,
    pub check: Check,
    pub alignment: Option<String>,
    pub plan: String,
    pub level: bool,
    pub above: String,
    pub below: String,
    pub reported_by: String,
    pub file: String,
}

impl Default for State {
    fn default() -> Self {
        State {
            sources: Vec::new(),
            alignments: Vec::new(),
            design: None,
            asbuilt: None,
            pair: Pair::Nearest,
            search: String::new(),
            three_d: false,
            check: Check::Radial,
            alignment: None,
            plan: String::new(),
            level: true,
            above: String::new(),
            below: String::new(),
            reported_by: String::new(),
            file: String::new(),
        }
    }
}

/// What the dialog's fields send.
#[derive(Debug, Clone)]
pub enum ConformPointMsg {
    Design(String),
    AsBuilt(String),
    Pair(String),
    Search(String),
    Distance(String),
    Check(String),
    Alignment(String),
    Plan(String),
    Level(bool),
    Above(String),
    Below(String),
    ReportedBy(String),
    File(String),
    Ok,
}

/// What the lists call a source: a point group by its name, a layer as
/// `Layer: <name>`.
pub fn source_label(source: &Source) -> String {
    match source {
        Source::Group(name) => name.clone(),
        Source::Layer(name) => format!("{}: {name}", t!("Layer")),
    }
}

fn other_points() -> String {
    t!("All other points").into_owned()
}

fn select_alignment() -> String {
    t!("Select an alignment").into_owned()
}

fn pair_label(pair: Pair) -> String {
    match pair {
        Pair::Nearest => t!("Nearest point"),
        Pair::Description => t!("Description is the design ID"),
        Pair::DescriptionNearest => t!("Description, then nearest"),
    }
    .into_owned()
}

fn distance_label(three_d: bool) -> String {
    if three_d { t!("3D") } else { t!("2D (plan)") }.into_owned()
}

fn check_label(check: Check) -> String {
    match check {
        Check::Radial => t!("Radial (2D distance)"),
        Check::EastNorth => t!("dE / dN"),
        Check::ChainageOffset => t!("Chainage / offset"),
    }
    .into_owned()
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: ConformPointMsg) {
        match msg {
            ConformPointMsg::Design(g) => self.design = Some(g),
            ConformPointMsg::AsBuilt(g) => self.asbuilt = (g != other_points()).then_some(g),
            ConformPointMsg::Pair(p) => {
                if let Some(p) = Pair::ALL.into_iter().find(|&w| pair_label(w) == p) {
                    self.pair = p;
                }
            }
            ConformPointMsg::Search(v) => self.search = v,
            ConformPointMsg::Distance(d) => self.three_d = d == distance_label(true),
            ConformPointMsg::Check(c) => {
                if let Some(c) = Check::ALL.into_iter().find(|&w| check_label(w) == c) {
                    self.check = c;
                }
            }
            ConformPointMsg::Alignment(a) => self.alignment = (a != select_alignment()).then_some(a),
            ConformPointMsg::Plan(v) => self.plan = v,
            ConformPointMsg::Level(on) => self.level = on,
            ConformPointMsg::Above(v) => self.above = v,
            ConformPointMsg::Below(v) => self.below = v,
            ConformPointMsg::ReportedBy(v) => self.reported_by = v,
            ConformPointMsg::File(v) => self.file = v,
            ConformPointMsg::Ok => {}
        }
    }

    /// The command line OK runs; none while a field is not valid.
    pub fn command(&self) -> Option<String> {
        let find = |label: &String| self.sources.iter().find(|(l, _)| l == label).map(|(_, s)| s.clone());
        let design_label = self.design.as_ref()?;
        if self.asbuilt.as_ref() == Some(design_label) {
            return None;
        }
        let design = find(design_label)?;
        let asbuilt = match &self.asbuilt {
            None => None,
            Some(label) => Some(find(label)?),
        };
        let positive = |t: &str| number(t).filter(|v| *v >= 0.0);
        let nearest = self.pair != Pair::Description;
        let search = match self.pair {
            Pair::Description => None,
            _ if self.search.trim().is_empty() => Some(0.0),
            _ => Some(positive(&self.search)?),
        };
        let alignment = match self.check {
            Check::ChainageOffset => Some(self.alignment.clone()?),
            _ => None,
        };
        let (above, below) = if self.level { (Some(positive(&self.above)?), Some(positive(&self.below)?)) } else { (None, None) };
        let file = self.file.trim();
        if file.is_empty() {
            return None;
        }
        Some(command_line(&Request {
            design: Some(design),
            asbuilt,
            pair: Some(self.pair),
            search,
            three_d: nearest.then_some(self.three_d),
            check: Some(self.check),
            alignment,
            plan: Some(positive(&self.plan)?),
            level: Some(self.level),
            above,
            below,
            reported_by: Some(self.reported_by.clone()).filter(|b| !b.trim().is_empty()),
            file: Some(file.to_string()),
        }))
    }
}

fn msg(m: ConformPointMsg) -> Message {
    Message::ConformPoint(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let label = |s: &'static str| text(t!(s)).size(12).width(170);
    let field = |placeholder: &'static str, value: &str, on: fn(String) -> ConformPointMsg| {
        text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(Fill)
    };
    let line = |name: &'static str, placeholder: &'static str, value: &str, on: fn(String) -> ConformPointMsg| {
        row![label(name), field(placeholder, value, on)].spacing(8).align_y(iced::Center)
    };
    let picker = |name: &'static str, chosen: Option<String>, options: Vec<String>, on: fn(String) -> ConformPointMsg| {
        row![label(name), pick_list(chosen, options, |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(12).width(Fill)]
            .spacing(8)
            .align_y(iced::Center)
    };
    let labels: Vec<String> = state.sources.iter().map(|(l, _)| l.clone()).collect();
    let mut shots = vec![other_points()];
    shots.extend(labels.iter().cloned());
    let mut alignments = vec![select_alignment()];
    alignments.extend(state.alignments.iter().cloned());

    let mut form = column![
        picker("Design points", state.design.clone(), labels, ConformPointMsg::Design),
        picker("As-built points", Some(state.asbuilt.clone().unwrap_or_else(other_points)), shots, ConformPointMsg::AsBuilt),
        picker("Pair by", Some(pair_label(state.pair)), Pair::ALL.map(pair_label).to_vec(), ConformPointMsg::Pair),
    ]
    .spacing(10);
    if state.pair != Pair::Description {
        form = form
            .push(line("Search distance", "0.5", &state.search, ConformPointMsg::Search))
            .push(picker("Nearest in", Some(distance_label(state.three_d)), vec![distance_label(false), distance_label(true)], ConformPointMsg::Distance));
    }
    form = form.push(picker("Plan check", Some(check_label(state.check)), Check::ALL.map(check_label).to_vec(), ConformPointMsg::Check));
    if state.check == Check::ChainageOffset {
        form = form.push(picker(
            "Alignment",
            Some(state.alignment.clone().unwrap_or_else(select_alignment)),
            alignments,
            ConformPointMsg::Alignment,
        ));
    }
    form = form
        .push(line("Plan tolerance (mm)", "10", &state.plan, ConformPointMsg::Plan))
        .push(
            row![label("Level"), checkbox(state.level).label(t!("Check the level")).on_toggle(|on| msg(ConformPointMsg::Level(on)))]
                .spacing(8)
                .align_y(iced::Center),
        );
    if state.level {
        form = form
            .push(line("Tolerance above (mm)", "10", &state.above, ConformPointMsg::Above))
            .push(line("Tolerance below (mm)", "10", &state.below, ConformPointMsg::Below));
    }
    form = form
        .push(line("Reported by", "", &state.reported_by, ConformPointMsg::ReportedBy))
        .push(line("Report file (.txt)", "", &state.file, ConformPointMsg::File))
        .push(text(t!("Every shot is reported; a blank or 0 search distance has no limit.")).size(11))
        .push(text(t!("By description: the shot's description (or its first word) is the design point's name or number.")).size(11))
        .push(text(t!("A CSV with the same rows is saved beside the text report.")).size(11))
        .push(
            row![
                Space::new().width(Fill),
                dialog_button(t!("Cancel"), Message::CloseModal, false),
                dialog_button_styled_opt(t!("OK"), crate::ui::style::form::on_enter_maybe(state.command().is_some().then_some(msg(ConformPointMsg::Ok))), button::primary),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    form.padding(12).width(sizing.width).height(sizing.height).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_makes_the_command_line() {
        let sources = [Source::Group("Design pits".into()), Source::Group("Pit shots".into()), Source::Layer("PIT ASBUILT".into())];
        let mut s = State {
            sources: sources.iter().map(|x| (source_label(x), x.clone())).collect(),
            alignments: vec!["MC01".into()],
            search: "0.5".into(),
            plan: "10".into(),
            above: "10".into(),
            below: "10".into(),
            file: r"C:\a\b.txt".into(),
            ..State::default()
        };
        assert_eq!(s.command(), None, "no design group yet");
        s.update(ConformPointMsg::Design("Design pits".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(r#"CONFORMPOINT DESIGN "Design pits" PAIR NEAREST SEARCH 0.5 DISTANCE 2D CHECK RADIAL PLAN 10 LEVEL ON ABOVE 10 BELOW 10 FILE "C:\a\b.txt""#)
        );
        s.update(ConformPointMsg::AsBuilt("Design pits".into()));
        assert_eq!(s.command(), None, "the same group twice");
        s.update(ConformPointMsg::AsBuilt(source_label(&Source::Layer("PIT ASBUILT".into()))));
        assert!(s.command().unwrap().contains(r#"ASBUILTLAYER "PIT ASBUILT" PAIR"#));
        s.update(ConformPointMsg::AsBuilt("Pit shots".into()));
        s.update(ConformPointMsg::Pair(pair_label(Pair::Description)));
        s.update(ConformPointMsg::Level(false));
        assert_eq!(
            s.command().as_deref(),
            Some(r#"CONFORMPOINT DESIGN "Design pits" ASBUILT "Pit shots" PAIR DESC CHECK RADIAL PLAN 10 LEVEL OFF FILE "C:\a\b.txt""#)
        );
        s.update(ConformPointMsg::Check(check_label(Check::ChainageOffset)));
        assert_eq!(s.command(), None, "no alignment for the chainage check");
        s.update(ConformPointMsg::Alignment("MC01".into()));
        assert!(s.command().unwrap().contains(r#"CHECK CHOFF ALIGNMENT "MC01" PLAN 10"#));
        s.update(ConformPointMsg::Pair(pair_label(Pair::DescriptionNearest)));
        s.update(ConformPointMsg::Search(String::new()));
        s.update(ConformPointMsg::Distance(distance_label(true)));
        assert!(s.command().unwrap().contains("PAIR DESCNEAREST SEARCH 0 DISTANCE 3D CHECK"), "blank search is no limit");
        s.update(ConformPointMsg::Plan("-1".into()));
        assert_eq!(s.command(), None, "a tolerance below 0");
    }
}
