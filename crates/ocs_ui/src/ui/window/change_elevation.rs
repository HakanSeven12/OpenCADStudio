//! The CHANGEELEVATION window: the way (from a surface, to a level, raise or
//! lower) and that way's settings only, then whether to keep the objects and
//! make copies, or to change nothing and save a report.

use crate::modules::civil::change_elevation::{Request, Way};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio};
use iced::widget::{button, checkbox, column, container, pick_list, progress_bar, row, text, text_input};
use iced::{Element, Fill};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Surface,
    Level,
    Raise,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    /// How many objects the window works on.
    pub objects: usize,
    pub mode: Mode,
    pub surfaces: Vec<String>,
    /// How many of the objects build each surface, in `surfaces` order.
    pub building: Vec<usize>,
    pub surface: Option<String>,
    pub height: String,
    pub vertices: bool,
    pub tolerance: String,
    pub level: String,
    pub raise: String,
    pub layers: Vec<String>,
    /// The layer of the copies: one of `layers`, or a new name.
    pub layer: String,
    pub copy: bool,
    pub report_only: bool,
    pub save_report: bool,
    pub crossings: bool,
    pub file: String,
    /// Why the last Apply changed nothing.
    pub error: Option<String>,
    /// The work going on in the background.
    pub running: Option<Running>,
}

#[derive(Clone, Debug)]
pub struct Running {
    /// Objects worked out so far.
    pub done: Arc<AtomicUsize>,
    pub total: usize,
    pub started: iced::time::Instant,
    /// Worked out; the drawing is being written.
    pub writing: bool,
    /// The writing alone takes a while (many COGO points).
    pub long_write: bool,
}

impl Running {
    /// Whether the bar shows: not for work that ends at once, and at once
    /// before a write that blocks the window for long.
    pub fn shown(&self, now: iced::time::Instant) -> bool {
        (self.writing && self.long_write) || now.saturating_duration_since(self.started) >= iced::time::Duration::from_millis(400)
    }
}

#[derive(Debug, Clone)]
pub enum ChangeElevationMsg {
    Mode(Mode),
    Surface(String),
    Height(String),
    Vertices(bool),
    Tolerance(String),
    Level(String),
    Raise(String),
    Copy(bool),
    Layer(String),
    ReportOnly(bool),
    SaveReport(bool),
    Crossings(bool),
    File(String),
    Apply,
    /// Stop the background work; nothing has been written.
    Cancel,
    /// The background job of this number has worked everything out.
    Planned(u64),
    /// Write what the job of this number worked out.
    Write(u64),
}

/// A typed number; none for anything else.
fn value(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl State {
    pub fn update(&mut self, msg: ChangeElevationMsg) {
        use ChangeElevationMsg as M;
        self.error = None;
        match msg {
            M::Mode(v) => self.mode = v,
            M::Surface(v) => self.surface = Some(v),
            M::Height(v) => self.height = v,
            M::Vertices(v) => self.vertices = v,
            M::Tolerance(v) => self.tolerance = v,
            M::Level(v) => self.level = v,
            M::Raise(v) => self.raise = v,
            M::Copy(v) => self.copy = v,
            M::Layer(v) => self.layer = v,
            M::ReportOnly(v) => self.report_only = v,
            M::SaveReport(v) => self.save_report = v,
            M::Crossings(v) => self.crossings = v,
            M::File(v) => self.file = v,
            M::Apply | M::Cancel | M::Planned(_) | M::Write(_) => {}
        }
    }

    /// Crossing points are listed in a report of a surface's differences.
    pub fn crossings_usable(&self) -> bool {
        self.mode == Mode::Surface && (self.report_only || self.save_report)
    }

    /// What Apply does; none while something is missing or not a number.
    pub fn request(&self) -> Option<Request> {
        let way = match self.mode {
            Mode::Surface => Way::Surface {
                surface: self.surface.clone()?,
                height: value(&self.height)?,
                vertices: self.vertices,
                tolerance: value(&self.tolerance).filter(|t| *t > 0.0)?,
            },
            Mode::Level => Way::Level(value(&self.level)?),
            Mode::Raise => Way::Raise(value(&self.raise)?),
        };
        let layer = self.layer.trim();
        let copy = (self.copy && !self.report_only).then(|| layer.to_string());
        let file = (self.report_only || self.save_report).then(|| self.file.trim().to_string());
        if copy.as_ref().is_some_and(String::is_empty) || file.as_ref().is_some_and(String::is_empty) || self.objects == 0 {
            return None;
        }
        Some(Request { way, objects: Vec::new(), copy, report_only: self.report_only, file, crossings: self.crossings && self.crossings_usable() })
    }
}

fn msg(m: ChangeElevationMsg) -> Message {
    Message::ChangeElevation(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use ChangeElevationMsg as M;
    // While the window is measured a field has a width of its own.
    let wide = match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(280.0),
    };
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let field = |placeholder: &str, value: &str, on: Option<fn(String) -> ChangeElevationMsg>| {
        let input = text_input(placeholder, value).padding([5, 8]).size(13).width(wide);
        match on {
            Some(on) => input.on_input(move |v| msg(on(v))),
            None => input,
        }
    };
    let line = |caption: &'static str, input: iced::widget::TextInput<'static, Message>| row![label(caption), input].spacing(8).align_y(iced::Center);
    let tick = |on: bool, caption: &'static str, set: Option<fn(bool) -> ChangeElevationMsg>| {
        let b = checkbox(on).label(t!(caption)).size(14).text_size(12);
        match set {
            Some(set) => b.on_toggle(move |v| msg(set(v))),
            None => b,
        }
    };
    let way = |caption: &'static str, mode: Mode| form_radio(t!(caption), mode, Some(state.mode), |v| msg(M::Mode(v)));
    // A report changes nothing, so nothing about the change can be set.
    let change = !state.report_only;

    let mut page = column![
        text(crate::tf!("{} selected", state.objects)).size(12),
        row![way("From surface", Mode::Surface), way("To a level", Mode::Level), way("Raise or lower", Mode::Raise)].spacing(14),
    ]
    .spacing(8);
    match state.mode {
        Mode::Surface => {
            let chosen = state.surface.clone();
            page = page
                .push(
                    row![
                        label("Surface"),
                        pick_list(chosen.clone(), state.surfaces.clone(), |s: &String| s.clone()).on_select(|s| msg(M::Surface(s))).placeholder(t!("Select a surface").into_owned()).text_size(12).width(wide),
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                )
                .push(line("Height above surface", field("0.000", &state.height, Some(M::Height))))
                .push(tick(state.vertices, "Add vertices where lines cross triangles", change.then_some(M::Vertices)))
                .push(line("Arc chord tolerance", field("0.01", &state.tolerance, change.then_some(M::Tolerance))));
            let built = chosen.and_then(|s| state.surfaces.iter().position(|x| *x == s)).and_then(|k| state.building.get(k).copied()).unwrap_or(0);
            if built > 0 {
                page = page.push(text(crate::tf!("Warning: {} of the objects build this surface; it changes when it is rebuilt.", built)).size(12).style(text::danger));
            }
        }
        Mode::Level => page = page.push(line("Level", field("", &state.level, Some(M::Level)))),
        Mode::Raise => page = page.push(line("Raise by", field("-0.150", &state.raise, Some(M::Raise)))).push(text(t!("A negative value lowers.")).size(11).style(muted_style)),
    }
    page = page.push(tick(state.copy && change, "Make a new copy", change.then_some(M::Copy)));
    if state.copy && change {
        let existing = state.layers.iter().find(|l| **l == state.layer).cloned();
        page = page.push(
            row![
                label("Layer of the copies"),
                pick_list(existing, state.layers.clone(), |s: &String| s.clone()).on_select(|s| msg(M::Layer(s))).placeholder(t!("New layer").into_owned()).text_size(12).width(150),
                text_input("", &state.layer).on_input(|v| msg(M::Layer(v))).padding([5, 8]).size(13).width(match sizing.width {
                    Fill => Fill,
                    _ => iced::Length::Fixed(122.0),
                }),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    page = page.push(tick(state.report_only, "Report only", Some(M::ReportOnly)));
    if !state.report_only {
        page = page.push(tick(state.save_report, "Save a report", Some(M::SaveReport)));
    }
    if state.report_only || state.save_report {
        page = page.push(line("Report file", field("report.txt", &state.file, Some(M::File))));
    }
    let usable = state.crossings_usable();
    page = page.push(tick(state.crossings && usable, "List crossing points in the report", usable.then_some(M::Crossings)));
    if let Some(error) = &state.error {
        page = page.push(text(error.as_str()).size(11).style(text::danger).width(match sizing.width {
            Fill => Fill,
            _ => iced::Length::Fixed(440.0),
        }));
    }
    if let Some(running) = state.running.as_ref().filter(|r| r.shown(iced::time::Instant::now())) {
        let done = running.done.load(Ordering::Relaxed).min(running.total);
        let line = match running.writing {
            true => crate::tf!("Writing {} objects to the drawing…", running.total),
            false => crate::tf!("Working out {} of {} objects…", done, running.total),
        };
        page = page.push(text(line.into_owned()).size(12)).push(container(progress_bar(0.0..=running.total.max(1) as f32, done as f32).girth(iced::Length::Fixed(6.0))).width(wide));
    }
    let busy = state.running.is_some();
    let ready = !busy && state.request().is_some();
    page.push(
        row![
            match busy {
                true => dialog_button(t!("Cancel"), msg(M::Cancel), false),
                false => dialog_button(t!("Close"), Message::CloseModal, false),
            },
            dialog_button_styled_opt(
                t!("Apply"),
                crate::ui::style::form::on_enter_maybe(ready.then_some(msg(M::Apply))),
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

    fn window() -> State {
        State { objects: 2, surfaces: vec!["Top".into()], surface: Some("Top".into()), height: "0.000".into(), vertices: true, tolerance: "0.01".into(), layer: "0".into(), ..State::default() }
    }

    #[test]
    fn apply_waits_for_what_the_way_needs() {
        use ChangeElevationMsg as M;
        let mut s = window();
        assert!(matches!(s.request().unwrap().way, Way::Surface { height, vertices: true, .. } if height == 0.0));
        for bad in ["", "x", "inf"] {
            s.update(M::Height(bad.into()));
            assert!(s.request().is_none(), "{bad}");
        }
        s.update(M::Mode(Mode::Level));
        assert!(s.request().is_none(), "no level is guessed");
        s.update(M::Level("12.5".into()));
        assert_eq!(s.request().unwrap().way, Way::Level(12.5));
        s.update(M::Mode(Mode::Raise));
        assert!(s.request().is_none());
        s.update(M::Raise("+0.15".into()));
        assert_eq!(s.request().unwrap().way, Way::Raise(0.15));
        s.update(M::Copy(true));
        s.update(M::Layer(" ".into()));
        assert!(s.request().is_none(), "a copy needs a layer");
        // A report only copies nothing and needs a file.
        s.update(M::ReportOnly(true));
        assert!(s.request().is_none());
        s.update(M::File("r.txt".into()));
        let r = s.request().unwrap();
        assert_eq!((r.copy, r.report_only, r.file.as_deref()), (None, true, Some("r.txt")));
        s.objects = 0;
        assert!(s.request().is_none());
    }

    #[test]
    fn crossing_points_go_only_with_a_report_from_a_surface() {
        use ChangeElevationMsg as M;
        let mut s = window();
        let listed = |s: &State| s.request().unwrap().crossings;
        s.update(M::Crossings(true));
        assert!(!s.crossings_usable() && !listed(&s), "no report is made");
        s.update(M::SaveReport(true));
        s.update(M::File("r.txt".into()));
        assert!(s.crossings_usable() && listed(&s));
        s.update(M::SaveReport(false));
        s.update(M::ReportOnly(true));
        assert!(s.crossings_usable() && listed(&s));
        s.update(M::Mode(Mode::Level));
        s.update(M::Level("8".into()));
        assert!(!s.crossings_usable() && !listed(&s), "not from a surface");
    }

    #[test]
    fn a_short_job_shows_no_bar() {
        let started = iced::time::Instant::now();
        let running = Running { done: Default::default(), total: 1_000, started, writing: false, long_write: true };
        assert!(!running.shown(started + iced::time::Duration::from_millis(399)));
        assert!(running.shown(started + iced::time::Duration::from_millis(400)));
    }
}
