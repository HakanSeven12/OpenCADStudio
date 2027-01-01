//! The VIEWEDITCORRIDORSECTION panel: a corridor's cross section at one
//! station, drawn with the ground, and the stations added by hand.

use std::sync::Arc;

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{button, column, pick_list, row, scrollable, slider, text, text_input};
use iced::{Color, Element, Fill, Point, Rectangle, Renderer, Theme};

use super::corridor_properties::Named;
use crate::entities::corridor_edit::{Cut, Cuts};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};

#[derive(Clone, Debug, Default)]
pub struct State {
    /// The id of the drawing tab the panel was opened on.
    pub tab: u64,
    pub corridors: Vec<Named>,
    pub corridor: Option<Named>,
    pub cuts: Option<Arc<Cuts>>,
    /// The section shown.
    pub at: usize,
    pub surfaces: Vec<Named>,
    pub ground: Option<Named>,
    /// The ground across the section shown.
    pub ground_line: Vec<Vec<[f64; 2]>>,
    /// The stations added by hand on each baseline.
    pub added: Vec<Vec<f64>>,
    pub station: String,
    /// Why stations are not added or removed.
    pub locked: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum CorridorSectionMsg {
    Corridor(Named),
    Show(usize),
    Station(String),
    /// Show the section nearest to the typed station.
    Go,
    Ground(Named),
    /// Add a section at the typed station.
    Add,
    /// Take away the shown section, added by hand.
    Remove,
}

/// Stations nearer than this are one.
const SAME: f64 = 1e-4;

impl State {
    pub fn shown(&self) -> Option<&Cut> {
        self.cuts.as_ref()?.cuts.get(self.at)
    }

    pub fn typed(&self) -> Result<f64, String> {
        let found = self.station.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        found.ok_or_else(|| t!("Type the station.").into_owned())
    }

    /// The section nearest to `station` on the shown baseline.
    pub fn nearest(&self, station: f64) -> Option<usize> {
        let line = self.shown()?.baseline;
        let cuts = self.cuts.as_ref()?.cuts.iter().enumerate().filter(|(_, c)| c.baseline == line);
        cuts.min_by(|a, b| (a.1.station - station).abs().total_cmp(&(b.1.station - station).abs())).map(|c| c.0)
    }

    /// Whether the shown section was added by hand.
    pub fn is_added(&self) -> bool {
        self.shown().is_some_and(|c| self.added.get(c.baseline).is_some_and(|l| l.iter().any(|s| (s - c.station).abs() < SAME)))
    }

    /// How far the shown section reaches, with some ground beside it.
    pub fn reach(&self) -> f64 {
        let widest = self.shown().into_iter().flat_map(|c| &c.points).map(|p| p.0[0].abs()).fold(0.0, f64::max);
        (widest * 1.3).max(1.0)
    }
}

fn msg(m: CorridorSectionMsg) -> Message {
    Message::CorridorSection(m)
}

struct Picture<'a>(&'a State);

impl canvas::Program<Message> for Picture<'_> {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: iced::mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let palette = theme.palette();
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), palette.background.weak.color);
        let ink = palette.background.base.text;
        let faint = ink.scale_alpha(0.4);
        let (w, h) = (bounds.width, bounds.height);
        let Some(cut) = self.0.shown().filter(|c| !c.points.is_empty()) else {
            frame.fill_text(Text { content: t!("No section to show.").into_owned(), position: Point::new(10.0, h / 2.0), color: faint, size: 12.0.into(), ..Text::default() });
            return vec![frame.into_geometry()];
        };
        let marked = || cut.strings.iter().flat_map(|m| m.crossings.iter().flatten().copied());
        let places = || cut.points.iter().map(|p| p.0).chain(marked());
        let ground = || self.0.ground_line.iter().flatten().copied();
        let ends = |at: usize, from: &mut dyn Iterator<Item = [f64; 2]>| from.fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[at]), b.max(p[at])));
        let (x0, x1) = ends(0, &mut places().chain(ground()));
        let (z0, z1) = ends(1, &mut places().chain(ground()));
        // Widths and heights in one scale.
        let (mx, my) = (30.0f32, 26.0f32);
        let scale = (f64::from(w - 2.0 * mx) / (x1 - x0).max(0.1)).min(f64::from(h - 2.0 * my) / (z1 - z0).max(0.1));
        let (xc, zc) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
        let at = |p: [f64; 2]| Point::new(w / 2.0 + ((p[0] - xc) * scale) as f32, h / 2.0 - ((p[1] - zc) * scale) as f32);
        let mut run = |points: &[[f64; 2]], colour: Color, width: f32| {
            for p in points.windows(2) {
                frame.stroke(&Path::line(at(p[0]), at(p[1])), Stroke::default().with_color(colour).with_width(width));
            }
        };
        run(&[[0.0, z0], [0.0, z1]], faint, 1.0);
        for piece in &self.0.ground_line {
            run(piece, Color::from_rgb(0.72, 0.48, 0.2), 1.5);
        }
        for (codes, places) in &cut.links {
            let has = |code: &str| codes.iter().any(|c| c == code);
            let (colour, width) = match (has("Top"), has("Datum")) {
                (true, _) => (Color::from_rgb(0.1, 0.65, 0.3), 2.0),
                (_, true) => (palette.primary.base.color, 2.0),
                _ => (faint, 1.0),
            };
            run(places, colour, width);
        }
        for p in cut.points.iter().map(|p| p.0) {
            frame.fill(&Path::circle(at(p), 2.0), ink);
        }
        // The strings a strip takes its crossfall from: a dashed line
        // between where they cross, its slope written over it.
        let string = Color::from_rgb(0.85, 0.35, 0.1);
        for mark in &cut.strings {
            for p in mark.crossings.iter().flatten() {
                let c = at(*p);
                frame.stroke(&Path::line(Point::new(c.x - 4.0, c.y - 4.0), Point::new(c.x + 4.0, c.y + 4.0)), Stroke::default().with_color(string).with_width(1.5));
                frame.stroke(&Path::line(Point::new(c.x - 4.0, c.y + 4.0), Point::new(c.x + 4.0, c.y - 4.0)), Stroke::default().with_color(string).with_width(1.5));
            }
            if let [Some(a), Some(b)] = mark.crossings {
                let dash = canvas::LineDash { segments: &[4.0, 3.0], offset: 0 };
                frame.stroke(&Path::line(at(a), at(b)), Stroke { line_dash: dash, ..Stroke::default().with_color(string).with_width(1.0) });
                let words = mark.slope.map_or_else(|| t!("no slope").into_owned(), |v| format!("{:+.2} %", v * 100.0));
                let middle = at([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
                frame.fill_text(Text { content: words, position: Point::new(middle.x - 18.0, middle.y - 18.0), color: string, size: 11.0.into(), ..Text::default() });
            }
        }
        let title = crate::tf!("Station {}", format!("{:.3}", cut.station)).into_owned();
        frame.fill_text(Text { content: title, position: Point::new(8.0, 6.0), color: ink, size: 12.0.into(), ..Text::default() });
        vec![frame.into_geometry()]
    }
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use CorridorSectionMsg as M;
    let wide = match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(620.0),
    };
    let choose = |caption: &'static str, chosen: Option<Named>, list: Vec<Named>, on: fn(Named) -> CorridorSectionMsg| {
        row![text(t!(caption)).size(12).width(70), pick_list(chosen, list, |n: &Named| n.0.clone()).on_select(move |n| msg(on(n))).placeholder(t!("Choose").into_owned()).text_size(12).width(220)].spacing(8).align_y(iced::Center)
    };
    let count = state.cuts.as_ref().map_or(0, |c| c.cuts.len());
    let last = count.saturating_sub(1);
    let go = |name: &'static str, to: usize| dialog_button_styled_opt(t!(name), (count > 0 && to != state.at).then(|| msg(M::Show(to))), button::secondary);
    let mut page = column![
        row![choose("Corridor", state.corridor.clone(), state.corridors.clone(), M::Corridor), choose("Ground", state.ground.clone(), state.surfaces.clone(), M::Ground)].spacing(16),
        iced::widget::canvas(Picture(state)).width(wide).height(260),
        slider(0..=last as u32, state.at as u32, |v| msg(M::Show(v as usize))).width(wide),
        row![
            go("First", 0),
            go("Previous", state.at.saturating_sub(1)),
            go("Next", (state.at + 1).min(last)),
            go("Last", last),
            text(crate::tf!("Section {} of {}", (state.at + 1).min(count), count).into_owned()).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(8);
    let open = state.locked.is_none();
    let is_typed = state.typed().is_ok();
    page = page.push(
        row![
            text(t!("Station")).size(12).width(70),
            text_input("", &state.station).on_input(|v| msg(M::Station(v))).on_submit(msg(M::Go)).padding([4, 8]).size(12).width(120),
            dialog_button_styled_opt(t!("Go"), is_typed.then(|| msg(M::Go)), button::secondary),
            dialog_button_styled_opt(t!("Add section"), (open && is_typed).then(|| msg(M::Add)), button::secondary),
            dialog_button_styled_opt(t!("Remove section"), (open && state.is_added()).then(|| msg(M::Remove)), button::secondary),
        ]
        .spacing(8)
        .align_y(iced::Center),
    );
    if let Some(cut) = state.shown() {
        let mut rows = column![].spacing(2);
        let mut points: Vec<_> = cut.points.iter().collect();
        points.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        for (p, codes) in points {
            let words = format!("{:>10.3}  {:>10.3}  {}", p[0], p[1], codes.join(", "));
            rows = rows.push(text(words).size(11).font(iced::Font::MONOSPACE));
        }
        page = page.push(text(t!("Offset, elevation and codes of each point")).size(12)).push(scrollable(rows).height(130).width(wide));
        for mark in &cut.strings {
            let words = match mark.slope {
                Some(v) => crate::tf!("Crossfall from two strings: {} between the marks.", format!("{:+.2} %", v * 100.0)),
                None => t!("Crossfall from two strings: no slope here, the strip keeps the assembly's own."),
            };
            page = page.push(text(words.into_owned()).size(11).style(muted_style).width(wide));
        }
    }
    let stored = state.cuts.as_ref().is_some_and(|c| c.stored).then(|| t!("These are the sections the drawing holds.").into_owned());
    for words in stored.iter().chain(&state.locked) {
        page = page.push(text(words.clone()).size(11).style(muted_style).width(wide));
    }
    if let Some(e) = &state.error {
        page = page.push(text(e.as_str()).size(11).style(text::danger).width(wide));
    }
    page.push(row![dialog_button(t!("Close"), Message::CloseModal, false)]).padding(12).width(sizing.width).height(sizing.height).into()
}
