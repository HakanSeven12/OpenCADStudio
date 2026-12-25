//! The CONFORMDRAINAGE dialog (#4776): the layer the design pipes are on,
//! the pipe shots, the design and as-built pits (each a point group or a
//! layer of points and blocks), the tolerances in plan,
//! level and grade, how far above the invert the shots were taken, the
//! search distance, the pit tolerances, who reported it and the report's
//! file. OK runs the command line it makes
//! (`crate::modules::civil::conform_drainage`).

use crate::modules::civil::conform_drainage::{command_line, Request, Source};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, column, pick_list, row, text, text_input, Space};
use iced::{Element, Fill};

#[derive(Clone, Debug, Default)]
pub struct State {
    /// The layers that hold lines, 3D polylines or feature lines, with
    /// how many each holds: the list shows `name (n)`.
    pub layers: Vec<(String, usize)>,
    pub groups: Vec<String>,
    /// The layers that hold points or block inserts (pits), with how
    /// many.
    pub pit_layers: Vec<(String, usize)>,
    /// The chosen layer's name.
    pub layer: Option<String>,
    /// None: all points.
    pub group: Option<String>,
    /// None: no pits checked.
    pub pits: Option<Source>,
    pub pit_shots: Option<Source>,
    pub plan: String,
    pub above: String,
    pub below: String,
    pub grade: String,
    pub height: String,
    pub search: String,
    pub pit_plan: String,
    pub pit_level: String,
    pub reported_by: String,
    pub file: String,
}

/// What the dialog's fields send.
#[derive(Debug, Clone)]
pub enum ConformDrainageMsg {
    Layer(String),
    Points(String),
    Pits(String),
    PitShots(String),
    Plan(String),
    Above(String),
    Below(String),
    Grade(String),
    Height(String),
    Search(String),
    PitPlan(String),
    PitLevel(String),
    ReportedBy(String),
    File(String),
    Ok,
}

fn all_points() -> String {
    t!("All points").into_owned()
}

fn no_pits() -> String {
    t!("(no pits)").into_owned()
}

fn layer_label((name, count): &(String, usize)) -> String {
    format!("{name} ({count})")
}

/// What the pit lists show for a layer of points and blocks.
fn pit_layer_label(layer: &(String, usize)) -> String {
    format!("{} {}", t!("Layer"), layer_label(layer))
}

/// What the pit lists show for `source`.
fn source_label(state: &State, source: &Option<Source>) -> String {
    match source {
        None => no_pits(),
        Some(Source::Group(g)) => g.clone(),
        Some(Source::Layer(l)) => {
            state.pit_layers.iter().find(|x| &x.0 == l).map_or_else(|| format!("{} {l}", t!("Layer")), pit_layer_label)
        }
    }
}

impl State {
    /// The pit source a pit list's `label` names.
    fn source(&self, label: &str) -> Option<Source> {
        if label == no_pits() {
            return None;
        }
        if let Some(l) = self.pit_layers.iter().find(|x| pit_layer_label(x) == label) {
            return Some(Source::Layer(l.0.clone()));
        }
        Some(Source::Group(label.to_string()))
    }

    /// What both pit lists offer: none, the point groups, the layers.
    fn pit_options(&self) -> Vec<String> {
        let mut options = vec![no_pits()];
        options.extend(self.groups.iter().cloned());
        options.extend(self.pit_layers.iter().map(pit_layer_label));
        options
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: ConformDrainageMsg) {
        match msg {
            ConformDrainageMsg::Layer(l) => {
                self.layer = self.layers.iter().find(|x| layer_label(x) == l).map(|x| x.0.clone()).or(Some(l));
            }
            ConformDrainageMsg::Points(g) => self.group = (g != all_points()).then_some(g),
            ConformDrainageMsg::Pits(g) => self.pits = self.source(&g),
            ConformDrainageMsg::PitShots(g) => self.pit_shots = self.source(&g),
            ConformDrainageMsg::Plan(v) => self.plan = v,
            ConformDrainageMsg::Above(v) => self.above = v,
            ConformDrainageMsg::Below(v) => self.below = v,
            ConformDrainageMsg::Grade(v) => self.grade = v,
            ConformDrainageMsg::Height(v) => self.height = v,
            ConformDrainageMsg::Search(v) => self.search = v,
            ConformDrainageMsg::PitPlan(v) => self.pit_plan = v,
            ConformDrainageMsg::PitLevel(v) => self.pit_level = v,
            ConformDrainageMsg::ReportedBy(v) => self.reported_by = v,
            ConformDrainageMsg::File(v) => self.file = v,
            ConformDrainageMsg::Ok => {}
        }
    }

    /// The command line OK runs; none while a field is not valid.
    pub fn command(&self) -> Option<String> {
        let layer = self.layer.clone()?;
        let positive = |t: &str| number(t).filter(|v| *v >= 0.0);
        if self.pits.is_some() != self.pit_shots.is_some() {
            return None;
        }
        let pits = self.pits.is_some();
        let file = self.file.trim();
        if file.is_empty() {
            return None;
        }
        Some(command_line(&Request {
            layer: Some(layer),
            group: self.group.clone(),
            pits: self.pits.clone(),
            pit_shots: self.pit_shots.clone(),
            plan: Some(positive(&self.plan)?),
            above: Some(positive(&self.above)?),
            below: Some(positive(&self.below)?),
            grade: Some(positive(&self.grade)?),
            height: Some(number(&self.height)?),
            search: Some(number(&self.search).filter(|v| *v > 0.0)?),
            pit_plan: if pits { Some(positive(&self.pit_plan)?) } else { None },
            pit_level: if pits { Some(positive(&self.pit_level)?) } else { None },
            reported_by: Some(self.reported_by.clone()).filter(|b| !b.trim().is_empty()),
            file: Some(file.to_string()),
        }))
    }
}

fn msg(m: ConformDrainageMsg) -> Message {
    Message::ConformDrainage(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let label = |s: &'static str| text(t!(s)).size(12).width(190);
    let field = |placeholder: &'static str, value: &str, on: fn(String) -> ConformDrainageMsg| {
        text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(Fill)
    };
    let line = |name: &'static str, placeholder: &'static str, value: &str, on: fn(String) -> ConformDrainageMsg| {
        row![label(name), field(placeholder, value, on)].spacing(8).align_y(iced::Center)
    };
    let pick = |name: &'static str, chosen: String, options: Vec<String>, on: fn(String) -> ConformDrainageMsg| {
        row![label(name), pick_list(Some(chosen), options, |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(12).width(Fill)]
            .spacing(8)
            .align_y(iced::Center)
    };
    let mut groups = vec![all_points()];
    groups.extend(state.groups.iter().cloned());
    let pit_options = state.pit_options();
    let labels: Vec<String> = state.layers.iter().map(layer_label).collect();
    let chosen = state.layer.as_ref().map(|l| state.layers.iter().find(|x| &x.0 == l).map_or_else(|| l.clone(), layer_label));

    column![
        row![
            label("Design pipes (layer)"),
            pick_list(chosen, labels, |s: &String| s.clone())
                .on_select(|s| msg(ConformDrainageMsg::Layer(s)))
                .placeholder(t!("Select a layer").into_owned())
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        pick("Pipe shots", state.group.clone().unwrap_or_else(all_points), groups, ConformDrainageMsg::Points),
        line("Tolerance plan (mm)", "50", &state.plan, ConformDrainageMsg::Plan),
        line("Tolerance above (mm)", "10", &state.above, ConformDrainageMsg::Above),
        line("Tolerance below (mm)", "10", &state.below, ConformDrainageMsg::Below),
        line("Tolerance grade (%)", "0.5", &state.grade, ConformDrainageMsg::Grade),
        line("Shots above invert", "0", &state.height, ConformDrainageMsg::Height),
        line("Search distance", "1", &state.search, ConformDrainageMsg::Search),
        pick("Design pits", source_label(state, &state.pits), pit_options.clone(), ConformDrainageMsg::Pits),
        pick("As-built pits", source_label(state, &state.pit_shots), pit_options, ConformDrainageMsg::PitShots),
        line("Pit tolerance plan (mm)", "50", &state.pit_plan, ConformDrainageMsg::PitPlan),
        line("Pit tolerance level (mm)", "10", &state.pit_level, ConformDrainageMsg::PitLevel),
        line("Reported by", "", &state.reported_by, ConformDrainageMsg::ReportedBy),
        line("Report file (.txt)", "", &state.file, ConformDrainageMsg::File),
        text(t!("Design pipes are drawn in the flow direction at invert level; each shot goes to the nearest pipe within the search distance.")).size(11),
        text(t!("A CSV with the same rows is saved beside the text report (and one for the pits).")).size(11),
        row![
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button_styled_opt(t!("OK"), crate::ui::style::form::on_enter_maybe(state.command().is_some().then_some(msg(ConformDrainageMsg::Ok))), button::primary),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(10)
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_makes_the_command_line() {
        let mut s = State {
            layers: vec![("STW".into(), 4), ("DRAIN DESIGN".into(), 12)],
            groups: vec!["Pipe shots".into(), "Design pits".into(), "Pit shots".into()],
            pit_layers: vec![("PITS-D".into(), 3), ("PITS-AB".into(), 2)],
            plan: "50".into(),
            above: "10".into(),
            below: "10".into(),
            grade: "0.5".into(),
            height: "0".into(),
            search: "1".into(),
            pit_plan: "50".into(),
            pit_level: "10".into(),
            file: r"C:\a\b.txt".into(),
            ..State::default()
        };
        assert_eq!(s.command(), None, "no layer yet");
        s.update(ConformDrainageMsg::Layer("DRAIN DESIGN (12)".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(r#"CONFORMDRAINAGE LAYER "DRAIN DESIGN" PLAN 50 ABOVE 10 BELOW 10 GRADE 0.5 HEIGHT 0 SEARCH 1 FILE "C:\a\b.txt""#)
        );
        s.update(ConformDrainageMsg::Points("Pipe shots".into()));
        s.update(ConformDrainageMsg::Pits("Design pits".into()));
        assert_eq!(s.command(), None, "design pits without as-built pits");
        s.update(ConformDrainageMsg::PitShots("Pit shots".into()));
        assert!(s
            .command()
            .unwrap()
            .contains(r#"GROUP "Pipe shots" PITS "Design pits" PITSHOTS "Pit shots" PLAN 50"#));
        assert!(s.command().unwrap().contains("SEARCH 1 PITPLAN 50 PITLEVEL 10 FILE"));
        // Design pits on one layer, as-built on another.
        assert_eq!(s.pit_options().last().map(String::as_str), Some("Layer PITS-AB (2)"));
        s.update(ConformDrainageMsg::Pits("Layer PITS-D (3)".into()));
        s.update(ConformDrainageMsg::PitShots("Layer PITS-AB (2)".into()));
        assert_eq!(source_label(&s, &s.pits), "Layer PITS-D (3)");
        assert!(s.command().unwrap().contains(r#"PITSLAYER "PITS-D" PITSHOTSLAYER "PITS-AB" PLAN 50"#));
        s.update(ConformDrainageMsg::PitShots("(no pits)".into()));
        assert_eq!(s.command(), None, "design pits without as-built pits");
        s.update(ConformDrainageMsg::PitShots("Pit shots".into()));
        s.update(ConformDrainageMsg::Search("0".into()));
        assert_eq!(s.command(), None, "a search distance of 0");
        s.update(ConformDrainageMsg::Search("1".into()));
        s.update(ConformDrainageMsg::Grade("-1".into()));
        assert_eq!(s.command(), None, "a tolerance below 0");
    }
}
