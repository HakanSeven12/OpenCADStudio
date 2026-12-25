//! The CONFORMSTRING dialog (#4776): the design string, an optional
//! alignment, which points, which side the road is on, the depth, the
//! tolerances in / out and above / below, the chainages to check, the gap
//! between runs, a search distance, who reported it and the report's
//! file. OK runs the command line it makes
//! (`crate::modules::civil::conform_string`).

use crate::modules::civil::conform_string::{command_line, Request, Road};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, column, pick_list, row, text, text_input, Space};
use iced::{Element, Fill};

#[derive(Clone, Debug, Default)]
pub struct State {
    /// The design strings: what the list shows, and what the command line
    /// names it by (a feature line's name, a 3D polyline's handle).
    pub strings: Vec<(String, String)>,
    pub alignments: Vec<String>,
    pub groups: Vec<String>,
    /// The chosen string's label.
    pub string: Option<String>,
    /// None: no alignment (chainage along the string).
    pub alignment: Option<String>,
    /// None: all points.
    pub group: Option<String>,
    /// None: from the alignment (left without one).
    pub road: Option<Road>,
    pub depth: String,
    pub inward: String,
    pub outward: String,
    pub above: String,
    pub below: String,
    /// Blank: from the start / to the end.
    pub start: String,
    pub end: String,
    pub gap: String,
    /// Blank: every shot.
    pub search: String,
    pub reported_by: String,
    pub file: String,
}

/// What the dialog's fields send.
#[derive(Debug, Clone)]
pub enum ConformStringMsg {
    String(String),
    Alignment(String),
    Points(String),
    Road(String),
    Depth(String),
    In(String),
    Out(String),
    Above(String),
    Below(String),
    Start(String),
    End(String),
    Gap(String),
    Search(String),
    ReportedBy(String),
    File(String),
    Ok,
}

fn none_alignment() -> String {
    t!("(none)").into_owned()
}

fn all_points() -> String {
    t!("All points").into_owned()
}

fn road_label(road: Option<Road>) -> String {
    match road {
        None | Some(Road::Alignment) => t!("The alignment's side"),
        Some(Road::Left) => t!("Left of the string"),
        Some(Road::Right) => t!("Right of the string"),
    }
    .into_owned()
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A field that may be left blank: none when blank, an error (`Err`) when
/// it is not a number.
fn optional(text: &str) -> Result<Option<f64>, ()> {
    if text.trim().is_empty() {
        Ok(None)
    } else {
        number(text).map(Some).ok_or(())
    }
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: ConformStringMsg) {
        match msg {
            ConformStringMsg::String(s) => self.string = Some(s),
            ConformStringMsg::Alignment(a) => self.alignment = (a != none_alignment()).then_some(a),
            ConformStringMsg::Points(g) => self.group = (g != all_points()).then_some(g),
            ConformStringMsg::Road(r) => {
                self.road = [Road::Left, Road::Right].into_iter().find(|&w| road_label(Some(w)) == r);
            }
            ConformStringMsg::Depth(v) => self.depth = v,
            ConformStringMsg::In(v) => self.inward = v,
            ConformStringMsg::Out(v) => self.outward = v,
            ConformStringMsg::Above(v) => self.above = v,
            ConformStringMsg::Below(v) => self.below = v,
            ConformStringMsg::Start(v) => self.start = v,
            ConformStringMsg::End(v) => self.end = v,
            ConformStringMsg::Gap(v) => self.gap = v,
            ConformStringMsg::Search(v) => self.search = v,
            ConformStringMsg::ReportedBy(v) => self.reported_by = v,
            ConformStringMsg::File(v) => self.file = v,
            ConformStringMsg::Ok => {}
        }
    }

    /// The command line OK runs; none while a field is not valid.
    pub fn command(&self) -> Option<String> {
        let label = self.string.as_ref()?;
        let string = self.strings.iter().find(|(l, _)| l == label)?.1.clone();
        let positive = |t: &str| number(t).filter(|v| *v >= 0.0);
        let start = optional(&self.start).ok()?;
        let end = optional(&self.end).ok()?;
        if let (Some(a), Some(b)) = (start, end) {
            if b < a {
                return None;
            }
        }
        let search = optional(&self.search).ok()?.filter(|v| *v > 0.0);
        if optional(&self.search).ok()?.is_some_and(|v| v < 0.0) {
            return None;
        }
        let file = self.file.trim();
        if file.is_empty() {
            return None;
        }
        Some(command_line(&Request {
            string: Some(string),
            alignment: self.alignment.clone(),
            group: self.group.clone(),
            road: Some(self.road.unwrap_or(if self.alignment.is_some() { Road::Alignment } else { Road::Left })),
            depth: Some(number(&self.depth)?),
            inward: Some(positive(&self.inward)?),
            outward: Some(positive(&self.outward)?),
            above: Some(positive(&self.above)?),
            below: Some(positive(&self.below)?),
            start,
            end,
            gap: Some(positive(&self.gap)?),
            search,
            reported_by: Some(self.reported_by.clone()).filter(|b| !b.trim().is_empty()),
            file: Some(file.to_string()),
        }))
    }
}

fn msg(m: ConformStringMsg) -> Message {
    Message::ConformString(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let label = |s: &'static str| text(t!(s)).size(12).width(170);
    let field = |placeholder: &'static str, value: &str, on: fn(String) -> ConformStringMsg| {
        text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(Fill)
    };
    let line = |name: &'static str, placeholder: &'static str, value: &str, on: fn(String) -> ConformStringMsg| {
        row![label(name), field(placeholder, value, on)].spacing(8).align_y(iced::Center)
    };
    let mut alignments = vec![none_alignment()];
    alignments.extend(state.alignments.iter().cloned());
    let mut groups = vec![all_points()];
    groups.extend(state.groups.iter().cloned());
    let labels: Vec<String> = state.strings.iter().map(|(l, _)| l.clone()).collect();
    let roads = vec![road_label(None), road_label(Some(Road::Left)), road_label(Some(Road::Right))];

    column![
        row![
            label("Design string"),
            pick_list(state.string.clone(), labels, |s: &String| s.clone())
                .on_select(|s| msg(ConformStringMsg::String(s)))
                .placeholder(t!("Select a string").into_owned())
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Alignment"),
            pick_list(Some(state.alignment.clone().unwrap_or_else(none_alignment)), alignments, |s: &String| s.clone())
                .on_select(|s| msg(ConformStringMsg::Alignment(s)))
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Points"),
            pick_list(Some(state.group.clone().unwrap_or_else(all_points)), groups, |s: &String| s.clone())
                .on_select(|s| msg(ConformStringMsg::Points(s)))
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Road side (IN)"),
            pick_list(Some(road_label(state.road.or(state.alignment.is_none().then_some(Road::Left)))), roads, |s: &String| s.clone())
                .on_select(|s| msg(ConformStringMsg::Road(s)))
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        line("Depth below design", "0", &state.depth, ConformStringMsg::Depth),
        line("Tolerance in (mm)", "20", &state.inward, ConformStringMsg::In),
        line("Tolerance out (mm)", "20", &state.outward, ConformStringMsg::Out),
        line("Tolerance above (mm)", "10", &state.above, ConformStringMsg::Above),
        line("Tolerance below (mm)", "10", &state.below, ConformStringMsg::Below),
        line("Start chainage", "", &state.start, ConformStringMsg::Start),
        line("End chainage", "", &state.end, ConformStringMsg::End),
        line("Gap between runs", "15", &state.gap, ConformStringMsg::Gap),
        line("Search distance", "", &state.search, ConformStringMsg::Search),
        line("Reported by", "", &state.reported_by, ConformStringMsg::ReportedBy),
        line("Report file (.txt)", "", &state.file, ConformStringMsg::File),
        text(t!("Blank chainages check the whole string; a blank search distance lists every shot.")).size(11),
        text(t!("A CSV with the same rows is saved beside the text report.")).size(11),
        row![
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("OK"),
                crate::ui::style::form::on_enter_maybe(
                    state
                        .command()
                        .is_some()
                        .then_some(msg(ConformStringMsg::Ok))
                ),
                button::primary
            ),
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
            strings: vec![("KB01".into(), "KB01".into()), ("3D polyline 2F1 (KERB)".into(), "2F1".into())],
            alignments: vec!["MC01".into()],
            depth: "0".into(),
            inward: "20".into(),
            outward: "20".into(),
            above: "10".into(),
            below: "10".into(),
            gap: "15".into(),
            file: r"C:\a\b.txt".into(),
            ..State::default()
        };
        assert_eq!(s.command(), None, "no string yet");
        s.update(ConformStringMsg::String("3D polyline 2F1 (KERB)".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(r#"CONFORMSTRING STRING "2F1" ROAD LEFT DEPTH 0 IN 20 OUT 20 ABOVE 10 BELOW 10 GAP 15 FILE "C:\a\b.txt""#)
        );
        s.update(ConformStringMsg::Alignment("MC01".into()));
        assert!(s.command().unwrap().contains(r#"ALIGNMENT "MC01" ROAD ALIGNMENT"#));
        s.update(ConformStringMsg::Road(road_label(Some(Road::Right))));
        assert!(s.command().unwrap().contains("ROAD RIGHT"));
        s.update(ConformStringMsg::Start("100".into()));
        s.update(ConformStringMsg::End("50".into()));
        assert_eq!(s.command(), None, "the end before the start");
        s.update(ConformStringMsg::End("250.5".into()));
        s.update(ConformStringMsg::Search("x".into()));
        assert_eq!(s.command(), None, "a search distance that is not a number");
        s.update(ConformStringMsg::Search("0.5".into()));
        assert!(s.command().unwrap().contains("START 100 END 250.5 GAP 15 SEARCH 0.5 FILE"));
        s.update(ConformStringMsg::Out("-1".into()));
        assert_eq!(s.command(), None, "a tolerance below 0");
    }
}
