//! The SHRINKWRAP panel: the objects, whether they are wrapped outside or
//! the spaces between them filled, the widest opening crossed, and the new
//! lines' name and layer. Every change redraws the preview; Apply draws the
//! lines and keeps the panel open.

use crate::modules::draw::draw::shrink_wrap::{size, Request};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt, form_radio};
use document::Handle;
use iced::widget::{button, checkbox, column, pick_list, row, text, text_input};
use iced::{Element, Fill};
use ocs_geom::geom2d::shrink_wrap::WrapMode;

#[derive(Clone, Debug, Default)]
pub struct State {
    pub objects: Vec<u64>,
    pub holes: bool,
    /// The spaces to fill, by a point in each; none fills all.
    pub inside: Vec<[f64; 2]>,
    pub gap: String,
    /// The smallest hole filled; empty fills all.
    pub smallest: String,
    pub heights: bool,
    pub texts: bool,
    pub name: String,
    /// The name the line gets when the field is left empty.
    pub default_name: String,
    pub layers: Vec<String>,
    pub layer: String,
    /// What the preview shows, or why there is none.
    pub found: Option<Result<String, String>>,
    /// Whether the preview shows anything to draw.
    pub ready: bool,
}

#[derive(Debug, Clone)]
pub enum ShrinkWrapMsg {
    PickObjects,
    PickInside,
    Holes(bool),
    Gap(String),
    Smallest(String),
    Heights(bool),
    Texts(bool),
    Name(String),
    Layer(String),
    Apply,
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: ShrinkWrapMsg) {
        use ShrinkWrapMsg as M;
        match msg {
            M::Holes(v) => self.holes = v,
            M::Gap(v) => self.gap = v,
            M::Smallest(v) => self.smallest = v,
            M::Heights(v) => self.heights = v,
            M::Texts(v) => self.texts = v,
            M::Name(v) => self.name = v,
            M::Layer(v) => self.layer = v,
            M::PickObjects | M::PickInside | M::Apply => {}
        }
    }

    /// What to draw; none while a field is missing or wrong.
    pub fn request(&self) -> Option<Request> {
        let given = |v: &str| Some(v.trim().to_string()).filter(|v| !v.is_empty());
        let smallest = match given(&self.smallest).filter(|_| self.holes) {
            Some(v) => size("", &v).ok()?,
            None => 0.0,
        };
        let request = Request {
            mode: match (self.holes, self.inside.is_empty()) {
                (false, _) => WrapMode::Outside,
                (true, true) => WrapMode::Holes,
                (true, false) => WrapMode::HolesAt(self.inside.clone()),
            },
            gap: size("", self.gap.trim()).ok()?,
            smallest,
            heights: self.heights,
            texts: self.texts,
            name: given(&self.name),
            layer: Some(self.layer.clone()),
            objects: self.objects.iter().map(|h| Handle::new(*h)).collect(),
        };
        (!request.objects.is_empty()).then_some(request)
    }
}

fn msg(m: ShrinkWrapMsg) -> Message {
    Message::ShrinkWrap(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use ShrinkWrapMsg as M;
    // While the window is measured a field has a width of its own.
    let measured = |width: f32| match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(width),
    };
    let wide = measured(260.0);
    let label = |s: &'static str| text(t!(s)).size(12).width(120);
    let pick = |m: ShrinkWrapMsg| button(text(t!("Pick on screen")).size(11)).on_press(msg(m)).style(button_style(false)).padding([4, 10]);
    let field = |placeholder: &str, value: &str, on: fn(String) -> ShrinkWrapMsg| text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(wide);
    let count = |n: usize, none: &'static str| match n {
        0 => text(t!(none)).size(12).style(muted_style).width(wide),
        n => text(crate::tf!("{} selected", n)).size(12).width(wide),
    };
    let mut page = column![
        row![label("Objects"), count(state.objects.len(), "None selected"), pick(M::PickObjects)].spacing(8).align_y(iced::Center),
        row![
            label("Draw"),
            form_radio(t!("Around the outside"), false, Some(state.holes), |v| msg(M::Holes(v))),
            form_radio(t!("In the spaces between"), true, Some(state.holes), |v| msg(M::Holes(v))),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(8);
    if state.holes {
        page = page
            .push(row![label("Spaces"), count(state.inside.len(), "All of them"), pick(M::PickInside)].spacing(8).align_y(iced::Center))
            .push(row![label("Smallest area"), field("0", &state.smallest, M::Smallest)].spacing(8).align_y(iced::Center));
    }
    page = page
        .push(row![label("Largest gap"), field("1", &state.gap, M::Gap)].spacing(8).align_y(iced::Center))
        .push(
            text(t!("Openings up to this wide are crossed straight. Small wraps tight, large like a rubber band. Around points: a little more than their spacing."))
                .size(11)
                .style(muted_style)
                .width(measured(480.0)),
        )
        .push(row![label("Name"), field(&state.default_name, &state.name, M::Name)].spacing(8).align_y(iced::Center))
        .push(
            row![label("Layer"), pick_list(Some(state.layer.clone()), state.layers.clone(), |s: &String| s.clone()).on_select(|s| msg(M::Layer(s))).text_size(12).width(wide)]
                .spacing(8)
                .align_y(iced::Center),
        )
        .push(checkbox(state.heights).label(t!("3D line, at the objects' elevations")).on_toggle(|v| msg(M::Heights(v))).size(14).text_size(12))
        .push(checkbox(state.texts).label(t!("Include texts")).on_toggle(|v| msg(M::Texts(v))).size(14).text_size(12));
    if let Some(found) = &state.found {
        let (line, failed) = match found {
            Ok(line) => (line, false),
            Err(line) => (line, true),
        };
        let line = text(line.as_str()).size(11).width(measured(480.0));
        page = page.push(if failed { line.style(text::danger) } else { line });
    }
    page.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Apply"),
                crate::ui::style::form::on_enter_maybe(
                    (state.ready && state.request().is_some()).then_some(msg(M::Apply))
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
        State { objects: vec![0x10], gap: "1".into(), layers: vec!["0".into()], layer: "0".into(), ready: true, ..State::default() }
    }

    #[test]
    fn apply_waits_until_every_field_reads() {
        let mut s = panel();
        assert_eq!(s.request().unwrap().mode, WrapMode::Outside);
        assert!(!s.request().unwrap().texts);
        s.update(ShrinkWrapMsg::Texts(true));
        assert!(s.request().unwrap().texts);
        s.update(ShrinkWrapMsg::Holes(true));
        s.update(ShrinkWrapMsg::Name(" PAD ".into()));
        let r = s.request().unwrap();
        assert_eq!((r.mode, r.smallest, r.name.as_deref()), (WrapMode::Holes, 0.0, Some("PAD")));
        s.inside = vec![[1.0, 2.0]];
        assert_eq!(s.request().unwrap().mode, WrapMode::HolesAt(vec![[1.0, 2.0]]));
        for bad in ["", "wide", "-1"] {
            s.update(ShrinkWrapMsg::Gap(bad.into()));
            assert!(s.request().is_none(), "{bad}");
        }
        s = panel();
        s.objects.clear();
        assert!(s.request().is_none(), "no objects");
    }

    /// On a wide screen the window asks for the width of its fields.
    #[test]
    fn the_window_is_not_as_wide_as_the_screen() {
        use crate::ui::modal::ModalSizing;
        use iced_test::simulator::Simulator;
        let mut s = panel();
        s.holes = true;
        let mut ui = Simulator::with_size(iced::Settings::default(), (1900.0, 900.0), view_window(&s, ModalSizing::INTRINSIC));
        for caption in ["Apply", "Pick on screen", "Name", "Smallest area", "Include texts"] {
            let found = ui.find(t!(caption).as_ref()).unwrap().bounds();
            assert!(found.x + found.width < 640.0, "{caption}: {found:?}");
        }
    }
}
