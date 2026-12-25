//! The SURFACEOFFSET panel: the surface (from the list or the screen), the
//! closed boundaries (none: all of it), the areas left out, the vertical offset, the name and
//! layer, and whether several boundaries make separate surfaces or the parts
//! of one. Apply makes them and keeps the panel open for the next boundaries.

use crate::modules::civil::surface_offset::{offsets, Request};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt, form_radio};
use document::Handle;
use iced::widget::{button, column, pick_list, row, text, text_input};
use iced::{Element, Fill};

#[derive(Clone, Debug, Default)]
pub struct State {
    /// The drawing's surfaces: the name shown, and the handle.
    pub surfaces: Vec<(String, u64)>,
    pub source: Option<usize>,
    /// None: the whole surface.
    pub boundaries: Vec<u64>,
    pub except: Vec<u64>,
    /// One vertical distance, or several separated by commas.
    pub offset: String,
    /// Empty: the surface's name and the offset.
    pub name: String,
    pub layers: Vec<String>,
    pub layer: String,
    /// All boundaries as the parts of one surface.
    pub one: bool,
    /// Made as it stands: a change or a new pick makes Apply ready again.
    pub made: bool,
    /// What the last Apply made, or why it made nothing.
    pub said: Option<Result<String, String>>,
}

#[derive(Debug, Clone)]
pub enum SurfaceOffsetMsg {
    Surface(String),
    PickSurface,
    PickBoundaries,
    PickExcept,
    Offset(String),
    Name(String),
    Layer(String),
    One(bool),
    Apply,
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: SurfaceOffsetMsg) {
        use SurfaceOffsetMsg as M;
        self.made = false;
        match msg {
            M::Surface(s) => self.source = self.surfaces.iter().position(|x| x.0 == s),
            M::Offset(v) => self.offset = v,
            M::Name(v) => self.name = v,
            M::Layer(v) => self.layer = v,
            M::One(v) => self.one = v,
            M::PickSurface | M::PickBoundaries | M::PickExcept | M::Apply => {}
        }
    }

    /// The surface and what to make of it; none while a field is missing.
    pub fn request(&self) -> Option<(u64, Request)> {
        let source = self.surfaces.get(self.source?)?.1;
        let offsets = offsets(&self.offset).ok().filter(|o| !o.is_empty())?;
        let handles = |v: &[u64]| v.iter().map(|h| Handle::new(*h)).collect();
        Some((
            source,
            Request {
                offsets,
                boundaries: handles(&self.boundaries),
                except: handles(&self.except),
                name: Some(self.name.trim().to_string()).filter(|n| !n.is_empty()),
                layer: Some(self.layer.clone()),
                one: self.one,
                ..Request::default()
            },
        ))
    }

    /// After Apply: ready for the next boundaries when something was made.
    /// With those gone Apply would take the whole surface, so it waits.
    pub fn applied(&mut self, made: Result<String, String>) {
        if made.is_ok() {
            self.boundaries.clear();
            self.except.clear();
            self.name.clear();
            self.made = true;
        }
        self.said = Some(made);
    }
}

fn msg(m: SurfaceOffsetMsg) -> Message {
    Message::SurfaceOffset(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use SurfaceOffsetMsg as M;
    // While the window is measured a field has a width of its own.
    let wide = match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(260.0),
    };
    let label = |s: &'static str| text(t!(s)).size(12).width(120);
    let pick = |m: SurfaceOffsetMsg| button(text(t!("Pick on screen")).size(11)).on_press(msg(m)).style(button_style(false)).padding([4, 10]);
    let field = |placeholder: String, value: &str, on: fn(String) -> SurfaceOffsetMsg| text_input(&placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(wide);
    let count = |n: usize, none: &'static str| match n {
        0 => text(t!(none)).size(12).style(muted_style).width(wide),
        n => text(crate::tf!("{} selected", n)).size(12).width(wide),
    };
    let names: Vec<String> = state.surfaces.iter().map(|s| s.0.clone()).collect();
    let chosen = state.source.and_then(|k| names.get(k).cloned());
    let default_name = match (&chosen, state.offset.trim()) {
        (Some(s), o) if !o.is_empty() && !o.contains(',') => format!("{s} {o}"),
        _ => String::new(),
    };
    let mut page = column![
        row![
            label("Surface"),
            pick_list(chosen, names, |s: &String| s.clone()).on_select(|s| msg(M::Surface(s))).placeholder(t!("Select a surface").into_owned()).text_size(12).width(wide),
            pick(M::PickSurface),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![label("Boundaries"), count(state.boundaries.len(), "The whole surface"), pick(M::PickBoundaries)].spacing(8).align_y(iced::Center),
        row![label("Leave out"), count(state.except.len(), "None selected"), pick(M::PickExcept)].spacing(8).align_y(iced::Center),
        row![label("Vertical offset"), field("-0.1".into(), &state.offset, M::Offset)].spacing(8).align_y(iced::Center),
        text(t!("A negative offset lowers. Several offsets, separated by commas, make a surface each.")).size(11).style(muted_style),
        row![label("Name"), field(default_name, &state.name, M::Name)].spacing(8).align_y(iced::Center),
        row![label("Layer"), pick_list(Some(state.layer.clone()), state.layers.clone(), |s: &String| s.clone()).on_select(|s| msg(M::Layer(s))).text_size(12).width(wide)]
            .spacing(8)
            .align_y(iced::Center),
        row![
            label("Several boundaries"),
            form_radio(t!("Separate surfaces"), false, Some(state.one), |v| msg(M::One(v))),
            form_radio(t!("One surface with several parts"), true, Some(state.one), |v| msg(M::One(v))),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(8);
    if let Some(said) = &state.said {
        let (line, failed) = match said {
            Ok(line) => (line, false),
            Err(line) => (line, true),
        };
        let line = text(line.as_str()).size(11).width(match sizing.width {
            Fill => Fill,
            _ => iced::Length::Fixed(480.0),
        });
        page = page.push(if failed { line.style(text::danger) } else { line });
    } else if state.request().is_none() {
        page = page.push(text(t!("Choose a surface and enter a vertical offset.")).size(11).style(muted_style));
    }
    let ready = !state.made && state.request().is_some();
    page.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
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

    fn panel() -> State {
        State { surfaces: vec![("Top".into(), 0x10), ("Ground".into(), 0x20)], layers: vec!["0".into()], layer: "0".into(), ..State::default() }
    }

    #[test]
    fn apply_waits_for_a_surface_and_an_offset() {
        let mut s = panel();
        assert!(s.request().is_none());
        s.update(SurfaceOffsetMsg::Surface("Ground".into()));
        assert!(s.request().is_none(), "no offset");
        s.update(SurfaceOffsetMsg::Offset("-0.04, -0.1".into()));
        assert!(s.request().unwrap().1.boundaries.is_empty(), "the whole surface");
        s.boundaries = vec![0x30, 0x31];
        s.update(SurfaceOffsetMsg::One(true));
        let (source, r) = s.request().unwrap();
        assert_eq!((source, r.offsets, r.boundaries.len(), r.one, r.name), (0x20, vec![-0.04, -0.1], 2, true, None));
        for bad in ["", "deep", ","] {
            s.update(SurfaceOffsetMsg::Offset(bad.into()));
            assert!(s.request().is_none(), "{bad}");
        }
        s.applied(Err("no".into()));
        assert_eq!(s.boundaries.len(), 2, "kept to try again");
        s.applied(Ok("made".into()));
        assert!(s.boundaries.is_empty() && s.made);
        s.update(SurfaceOffsetMsg::Offset("-0.2".into()));
        assert!(!s.made);
    }

    /// On a wide screen the window asks for the width of its fields.
    #[test]
    fn the_window_is_not_as_wide_as_the_screen() {
        use crate::ui::modal::ModalSizing;
        use iced_test::simulator::Simulator;
        let s = panel();
        let mut ui = Simulator::with_size(iced::Settings::default(), (1900.0, 900.0), view_window(&s, ModalSizing::INTRINSIC));
        for caption in ["Apply", "Pick on screen", "Several boundaries"] {
            let found = ui.find(t!(caption).as_ref()).unwrap().bounds();
            assert!(found.x + found.width < 640.0, "{caption}: {found:?}");
        }
    }
}
