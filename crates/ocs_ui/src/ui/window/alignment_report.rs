//! The ALIGNMENTREPORT panel: the alignment, its layout profile and the
//! decimals at the top, the set-out table's interval and offsets, the files
//! and the points option, and the report below, the geometry or the set-out
//! table. What it runs is the command line it stands for, so the panel and
//! the line say and refuse the same. No decimals, interval or offset is
//! filled in for the user: they belong to the job.

use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::Element;

use crate::modules::civil::alignment_report::{parse, Request};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio};

/// No profile: the report has no levels and no vertical geometry.
pub const NO_PROFILE: &str = "(none)";

/// Which part of the report the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Geometry,
    Setout,
}

/// What the last Report worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub geometry: String,
    pub setout: Option<String>,
    /// What it said: notes, files saved, points added.
    pub notes: Vec<String>,
}

/// The fields as typed.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The drawing's alignments, each with its layout profiles.
    pub profiles: Vec<(String, Vec<String>)>,
    pub alignment: Option<String>,
    pub profile: Option<String>,
    pub decimals: String,
    pub seconds: String,
    pub interval: String,
    pub left: String,
    pub right: String,
    pub text_file: String,
    pub csv_file: String,
    pub points: bool,
    pub page: Page,
    pub shown: Option<Result<Shown, String>>,
}

#[derive(Debug, Clone)]
pub enum AlignmentReportMsg {
    Alignment(String),
    Profile(String),
    Decimals(String),
    Seconds(String),
    Interval(String),
    Left(String),
    Right(String),
    TextFile(String),
    CsvFile(String),
    Points(bool),
    Page(Page),
    Report,
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: AlignmentReportMsg) {
        use AlignmentReportMsg as M;
        match msg {
            M::Alignment(v) => {
                if self.alignment.as_ref() != Some(&v) {
                    self.profile = None;
                }
                self.alignment = Some(v);
            }
            M::Profile(v) => self.profile = (v != NO_PROFILE).then_some(v),
            M::Decimals(v) => self.decimals = v,
            M::Seconds(v) => self.seconds = v,
            M::Interval(v) => self.interval = v,
            M::Left(v) => self.left = v,
            M::Right(v) => self.right = v,
            M::TextFile(v) => self.text_file = v,
            M::CsvFile(v) => self.csv_file = v,
            M::Points(v) => self.points = v,
            M::Page(p) => self.page = p,
            M::Report => {}
        }
    }

    /// The layout profiles of the chosen alignment.
    pub fn profile_names(&self) -> Vec<String> {
        let mut out = vec![NO_PROFILE.to_string()];
        if let Some((_, names)) = self.profiles.iter().find(|(a, _)| Some(a) == self.alignment.as_ref()) {
            out.extend(names.iter().cloned());
        }
        out
    }

    /// The command line the fields stand for; what is missing or wrong is
    /// said instead.
    pub fn command_line(&self) -> Result<String, String> {
        let quote = |v: &str| format!("\"{}\"", v.trim().replace('"', ""));
        let mut line = crate::modules::civil::alignment_report::NAME.to_string();
        let mut push = |key: &str, value: String| {
            line.push(' ');
            line.push_str(key);
            line.push(' ');
            line.push_str(&value);
        };
        if let Some(a) = &self.alignment {
            push("ALIGNMENT", quote(a));
        }
        if let Some(p) = &self.profile {
            push("PROFILE", quote(p));
        }
        for (key, value) in [("DECIMALS", &self.decimals), ("SECONDS", &self.seconds), ("INTERVAL", &self.interval)] {
            if !value.trim().is_empty() {
                push(key, value.trim().to_string());
            }
        }
        for (key, value) in [("LEFT", &self.left), ("RIGHT", &self.right), ("TEXT", &self.text_file), ("CSV", &self.csv_file)] {
            if !value.trim().is_empty() {
                push(key, quote(value));
            }
        }
        if self.points {
            push("POINTS", "YES".to_string());
        }
        // The line is read back, so that the panel refuses what the line
        // refuses, and says what the report still needs.
        parse(&line)?.options()?;
        Ok(line)
    }

    pub fn request(&self) -> Result<Request, String> {
        parse(&self.command_line()?)
    }
}

fn msg(m: AlignmentReportMsg) -> Message {
    Message::AlignmentReport(m)
}

/// The width of the panel's page.
const PAGE: f32 = 900.0;

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use AlignmentReportMsg as M;
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let field = |value: &str, on: fn(String) -> AlignmentReportMsg| text_input("", value).on_input(move |v| msg(on(v))).padding([4, 8]).size(12).width(200);
    let line = |name: &'static str, value: &str, on: fn(String) -> AlignmentReportMsg| row![label(name), field(value, on)].spacing(8).align_y(iced::Center);
    let pick = |name: &'static str, chosen: Option<String>, names: Vec<String>, on: fn(String) -> AlignmentReportMsg| {
        row![label(name), pick_list(chosen, names, |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(12).width(200)].spacing(8).align_y(iced::Center)
    };
    let note = |s: String| text(s).size(11).style(muted_style).width(400);

    let alignments: Vec<String> = state.profiles.iter().map(|(a, _)| a.clone()).collect();
    let profile = Some(state.profile.clone().unwrap_or_else(|| NO_PROFILE.to_string()));
    let left = column![
        pick("Alignment", state.alignment.clone(), alignments, M::Alignment),
        pick("Layout profile", profile, state.profile_names(), M::Profile),
        note(t!("Levels and the vertical geometry come from the profile; without one they are left out.").into_owned()),
        line("Decimals", &state.decimals, M::Decimals),
        line("Decimals of seconds", &state.seconds, M::Seconds),
    ]
    .spacing(6);
    let right = column![
        line("Set-out interval", &state.interval, M::Interval),
        line("Offsets left", &state.left, M::Left),
        line("Offsets right", &state.right, M::Right),
        note(t!("Offsets apart by spaces; a crossfall in % after @ (3.5@2.5), positive falls away from the centre line. Empty interval: no set-out table.").into_owned()),
        line("Text file (.txt)", &state.text_file, M::TextFile),
        line("CSV file (.csv)", &state.csv_file, M::CsvFile),
        checkbox(state.points).label(t!("Set-out points in the drawing")).on_toggle(|v| msg(M::Points(v))).size(15).text_size(12),
    ]
    .spacing(6);

    let request = state.command_line();
    let mut page = column![row![left, right].spacing(24)].spacing(8);
    match &request {
        Ok(l) => page = page.push(text(l.clone()).size(10).style(muted_style).width(PAGE)),
        Err(missing) => page = page.push(note(missing.clone())),
    }
    match &state.shown {
        Some(Ok(shown)) => {
            for n in &shown.notes {
                page = page.push(text(n.clone()).size(11).width(PAGE));
            }
            let chosen = if shown.setout.is_some() { state.page } else { Page::Geometry };
            page = page.push(
                row![
                    form_radio(t!("Geometry"), Page::Geometry, Some(chosen), |p| msg(M::Page(p))),
                    form_radio(t!("Set-out table"), Page::Setout, Some(chosen), |p| msg(M::Page(p))),
                ]
                .spacing(12),
            );
            let body = match (chosen, &shown.setout) {
                (Page::Setout, Some(s)) => s.clone(),
                _ => shown.geometry.clone(),
            };
            page = page.push(
                scrollable(text(body).size(11).font(iced::Font::MONOSPACE))
                    .direction(scrollable::Direction::Both { vertical: scrollable::Scrollbar::new(), horizontal: scrollable::Scrollbar::new() })
                    .width(PAGE)
                    .height(360),
            );
        }
        Some(Err(e)) => page = page.push(text(e.clone()).size(11).style(text::danger).width(PAGE)),
        None => {}
    }
    page.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Report"),
                crate::ui::style::form::on_enter_maybe(request.is_ok().then_some(msg(M::Report))),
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

    fn state() -> State {
        State { profiles: vec![("Road A".into(), vec!["Design".into()]), ("Road B".into(), Vec::new())], ..State::default() }
    }

    #[test]
    fn the_panel_says_what_is_missing_and_writes_the_line() {
        let mut s = state();
        assert!(s.command_line().unwrap_err().contains("alignment"));
        s.update(AlignmentReportMsg::Alignment("Road A".into()));
        assert!(s.command_line().unwrap_err().contains("decimals"));
        s.update(AlignmentReportMsg::Decimals("3".into()));
        s.update(AlignmentReportMsg::Seconds("1".into()));
        assert_eq!(s.command_line().unwrap(), "ALIGNMENTREPORT ALIGNMENT \"Road A\" DECIMALS 3 SECONDS 1");
        s.update(AlignmentReportMsg::Left("3.5@2.5 7".into()));
        assert!(s.command_line().unwrap_err().contains("interval"));
        s.update(AlignmentReportMsg::Interval("20".into()));
        s.update(AlignmentReportMsg::Profile("Design".into()));
        s.update(AlignmentReportMsg::Points(true));
        let r = s.request().unwrap();
        assert_eq!(r.profile.as_deref(), Some("Design"));
        assert_eq!(r.left.len(), 2);
        assert!(r.points);
        // A wrong number is refused as the line refuses it.
        s.update(AlignmentReportMsg::Decimals("x".into()));
        assert!(s.command_line().is_err());
    }

    #[test]
    fn another_alignment_forgets_the_profile() {
        let mut s = state();
        s.update(AlignmentReportMsg::Alignment("Road A".into()));
        assert_eq!(s.profile_names(), vec![NO_PROFILE.to_string(), "Design".to_string()]);
        s.update(AlignmentReportMsg::Profile("Design".into()));
        s.update(AlignmentReportMsg::Alignment("Road B".into()));
        assert_eq!(s.profile, None);
        assert_eq!(s.profile_names(), vec![NO_PROFILE.to_string()]);
    }
}
