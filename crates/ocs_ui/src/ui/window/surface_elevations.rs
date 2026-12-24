//! The SURFACEELEVATIONS panel: the surface, how its elevations are divided
//! and coloured, whether the colours fade into each other, and how far what
//! is under the surface shows through. Apply keeps the panel open.

use crate::modules::civil::surface_elevations::{ranges, Division, Request, MOUNTAIN_DEPTH, SCHEMES};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio};
use iced::widget::{button, checkbox, column, container, pick_list, row, space, text, text_input};
use iced::{Element, Fill};

#[derive(Clone, Debug)]
pub struct State {
    /// The drawing's surfaces: name and handle.
    pub surfaces: Vec<(String, u64)>,
    /// Each surface's lowest and highest elevation.
    pub limits: Vec<Option<(f64, f64)>>,
    pub source: Option<usize>,
    /// Ranges of a height rather than a number of them.
    pub every: bool,
    pub count: String,
    pub height: String,
    /// Empty: the surface's own limits.
    pub from: String,
    pub to: String,
    /// Index into [`SCHEMES`].
    pub scheme: usize,
    /// The water level of "Mountain and depth"; empty says it is missing.
    pub water: String,
    pub reverse: bool,
    pub fade: bool,
    /// Percent; empty leaves the surface's.
    pub transparency: String,
    /// The colours at the surface's height in other programs' 3D views.
    pub true_height: bool,
    /// What the last Apply did, or why it did nothing.
    pub said: Option<Result<String, String>>,
}

impl Default for State {
    fn default() -> Self {
        State {
            surfaces: Vec::new(),
            limits: Vec::new(),
            source: None,
            every: false,
            count: "8".into(),
            height: "0.25".into(),
            from: String::new(),
            to: String::new(),
            scheme: 0,
            water: String::new(),
            reverse: false,
            fade: true,
            transparency: String::new(),
            true_height: false,
            said: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum SurfaceElevationsMsg {
    Surface(String),
    Every(bool),
    Count(String),
    Height(String),
    From(String),
    To(String),
    Scheme(String),
    Water(String),
    Reverse(bool),
    Fade(bool),
    Transparency(String),
    TrueHeight(bool),
    Apply,
    Remove,
}

fn scheme_names() -> Vec<String> {
    let names: [std::borrow::Cow<'static, str>; SCHEMES.len()] = [
        t!("Rainbow, red high"),
        t!("Terrain"),
        t!("Blue"),
        t!("Grey"),
        t!("Mountain, green low to orange high"),
        t!("Depth, dark blue low to white"),
        t!("Mountain and depth, at a water level"),
        t!("Blue to yellow, for color-blind eyes"),
    ];
    names.into_iter().map(|n| n.into_owned()).collect()
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: SurfaceElevationsMsg) {
        use SurfaceElevationsMsg as M;
        match msg {
            M::Surface(s) => self.source = self.surfaces.iter().position(|x| x.0 == s),
            M::Every(v) => self.every = v,
            M::Count(v) => self.count = v,
            M::Height(v) => self.height = v,
            M::From(v) => self.from = v,
            M::To(v) => self.to = v,
            M::Scheme(v) => self.scheme = scheme_names().iter().position(|n| *n == v).unwrap_or(self.scheme),
            M::Water(v) => self.water = v,
            M::Reverse(v) => self.reverse = v,
            M::Fade(v) => self.fade = v,
            M::Transparency(v) => self.transparency = v,
            M::TrueHeight(v) => self.true_height = v,
            M::Apply | M::Remove => {}
        }
    }

    /// The surface and what to give it; none while a field does not read.
    /// Only the surface matters when the colours are removed (`off`).
    pub fn request(&self, off: bool) -> Option<(u64, Request)> {
        let h = self.surfaces.get(self.source?)?.1;
        if off {
            return Some((h, Request { off, ..Request::default() }));
        }
        let optional = |v: &str| match v.trim() {
            "" => Some(None),
            v => v.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some),
        };
        let division = if self.every { Division::Every(self.height.trim().parse().ok()?) } else { Division::Count(self.count.trim().parse().ok()?) };
        let transparency = optional(&self.transparency)?;
        if transparency.is_some_and(|t| !(0.0..=90.0).contains(&t)) {
            return None;
        }
        // Mountain and depth has its water level and no other way round.
        let water = self.water_level();
        let zero = if water { optional(&self.water)? } else { None };
        let request = Request { division, from: optional(&self.from)?, to: optional(&self.to)?, scheme: SCHEMES[self.scheme].into(), reverse: self.reverse && !water, fade: self.fade, zero, transparency, true_height: Some(self.true_height), ..Request::default() };
        Some((h, request))
    }

    /// Whether the scheme divides at a water level.
    fn water_level(&self) -> bool {
        SCHEMES[self.scheme] == MOUNTAIN_DEPTH
    }

    /// The colours as Apply would give them, or why it would not.
    fn preview(&self) -> Option<Result<Vec<iced::Color>, String>> {
        let (_, request) = self.request(false)?;
        let (low, high) = (*self.limits.get(self.source?)?)?;
        Some(ranges(&request, low, high).map(|r| {
            r.iter()
                .map(|(c, ..)| match c {
                    document::types::Color::Rgb { r, g, b } => iced::Color::from_rgb8(*r, *g, *b),
                    _ => iced::Color::TRANSPARENT,
                })
                .collect()
        }))
    }
}

fn msg(m: SurfaceElevationsMsg) -> Message {
    Message::SurfaceElevations(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use SurfaceElevationsMsg as M;
    // While the window is measured a field has a width of its own.
    let wide = match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(300.0),
    };
    let label = |s: &'static str| text(t!(s)).size(12).width(120);
    let field = |placeholder: String, value: &str, on: fn(String) -> SurfaceElevationsMsg| text_input(&placeholder, value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13);
    let names: Vec<String> = state.surfaces.iter().map(|s| s.0.clone()).collect();
    let chosen = state.source.and_then(|k| names.get(k).cloned());
    let own = state.source.and_then(|k| state.limits.get(k).copied().flatten());
    let limit = |v: Option<f64>| v.map(|v| format!("{v:.3}")).unwrap_or_default();
    let schemes = scheme_names();
    let mut colours = column![row![label("Colors"), pick_list(Some(schemes[state.scheme].clone()), schemes, |s: &String| s.clone()).on_select(|s| msg(M::Scheme(s))).text_size(12).width(wide)].spacing(8).align_y(iced::Center)].spacing(8);
    if state.water_level() {
        colours = colours.push(row![label("Water level"), field(String::new(), &state.water, M::Water).width(100), text(t!("Depth colors below it, mountain colors above.")).size(11).style(muted_style)].spacing(8).align_y(iced::Center));
    }
    let mut page = column![
        row![label("Surface"), pick_list(chosen, names, |s: &String| s.clone()).on_select(|s| msg(M::Surface(s))).placeholder(t!("Select a surface").into_owned()).text_size(12).width(wide)]
            .spacing(8)
            .align_y(iced::Center),
        row![
            form_radio(t!("Number of ranges"), false, Some(state.every), |v| msg(M::Every(v))),
            field("8".into(), &state.count, M::Count).width(70),
            form_radio(t!("Height of a range"), true, Some(state.every), |v| msg(M::Every(v))),
            field("0.25".into(), &state.height, M::Height).width(70),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![label("From / to elevation"), field(limit(own.map(|o| o.0)), &state.from, M::From).width(100), field(limit(own.map(|o| o.1)), &state.to, M::To).width(100)]
            .spacing(8)
            .align_y(iced::Center),
        colours,
        row![
            // Greyed out where the colours cannot go the other way round.
            checkbox(state.reverse && !state.water_level()).label(t!("Reverse")).on_toggle_maybe((!state.water_level()).then_some(|v| msg(M::Reverse(v)))).size(15).text_size(12),
            checkbox(state.fade).label(t!("Fade the colors into each other")).on_toggle(|v| msg(M::Fade(v))).size(15).text_size(12),
        ]
        .spacing(16)
        .align_y(iced::Center),
        row![label("Transparency, %"), field("0".into(), &state.transparency, M::Transparency).width(70)].spacing(8).align_y(iced::Center),
        checkbox(state.true_height).label(t!("Colors at true height in 3D (a 2D plan in other programs then shows only lines)")).on_toggle(|v| msg(M::TrueHeight(v))).size(15).text_size(12),
    ]
    .spacing(8);
    let preview = state.preview();
    if let Some(Ok(colors)) = &preview {
        let bar = colors.iter().fold(row![], |bar, c| {
            let c = *c;
            bar.push(container(space::horizontal()).width(Fill).height(16).style(move |_| container::background(c)))
        });
        page = page.push(row![text(t!("Low")).size(11), bar.width(wide), text(t!("High")).size(11)].spacing(8).align_y(iced::Center));
    }
    let line_width = match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(430.0),
    };
    let ready = matches!(preview, Some(Ok(_)));
    let (line, failed) = match (&preview, &state.said) {
        (Some(Err(e)), _) | (_, Some(Err(e))) => (e.clone(), true),
        (_, Some(Ok(said))) => (said.clone(), false),
        _ => (t!("The colors are kept in the drawing as the surface's elevation analysis.").into_owned(), false),
    };
    let line = text(line).size(11).width(line_width);
    page = page.push(if failed { line.style(text::danger) } else { line.style(muted_style) });
    page.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Remove colors"),
                state.source.is_some().then_some(msg(M::Remove)),
                button::secondary
            ),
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
        State { surfaces: vec![("Ground".into(), 0x20)], limits: vec![Some((10.0, 12.0))], source: Some(0), ..State::default() }
    }

    #[test]
    fn apply_waits_until_every_field_reads() {
        let mut s = panel();
        let (h, r) = s.request(false).unwrap();
        assert_eq!((h, r.division, r.fade, r.transparency), (0x20, Division::Count(8), true, None));
        for (good, bad) in [(SurfaceElevationsMsg::Count("5".into()), SurfaceElevationsMsg::Count("x".into())), (SurfaceElevationsMsg::From("11".into()), SurfaceElevationsMsg::From("a".into())), (SurfaceElevationsMsg::Transparency("40".into()), SurfaceElevationsMsg::Transparency("95".into()))] {
            s.update(bad);
            assert!(s.request(false).is_none());
            s.update(good);
            assert!(s.request(false).is_some());
        }
        // Reads, but makes no ranges: said in the panel.
        s.update(SurfaceElevationsMsg::From("13".into()));
        assert!(matches!(s.preview(), Some(Err(_))));
        assert!(s.request(true).unwrap().1.off);
    }

    #[test]
    fn mountain_and_depth_asks_for_its_water_level_and_does_not_reverse() {
        use crate::ui::modal::ModalSizing;
        use iced_test::simulator::Simulator;
        let mut s = panel();
        s.reverse = true;
        let shown = |s: &State| Simulator::with_size(iced::Settings::default(), (900.0, 700.0), view_window(s, ModalSizing::INTRINSIC)).find(t!("Water level").as_ref()).is_ok();
        assert!(!shown(&s));
        assert!(s.request(false).unwrap().1.reverse);
        s.update(SurfaceElevationsMsg::Scheme(t!("Mountain and depth, at a water level").into_owned()));
        assert_eq!(SCHEMES[s.scheme], MOUNTAIN_DEPTH);
        assert!(shown(&s));
        // No level: said, and nothing to apply.
        let (_, r) = s.request(false).unwrap();
        assert_eq!((r.zero, r.reverse), (None, false));
        assert!(matches!(s.preview(), Some(Err(e)) if e.contains("water level")));
        s.update(SurfaceElevationsMsg::Water("x".into()));
        assert!(s.request(false).is_none());
        s.update(SurfaceElevationsMsg::Water("11.2".into()));
        let (_, r) = s.request(false).unwrap();
        assert_eq!((r.zero, r.reverse, r.scheme.as_str()), (Some(11.2), false, MOUNTAIN_DEPTH));
        let colours = s.preview().unwrap().unwrap();
        assert!(colours.len() > 2);
        // Another scheme forgets the level and takes Reverse again.
        s.update(SurfaceElevationsMsg::Scheme(t!("Blue to yellow, for color-blind eyes").into_owned()));
        let (_, r) = s.request(false).unwrap();
        assert_eq!((r.zero, r.reverse, r.scheme.as_str()), (None, true, "BLUEYELLOW"));
        assert_eq!(scheme_names().len(), SCHEMES.len());
    }

    /// On a wide screen the window asks for the width of its fields.
    #[test]
    fn the_window_is_not_as_wide_as_the_screen() {
        use crate::ui::modal::ModalSizing;
        use iced_test::simulator::Simulator;
        let s = panel();
        let mut ui = Simulator::with_size(iced::Settings::default(), (1900.0, 900.0), view_window(&s, ModalSizing::INTRINSIC));
        for caption in ["Apply", "High"] {
            let found = ui.find(t!(caption).as_ref()).unwrap().bounds();
            assert!(found.x + found.width < 640.0, "{caption}: {found:?}");
        }
    }
}
