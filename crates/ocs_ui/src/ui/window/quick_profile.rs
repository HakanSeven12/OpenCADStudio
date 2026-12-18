//! The Quick Profile pallet (QUICKPROFILE): a temporary section along a
//! line. The chart shows every surface ticked on, the lines the section
//! crosses (a tick with their name or code), the grades of the first
//! surface, and under the cursor the chainage, each surface's elevation and
//! the difference between the two surfaces marked A and B. Nothing in it
//! changes the drawing.

use crate::modules::civil::quick_profile::{difference, elevation_at, grade_text, grades, GradeStyle, Section};
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use iced::advanced::mouse;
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
    /// Vertical exaggeration as typed; [`Self::exaggeration`] reads it.
    pub exaggeration: String,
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
            exaggeration: "5".into(),
            grade_style: GradeStyle::Percent,
            min_length: "1".into(),
            a: None,
            b: None,
            cursor: None,
        }
    }
}

impl QuickProfilePalette {
    /// The vertical exaggeration: 1 to 100, 1 while the field reads no number.
    pub fn exaggeration(&self) -> f64 {
        self.exaggeration.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).map_or(1.0, |v| v.clamp(1.0, 100.0))
    }

    /// The shortest piece given its own grade, 0 while the field reads no number.
    pub fn min_length(&self) -> f64 {
        self.min_length.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
    }

    /// A new section: every surface shows, the ones the line crosses first,
    /// and the first two are A and B.
    pub fn open(&mut self, tab: u64, mut section: Section) {
        section.surfaces.sort_by_key(|s| s.runs.is_empty());
        self.hidden.clear();
        self.a = section.surfaces.first().map(|s| s.handle.value());
        self.b = section.surfaces.get(1).map(|s| s.handle.value());
        self.tab = tab;
        self.section = Some(section);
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
            QuickProfileMsg::Exaggeration(v) => self.exaggeration = v,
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
        field(crate::tr!("quick-profile", "exaggeration"), &palette.exaggeration, QuickProfileMsg::Exaggeration),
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

/// How chainage and elevation map onto the chart, keeping the vertical
/// exaggeration: the scale that fits both ways.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub left: f32,
    pub bottom: f32,
    pub scale: f64,
    pub exaggeration: f64,
    pub z0: f64,
}

/// Margins of the plot: elevations on the left, chainages below, labels above.
const LEFT: f32 = 48.0;
const RIGHT: f32 = 10.0;
const TOP: f32 = 30.0;
const BOTTOM: f32 = 20.0;

impl Frame {
    /// Fits `0..length` across and `z_lo..z_hi` (padded) up `size`.
    pub fn fit(size: iced::Size, length: f64, (z_lo, z_hi): (f64, f64), exaggeration: f64) -> Frame {
        let (w, h) = (((size.width - LEFT - RIGHT) as f64).max(1.0), ((size.height - TOP - BOTTOM) as f64).max(1.0));
        let span = (z_hi - z_lo).max(0.1);
        let scale = (w / length.max(1e-9)).min(h / (span * 1.2 * exaggeration));
        // Centred vertically.
        let used = span * scale * exaggeration;
        let z0 = z_lo - ((h - used) / 2.0) / (scale * exaggeration);
        Frame { left: LEFT, bottom: size.height - BOTTOM, scale, exaggeration, z0 }
    }

    pub fn point(&self, c: f64, z: f64) -> Point {
        Point::new(self.left + (c * self.scale) as f32, self.bottom - ((z - self.z0) * self.scale * self.exaggeration) as f32)
    }

    pub fn chainage(&self, x: f32) -> f64 {
        (x - self.left) as f64 / self.scale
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

impl Chart<'_> {
    fn frame(&self, size: iced::Size) -> Option<Frame> {
        Some(Frame::fit(size, self.section.length, z_range(self.palette, self.section)?, self.palette.exaggeration()))
    }
}

impl canvas::Program<Message> for Chart<'_> {
    /// The chainage last reported.
    type State = Option<f64>;

    fn update(&self, last: &mut Option<f64>, _event: &canvas::Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<iced::widget::Action<Message>> {
        let at = cursor
            .position_in(bounds)
            .and_then(|p| Some((p, self.frame(bounds.size())?)))
            .map(|(p, f)| f.chainage(p.x))
            .filter(|c| (0.0..=self.section.length).contains(c));
        (at != *last).then(|| {
            *last = at;
            iced::widget::Action::publish(msg(QuickProfileMsg::Cursor(at)))
        })
    }

    fn draw(&self, _state: &Option<f64>, renderer: &iced::Renderer, theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let ink = theme.palette().background.base.text;
        let faint = Color { a: 0.25, ..ink };
        let Some(f) = self.frame(bounds.size()) else {
            return vec![frame.into_geometry()];
        };
        let label = |frame: &mut canvas::Frame, content: String, at: Point, color: Color, align_x: iced::alignment::Horizontal| {
            frame.fill_text(canvas::Text { content, position: at, color, size: iced::Pixels(10.0), align_x: align_x.into(), align_y: iced::alignment::Vertical::Center, ..Default::default() });
        };
        // Grid: chainages across, elevations up.
        let (top, right) = (TOP, bounds.width - RIGHT);
        let step = tick_step(self.section.length, ((right - f.left) / 80.0) as f64);
        let mut c = 0.0;
        while c <= self.section.length + 1e-9 {
            let x = f.point(c, f.z0).x;
            frame.stroke(&canvas::Path::line(Point::new(x, top), Point::new(x, f.bottom)), canvas::Stroke::default().with_color(faint).with_width(1.0));
            label(&mut frame, format!("{c:.0}"), Point::new(x, f.bottom + 10.0), ink, iced::alignment::Horizontal::Center);
            c += step;
        }
        let (z_lo, z_hi) = (f.elevation(f.bottom), f.elevation(top));
        let zstep = tick_step(z_hi - z_lo, ((f.bottom - top) / 40.0) as f64);
        let mut z = (z_lo / zstep).ceil() * zstep;
        while z <= z_hi {
            let y = f.point(0.0, z).y;
            frame.stroke(&canvas::Path::line(Point::new(f.left, y), Point::new(right, y)), canvas::Stroke::default().with_color(faint).with_width(1.0));
            label(&mut frame, format!("{z:.2}"), Point::new(f.left - 4.0, y), ink, iced::alignment::Horizontal::Right);
            z += zstep;
        }
        // Crossed lines: a tick, a dot at their elevation and their label,
        // staggered over two rows.
        for (k, cr) in self.section.crossings.iter().enumerate() {
            let x = f.point(cr.chainage, f.z0).x;
            frame.stroke(&canvas::Path::line(Point::new(x, top), Point::new(x, f.bottom)), canvas::Stroke::default().with_color(Color { a: 0.5, ..ink }).with_width(1.0));
            if let Some(z) = cr.elevation {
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
                let path = canvas::Path::new(|p| {
                    for (i, q) in run.iter().enumerate() {
                        let at = f.point(q[0], q[1]);
                        if i == 0 {
                            p.move_to(at)
                        } else {
                            p.line_to(at)
                        }
                    }
                });
                frame.stroke(&path, canvas::Stroke::default().with_color(surface_color(k)).with_width(1.6));
                if Some(k) == graded {
                    for g in grades(run, self.palette.min_length()) {
                        let mid = (g.from + g.to) / 2.0;
                        let (Some(z), wide) = (elevation_at(std::slice::from_ref(run), mid), ((g.to - g.from) * f.scale) as f32) else { continue };
                        if wide >= 36.0 {
                            let at = f.point(mid, z);
                            label(&mut frame, grade_text(g.grade, self.palette.grade_style), Point::new(at.x, at.y - 9.0), surface_color(k), iced::alignment::Horizontal::Center);
                        }
                    }
                }
            }
        }
        // The cursor.
        if let Some(c) = self.palette.cursor {
            let x = f.point(c, f.z0).x;
            frame.stroke(&canvas::Path::line(Point::new(x, top), Point::new(x, f.bottom)), canvas::Stroke::default().with_color(ink).with_width(1.0));
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _state: &Option<f64>, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) {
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
        assert_eq!(p.exaggeration(), 5.0);
        p.update(QuickProfileMsg::Exaggeration("abc".into()));
        assert_eq!(p.exaggeration(), 1.0);
        p.update(QuickProfileMsg::Exaggeration("1000".into()));
        assert_eq!(p.exaggeration(), 100.0);
        p.update(QuickProfileMsg::MinLength("-2".into()));
        assert_eq!(p.min_length(), 0.0);
    }
}
