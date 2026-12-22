//! The Quick Profile pallet (QUICKPROFILE): a temporary section along a
//! line. The chart shows every surface ticked on, the lines the section
//! crosses (a tick with their name or code), the grades of the first
//! surface, and under the cursor the chainage, each surface's elevation and
//! the difference between the two surfaces marked A and B. The wheel zooms,
//! with Ctrl it changes the vertical exaggeration, held down it pans and
//! double-clicked it shows everything. Nothing in it changes the drawing.

use crate::modules::civil::quick_profile::{difference, elevation_at, grade_text, grades, GradeStyle, Section};
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use iced::advanced::mouse;
use iced::keyboard;
use iced::widget::canvas;
use iced::widget::{column, container, row, text, text_input, Space};
use iced::{Color, Element, Fill, Point, Rectangle, Theme};
use std::collections::BTreeSet;

/// The pallet's icon (the surface profile tool's).
pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/surfaceprofile.svg");

/// The pallet's state. The section belongs to the tab it was taken in.
#[derive(Debug, Clone)]
pub struct QuickProfilePalette {
    pub show: bool,
    pub tab: u64,
    pub section: Option<Section>,
    /// The surface list is open (its bar opens and closes it).
    pub list_open: bool,
    /// Surfaces ticked off, by handle.
    pub hidden: BTreeSet<u64>,
    /// Which part of the section the chart shows, and how stretched.
    pub view: ProfileView,
    pub grade_style: GradeStyle,
    /// Shortest piece given its own grade, as typed.
    pub min_length: String,
    /// The surfaces whose difference (A − B) is shown, by handle.
    pub a: Option<u64>,
    pub b: Option<u64>,
    /// The chainage under the cursor.
    pub cursor: Option<f64>,
}

impl Default for QuickProfilePalette {
    fn default() -> Self {
        Self {
            show: false,
            tab: 0,
            section: None,
            list_open: false,
            hidden: BTreeSet::new(),
            view: ProfileView::default(),
            grade_style: GradeStyle::Percent,
            min_length: "1".into(),
            a: None,
            b: None,
            cursor: None,
        }
    }
}

impl QuickProfilePalette {
    /// The shortest piece given its own grade, 0 while the field reads no number.
    pub fn min_length(&self) -> f64 {
        self.min_length.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
    }

    /// What there is to show: the section's length and the elevations of the
    /// surfaces ticked on. `None` while there is nothing.
    fn extent(&self) -> Option<Extent> {
        let section = self.section.as_ref()?;
        Some(Extent { length: section.length, z: z_range(self, section)? })
    }

    /// How the chart of this size maps the section.
    pub fn frame(&self, size: iced::Size) -> Option<Frame> {
        Some(self.view.frame(size, self.extent()?))
    }

    /// A new section: all of it in view, every surface shows, the ones the
    /// line crosses first, and the first two are A and B.
    pub fn open(&mut self, tab: u64, mut section: Section) {
        section.surfaces.sort_by_key(|s| s.runs.is_empty());
        self.hidden.clear();
        self.a = section.surfaces.first().map(|s| s.handle.value());
        self.b = section.surfaces.get(1).map(|s| s.handle.value());
        self.tab = tab;
        self.section = Some(section);
        self.view.show_all();
        self.cursor = None;
        self.show = true;
    }

    pub fn update(&mut self, msg: QuickProfileMsg) {
        match msg {
            QuickProfileMsg::Toggle(h) => {
                if !self.hidden.remove(&h) {
                    self.hidden.insert(h);
                }
            }
            QuickProfileMsg::List => self.list_open = !self.list_open,
            QuickProfileMsg::Exaggeration(v) => self.view.exaggeration = v,
            QuickProfileMsg::Zoom { at, size, notches } => {
                if let Some(extent) = self.extent() {
                    self.view.zoom(size, extent, at, notches);
                }
            }
            QuickProfileMsg::Stretch { at, size, steps } => {
                if let Some(extent) = self.extent() {
                    self.view.stretch(size, extent, at, steps);
                }
            }
            QuickProfileMsg::Pan { delta, size } => {
                if let Some(extent) = self.extent() {
                    self.view.pan(size, extent, delta);
                }
            }
            QuickProfileMsg::ShowAll => self.view.show_all(),
            QuickProfileMsg::MinLength(v) => self.min_length = v,
            QuickProfileMsg::GradeStyle(s) => self.grade_style = s,
            QuickProfileMsg::A(h) => self.a = Some(h),
            QuickProfileMsg::B(h) => self.b = Some(h),
            QuickProfileMsg::Cursor(c) => self.cursor = c,
            QuickProfileMsg::Again => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum QuickProfileMsg {
    /// Tick a surface on or off.
    Toggle(u64),
    /// Open or close the surface list.
    List,
    Exaggeration(String),
    /// Zoom at a point of a chart of this size; more than 0 zooms in.
    Zoom { at: Point, size: iced::Size, notches: f64 },
    /// Step the vertical exaggeration at a point of the chart.
    Stretch { at: Point, size: iced::Size, steps: i32 },
    /// Move the section by this many pixels.
    Pan { delta: iced::Vector, size: iced::Size },
    /// Show the whole section.
    ShowAll,
    MinLength(String),
    GradeStyle(GradeStyle),
    /// Mark a surface as A (or B) of the difference.
    A(u64),
    B(u64),
    /// The chainage under the cursor in the chart (`None` off it).
    Cursor(Option<f64>),
    /// Take another section (runs QUICKPROFILE).
    Again,
}

fn msg(m: QuickProfileMsg) -> Message {
    Message::QuickProfile(m)
}

/// The colour of the `k`-th surface.
pub fn surface_color(k: usize) -> Color {
    const COLORS: [[u8; 3]; 8] = [[31, 119, 180], [255, 127, 14], [44, 160, 44], [214, 39, 40], [148, 103, 189], [140, 86, 75], [227, 119, 194], [23, 190, 207]];
    let [r, g, b] = COLORS[k % COLORS.len()];
    Color::from_rgb8(r, g, b)
}

pub fn view<'a>(palette: &'a QuickProfilePalette, tab: u64, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::QuickProfile, crate::t!("Quick Profile").into_owned(), chrome);
    let again = kit::text_button(crate::tr!("quick-profile", "new-section"), Some(msg(QuickProfileMsg::Again)), true);
    let Some(section) = palette.section.as_ref().filter(|_| palette.tab == tab) else {
        return kit::palette(
            title_bar,
            column![kit::band(row![again, Space::new().width(Fill)]), kit::empty_state(crate::tr!("quick-profile", "empty"))],
            width,
        );
    };
    let percent = palette.grade_style == GradeStyle::Percent;
    let tools = row![
        again,
        Space::new().width(Fill),
        kit::text_button("%", Some(msg(QuickProfileMsg::GradeStyle(GradeStyle::Percent))), percent),
        kit::text_button(crate::tr!("quick-profile", "one-in"), Some(msg(QuickProfileMsg::GradeStyle(GradeStyle::OneIn))), !percent),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    let field = |label: String, value: &'a str, on: fn(String) -> QuickProfileMsg| {
        row![
            text(label).size(12).width(Fill),
            text_input("", value).on_input(move |v| msg(on(v))).padding([2, 6]).size(12).width(70),
        ]
        .spacing(6)
        .align_y(iced::Center)
    };
    let settings = column![
        field(crate::tr!("quick-profile", "exaggeration"), &palette.view.exaggeration, QuickProfileMsg::Exaggeration),
        field(crate::tr!("quick-profile", "min-length"), &palette.min_length, QuickProfileMsg::MinLength),
    ]
    .spacing(4);

    let mut list = column![].spacing(2);
    for (k, s) in section.surfaces.iter().enumerate() {
        let h = s.handle.value();
        let shown = !palette.hidden.contains(&h);
        let swatch = container(Space::new().width(14).height(3)).style(move |_: &Theme| container::Style { background: Some(surface_color(k).into()), ..Default::default() });
        let name = if s.name.is_empty() { format!("{h:X}") } else { s.name.clone() };
        let empty = s.runs.is_empty();
        let label = if empty { format!("{name} {}", crate::tr!("quick-profile", "not-crossed")) } else { name };
        list = list.push(
            row![
                kit::form::check(label, shown, Some(msg(QuickProfileMsg::Toggle(h)))),
                Space::new().width(Fill),
                swatch,
                kit::text_button("A", Some(msg(QuickProfileMsg::A(h))), palette.a == Some(h)),
                kit::text_button("B", Some(msg(QuickProfileMsg::B(h))), palette.b == Some(h)),
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    }

    let chart = canvas::Canvas::new(Chart { palette, section }).width(Fill).height(Fill);
    let readout = text(readout(palette, section)).size(12);
    // With many surfaces the list and the readout scroll: the chart takes
    // the height they leave.
    let crossed = section.surfaces.iter().filter(|s| !s.runs.is_empty()).count();
    let bar = kit::category_bar(format!("{}  {crossed} / {}", crate::t!("Surfaces"), section.surfaces.len()), !palette.list_open, msg(QuickProfileMsg::List));
    let mut surfaces = column![bar].spacing(4);
    if palette.list_open {
        surfaces = surfaces.push(container(kit::scroll_area(list)).height(iced::Length::Fit.max(LIST_HEIGHT)));
    }
    let readout = container(kit::scroll_area(readout)).height(iced::Length::Fit.max(READOUT_HEIGHT));
    let body = column![kit::band(tools), container(column![settings, surfaces].spacing(6)).padding([4, 8]), container(chart).height(Fill), container(readout).padding([2, 8])];
    kit::palette(title_bar, body, width)
}

/// The most height the open surface list takes: about seven surfaces.
const LIST_HEIGHT: f32 = 170.0;
/// The most height the readout takes: about four lines.
const READOUT_HEIGHT: f32 = 64.0;

/// The line under the chart: the chainage under the cursor, each shown
/// surface's elevation there and A − B.
pub fn readout(palette: &QuickProfilePalette, section: &Section) -> String {
    let Some(c) = palette.cursor else {
        return format!("{} {:.3}", crate::tr!("quick-profile", "length"), section.length);
    };
    let mut parts = vec![format!("{} {c:.3}", crate::tr!("quick-profile", "chainage"))];
    for s in section.surfaces.iter().filter(|s| !palette.hidden.contains(&s.handle.value())) {
        if let Some(z) = elevation_at(&s.runs, c) {
            parts.push(format!("{} {z:.3}", s.name));
        }
    }
    let find = |h: Option<u64>| h.and_then(|h| section.surfaces.iter().find(|s| s.handle.value() == h));
    if let (Some(a), Some(b)) = (find(palette.a), find(palette.b)) {
        if a.handle != b.handle {
            if let Some(d) = difference(a, b, c) {
                parts.push(format!("A−B {d:+.3}"));
            }
        }
    }
    parts.join("  ")
}

/// What a chart has to show: a section's length and its elevations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub length: f64,
    pub z: (f64, f64),
}

/// How one profile is looked at: zoom, position and vertical exaggeration.
/// Everything the mouse changes in the chart is here.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileView {
    /// Vertical exaggeration as typed; [`Self::exaggeration`] reads it.
    pub exaggeration: String,
    /// The part in view; `None` shows everything, whatever the chart's size.
    pub place: Option<Place>,
}

/// The middle of the plot and the pixels per metre along the section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub chainage: f64,
    pub elevation: f64,
    pub scale: f64,
}

/// One notch of the wheel zooms by this much.
const ZOOM_STEP: f64 = 1.2;
/// The furthest out, against everything in view.
const MIN_ZOOM: f64 = 0.1;
/// The closest in, in pixels per metre: 5 pixels to a millimetre.
const MAX_SCALE: f64 = 5000.0;
/// The exaggerations Ctrl + wheel steps through.
const EXAGGERATIONS: [f64; 19] = [1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 60.0, 80.0, 100.0];

impl Default for ProfileView {
    fn default() -> Self {
        Self { exaggeration: "5".into(), place: None }
    }
}

impl ProfileView {
    /// The vertical exaggeration: 1 to 100, 1 while the field reads no number.
    pub fn exaggeration(&self) -> f64 {
        self.exaggeration.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).map_or(1.0, |v| v.clamp(1.0, 100.0))
    }

    pub fn frame(&self, size: iced::Size, extent: Extent) -> Frame {
        let exaggeration = self.exaggeration();
        let Some(p) = self.place else {
            return Frame::fit(size, extent.length, extent.z, exaggeration);
        };
        let (w, h) = plot_size(size);
        Frame {
            left: LEFT,
            bottom: size.height - BOTTOM,
            scale: p.scale,
            exaggeration,
            c0: p.chainage - w / 2.0 / p.scale,
            z0: p.elevation - h / 2.0 / (p.scale * exaggeration),
        }
    }

    /// Takes a new scale and exaggeration with what `f` shows at `at` staying there.
    fn hold(&mut self, size: iced::Size, f: &Frame, at: Point, scale: f64, exaggeration: f64) {
        let (w, h) = plot_size(size);
        let right = w / 2.0 - (at.x - f.left) as f64;
        let up = h / 2.0 - (f.bottom - at.y) as f64;
        self.place = Some(Place {
            chainage: f.chainage(at.x) + right / scale,
            elevation: f.elevation(at.y) + up / (scale * exaggeration),
            scale,
        });
    }

    /// Zooms by `notches` of the wheel (more than 0 is in) at a point of the chart.
    pub fn zoom(&mut self, size: iced::Size, extent: Extent, at: Point, notches: f64) {
        let f = self.frame(size, extent);
        let fit = Frame::fit(size, extent.length, extent.z, f.exaggeration).scale;
        let (lo, hi) = ((fit * MIN_ZOOM).min(f.scale), MAX_SCALE.max(fit).max(f.scale));
        let scale = (f.scale * ZOOM_STEP.powf(notches)).clamp(lo, hi);
        self.hold(size, &f, at, scale, f.exaggeration);
    }

    /// Takes the vertical exaggeration `steps` round values up or down, at a
    /// point of the chart.
    pub fn stretch(&mut self, size: iced::Size, extent: Extent, at: Point, steps: i32) {
        let f = self.frame(size, extent);
        let mut to = f.exaggeration;
        for _ in 0..steps.unsigned_abs().min(EXAGGERATIONS.len() as u32) {
            let next = if steps > 0 { EXAGGERATIONS.iter().find(|e| **e > to) } else { EXAGGERATIONS.iter().rev().find(|e| **e < to) };
            to = next.copied().unwrap_or(to);
        }
        if to != f.exaggeration {
            self.hold(size, &f, at, f.scale, to);
            self.exaggeration = to.to_string();
        }
    }

    /// Moves the section by `delta` pixels. The middle of the plot stays on
    /// the section, or comes no further from it.
    pub fn pan(&mut self, size: iced::Size, extent: Extent, delta: iced::Vector) {
        let f = self.frame(size, extent);
        let (w, h) = plot_size(size);
        let (up, across) = (f.scale * f.exaggeration, f.scale);
        let (c, z) = (f.c0 + w / 2.0 / across, f.z0 + h / 2.0 / up);
        let within = |to: f64, from: f64, (lo, hi): (f64, f64)| to.clamp(lo.min(from), hi.max(from));
        self.place = Some(Place {
            chainage: within(c - delta.x as f64 / across, c, (0.0, extent.length)),
            elevation: within(z + delta.y as f64 / up, z, extent.z),
            scale: f.scale,
        });
    }

    /// Shows everything, at the same exaggeration.
    pub fn show_all(&mut self) {
        self.place = None;
    }
}

/// How chainage and elevation map onto the chart, keeping the vertical
/// exaggeration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub left: f32,
    pub bottom: f32,
    pub scale: f64,
    pub exaggeration: f64,
    /// The chainage and the elevation at the plot's lower left corner.
    pub c0: f64,
    pub z0: f64,
}

/// Margins of the plot: elevations on the left, chainages below, labels above.
const LEFT: f32 = 48.0;
const RIGHT: f32 = 10.0;
const TOP: f32 = 30.0;
const BOTTOM: f32 = 20.0;

/// The width and height of the plot inside its margins.
fn plot_size(size: iced::Size) -> (f64, f64) {
    (((size.width - LEFT - RIGHT) as f64).max(1.0), ((size.height - TOP - BOTTOM) as f64).max(1.0))
}

impl Frame {
    /// Fits `0..length` across and `z_lo..z_hi` (padded) up `size`.
    pub fn fit(size: iced::Size, length: f64, (z_lo, z_hi): (f64, f64), exaggeration: f64) -> Frame {
        let (w, h) = plot_size(size);
        let span = (z_hi - z_lo).max(0.1);
        let scale = (w / length.max(1e-9)).min(h / (span * 1.2 * exaggeration));
        // Centred vertically.
        let used = span * scale * exaggeration;
        let z0 = z_lo - ((h - used) / 2.0) / (scale * exaggeration);
        Frame { left: LEFT, bottom: size.height - BOTTOM, scale, exaggeration, c0: 0.0, z0 }
    }

    pub fn point(&self, c: f64, z: f64) -> Point {
        let [x, y] = self.pixel(c, z);
        Point::new(x as f32, y as f32)
    }

    fn pixel(&self, c: f64, z: f64) -> [f64; 2] {
        [self.left as f64 + (c - self.c0) * self.scale, self.bottom as f64 - (z - self.z0) * self.scale * self.exaggeration]
    }

    pub fn chainage(&self, x: f32) -> f64 {
        self.c0 + (x - self.left) as f64 / self.scale
    }

    pub fn elevation(&self, y: f32) -> f64 {
        self.z0 + (self.bottom - y) as f64 / (self.scale * self.exaggeration)
    }
}

/// A round step for about `count` ticks over `span`.
pub fn tick_step(span: f64, count: f64) -> f64 {
    let raw = (span / count.max(1.0)).max(1e-9);
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p)
}

/// The multiples of `step` in `lo..=hi` with their labels, which have at
/// least `decimals` and as many as the step needs.
fn ticks(lo: f64, hi: f64, step: f64, decimals: usize) -> Vec<(f64, String)> {
    let decimals = decimals.max((-step.log10() - 1e-9).ceil().max(0.0) as usize);
    let (from, to) = ((lo / step - 1e-9).ceil() as i64, (hi / step + 1e-9).floor() as i64);
    (from..=to).map(|k| k as f64 * step).map(|v| (v, format!("{v:.decimals$}"))).collect()
}

/// The pieces of a line (in pixels) inside the plot.
fn clip(points: impl IntoIterator<Item = [f64; 2]>, plot: Rectangle) -> Vec<Vec<Point>> {
    let lo = [plot.x as f64, plot.y as f64];
    let hi = [(plot.x + plot.width) as f64, (plot.y + plot.height) as f64];
    let mut pieces: Vec<Vec<Point>> = Vec::new();
    let mut last: Option<[f64; 2]> = None;
    // The last piece reaches the point just passed.
    let mut joined = false;
    for q in points {
        let Some(p) = last.replace(q) else { continue };
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for i in 0..2 {
            let d = q[i] - p[i];
            if d == 0.0 {
                if p[i] < lo[i] || p[i] > hi[i] {
                    t1 = -1.0;
                }
                continue;
            }
            let (a, b) = ((lo[i] - p[i]) / d, (hi[i] - p[i]) / d);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
        if t0 >= t1 {
            joined = false;
            continue;
        }
        let at = |t: f64| Point::new((p[0] + (q[0] - p[0]) * t) as f32, (p[1] + (q[1] - p[1]) * t) as f32);
        match pieces.last_mut().filter(|_| joined && t0 == 0.0) {
            Some(piece) => piece.push(at(t1)),
            None => pieces.push(vec![at(t0), at(t1)]),
        }
        joined = t1 == 1.0;
    }
    pieces
}

/// The chainage in the middle of what shows of a graded piece of `run`, and
/// how many pixels wide that is.
fn label_place(f: &Frame, plot: Rectangle, run: &Vec<[f64; 2]>, (from, to): (f64, f64)) -> Option<(f64, f32)> {
    let z = |c| elevation_at(std::slice::from_ref(run), c);
    let seen = clip([f.pixel(from, z(from)?), f.pixel(to, z(to)?)], plot);
    let (a, b) = (seen.first()?.first()?.x, seen.last()?.last()?.x);
    Some((f.chainage((a + b) / 2.0), b - a))
}

/// The elevation range of what is shown.
fn z_range(palette: &QuickProfilePalette, section: &Section) -> Option<(f64, f64)> {
    let shown = section.surfaces.iter().filter(|s| !palette.hidden.contains(&s.handle.value()));
    let zs = shown.flat_map(|s| s.runs.iter().flatten().map(|p| p[1])).chain(section.crossings.iter().filter_map(|c| c.elevation));
    zs.fold(None, |r: Option<(f64, f64)>, z| Some(r.map_or((z, z), |(lo, hi)| (lo.min(z), hi.max(z)))))
}

struct Chart<'a> {
    palette: &'a QuickProfilePalette,
    section: &'a Section,
}

/// What the chart keeps between events.
#[derive(Default)]
struct ChartState {
    /// The chainage last reported.
    last: Option<f64>,
    modifiers: keyboard::Modifiers,
    /// Where the mouse last was while the wheel button is held down.
    pan: Option<Point>,
    /// The last press of the wheel button, to tell a double click.
    click: Option<mouse::Click>,
    /// Ctrl + wheel not yet a whole step (smooth wheels and touchpads).
    turned: f32,
}

/// Pixels of a touchpad's scroll that count as a notch of the wheel.
const NOTCH_PIXELS: f32 = 50.0;

impl canvas::Program<Message> for Chart<'_> {
    type State = ChartState;

    fn update(&self, state: &mut ChartState, event: &canvas::Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<iced::widget::Action<Message>> {
        let size = bounds.size();
        let send = |m: QuickProfileMsg| Some(iced::widget::Action::publish(msg(m)).and_capture());
        let inside = cursor.position_in(bounds);
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.modifiers = *m;
                state.turned = 0.0;
            }
            canvas::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if let Some(at) = inside {
                    let notches = match *delta {
                        mouse::ScrollDelta::Lines { y, .. } => y,
                        mouse::ScrollDelta::Pixels { y, .. } => y / NOTCH_PIXELS,
                    };
                    if !(state.modifiers.control() || state.modifiers.command()) {
                        return send(QuickProfileMsg::Zoom { at, size, notches: notches as f64 });
                    }
                    state.turned += notches;
                    let steps = state.turned.trunc();
                    state.turned -= steps;
                    if steps == 0.0 {
                        return Some(iced::widget::Action::capture());
                    }
                    return send(QuickProfileMsg::Stretch { at, size, steps: steps as i32 });
                }
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle)) if inside.is_some() => {
                let at = cursor.position()?;
                let click = mouse::Click::new(at, mouse::Button::Middle, state.click);
                state.click = Some(click);
                if click.kind() == mouse::click::Kind::Double {
                    state.pan = None;
                    return send(QuickProfileMsg::ShowAll);
                }
                state.pan = Some(at);
                return Some(iced::widget::Action::capture());
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Middle)) if state.pan.take().is_some() => {
                return Some(iced::widget::Action::capture());
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let (Some(from), Some(to)) = (state.pan, cursor.position()) {
                    state.pan = Some(to);
                    return send(QuickProfileMsg::Pan { delta: to - from, size });
                }
            }
            _ => {}
        }
        let at = inside
            .filter(|p| (LEFT..=size.width - RIGHT).contains(&p.x))
            .and_then(|p| Some(self.palette.frame(size)?.chainage(p.x)))
            .filter(|c| (0.0..=self.section.length).contains(c));
        (at != state.last).then(|| {
            state.last = at;
            iced::widget::Action::publish(msg(QuickProfileMsg::Cursor(at)))
        })
    }

    fn draw(&self, _state: &ChartState, renderer: &iced::Renderer, theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let ink = theme.palette().background.base.text;
        let faint = Color { a: 0.25, ..ink };
        let Some(f) = self.palette.frame(bounds.size()) else {
            return vec![frame.into_geometry()];
        };
        let label = |frame: &mut canvas::Frame, content: String, at: Point, color: Color, align_x: iced::alignment::Horizontal| {
            frame.fill_text(canvas::Text { content, position: at, color, size: iced::Pixels(10.0), align_x: align_x.into(), align_y: iced::alignment::Vertical::Center, ..Default::default() });
        };
        // Grid: chainages across, elevations up.
        let (top, right) = (TOP, bounds.width - RIGHT);
        let plot = Rectangle::new(Point::new(f.left, top), iced::Size::new((right - f.left).max(0.0), (f.bottom - top).max(0.0)));
        let across = |x: f32| (plot.x - 0.5..=plot.x + plot.width + 0.5).contains(&x);
        let inside = |p: Point| across(p.x) && (top..=f.bottom).contains(&p.y);
        let (c_lo, c_hi) = (f.chainage(f.left), f.chainage(right));
        let step = tick_step(c_hi - c_lo, ((right - f.left) / 80.0) as f64);
        for (c, at) in ticks(c_lo.max(0.0), c_hi.min(self.section.length), step, 0) {
            let x = f.point(c, f.z0).x;
            frame.stroke(&canvas::Path::line(Point::new(x, top), Point::new(x, f.bottom)), canvas::Stroke::default().with_color(faint).with_width(1.0));
            label(&mut frame, at, Point::new(x, f.bottom + 10.0), ink, iced::alignment::Horizontal::Center);
        }
        let (z_lo, z_hi) = (f.elevation(f.bottom), f.elevation(top));
        let zstep = tick_step(z_hi - z_lo, ((f.bottom - top) / 40.0) as f64);
        for (z, at) in ticks(z_lo, z_hi, zstep, 2) {
            let y = f.point(f.c0, z).y;
            frame.stroke(&canvas::Path::line(Point::new(f.left, y), Point::new(right, y)), canvas::Stroke::default().with_color(faint).with_width(1.0));
            label(&mut frame, at, Point::new(f.left - 4.0, y), ink, iced::alignment::Horizontal::Right);
        }
        // Crossed lines: a tick, a dot at their elevation and their label,
        // staggered over two rows.
        for (k, cr) in self.section.crossings.iter().enumerate() {
            let x = f.point(cr.chainage, f.z0).x;
            if !across(x) {
                continue;
            }
            frame.stroke(&canvas::Path::line(Point::new(x, top), Point::new(x, f.bottom)), canvas::Stroke::default().with_color(Color { a: 0.5, ..ink }).with_width(1.0));
            if let Some(z) = cr.elevation.filter(|z| inside(f.point(cr.chainage, *z))) {
                frame.fill(&canvas::Path::circle(f.point(cr.chainage, z), 2.5), ink);
            }
            let text = match cr.elevation {
                Some(z) => format!("{} {z:.3}", cr.label),
                None => cr.label.clone(),
            };
            label(&mut frame, text, Point::new(x, 8.0 + 12.0 * (k % 2) as f32), ink, iced::alignment::Horizontal::Center);
        }
        // The surfaces.
        let first = self.section.surfaces.iter().position(|s| !self.palette.hidden.contains(&s.handle.value()));
        let graded = self.palette.a.and_then(|a| self.section.surfaces.iter().position(|s| s.handle.value() == a && !self.palette.hidden.contains(&a))).or(first);
        for (k, s) in self.section.surfaces.iter().enumerate() {
            if self.palette.hidden.contains(&s.handle.value()) {
                continue;
            }
            for run in &s.runs {
                let pieces = clip(run.iter().map(|q| f.pixel(q[0], q[1])), plot);
                let path = canvas::Path::new(|p| {
                    for piece in &pieces {
                        p.move_to(piece[0]);
                        for at in &piece[1..] {
                            p.line_to(*at);
                        }
                    }
                });
                frame.stroke(&path, canvas::Stroke::default().with_color(surface_color(k)).with_width(1.6));
                if Some(k) == graded {
                    for g in grades(run, self.palette.min_length()) {
                        let Some((mid, wide)) = label_place(&f, plot, run, (g.from, g.to)) else { continue };
                        let Some(z) = elevation_at(std::slice::from_ref(run), mid) else { continue };
                        let at = f.point(mid, z);
                        if wide >= 36.0 && inside(at) {
                            label(&mut frame, grade_text(g.grade, self.palette.grade_style), Point::new(at.x, at.y - 9.0), surface_color(k), iced::alignment::Horizontal::Center);
                        }
                    }
                }
            }
        }
        // The cursor.
        if let Some(c) = self.palette.cursor {
            let x = f.point(c, f.z0).x;
            if across(x) {
                frame.stroke(&canvas::Path::line(Point::new(x, top), Point::new(x, f.bottom)), canvas::Stroke::default().with_color(ink).with_width(1.0));
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &ChartState, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if state.pan.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::quick_profile::SurfaceCut;
    use document::Handle;

    fn section() -> Section {
        Section {
            path: vec![[500_010.0, 6_000_030.0], [500_090.0, 6_000_030.0]],
            length: 80.0,
            surfaces: vec![
                SurfaceCut { handle: Handle::new(0x10), name: "Design".into(), runs: vec![vec![[0.0, 10.5], [30.0, 12.0], [80.0, 7.0]]] },
                SurfaceCut { handle: Handle::new(0x11), name: "Asbuilt".into(), runs: vec![vec![[0.0, 10.25], [30.0, 11.75]]] },
            ],
            crossings: Vec::new(),
        }
    }

    /// With far more surfaces than fit, the chart still has its place and the
    /// surfaces the line crosses head the list.
    #[test]
    fn many_surfaces_leave_the_chart_its_height() {
        use iced_test::simulator::Simulator;
        let mut s = section();
        for k in 0..130 {
            s.surfaces.insert(0, SurfaceCut { handle: Handle::new(0x100 + k), name: format!("Far {k}"), runs: Vec::new() });
        }
        let mut palette = QuickProfilePalette::default();
        palette.open(1, s);
        assert_eq!((palette.a, palette.b), (Some(0x10), Some(0x11)));
        let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let height = |p: &QuickProfilePalette| {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 800.0), view(p, 1, 420.0, chrome));
            let length = format!("{} 80.000", crate::tr!("quick-profile", "length"));
            let list_end = ui.find(crate::tr!("quick-profile", "min-length").as_str()).unwrap().bounds();
            let readout = ui.find(length.as_str()).unwrap().bounds();
            (readout.y - list_end.y, readout.y + readout.height)
        };
        let (closed, bottom) = height(&palette);
        assert!(bottom <= 800.0, "the readout stays in the pallet: {bottom}");
        // The list starts closed; its bar opens it.
        {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 800.0), view(&palette, 1, 420.0, chrome));
            assert!(ui.find("Design").is_err());
            ui.click(format!("{}  2 / 132", crate::t!("Surfaces")).as_str()).unwrap();
            assert!(ui.into_messages().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::List))));
        }
        palette.update(QuickProfileMsg::List);
        let (open, bottom) = height(&palette);
        assert!(bottom <= 800.0, "the readout stays in the pallet: {bottom}");
        assert!(open > LIST_HEIGHT + 300.0, "room for the chart: {open}");
        assert!(open <= closed + 1.0);
    }

    #[test]
    fn the_readout_gives_each_surface_and_the_difference() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        assert_eq!((p.a, p.b), (Some(0x10), Some(0x11)));
        assert_eq!(readout(&p, p.section.as_ref().unwrap()), "Length 80.000");
        p.update(QuickProfileMsg::Cursor(Some(15.0)));
        assert_eq!(readout(&p, p.section.as_ref().unwrap()), "Ch 15.000  Design 11.250  Asbuilt 11.000  A−B +0.250");
        // Off the as-built: no difference; a surface ticked off is left out.
        p.update(QuickProfileMsg::Cursor(Some(50.0)));
        p.update(QuickProfileMsg::Toggle(0x11));
        assert_eq!(readout(&p, p.section.as_ref().unwrap()), "Ch 50.000  Design 10.000");
    }

    #[test]
    fn the_frame_keeps_the_exaggeration_and_maps_back() {
        let size = iced::Size::new(400.0, 250.0);
        for ex in [1.0, 5.0, 10.0] {
            let f = Frame::fit(size, 80.0, (7.0, 12.0), ex);
            let (a, b) = (f.point(0.0, 7.0), f.point(10.0, 8.0));
            // One metre up is `ex` times one metre across.
            assert!((((a.y - b.y) as f64) / ((b.x - a.x) as f64) * 10.0 - ex).abs() < 1e-3, "{ex}");
            assert!((f.chainage(b.x) - 10.0).abs() < 1e-3 && (f.elevation(b.y) - 8.0).abs() < 1e-3);
            // The surfaces fit inside the plot.
            let (lo, hi) = (f.point(80.0, 7.0), f.point(80.0, 12.0));
            assert!(lo.x <= size.width - RIGHT + 0.01 && hi.y >= TOP - 0.01 && lo.y <= size.height - BOTTOM + 0.01, "{ex}: {lo:?} {hi:?}");
        }
    }

    #[test]
    fn ticks_fall_on_round_steps() {
        assert_eq!(tick_step(80.0, 4.0), 20.0);
        assert_eq!(tick_step(5.0, 6.0), 1.0);
        assert_eq!(tick_step(0.37, 4.0), 0.1);
    }

    #[test]
    fn typed_settings_are_read_safely() {
        let mut p = QuickProfilePalette::default();
        assert_eq!(p.view.exaggeration(), 5.0);
        p.update(QuickProfileMsg::Exaggeration("abc".into()));
        assert_eq!(p.view.exaggeration(), 1.0);
        p.update(QuickProfileMsg::Exaggeration("1000".into()));
        assert_eq!(p.view.exaggeration(), 100.0);
        p.update(QuickProfileMsg::MinLength("-2".into()));
        assert_eq!(p.min_length(), 0.0);
    }

    const SIZE: iced::Size = iced::Size::new(400.0, 250.0);
    const EXTENT: Extent = Extent { length: 80.0, z: (7.0, 12.0) };

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        for at in [Point::new(120.0, 90.0), Point::new(390.0, 40.0)] {
            let mut v = ProfileView::default();
            let before = v.frame(SIZE, EXTENT);
            for notches in [1.0, 3.0, -2.0, 0.5, -10.0] {
                let scale = v.frame(SIZE, EXTENT).scale;
                v.zoom(SIZE, EXTENT, at, notches);
                let f = v.frame(SIZE, EXTENT);
                assert!(near(f.chainage(at.x), before.chainage(at.x)) && near(f.elevation(at.y), before.elevation(at.y)), "{at:?} {notches}");
                assert_eq!(f.scale > scale, notches > 0.0);
                assert_eq!(f.exaggeration, 5.0);
            }
        }
    }

    #[test]
    fn zooming_stops_at_its_limits() {
        let fit = ProfileView::default().frame(SIZE, EXTENT).scale;
        let mut v = ProfileView::default();
        v.zoom(SIZE, EXTENT, Point::new(100.0, 100.0), 1e6);
        assert_eq!(v.frame(SIZE, EXTENT).scale, MAX_SCALE);
        v.zoom(SIZE, EXTENT, Point::new(100.0, 100.0), -1e6);
        assert!(near(v.frame(SIZE, EXTENT).scale, fit * MIN_ZOOM));
        // A section so short that it already shows larger than the limit.
        let short = Extent { length: 0.001, z: (7.0, 7.0) };
        let mut v = ProfileView { exaggeration: "1".into(), place: None };
        let fit = v.frame(SIZE, short).scale;
        v.zoom(SIZE, short, Point::new(100.0, 100.0), 1.0);
        assert!(v.frame(SIZE, short).scale.is_finite() && v.frame(SIZE, short).scale <= fit.max(MAX_SCALE));
    }

    #[test]
    fn stretching_keeps_the_point_and_takes_round_values_in_the_box() {
        let at = Point::new(200.0, 60.0);
        let mut v = ProfileView::default();
        let before = v.frame(SIZE, EXTENT);
        v.stretch(SIZE, EXTENT, at, 1);
        assert_eq!(v.exaggeration, "6");
        let f = v.frame(SIZE, EXTENT);
        assert!(near(f.chainage(at.x), before.chainage(at.x)) && near(f.elevation(at.y), before.elevation(at.y)));
        assert!(near(f.scale, before.scale), "chainages stay where they are");
        v.stretch(SIZE, EXTENT, at, -2);
        assert_eq!(v.exaggeration, "4");
        // From a typed value: the next round one.
        v.exaggeration = "7.3".into();
        v.stretch(SIZE, EXTENT, at, 1);
        assert_eq!(v.exaggeration, "8");
        v.stretch(SIZE, EXTENT, at, 100);
        assert_eq!(v.exaggeration, "100");
        v.stretch(SIZE, EXTENT, at, -100);
        assert_eq!(v.exaggeration, "1");
    }

    #[test]
    fn panning_moves_with_the_mouse_and_never_loses_the_profile() {
        let mut v = ProfileView::default();
        v.zoom(SIZE, EXTENT, Point::new(220.0, 120.0), 5.0);
        let (from, to) = (Point::new(200.0, 100.0), Point::new(230.0, 85.0));
        let f = v.frame(SIZE, EXTENT);
        v.pan(SIZE, EXTENT, to - from);
        let g = v.frame(SIZE, EXTENT);
        assert!(near(g.chainage(to.x), f.chainage(from.x)) && near(g.elevation(to.y), f.elevation(from.y)));
        assert_eq!(g.scale, f.scale);
        for d in [1e6, -1e6] {
            v.pan(SIZE, EXTENT, iced::Vector::new(d, d));
            let p = v.place.unwrap();
            assert!((0.0..=80.0).contains(&p.chainage) && (7.0..=12.0).contains(&p.elevation), "{p:?}");
        }
    }

    #[test]
    fn show_all_fits_again_and_keeps_the_exaggeration() {
        let mut v = ProfileView::default();
        v.stretch(SIZE, EXTENT, Point::new(100.0, 100.0), 2);
        v.zoom(SIZE, EXTENT, Point::new(100.0, 100.0), 4.0);
        v.pan(SIZE, EXTENT, iced::Vector::new(40.0, 10.0));
        v.show_all();
        assert_eq!(v.exaggeration, "8");
        assert_eq!(v.frame(SIZE, EXTENT), Frame::fit(SIZE, 80.0, (7.0, 12.0), 8.0));
    }

    /// A new section starts with everything in view, at the exaggeration in use.
    #[test]
    fn a_new_section_shows_everything() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        p.update(QuickProfileMsg::Stretch { at: Point::new(100.0, 100.0), size: SIZE, steps: 1 });
        p.update(QuickProfileMsg::Zoom { at: Point::new(100.0, 100.0), size: SIZE, notches: 2.0 });
        assert!(p.view.place.is_some());
        p.open(1, section());
        assert_eq!(p.view, ProfileView { exaggeration: "6".into(), place: None });
    }

    #[test]
    fn lines_are_cut_at_the_edge_of_the_plot() {
        let plot = Rectangle::new(Point::new(0.0, 0.0), iced::Size::new(10.0, 10.0));
        let cut = |p: &[[f64; 2]]| clip(p.iter().copied(), plot);
        assert_eq!(cut(&[[1.0, 1.0], [5.0, 5.0], [9.0, 1.0]]), [vec![Point::new(1.0, 1.0), Point::new(5.0, 5.0), Point::new(9.0, 1.0)]]);
        // Out over the top and back in: two pieces.
        assert_eq!(cut(&[[0.0, 5.0], [5.0, -5.0], [10.0, 5.0]]), [vec![Point::new(0.0, 5.0), Point::new(2.5, 0.0)], vec![Point::new(7.5, 0.0), Point::new(10.0, 5.0)]]);
        // Straight through from far away; passing by.
        assert_eq!(cut(&[[-1e9, 4.0], [1e9, 4.0]]), [vec![Point::new(0.0, 4.0), Point::new(10.0, 4.0)]]);
        assert!(cut(&[[-5.0, 4.0], [4.0, -6.0]]).is_empty());
    }

    #[test]
    fn grid_labels_show_the_step() {
        assert_eq!(ticks(0.0, 45.0, 20.0, 0), [(0.0, "0".to_string()), (20.0, "20".into()), (40.0, "40".into())]);
        assert_eq!(ticks(-0.3, 0.2, 0.2, 0).iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["-0.2", "0.0", "0.2"]);
        assert_eq!(ticks(10.001, 10.006, 0.005, 2).iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["10.005"]);
    }

    /// Wheel, Ctrl + wheel, wheel button held and double-clicked over the chart.
    #[test]
    fn the_mouse_moves_the_view() {
        use canvas::Program;
        use iced::keyboard::{self, Modifiers};
        use iced::mouse::{Button, Event as M, ScrollDelta};
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let bounds = Rectangle::new(Point::new(20.0, 300.0), SIZE);
        let mut state = ChartState::default();
        let mut send = |p: &mut QuickProfilePalette, event: canvas::Event, at: Point| {
            let section = p.section.clone().unwrap();
            let cursor = mouse::Cursor::Available(at + iced::Vector::new(bounds.x, bounds.y));
            let action = Chart { palette: p, section: &section }.update(&mut state, &event, bounds, cursor);
            let sent = action.and_then(|a| a.into_inner().0);
            if let Some(Message::QuickProfile(m)) = sent.clone() {
                p.update(m);
            }
            matches!(sent, Some(Message::QuickProfile(_)))
        };
        let frame = |p: &QuickProfilePalette| p.frame(SIZE).unwrap();
        let wheel = |y| canvas::Event::Mouse(M::WheelScrolled { delta: ScrollDelta::Lines { x: 0.0, y } });
        let at = Point::new(150.0, 100.0);
        let fit = frame(&p);
        send(&mut p, wheel(1.0), at);
        assert!(frame(&p).scale > fit.scale && near(frame(&p).chainage(at.x), fit.chainage(at.x)));
        // Outside the chart the wheel is not the chart's.
        assert!(!send(&mut p, wheel(1.0), Point::new(150.0, -50.0)) || p.cursor.is_none());
        // Ctrl: a smooth wheel adds up to whole steps.
        send(&mut p, canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::CTRL)), at);
        send(&mut p, wheel(0.5), at);
        assert_eq!(p.view.exaggeration, "5");
        send(&mut p, wheel(0.5), at);
        assert_eq!(p.view.exaggeration, "6");
        send(&mut p, canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty())), at);
        // Held down, it pans, outside the chart too, until released.
        let before = frame(&p);
        send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Middle)), at);
        let to = Point::new(170.0, 95.0);
        send(&mut p, canvas::Event::Mouse(M::CursorMoved { position: to }), to);
        assert!(near(frame(&p).chainage(to.x), before.chainage(at.x)));
        let place = p.view.place;
        send(&mut p, canvas::Event::Mouse(M::ButtonReleased(Button::Middle)), to);
        send(&mut p, canvas::Event::Mouse(M::CursorMoved { position: at }), at);
        assert_eq!(p.view.place, place);
        // Twice quickly: everything.
        for _ in 0..2 {
            send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Middle)), at);
            send(&mut p, canvas::Event::Mouse(M::ButtonReleased(Button::Middle)), at);
        }
        assert_eq!(p.view.place, None);
        assert_eq!(p.view.exaggeration, "6");
    }

    /// A grade is written where its slope shows, not at the slope's middle.
    #[test]
    fn a_grade_label_follows_what_shows_of_its_slope() {
        let run = vec![[0.0, 10.0], [100.0, 0.0]];
        let plot = Rectangle::new(Point::new(0.0, 0.0), iced::Size::new(100.0, 100.0));
        // Chainage 0 to 100 and elevation 0 to 5: the second half shows.
        let f = Frame { left: 0.0, bottom: 100.0, scale: 1.0, exaggeration: 20.0, c0: 0.0, z0: 0.0 };
        let (mid, wide) = label_place(&f, plot, &run, (0.0, 100.0)).unwrap();
        assert!((mid - 75.0).abs() < 1e-3 && (wide - 50.0).abs() < 1e-3, "{mid} {wide}");
        // Out of view altogether.
        assert_eq!(label_place(&Frame { z0: 20.0, ..f }, plot, &run, (0.0, 100.0)), None);
    }
}
