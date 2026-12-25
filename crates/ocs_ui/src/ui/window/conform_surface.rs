//! The CONFORMSURFACE dialog (#4776): the design surface, an optional
//! alignment, which points, the depth below the design, the tolerances,
//! who reported it and the report's file. OK runs the command line it
//! makes (`crate::modules::civil::conform`).

use crate::modules::civil::conform::{command_line, Request};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, column, pick_list, row, text, text_input, Space};
use iced::{Element, Fill};

#[derive(Clone, Debug, Default)]
pub struct State {
    pub surfaces: Vec<String>,
    pub alignments: Vec<String>,
    pub groups: Vec<String>,
    pub surface: Option<String>,
    /// None: no alignment (no chainages).
    pub alignment: Option<String>,
    /// None: all points.
    pub group: Option<String>,
    pub depth: String,
    pub above: String,
    pub below: String,
    pub reported_by: String,
    pub file: String,
}

/// What the dialog's fields send.
#[derive(Debug, Clone)]
pub enum ConformSurfaceMsg {
    Surface(String),
    Alignment(String),
    Points(String),
    Depth(String),
    Above(String),
    Below(String),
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

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: ConformSurfaceMsg) {
        match msg {
            ConformSurfaceMsg::Surface(s) => self.surface = Some(s),
            ConformSurfaceMsg::Alignment(a) => self.alignment = (a != none_alignment()).then_some(a),
            ConformSurfaceMsg::Points(g) => self.group = (g != all_points()).then_some(g),
            ConformSurfaceMsg::Depth(v) => self.depth = v,
            ConformSurfaceMsg::Above(v) => self.above = v,
            ConformSurfaceMsg::Below(v) => self.below = v,
            ConformSurfaceMsg::ReportedBy(v) => self.reported_by = v,
            ConformSurfaceMsg::File(v) => self.file = v,
            ConformSurfaceMsg::Ok => {}
        }
    }

    /// The command line OK runs; none while a field is not valid.
    pub fn command(&self) -> Option<String> {
        let surface = self.surface.clone()?;
        let depth = number(&self.depth)?;
        let above = number(&self.above).filter(|v| *v >= 0.0)?;
        let below = number(&self.below).filter(|v| *v >= 0.0)?;
        let file = self.file.trim();
        if file.is_empty() {
            return None;
        }
        Some(command_line(&Request {
            surface: Some(surface),
            alignment: self.alignment.clone(),
            group: self.group.clone(),
            depth: Some(depth),
            above: Some(above),
            below: Some(below),
            reported_by: Some(self.reported_by.clone()).filter(|b| !b.trim().is_empty()),
            file: Some(file.to_string()),
        }))
    }
}

fn msg(m: ConformSurfaceMsg) -> Message {
    Message::ConformSurface(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let field = |placeholder: &'static str, value: &str, on: fn(String) -> ConformSurfaceMsg| {
        text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(Fill)
    };
    let mut alignments = vec![none_alignment()];
    alignments.extend(state.alignments.iter().cloned());
    let mut groups = vec![all_points()];
    groups.extend(state.groups.iter().cloned());

    column![
        row![
            label("Design surface"),
            pick_list(state.surface.clone(), state.surfaces.clone(), |s: &String| s.clone())
                .on_select(|s| msg(ConformSurfaceMsg::Surface(s)))
                .placeholder(t!("Select a surface").into_owned())
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Alignment"),
            pick_list(Some(state.alignment.clone().unwrap_or_else(none_alignment)), alignments, |s: &String| s.clone())
                .on_select(|s| msg(ConformSurfaceMsg::Alignment(s)))
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Points"),
            pick_list(Some(state.group.clone().unwrap_or_else(all_points)), groups, |s: &String| s.clone())
                .on_select(|s| msg(ConformSurfaceMsg::Points(s)))
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![label("Depth below design"), field("0", &state.depth, ConformSurfaceMsg::Depth)].spacing(8).align_y(iced::Center),
        row![label("Tolerance above (mm)"), field("15", &state.above, ConformSurfaceMsg::Above)].spacing(8).align_y(iced::Center),
        row![label("Tolerance below (mm)"), field("15", &state.below, ConformSurfaceMsg::Below)].spacing(8).align_y(iced::Center),
        row![label("Reported by"), field("", &state.reported_by, ConformSurfaceMsg::ReportedBy)].spacing(8).align_y(iced::Center),
        row![label("Report file (.txt)"), field("", &state.file, ConformSurfaceMsg::File)].spacing(8).align_y(iced::Center),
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
                        .then_some(msg(ConformSurfaceMsg::Ok))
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
            surfaces: vec!["FSL".into()],
            alignments: vec!["MC01".into()],
            depth: "0".into(),
            above: "15".into(),
            below: "10".into(),
            file: r"C:\a\b.txt".into(),
            ..State::default()
        };
        assert_eq!(s.command(), None, "no surface yet");
        s.update(ConformSurfaceMsg::Surface("FSL".into()));
        s.update(ConformSurfaceMsg::Alignment("MC01".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(r#"CONFORMSURFACE SURFACE "FSL" ALIGNMENT "MC01" DEPTH 0 ABOVE 15 BELOW 10 FILE "C:\a\b.txt""#)
        );
        s.update(ConformSurfaceMsg::Alignment(none_alignment()));
        s.update(ConformSurfaceMsg::Below("-1".into()));
        assert_eq!(s.command(), None, "a tolerance below 0");
        s.update(ConformSurfaceMsg::Below("12".into()));
        assert!(s.command().unwrap().contains("BELOW 12 FILE"));
        assert!(!s.command().unwrap().contains("ALIGNMENT"));
    }
}
