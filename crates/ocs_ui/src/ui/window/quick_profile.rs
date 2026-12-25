//! The Quick Profile pallet (QUICKPROFILE): a temporary section along a
//! line. The chart shows every surface ticked on, the lines the section
//! crosses (a tick with their name or code), the grades of the first
//! surface, and under the cursor the chainage, each surface's elevation and
//! the difference between the two surfaces marked A and B. The wheel zooms,
//! with Ctrl it changes the vertical exaggeration, held down it pans and
//! double-clicked it shows everything. Nothing in it changes the drawing.

use crate::output::profile_print::{Align, Mark};
use crate::modules::civil::quick_profile::{difference, elevation_at, grade_text, grades, GradeStyle, Section};
use crate::modules::civil::quick_profile_clouds::CloudCut;
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use iced::advanced::mouse;
use iced::keyboard;
use iced::widget::canvas;
use iced::widget::{column, container, row, text, text_input, Space};
use iced::{Color, Element, Fill, Point, Rectangle, Theme};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[path = "quick_profile_bodies.rs"]
mod bodies;
pub use bodies::{body_marks, body_status, BodiesDone, Bodies, BodyJob, BodyState, BODY_POINT};
#[path = "quick_profile_steps.rs"]
mod steps;
pub use steps::{axis_word, read_station, shift, station_text, Steps};

/// The pallet's icon (the surface profile tool's).
pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/surfaceprofile.svg");

/// One section with everything about how it is looked at: one tab of the
/// pallet. It belongs to the drawing tab it was taken in.
#[derive(Debug, Clone)]
pub struct Profile {
    pub id: u32,
    /// `pview1`, `pview2` ...: the smallest number free in its drawing.
    pub name: String,
    /// The drawing tab the section was taken in.
    pub tab: u64,
    pub section: Section,
    /// Surfaces ticked off, by handle.
    pub hidden: BTreeSet<u64>,
    /// Which part of the section the chart shows, and how stretched.
    pub view: ProfileView,
    /// The surfaces whose difference (A − B) is shown, by handle.
    pub a: Option<u64>,
    pub b: Option<u64>,
    /// The chainage under the cursor.
    pub cursor: Option<f64>,
    /// Measurements, in the order they were taken.
    pub measures: Vec<Measure>,
    /// The first point of a measurement under way.
    pub first: Option<Spot>,
    /// Measurements stay drawn on the chart.
    pub keep: bool,
    /// The chart's size on screen, last seen: printing shows the same part.
    pub chart_size: Option<iced::Size>,
    /// The point clouds along the line.
    pub clouds: Clouds,
    /// The IFC objects and 3D bodies the line cuts.
    pub bodies: Bodies,
    /// The chainage being typed across an alignment; none shows where the
    /// section stands.
    pub typed: Option<String>,
}

/// The point clouds of one profile: shown or not, the slice's thickness, and
/// what the last cut found.
#[derive(Debug, Clone, Default)]
pub struct Clouds {
    /// The tick box: the clouds are cut and shown.
    pub on: bool,
    /// The slice's whole width, half each side of the line, as typed, in
    /// drawing units.
    pub thickness: String,
    pub state: CloudState,
    /// Set to stop the cut under way.
    pub stop: Option<Arc<AtomicBool>>,
    /// The number of the last cut started: only its result is taken.
    pub job: u64,
}

impl Clouds {
    /// The thickness typed, when it is a length above 0.
    pub fn thickness(&self) -> Option<f64> {
        self.thickness.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
    }

    /// The points shown: the last cut's while the box is ticked.
    pub fn shown(&self) -> Option<&CloudCut> {
        match &self.state {
            CloudState::Done(cut) if self.on => Some(cut),
            _ => None,
        }
    }

    /// Stops the cut under way, if any.
    fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// Where the cut of the clouds stands.
#[derive(Debug, Clone, Default)]
pub enum CloudState {
    /// Nothing cut: the box is not ticked or the thickness is not a length.
    #[default]
    Idle,
    /// Being read and cut in the background.
    Reading,
    Done(Arc<CloudCut>),
}

/// A cut to start, for the host: which profile and which cut, the line, the
/// thickness and the switch that stops it.
#[derive(Debug, Clone)]
pub struct CloudJob {
    pub profile: u32,
    pub job: u64,
    pub path: Vec<[f64; 2]>,
    pub thickness: f64,
    pub stop: Arc<AtomicBool>,
}

/// A finished cut, handed back to the pallet: equal when it is the same one.
#[derive(Debug, Clone)]
pub struct CutDone(pub Arc<CloudCut>);

impl PartialEq for CutDone {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Stands for a point of a cloud where a [`Spot`] names its surface.
pub const CLOUD_POINT: u64 = 0;

/// A point picked on the chart: true chainage and elevation, and the
/// surface it was snapped to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub chainage: f64,
    pub elevation: f64,
    pub surface: Option<u64>,
}

/// A measurement between two picked points. Its values are true, whatever
/// the exaggeration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    pub from: Spot,
    pub to: Spot,
}

impl Measure {
    pub fn horizontal(&self) -> f64 {
        (self.to.chainage - self.from.chainage).abs()
    }

    /// Up from the first point to the second.
    pub fn vertical(&self) -> f64 {
        self.to.elevation - self.from.elevation
    }

    pub fn slope_distance(&self) -> f64 {
        self.horizontal().hypot(self.vertical())
    }

    /// Rise over run along the chainage; `None` straight up or down.
    pub fn grade(&self) -> Option<f64> {
        let run = self.to.chainage - self.from.chainage;
        (run.abs() > 1e-9).then(|| (self.to.elevation - self.from.elevation) / run)
    }
}

/// A measurement as a line of the list: both points with the surfaces they
/// are on, and the distances and slope.
pub fn measure_text(profile: &Profile, m: &Measure) -> String {
    let name = |s: &Spot| match s.surface {
        Some(CLOUD_POINT) => format!(" {}", crate::tr!("quick-profile", "cloud-point")),
        Some(BODY_POINT) => format!(" {}", crate::tr!("quick-profile", "body-point")),
        h => h.and_then(|h| profile.section.surfaces.iter().find(|x| x.handle.value() == h)).map(|x| format!(" {}", x.name)).unwrap_or_default(),
    };
    let (ch, rl, at) = (axis_word(&profile.section), crate::tr!("quick-profile", "rl"), shift(&profile.section));
    let spot = |s: &Spot| format!("{ch} {:.3} {rl} {:.3}{}", s.chainage - at, s.elevation, name(s));
    let mut text = format!(
        "{} → {}  {} {:.3}  {} {:+.3}  {} {:.3}",
        spot(&m.from),
        spot(&m.to),
        crate::tr!("quick-profile", "horizontal"),
        m.horizontal(),
        crate::tr!("quick-profile", "vertical"),
        m.vertical() + 0.0,
        crate::tr!("quick-profile", "slope"),
        m.slope_distance()
    );
    if let Some(g) = m.grade() {
        text += &format!("  {:+.2}%  {}", g * 100.0 + 0.0, grade_text(g, GradeStyle::OneIn));
    }
    text
}

/// How near, in pixels, a click is taken to a vertex or a surface.
const SNAP: f32 = 10.0;

/// The point a click at `at` picks: with `first` given, a click straight
/// above or below it takes the point on another surface there; then the
/// nearest surface vertex; then the surface under the click; else the click
/// itself. `free` (Shift held) takes the click itself.
pub fn snap(profile: &Profile, f: &Frame, at: Point, first: Option<Spot>, free: bool) -> Spot {
    let raw = Spot { chainage: f.chainage(at.x), elevation: f.elevation(at.y), surface: None };
    if free {
        return raw;
    }
    let shown: Vec<_> = profile.section.surfaces.iter().filter(|s| !profile.hidden.contains(&s.handle.value())).collect();
    let nearest = |spots: Vec<(Spot, f32)>| spots.into_iter().filter(|(_, d)| *d <= SNAP).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| s);
    if let Some(a) = first.filter(|a| (f.point(a.chainage, a.elevation).x - at.x).abs() <= SNAP) {
        let others = shown.iter().filter(|s| Some(s.handle.value()) != a.surface).filter_map(|s| {
            let z = elevation_at(&s.runs, a.chainage)?;
            Some((Spot { chainage: a.chainage, elevation: z, surface: Some(s.handle.value()) }, (f.point(a.chainage, z).y - at.y).abs()))
        });
        if let Some(s) = others.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| s) {
            return s;
        }
    }
    let vertices = shown.iter().flat_map(|s| s.runs.iter().flatten().map(move |q| (Spot { chainage: q[0], elevation: q[1], surface: Some(s.handle.value()) }, f.point(q[0], q[1]).distance(at))));
    // The points of the clouds are points to snap to, as the vertices are.
    let (c_lo, c_hi) = (f.chainage(at.x - SNAP), f.chainage(at.x + SNAP));
    let cloud = profile.clouds.shown().map(|cut| {
        let from = cut.points.partition_point(|p| p.chainage < c_lo);
        cut.points[from..].iter().take_while(|p| p.chainage <= c_hi).map(|p| (Spot { chainage: p.chainage, elevation: p.elevation, surface: Some(CLOUD_POINT) }, f.point(p.chainage, p.elevation).distance(at)))
    });
    // The corners of the bodies as the vertices, then their edges.
    let (corner, edge) = bodies::body_spot(profile, f, at);
    let vertices = vertices.chain(cloud.into_iter().flatten()).chain(corner);
    if let Some(s) = nearest(vertices.collect()) {
        return s;
    }
    if let Some((s, _)) = edge {
        return s;
    }
    let on = shown.iter().filter_map(|s| {
        let z = elevation_at(&s.runs, raw.chainage)?;
        Some((Spot { chainage: raw.chainage, elevation: z, surface: Some(s.handle.value()) }, (f.point(raw.chainage, z).y - at.y).abs()))
    });
    nearest(on.collect()).unwrap_or(raw)
}

impl Profile {
    /// What there is to show: the section's length and the elevations of the
    /// surfaces ticked on. `None` while there is nothing.
    fn extent(&self) -> Option<Extent> {
        Some(Extent { length: self.section.length, z: z_range(self)? })
    }

    /// How the chart of this size maps the section.
    pub fn frame(&self, size: iced::Size) -> Option<Frame> {
        Some(self.view.frame(size, self.extent()?))
    }

    fn update(&mut self, msg: QuickProfileMsg) {
        match msg {
            QuickProfileMsg::Toggle(h) => {
                if !self.hidden.remove(&h) {
                    self.hidden.insert(h);
                }
            }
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
            QuickProfileMsg::A(h) => self.a = Some(h),
            QuickProfileMsg::B(h) => self.b = Some(h),
            QuickProfileMsg::Cursor(c) => self.cursor = c,
            QuickProfileMsg::Measure(spot) => match self.first.take() {
                Some(from) if from != spot => self.measures.push(Measure { from, to: spot }),
                Some(_) => {}
                None => self.first = Some(spot),
            },
            QuickProfileMsg::CancelMeasure => self.first = None,
            QuickProfileMsg::ClearMeasures => {
                self.measures.clear();
                self.first = None;
            }
            QuickProfileMsg::KeepMeasures => self.keep = !self.keep,
            QuickProfileMsg::ChartSize(size) => self.chart_size = Some(size),
            _ => {}
        }
    }
}

/// The pallet's state: the profiles of every drawing, and the settings they
/// share.
#[derive(Debug, Clone)]
pub struct QuickProfilePalette {
    pub show: bool,
    /// Every profile, in the order of their tabs.
    pub profiles: Vec<Profile>,
    /// The profile in front in each drawing tab, by id.
    front: BTreeMap<u64, u32>,
    next_id: u32,
    /// The surface list is open (its bar opens and closes it).
    pub list_open: bool,
    /// The settings are open (their bar opens and closes them).
    pub settings_open: bool,
    pub grade_style: GradeStyle,
    /// Shortest piece given its own grade, as typed.
    pub min_length: String,
    /// The paper printed on.
    pub paper: Paper,
    /// The point clouds' tick and thickness last used: a new profile starts
    /// with them.
    pub clouds_on: bool,
    pub thickness: String,
    /// The IFC objects' tick last used: a new profile starts with it.
    pub bodies_on: bool,
    /// The interval and widths across an alignment, last used.
    pub steps: Steps,
}

/// Paper for printing, landscape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    A4,
    A3,
}

impl Paper {
    /// Width and height in points.
    pub fn size(self) -> [f32; 2] {
        match self {
            Paper::A4 => crate::output::profile_print::A4,
            Paper::A3 => crate::output::profile_print::A3,
        }
    }
}

/// What printing writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintKind {
    /// A PDF page of vectors.
    Pdf,
    /// A JPG picture of the page.
    Jpg,
}

impl Default for QuickProfilePalette {
    fn default() -> Self {
        Self { show: false, profiles: Vec::new(), front: BTreeMap::new(), next_id: 1, list_open: false, settings_open: false, grade_style: GradeStyle::Percent, min_length: "1".into(), paper: Paper::A4, clouds_on: false, thickness: String::new(), bodies_on: false, steps: Steps::default() }
    }
}

impl QuickProfilePalette {
    /// The shortest piece given its own grade, 0 while the field reads no number.
    pub fn min_length(&self) -> f64 {
        self.min_length.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
    }

    /// The profiles of drawing tab `tab`, in tab order.
    pub fn profiles(&self, tab: u64) -> impl Iterator<Item = &Profile> {
        self.profiles.iter().filter(move |p| p.tab == tab)
    }

    /// The profile in front in drawing tab `tab`.
    pub fn profile(&self, tab: u64) -> Option<&Profile> {
        let id = self.front.get(&tab)?;
        self.profiles.iter().find(|p| p.id == *id)
    }

    pub fn profile_mut(&mut self, tab: u64) -> Option<&mut Profile> {
        let id = *self.front.get(&tab)?;
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    /// A new section in a new tab in front: all of it in view, every surface
    /// shows, the ones the line crosses first, and the first two are A and B.
    /// It keeps the exaggeration of the profile that was in front.
    pub fn open(&mut self, tab: u64, mut section: Section) -> u32 {
        section.surfaces.sort_by_key(|s| s.runs.is_empty());
        let exaggeration = self.profile(tab).map_or_else(|| ProfileView::default().exaggeration, |p| p.view.exaggeration.clone());
        let taken: BTreeSet<String> = self.profiles(tab).map(|p| p.name.clone()).collect();
        let name = (1..).map(|n| format!("pview{n}")).find(|n| !taken.contains(n)).unwrap_or_default();
        let id = self.next_id;
        self.next_id += 1;
        self.profiles.push(Profile {
            id,
            name,
            tab,
            a: section.surfaces.first().map(|s| s.handle.value()),
            b: section.surfaces.get(1).map(|s| s.handle.value()),
            section,
            hidden: BTreeSet::new(),
            view: ProfileView { exaggeration, place: None },
            cursor: None,
            measures: Vec::new(),
            first: None,
            keep: true,
            chart_size: None,
            clouds: Clouds { on: self.clouds_on, thickness: self.thickness.clone(), ..Clouds::default() },
            bodies: Bodies { on: self.bodies_on, ..Bodies::default() },
            typed: None,
        });
        self.front.insert(tab, id);
        self.show = true;
        id
    }

    /// Closes profile `id`; the tab next to it comes to the front.
    fn close(&mut self, id: u32) {
        let Some(k) = self.profiles.iter().position(|p| p.id == id) else { return };
        let mut closed = self.profiles.remove(k);
        closed.clouds.stop();
        closed.bodies.stop();
        let tab = closed.tab;
        if self.front.get(&tab) == Some(&id) {
            let next = self.profiles[k..].iter().chain(self.profiles[..k].iter().rev()).find(|p| p.tab == tab).map(|p| p.id);
            match next {
                Some(n) => self.front.insert(tab, n),
                None => self.front.remove(&tab),
            };
        }
    }

    /// Starts the points of the clouds over for the profile in front in
    /// drawing tab `tab`: the cut under way stops, and while the box is ticked
    /// with a thickness typed, the new cut for the host to run is given.
    pub fn start_cut(&mut self, tab: u64) -> Option<CloudJob> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let p = self.profile_mut(tab)?;
        p.clouds.stop();
        let thickness = p.clouds.thickness().filter(|_| p.clouds.on);
        let Some(thickness) = thickness else {
            p.clouds.state = CloudState::Idle;
            return None;
        };
        let stop = Arc::new(AtomicBool::new(false));
        p.clouds.job = NEXT.fetch_add(1, Ordering::Relaxed);
        p.clouds.state = CloudState::Reading;
        p.clouds.stop = Some(stop.clone());
        Some(CloudJob { profile: p.id, job: p.clouds.job, path: p.section.path.clone(), thickness, stop })
    }

    /// Starts the cut of the IFC objects and bodies over for the profile in
    /// front in drawing tab `tab`: the cut under way stops, and while the box
    /// is ticked the new cut for the host to run is given.
    pub fn start_bodies(&mut self, tab: u64) -> Option<BodyJob> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let p = self.profile_mut(tab)?;
        p.bodies.stop();
        if !p.bodies.on {
            p.bodies.state = BodyState::Idle;
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        p.bodies.job = NEXT.fetch_add(1, Ordering::Relaxed);
        p.bodies.state = BodyState::Reading;
        p.bodies.stop = Some(stop.clone());
        Some(BodyJob { profile: p.id, job: p.bodies.job, path: p.section.path.clone(), stop })
    }

    /// Whether any profile has its IFC objects ticked: else the IFC files
    /// read for them can go.
    pub fn needs_bodies(&self) -> bool {
        self.profiles.iter().any(|p| p.bodies.on)
    }

    /// Applies `msg` from the pallet shown over drawing tab `tab`.
    pub fn update(&mut self, tab: u64, msg: QuickProfileMsg) {
        match msg {
            QuickProfileMsg::List => self.list_open = !self.list_open,
            QuickProfileMsg::Settings => self.settings_open = !self.settings_open,
            QuickProfileMsg::MinLength(v) => self.min_length = v,
            QuickProfileMsg::GradeStyle(s) => self.grade_style = s,
            QuickProfileMsg::Paper(p) => self.paper = p,
            QuickProfileMsg::Print(_) | QuickProfileMsg::CopyMeasures => {}
            QuickProfileMsg::Select(id) => {
                if self.profiles(tab).any(|p| p.id == id) {
                    if let Some(p) = self.profile_mut(tab) {
                        p.cursor = None;
                    }
                    self.front.insert(tab, id);
                }
            }
            QuickProfileMsg::Close(id) => self.close(id),
            QuickProfileMsg::Again | QuickProfileMsg::Keep | QuickProfileMsg::Step(_) | QuickProfileMsg::StationGo => {}
            QuickProfileMsg::Interval(v) => self.steps.interval = v,
            QuickProfileMsg::LeftWidth(v) => self.steps.left = v,
            QuickProfileMsg::RightWidth(v) => self.steps.right = v,
            QuickProfileMsg::StationTyped(v) => {
                if let Some(p) = self.profile_mut(tab) {
                    p.typed = Some(v);
                }
            }
            QuickProfileMsg::Clouds => {
                if let Some(p) = self.profile_mut(tab) {
                    p.clouds.on = !p.clouds.on;
                    self.clouds_on = p.clouds.on;
                }
            }
            QuickProfileMsg::Thickness(v) => {
                if let Some(p) = self.profile_mut(tab) {
                    p.clouds.thickness = v.clone();
                    self.thickness = v;
                }
            }
            QuickProfileMsg::Bodies => {
                if let Some(p) = self.profile_mut(tab) {
                    p.bodies.on = !p.bodies.on;
                    self.bodies_on = p.bodies.on;
                }
            }
            QuickProfileMsg::BodiesCut { profile, job, cut } => {
                if let Some(p) = self.profiles.iter_mut().find(|p| p.id == profile && p.bodies.job == job) {
                    p.bodies.state = BodyState::Done(cut.0);
                    p.bodies.stop = None;
                }
            }
            QuickProfileMsg::CloudsCut { profile, job, cut } => {
                if let Some(p) = self.profiles.iter_mut().find(|p| p.id == profile && p.clouds.job == job) {
                    p.clouds.state = CloudState::Done(cut.0);
                    p.clouds.stop = None;
                }
            }
            m => {
                if let Some(p) = self.profile_mut(tab) {
                    p.update(m);
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum QuickProfileMsg {
    /// Tick a surface on or off.
    Toggle(u64),
    /// Open or close the surface list.
    List,
    /// Open or close the settings.
    Settings,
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
    /// A click on the chart picked this point: the first or the second of a
    /// measurement.
    Measure(Spot),
    /// Drop the first point of a measurement under way.
    CancelMeasure,
    ClearMeasures,
    /// Copy the measurements' list to the clipboard.
    CopyMeasures,
    /// Tick or untick keeping measurements drawn on the chart.
    KeepMeasures,
    /// The chart's size on screen.
    ChartSize(iced::Size),
    Paper(Paper),
    /// Print the profile in front.
    Print(PrintKind),
    /// Bring a profile's tab to the front.
    Select(u32),
    /// Close a profile's tab.
    Close(u32),
    /// Take another section (runs QUICKPROFILE).
    Again,
    /// Make surface profiles and a profile view of the section in front.
    Keep,
    /// Tick the point clouds on or off.
    Clouds,
    /// The slice thickness, as typed.
    Thickness(String),
    /// Cut `job` of the clouds of profile `profile` has ended.
    CloudsCut { profile: u32, job: u64, cut: CutDone },
    /// Tick the IFC objects (and 3D bodies) on or off.
    Bodies,
    /// Cut `job` of the bodies of profile `profile` has ended.
    BodiesCut { profile: u32, job: u64, cut: BodiesDone },
    /// Across an alignment: the next step (`true`) or the one before.
    Step(bool),
    /// The chainage, as typed.
    StationTyped(String),
    /// Go to the chainage typed.
    StationGo,
    /// The interval between steps, as typed.
    Interval(String),
    /// The width to the left, as typed.
    LeftWidth(String),
    /// The width to the right, as typed.
    RightWidth(String),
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
    let Some(profile) = palette.profile(tab) else {
        return kit::palette(
            title_bar,
            column![kit::band(row![again, Space::new().width(Fill)]), kit::empty_state(crate::tr!("quick-profile", "empty"))],
            width,
        );
    };
    let section = &profile.section;
    let percent = palette.grade_style == GradeStyle::Percent;
    // Only an alignment can hold a profile.
    let keep = kit::text_button(crate::tr!("quick-profile", "keep-section"), section.alignment.map(|_| msg(QuickProfileMsg::Keep)), false);
    let tools = row![
        again,
        kit::tooltip(keep, if section.across.is_some() { crate::tr!("quick-profile", "keep-across-tip") } else { crate::tr!("quick-profile", "keep-section-tip") }, kit::TipPosition::Bottom),
        Space::new().width(Fill),
        kit::text_button("A4", Some(msg(QuickProfileMsg::Paper(Paper::A4))), palette.paper == Paper::A4),
        kit::text_button("A3", Some(msg(QuickProfileMsg::Paper(Paper::A3))), palette.paper == Paper::A3),
        kit::text_button("PDF", Some(msg(QuickProfileMsg::Print(PrintKind::Pdf))), false),
        kit::text_button("JPG", Some(msg(QuickProfileMsg::Print(PrintKind::Jpg))), false),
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
    // The point clouds: a tick box, and the slice's thickness while it is
    // ticked.
    let mut clouds = row![kit::form::check(crate::tr!("quick-profile", "point-clouds"), profile.clouds.on, Some(msg(QuickProfileMsg::Clouds)))].spacing(6).align_y(iced::Center);
    if profile.clouds.on {
        clouds = clouds.push(Space::new().width(Fill)).push(text(crate::tr!("quick-profile", "thickness")).size(12)).push(text_input("", &profile.clouds.thickness).on_input(|v| msg(QuickProfileMsg::Thickness(v))).padding([2, 6]).size(12).width(70));
    }
    // The IFC objects: a tick box; 3D solids are cut with them.
    let bodies = kit::tooltip(
        kit::form::check(crate::tr!("quick-profile", "ifc-objects"), profile.bodies.on, Some(msg(QuickProfileMsg::Bodies))),
        crate::tr!("quick-profile", "ifc-objects-tip"),
        kit::TipPosition::Top,
    );
    let grades = row![
        text(crate::tr!("quick-profile", "grades-as")).size(12).width(Fill),
        kit::text_button("%", Some(msg(QuickProfileMsg::GradeStyle(GradeStyle::Percent))), percent),
        kit::text_button(crate::tr!("quick-profile", "one-in"), Some(msg(QuickProfileMsg::GradeStyle(GradeStyle::OneIn))), !percent),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    // The settings' bar gives the exaggeration in force, as the surfaces'
    // gives how many are crossed; what the clouds say stays under it,
    // open or closed, so a warning is never folded away.
    let bar = kit::category_bar(format!("{}  ×{}", crate::t!("Settings"), profile.view.exaggeration.trim()), !palette.settings_open, msg(QuickProfileMsg::Settings));
    let mut settings = column![bar].spacing(4);
    if palette.settings_open {
        settings = settings.push(
            column![
                grades,
                field(crate::tr!("quick-profile", "exaggeration"), &profile.view.exaggeration, QuickProfileMsg::Exaggeration),
                field(crate::tr!("quick-profile", "min-length"), &palette.min_length, QuickProfileMsg::MinLength),
                clouds,
                bodies,
            ]
            .spacing(4),
        );
        if section.across.is_some() {
            settings = settings.push(column(steps::steps_settings(palette, field)).spacing(4));
        }
    }
    for status in [cloud_status(profile), body_status(profile)].into_iter().flatten() {
        settings = settings.push(text(status).size(11));
    }

    let mut list = column![].spacing(2);
    for (k, s) in section.surfaces.iter().enumerate() {
        let h = s.handle.value();
        let shown = !profile.hidden.contains(&h);
        let swatch = container(Space::new().width(14).height(3)).style(move |_: &Theme| container::Style { background: Some(surface_color(k).into()), ..Default::default() });
        let name = if s.name.is_empty() { format!("{h:X}") } else { s.name.clone() };
        let empty = s.runs.is_empty();
        let label = if empty { format!("{name} {}", crate::tr!("quick-profile", "not-crossed")) } else { name };
        list = list.push(
            row![
                kit::form::check(label, shown, Some(msg(QuickProfileMsg::Toggle(h)))),
                Space::new().width(Fill),
                swatch,
                kit::text_button("A", Some(msg(QuickProfileMsg::A(h))), profile.a == Some(h)),
                kit::text_button("B", Some(msg(QuickProfileMsg::B(h))), profile.b == Some(h)),
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    }

    let chart = canvas::Canvas::new(Chart { palette, profile }).width(Fill).height(Fill);
    let readout = text(readout(profile)).size(12);
    // With many surfaces the list and the readout scroll: the chart takes
    // the height they leave.
    let crossed = section.surfaces.iter().filter(|s| !s.runs.is_empty()).count();
    let bar = kit::category_bar(format!("{}  {crossed} / {}", crate::t!("Surfaces"), section.surfaces.len()), !palette.list_open, msg(QuickProfileMsg::List));
    let mut surfaces = column![bar].spacing(4);
    if palette.list_open {
        surfaces = surfaces.push(container(kit::scroll_area(list)).height(iced::Length::Fit.max(LIST_HEIGHT)));
    }
    let readout = container(kit::scroll_area(readout)).height(iced::Length::Fit.max(READOUT_HEIGHT));
    // Measuring: what to do, the tick box, Copy and Clear, and the list.
    let any = !profile.measures.is_empty();
    let hint = if profile.first.is_some() { crate::tr!("quick-profile", "measure-second") } else { crate::tr!("quick-profile", "measure-hint") };
    let mut measuring = column![row![
        text(hint).size(11).width(iced::FillPortion(3)),
        container(kit::form::check(crate::tr!("quick-profile", "keep"), profile.keep, Some(msg(QuickProfileMsg::KeepMeasures)))).width(iced::FillPortion(2)),
        kit::text_button(crate::tr!("quick-profile", "copy"), any.then(|| msg(QuickProfileMsg::CopyMeasures)), false),
        kit::text_button(crate::tr!("quick-profile", "clear"), any.then(|| msg(QuickProfileMsg::ClearMeasures)), false),
    ]
    .spacing(6)
    .align_y(iced::Center)]
    .spacing(2);
    if any {
        let lines = profile.measures.iter().map(|m| text(measure_text(profile, m)).size(11).into());
        measuring = measuring.push(container(kit::scroll_area(column(lines.collect::<Vec<Element<'a, Message>>>()))).height(iced::Length::Fit.max(MEASURES_HEIGHT)));
    }
    // The tabs, once there are two profiles: a name to bring it to the
    // front and a cross to close it.
    let tabs = (palette.profiles(tab).count() > 1).then(|| {
        let tabs = palette.profiles(tab).map(|p| {
            let front = p.id == profile.id;
            row![kit::text_button(p.name.clone(), Some(msg(QuickProfileMsg::Select(p.id))), front), kit::text_button("×", Some(msg(QuickProfileMsg::Close(p.id))), front)].into()
        });
        kit::band(row(tabs.collect::<Vec<Element<'a, Message>>>()).spacing(8).wrap())
    });
    let mut body = column![];
    if let Some(tabs) = tabs {
        body = body.push(tabs);
    }
    // Across an alignment the steps stay in sight, the settings closed or open.
    let mut top = column![settings, surfaces].spacing(6);
    if let Some(steps) = steps::steps_row(profile) {
        top = column![steps, top].spacing(6);
    }
    let body = body.push(column![kit::band(tools), container(top).padding([4, 8]), container(chart).height(Fill), container(readout).padding([2, 8]), container(measuring).padding([2, 8])]);
    kit::palette(title_bar, body, width)
}

/// The most height the open surface list takes: about seven surfaces.
const LIST_HEIGHT: f32 = 170.0;
/// The most height the readout takes: about four lines.
const READOUT_HEIGHT: f32 = 64.0;
/// The most height the measurements take: about five lines.
const MEASURES_HEIGHT: f32 = 76.0;

/// The line under the chart: the chainage under the cursor, each shown
/// surface's elevation there and A − B.
pub fn readout(profile: &Profile) -> String {
    let section = &profile.section;
    let Some(c) = profile.cursor else {
        return format!("{} {:.3}", crate::tr!("quick-profile", "length"), section.length);
    };
    let mut parts = vec![format!("{} {:.3}", axis_word(section), c - shift(section))];
    for s in section.surfaces.iter().filter(|s| !profile.hidden.contains(&s.handle.value())) {
        if let Some(z) = elevation_at(&s.runs, c) {
            parts.push(format!("{} {z:.3}", s.name));
        }
    }
    let find = |h: Option<u64>| h.and_then(|h| section.surfaces.iter().find(|s| s.handle.value() == h));
    if let (Some(a), Some(b)) = (find(profile.a), find(profile.b)) {
        if a.handle != b.handle {
            if let Some(d) = difference(a, b, c) {
                parts.push(format!("A−B {d:+.3}"));
            }
        }
    }
    parts.join("  ")
}

/// What the point clouds' line under the tick box says: while the box is
/// ticked, that they are being read, how many points the slice holds and
/// how many are drawn, or that none are there, and any cloud not read.
pub fn cloud_status(profile: &Profile) -> Option<String> {
    let clouds = &profile.clouds;
    if !clouds.on {
        return None;
    }
    if clouds.thickness().is_none() {
        return Some(crate::tr!("quick-profile", "thickness-needed"));
    }
    let CloudState::Done(cut) = &clouds.state else {
        return Some(crate::tr!("quick-profile", "clouds-reading"));
    };
    let mut said = if cut.clouds == 0 && cut.unread.is_empty() {
        crate::tr!("quick-profile", "no-clouds")
    } else if cut.found == 0 {
        crate::tr!("quick-profile", "no-cloud-crossed")
    } else if cut.thinned() {
        crate::tr!("quick-profile", "cloud-points-thinned", shown = cut.points.len().to_string(), found = cut.found.to_string())
    } else {
        crate::tr!("quick-profile", "cloud-points", found = cut.found.to_string())
    };
    if !cut.unread.is_empty() {
        said = format!("{said}  {}", crate::tr!("quick-profile", "clouds-unread", names = cut.unread.join(", ")));
    }
    for (name, step) in &cut.read_thinned {
        said = format!("{said}  {}", crate::tr!("quick-profile", "clouds-read-thinned", name = name.as_str(), step = step.to_string()));
    }
    // Without the marks that keep a number's direction apart: the printed
    // page's font has no letter for them.
    Some(said.replace(['\u{2068}', '\u{2069}'], ""))
}

/// The points of the clouds the chart of `size` shows through `f`: a
/// square `side` wide each, one mark per colour.
pub fn cloud_marks(profile: &Profile, f: &Frame, size: iced::Size, side: f32) -> Vec<Mark> {
    let Some(cut) = profile.clouds.shown() else { return Vec::new() };
    let (c_lo, c_hi) = (f.chainage(f.left), f.chainage(size.width - RIGHT));
    let (top, bottom) = (TOP as f64, f.bottom as f64);
    let from = cut.points.partition_point(|p| p.chainage < c_lo);
    let mut by_color: BTreeMap<[u8; 3], Vec<[f32; 2]>> = BTreeMap::new();
    for p in cut.points[from..].iter().take_while(|p| p.chainage <= c_hi) {
        let [x, y] = f.pixel(p.chainage, p.elevation);
        if (top..=bottom).contains(&y) {
            by_color.entry(p.color).or_default().push([x as f32, y as f32]);
        }
    }
    by_color.into_iter().map(|([r, g, b], at)| Mark::Squares { at, side, color: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0] }).collect()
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
fn z_range(profile: &Profile) -> Option<(f64, f64)> {
    let section = &profile.section;
    let shown = section.surfaces.iter().filter(|s| !profile.hidden.contains(&s.handle.value()));
    let clouds = profile.clouds.shown().and_then(|cut| cut.z).into_iter().flat_map(|(lo, hi)| [lo, hi]);
    let zs = shown.flat_map(|s| s.runs.iter().flatten().map(|p| p[1])).chain(section.crossings.iter().filter_map(|c| c.elevation)).chain(clouds).chain(bodies::body_z(profile));
    zs.fold(None, |r: Option<(f64, f64)>, z| Some(r.map_or((z, z), |(lo, hi)| (lo.min(z), hi.max(z)))))
}

struct Chart<'a> {
    palette: &'a QuickProfilePalette,
    profile: &'a Profile,
}

/// `c` as RGBA.
fn rgba(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

fn color([r, g, b, a]: [f32; 4]) -> Color {
    Color { r, g, b, a }
}

/// Draws `marks` on the canvas.
fn paint(frame: &mut canvas::Frame, marks: &[Mark]) {
    let pt = |p: [f32; 2]| Point::new(p[0], p[1]);
    for m in marks {
        match m {
            Mark::Line { points, color: c, width } => {
                let Some((first, rest)) = points.split_first() else { continue };
                let path = canvas::Path::new(|p| {
                    p.move_to(pt(*first));
                    for q in rest {
                        p.line_to(pt(*q));
                    }
                });
                frame.stroke(&path, canvas::Stroke::default().with_color(color(*c)).with_width(*width));
            }
            Mark::Dot { at, radius, color: c } => frame.fill(&canvas::Path::circle(pt(*at), *radius), color(*c)),
            Mark::Squares { at, side, color: c } => {
                let path = canvas::Path::new(|p| {
                    for q in at {
                        p.rectangle(Point::new(q[0] - side / 2.0, q[1] - side / 2.0), iced::Size::new(*side, *side));
                    }
                });
                frame.fill(&path, color(*c));
            }
            Mark::Text { at, text, size, color: c, align } => {
                let align_x = match align {
                    Align::Left => iced::alignment::Horizontal::Left,
                    Align::Center => iced::alignment::Horizontal::Center,
                    Align::Right => iced::alignment::Horizontal::Right,
                };
                frame.fill_text(canvas::Text { content: text.clone(), position: pt(*at), color: color(*c), size: iced::Pixels(*size), align_x: align_x.into(), align_y: iced::alignment::Vertical::Center, ..Default::default() });
            }
        }
    }
}

/// The colour measurements are drawn in.
const MEASURE_COLOR: [f32; 4] = [0.85, 0.1, 0.6, 1.0];

/// Everything the chart of `size` shows through `f`, in `ink`: grid, crossed
/// lines, surfaces with their grades, measurements, the cursor, and with
/// `hover` the point a click would pick and the measurement under way.
pub fn chart_marks(palette: &QuickProfilePalette, profile: &Profile, f: &Frame, size: iced::Size, ink: [f32; 4], hover: Option<Spot>) -> Vec<Mark> {
    let mut marks = Vec::new();
    let with_alpha = |a: f32| [ink[0], ink[1], ink[2], ink[3] * a];
    let (faint, half) = (with_alpha(0.25), with_alpha(0.5));
    let line = |a: Point, b: Point, color: [f32; 4], width: f32| Mark::Line { points: vec![[a.x, a.y], [b.x, b.y]], color, width };
    let label = |text: String, at: Point, color: [f32; 4], align: Align| Mark::Text { at: [at.x, at.y], text, size: 10.0, color, align };
    let (top, right) = (TOP, size.width - RIGHT);
    let plot = Rectangle::new(Point::new(f.left, top), iced::Size::new((right - f.left).max(0.0), (f.bottom - top).max(0.0)));
    let across = |x: f32| (plot.x - 0.5..=plot.x + plot.width + 0.5).contains(&x);
    let inside = |p: Point| across(p.x) && (top - 0.5..=f.bottom + 0.5).contains(&p.y);
    let cut = |points: &[[f64; 2]], color: [f32; 4], width: f32| -> Vec<Mark> {
        clip(points.iter().map(|q| f.pixel(q[0], q[1])), plot).into_iter().map(|piece| Mark::Line { points: piece.iter().map(|p| [p.x, p.y]).collect(), color, width }).collect()
    };
    let section = &profile.section;
    // Grid: chainages across, elevations up.
    let (c_lo, c_hi) = (f.chainage(f.left), f.chainage(right));
    let step = tick_step(c_hi - c_lo, ((right - f.left) / 80.0) as f64);
    // Across an alignment the ticks fall on round offsets.
    let s0 = shift(section);
    for (o, at) in ticks(c_lo.max(0.0) - s0, c_hi.min(section.length) - s0, step, 0) {
        let x = f.point(o + s0, f.z0).x;
        marks.push(line(Point::new(x, top), Point::new(x, f.bottom), faint, 1.0));
        marks.push(label(at, Point::new(x, f.bottom + 10.0), ink, Align::Center));
    }
    let (z_lo, z_hi) = (f.elevation(f.bottom), f.elevation(top));
    let zstep = tick_step(z_hi - z_lo, ((f.bottom - top) / 40.0) as f64);
    for (z, at) in ticks(z_lo, z_hi, zstep, 2) {
        let y = f.point(f.c0, z).y;
        marks.push(line(Point::new(f.left, y), Point::new(right, y), faint, 1.0));
        marks.push(label(at, Point::new(f.left - 4.0, y), ink, Align::Right));
    }
    // Crossed lines: a tick, a dot at their elevation and their label,
    // staggered over two rows.
    for (k, cr) in section.crossings.iter().enumerate() {
        let x = f.point(cr.chainage, f.z0).x;
        if !across(x) {
            continue;
        }
        marks.push(line(Point::new(x, top), Point::new(x, f.bottom), half, 1.0));
        if let Some(z) = cr.elevation.filter(|z| inside(f.point(cr.chainage, *z))) {
            let at = f.point(cr.chainage, z);
            marks.push(Mark::Dot { at: [at.x, at.y], radius: 2.5, color: ink });
        }
        let text = match cr.elevation {
            Some(z) => format!("{} {z:.3}", cr.label),
            None => cr.label.clone(),
        };
        marks.push(label(text, Point::new(x, 8.0 + 12.0 * (k % 2) as f32), ink, Align::Center));
    }
    // The surfaces.
    let first = section.surfaces.iter().position(|s| !profile.hidden.contains(&s.handle.value()));
    let graded = profile.a.and_then(|a| section.surfaces.iter().position(|s| s.handle.value() == a && !profile.hidden.contains(&a))).or(first);
    for (k, s) in section.surfaces.iter().enumerate() {
        if profile.hidden.contains(&s.handle.value()) {
            continue;
        }
        let colour = rgba(surface_color(k));
        for run in &s.runs {
            marks.extend(cut(run, colour, 1.6));
            if Some(k) == graded {
                for g in grades(run, palette.min_length()) {
                    let Some((mid, wide)) = label_place(f, plot, run, (g.from, g.to)) else { continue };
                    let Some(z) = elevation_at(std::slice::from_ref(run), mid) else { continue };
                    let at = f.point(mid, z);
                    if wide >= 36.0 && inside(at) {
                        marks.push(label(grade_text(g.grade, palette.grade_style), Point::new(at.x, at.y - 9.0), colour, Align::Center));
                    }
                }
            }
        }
    }
    // Measurements: arrows first, then their values where they keep clear
    // of the lines and of other text.
    let mut measures: Vec<Measure> = if profile.keep { profile.measures.clone() } else { Vec::new() };
    if let Some(from) = profile.first {
        let at = f.point(from.chainage, from.elevation);
        if inside(at) {
            marks.push(Mark::Dot { at: [at.x, at.y], radius: 3.0, color: MEASURE_COLOR });
        }
        if let Some(to) = hover {
            measures.push(Measure { from, to });
        }
    }
    for m in &measures {
        let (a, b) = (f.point(m.from.chainage, m.from.elevation), f.point(m.to.chainage, m.to.elevation));
        marks.extend(cut(&[[m.from.chainage, m.from.elevation], [m.to.chainage, m.to.elevation]], MEASURE_COLOR, 1.2));
        let d = b - a;
        let long = (d.x * d.x + d.y * d.y).sqrt();
        if long > 1.0 && inside(b) {
            let (ux, uy) = (d.x / long, d.y / long);
            for side in [-1.0f32, 1.0] {
                let (c, sn) = (0.906f32, 0.423f32 * side);
                let tip = Point::new(b.x - 8.0 * (ux * c - uy * sn), b.y - 8.0 * (uy * c + ux * sn));
                marks.push(line(b, tip, MEASURE_COLOR, 1.2));
            }
        }
    }
    for m in &measures {
        let (a, b) = (f.point(m.from.chainage, m.from.elevation), f.point(m.to.chainage, m.to.elevation));
        let mid = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        if !inside(mid) {
            continue;
        }
        let mut text = format!("{:.3}  {:+.3}", m.horizontal(), m.vertical() + 0.0);
        if let Some(g) = m.grade() {
            text += &format!("  {:+.2}%", g * 100.0 + 0.0);
        }
        let at = clear_place(&marks, &text, 10.0, mid, plot);
        marks.push(label(text, at, MEASURE_COLOR, Align::Center));
    }
    // The point a click would pick: a ring on a surface, a cross off them.
    if let Some(h) = hover {
        let at = f.point(h.chainage, h.elevation);
        if h.surface.is_some() {
            let ring: Vec<[f32; 2]> = (0..=16).map(|k| k as f32 * std::f32::consts::TAU / 16.0).map(|t| [at.x + 5.0 * t.cos(), at.y + 5.0 * t.sin()]).collect();
            marks.push(Mark::Line { points: ring, color: MEASURE_COLOR, width: 1.2 });
        }
    }
    // The cursor.
    if let Some(c) = profile.cursor {
        let x = f.point(c, f.z0).x;
        if across(x) {
            marks.push(line(Point::new(x, top), Point::new(x, f.bottom), ink, 1.0));
        }
    }
    marks
}

/// The box a centred text of `size` at `at` takes.
fn text_box(text: &str, size: f32, at: [f32; 2], align: Align) -> Rectangle {
    let wide = crate::output::profile_print::text_width(text, size);
    let left = match align {
        Align::Left => at[0],
        Align::Center => at[0] - wide / 2.0,
        Align::Right => at[0] - wide,
    };
    Rectangle::new(Point::new(left, at[1] - 0.6 * size), iced::Size::new(wide, 1.2 * size))
}

/// Where a centred text near `mid` keeps clear of the drawn lines (the
/// surfaces and the measurements, not the grid) and of the other texts:
/// the first free place beside, above or below, stepping away, inside
/// `plot`.
/// Above when nothing is free.
fn clear_place(marks: &[Mark], text: &str, size: f32, mid: Point, plot: Rectangle) -> Point {
    let texts: Vec<Rectangle> = marks.iter().filter_map(|m| if let Mark::Text { at, text, size, align, .. } = m { Some(text_box(text, *size, *at, *align)) } else { None }).collect();
    let lines: Vec<&Vec<[f32; 2]>> = marks.iter().filter_map(|m| if let Mark::Line { points, width, .. } = m { (*width > 1.1).then_some(points) } else { None }).collect();
    let free = |r: &Rectangle| {
        let inside = r.x >= plot.x && r.y >= plot.y && r.x + r.width <= plot.x + plot.width && r.y + r.height <= plot.y + plot.height;
        inside && !texts.iter().any(|t| t.intersects(r)) && !lines.iter().any(|l| !clip(l.iter().map(|p| [p[0] as f64, p[1] as f64]), *r).is_empty())
    };
    let first = Point::new(mid.x, mid.y - 10.0);
    // Beside the middle first (a steep or vertical arrow), then above and
    // below, each straight over the middle or to either side.
    let side = crate::output::profile_print::text_width(text, size) / 2.0 + 6.0;
    let dys = std::iter::once(0.0).chain((1..=5).flat_map(|k| [-(12.0 * k as f32 - 2.0), 12.0 * k as f32]));
    dys.flat_map(|dy| [0.0, side, -side].map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| dx != 0.0 || dy != 0.0)
        .map(|(dx, dy)| Point::new(mid.x + dx, mid.y + dy))
        .find(|at| free(&text_box(text, size, [at.x, at.y], Align::Center)))
        .unwrap_or(first)
}

/// How the chart on paper, `size` big, maps the profile: the part shown on
/// screen, as large as fits, at the same exaggeration.
pub fn page_frame(profile: &Profile, size: iced::Size) -> Option<Frame> {
    let screen = profile.chart_size.unwrap_or(iced::Size::new(600.0, 300.0));
    let f = profile.frame(screen)?;
    let (c_lo, c_hi) = (f.chainage(LEFT), f.chainage(screen.width - RIGHT));
    let (z_lo, z_hi) = (f.elevation(f.bottom), f.elevation(TOP));
    let (w, h) = plot_size(size);
    let scale = (w / (c_hi - c_lo).max(1e-9)).min(h / ((z_hi - z_lo) * f.exaggeration).max(1e-9));
    let place = Place { chainage: (c_lo + c_hi) / 2.0, elevation: (z_lo + z_hi) / 2.0, scale };
    Some(ProfileView { exaggeration: profile.view.exaggeration.clone(), place: Some(place) }.frame(size, profile.extent()?))
}

/// The margin round a printed page, in points.
const PAGE_MARGIN: f32 = 28.0;

/// The page `paper` of `profile` in front: its name, the date and the
/// exaggeration, the surfaces' colours and names, the chart as on screen in
/// black on white, and the measurements.
pub fn print_page(palette: &QuickProfilePalette, profile: &Profile, paper: Paper, date: &str) -> Vec<Mark> {
    let [w, h] = paper.size();
    let m = PAGE_MARGIN;
    let black = [0.0, 0.0, 0.0, 1.0];
    let mut marks = vec![Mark::Text {
        at: [m, m + 6.0],
        text: format!("{} {}{}    {date}    {} {}", crate::t!("Quick Profile"), profile.name, steps::page_where(&profile.section), crate::tr!("quick-profile", "exaggeration"), profile.view.exaggeration()),
        size: 12.0,
        color: black,
        align: Align::Left,
    }];
    // The legend.
    let mut x = m;
    for (k, s) in profile.section.surfaces.iter().enumerate().filter(|(_, s)| !profile.hidden.contains(&s.handle.value()) && !s.runs.is_empty()) {
        let y = m + 24.0;
        marks.push(Mark::Line { points: vec![[x, y], [x + 16.0, y]], color: rgba(surface_color(k)), width: 2.0 });
        marks.push(Mark::Text { at: [x + 20.0, y], text: s.name.clone(), size: 9.0, color: black, align: Align::Left });
        x += 34.0 + crate::output::profile_print::text_width(&s.name, 9.0);
    }
    // The point clouds: a grey square, the thickness and what is drawn.
    if let Some(status) = cloud_status(profile).filter(|_| profile.clouds.shown().is_some()) {
        let y = m + 24.0;
        marks.push(Mark::Squares { at: vec![[x + 8.0, y]], side: 5.0, color: [0.5, 0.5, 0.5, 1.0] });
        let said = format!("{} {} {}  {status}", crate::tr!("quick-profile", "point-clouds"), crate::tr!("quick-profile", "thickness").to_lowercase(), profile.clouds.thickness.trim());
        marks.push(Mark::Text { at: [x + 20.0, y], text: said, size: 9.0, color: black, align: Align::Left });
    }
    // The IFC objects: a short line, and what was cut.
    if let Some(status) = body_status(profile).filter(|_| profile.bodies.shown().is_some()) {
        let y = m + 36.0;
        marks.push(Mark::Line { points: vec![[m, y], [m + 16.0, y]], color: black, width: 1.2 });
        marks.push(Mark::Text { at: [m + 20.0, y], text: format!("{}  {status}", crate::tr!("quick-profile", "ifc-objects")), size: 9.0, color: black, align: Align::Left });
    }
    // The measurements under the chart, as many as fit in a fifth of the page.
    let lines: Vec<String> = profile.measures.iter().map(|ms| measure_text(profile, ms)).collect();
    let shown = lines.len().min(((h / 5.0) / 11.0) as usize);
    let below = if shown > 0 { 8.0 + 11.0 * shown as f32 } else { 0.0 };
    let top = m + if profile.bodies.shown().is_some() { 48.0 } else { 36.0 };
    let chart = iced::Size::new(w - 2.0 * m, (h - top - m - below).max(40.0));
    let mut shown_profile = profile.clone();
    shown_profile.cursor = None;
    shown_profile.first = None;
    if let Some(f) = page_frame(profile, chart) {
        marks.extend(cloud_marks(profile, &f, chart, 1.0).into_iter().map(|mk| mk.moved([m, top])));
        marks.extend(body_marks(profile, &f, chart, black, 8.0).into_iter().map(|mk| mk.moved([m, top])));
        marks.extend(chart_marks(palette, &shown_profile, &f, chart, black, None).into_iter().map(|mk| mk.moved([m, top])));
    }
    for (k, text) in lines.into_iter().take(shown).enumerate() {
        marks.push(Mark::Text { at: [m, top + chart.height + 8.0 + 11.0 * k as f32 + 5.0], text, size: 8.0, color: black, align: Align::Left });
    }
    marks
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
    /// The size last reported.
    size: Option<iced::Size>,
    /// The points of the clouds as last drawn, and what they were drawn for:
    /// the cursor moving does not draw them again.
    clouds: canvas::Cache,
    clouds_for: std::cell::Cell<Option<(Frame, iced::Size, u64)>>,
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
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if state.pan.is_none() => {
                let f = self.profile.frame(size)?;
                let p = inside.filter(|p| (LEFT..=size.width - RIGHT).contains(&p.x) && (TOP..=f.bottom).contains(&p.y))?;
                return send(QuickProfileMsg::Measure(snap(self.profile, &f, p, self.profile.first, state.modifiers.shift())));
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) if inside.is_some() && self.profile.first.is_some() => {
                return send(QuickProfileMsg::CancelMeasure);
            }
            canvas::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Escape), .. }) if self.profile.first.is_some() => {
                return send(QuickProfileMsg::CancelMeasure);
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
        if state.size != Some(size) {
            state.size = Some(size);
            return Some(iced::widget::Action::publish(msg(QuickProfileMsg::ChartSize(size))));
        }
        let at = inside
            .filter(|p| (LEFT..=size.width - RIGHT).contains(&p.x))
            .and_then(|p| Some(self.profile.frame(size)?.chainage(p.x)))
            .filter(|c| (0.0..=self.profile.section.length).contains(c));
        (at != state.last).then(|| {
            state.last = at;
            iced::widget::Action::publish(msg(QuickProfileMsg::Cursor(at)))
        })
    }

    fn draw(&self, state: &ChartState, renderer: &iced::Renderer, theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let size = bounds.size();
        let Some(f) = self.profile.frame(size) else {
            return vec![frame.into_geometry()];
        };
        // The point a click would pick, and the measurement under way.
        let hover = cursor
            .position_in(bounds)
            .filter(|p| state.pan.is_none() && (LEFT..=size.width - RIGHT).contains(&p.x) && (TOP..=f.bottom).contains(&p.y))
            .map(|p| snap(self.profile, &f, p, self.profile.first, state.modifiers.shift()));
        let ink = rgba(theme.palette().background.base.text);
        let mut layers = Vec::new();
        if self.profile.clouds.shown().is_some() {
            let key = Some((f, size, self.profile.clouds.job));
            if state.clouds_for.get() != key {
                state.clouds.clear();
                state.clouds_for.set(key);
            }
            layers.push(state.clouds.draw(renderer, size, |frame| paint(frame, &cloud_marks(self.profile, &f, size, 2.0))));
        }
        paint(&mut frame, &body_marks(self.profile, &f, size, ink, 10.0));
        paint(&mut frame, &chart_marks(self.palette, self.profile, &f, size, ink, hover));
        layers.push(frame.into_geometry());
        layers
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
            alignment: None,
            across: None,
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
        assert_eq!((palette.profile(1).unwrap().a, palette.profile(1).unwrap().b), (Some(0x10), Some(0x11)));
        let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let height = |p: &QuickProfilePalette| {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 800.0), view(p, 1, 420.0, chrome));
            let length = format!("{} 80.000", crate::tr!("quick-profile", "length"));
            let list_end = ui.find(format!("{}  2 / 132", crate::t!("Surfaces")).as_str()).unwrap().bounds();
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
        palette.update(1, QuickProfileMsg::List);
        let (open, bottom) = height(&palette);
        assert!(bottom <= 800.0, "the readout stays in the pallet: {bottom}");
        assert!(open > LIST_HEIGHT + 300.0, "room for the chart: {open}");
        assert!(open <= closed + 1.0);
    }

    #[test]
    fn the_readout_gives_each_surface_and_the_difference() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        assert_eq!((p.profile(1).unwrap().a, p.profile(1).unwrap().b), (Some(0x10), Some(0x11)));
        assert_eq!(readout(p.profile(1).unwrap()), "Length 80.000");
        p.update(1, QuickProfileMsg::Cursor(Some(15.0)));
        assert_eq!(readout(p.profile(1).unwrap()), "Ch 15.000  Design 11.250  Asbuilt 11.000  A−B +0.250");
        // Off the as-built: no difference; a surface ticked off is left out.
        p.update(1, QuickProfileMsg::Cursor(Some(50.0)));
        p.update(1, QuickProfileMsg::Toggle(0x11));
        assert_eq!(readout(p.profile(1).unwrap()), "Ch 50.000  Design 10.000");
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
        p.open(1, section());
        assert_eq!(p.profile(1).unwrap().view.exaggeration(), 5.0);
        p.update(1, QuickProfileMsg::Exaggeration("abc".into()));
        assert_eq!(p.profile(1).unwrap().view.exaggeration(), 1.0);
        p.update(1, QuickProfileMsg::Exaggeration("1000".into()));
        assert_eq!(p.profile(1).unwrap().view.exaggeration(), 100.0);
        p.update(1, QuickProfileMsg::MinLength("-2".into()));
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
        p.update(1, QuickProfileMsg::Stretch { at: Point::new(100.0, 100.0), size: SIZE, steps: 1 });
        p.update(1, QuickProfileMsg::Zoom { at: Point::new(100.0, 100.0), size: SIZE, notches: 2.0 });
        assert!(p.profile(1).unwrap().view.place.is_some());
        p.open(1, section());
        assert_eq!(p.profile(1).unwrap().view, ProfileView { exaggeration: "6".into(), place: None });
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
            let shown = p.clone();
            let cursor = mouse::Cursor::Available(at + iced::Vector::new(bounds.x, bounds.y));
            let action = Chart { palette: &shown, profile: shown.profile(1).unwrap() }.update(&mut state, &event, bounds, cursor);
            let sent = action.and_then(|a| a.into_inner().0);
            if let Some(Message::QuickProfile(m)) = sent.clone() {
                p.update(1, m);
            }
            matches!(sent, Some(Message::QuickProfile(_)))
        };
        let frame = |p: &QuickProfilePalette| p.profile(1).unwrap().frame(SIZE).unwrap();
        let wheel = |y| canvas::Event::Mouse(M::WheelScrolled { delta: ScrollDelta::Lines { x: 0.0, y } });
        let at = Point::new(150.0, 100.0);
        let fit = frame(&p);
        send(&mut p, wheel(1.0), at);
        assert!(frame(&p).scale > fit.scale && near(frame(&p).chainage(at.x), fit.chainage(at.x)));
        // Outside the chart the wheel is not the chart's.
        assert!(!send(&mut p, wheel(1.0), Point::new(150.0, -50.0)) || p.profile(1).unwrap().cursor.is_none());
        // Ctrl: a smooth wheel adds up to whole steps.
        send(&mut p, canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::CTRL)), at);
        send(&mut p, wheel(0.5), at);
        assert_eq!(p.profile(1).unwrap().view.exaggeration, "5");
        send(&mut p, wheel(0.5), at);
        assert_eq!(p.profile(1).unwrap().view.exaggeration, "6");
        send(&mut p, canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty())), at);
        // Held down, it pans, outside the chart too, until released.
        let before = frame(&p);
        send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Middle)), at);
        let to = Point::new(170.0, 95.0);
        send(&mut p, canvas::Event::Mouse(M::CursorMoved { position: to }), to);
        assert!(near(frame(&p).chainage(to.x), before.chainage(at.x)));
        let place = p.profile(1).unwrap().view.place;
        send(&mut p, canvas::Event::Mouse(M::ButtonReleased(Button::Middle)), to);
        send(&mut p, canvas::Event::Mouse(M::CursorMoved { position: at }), at);
        assert_eq!(p.profile(1).unwrap().view.place, place);
        // Twice quickly: everything.
        for _ in 0..2 {
            send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Middle)), at);
            send(&mut p, canvas::Event::Mouse(M::ButtonReleased(Button::Middle)), at);
        }
        assert_eq!(p.profile(1).unwrap().view.place, None);
        assert_eq!(p.profile(1).unwrap().view.exaggeration, "6");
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

    fn names(p: &QuickProfilePalette, tab: u64) -> Vec<String> {
        p.profiles(tab).map(|p| p.name.clone()).collect()
    }

    /// Every section opens in a tab of its own, which keeps its own view,
    /// ticks and A/B; each drawing has its own tabs.
    #[test]
    fn each_section_gets_a_tab_that_keeps_its_own_view() {
        let mut p = QuickProfilePalette::default();
        let one = p.open(1, section());
        p.update(1, QuickProfileMsg::Zoom { at: Point::new(100.0, 100.0), size: SIZE, notches: 3.0 });
        p.update(1, QuickProfileMsg::Toggle(0x11));
        p.update(1, QuickProfileMsg::B(0x10));
        p.update(1, QuickProfileMsg::Exaggeration("8".into()));
        let two = p.open(1, section());
        assert_eq!(names(&p, 1), ["pview1", "pview2"]);
        let front = p.profile(1).unwrap();
        assert_eq!(front.id, two);
        assert_eq!(front.view, ProfileView { exaggeration: "8".into(), place: None }, "a new tab shows everything at the exaggeration in use");
        assert!(front.hidden.is_empty() && front.b == Some(0x11));
        p.update(1, QuickProfileMsg::Select(one));
        let back = p.profile(1).unwrap();
        assert!(back.id == one && back.view.place.is_some() && back.hidden.contains(&0x11) && back.b == Some(0x10));
        // Another drawing: its own tabs and its own front.
        let other = p.open(2, section());
        assert_eq!(names(&p, 2), ["pview1"]);
        assert_eq!(p.profile(1).unwrap().id, one);
        // A tab of another drawing is not brought to the front here.
        p.update(1, QuickProfileMsg::Select(other));
        assert_eq!(p.profile(1).unwrap().id, one);
        // Closing the front tab brings its neighbour; its name is free again.
        p.update(1, QuickProfileMsg::Close(one));
        assert_eq!(p.profile(1).unwrap().id, two);
        p.open(1, section());
        assert_eq!(names(&p, 1), ["pview2", "pview1"]);
        let all: Vec<u32> = p.profiles(1).map(|p| p.id).collect();
        for id in all {
            p.update(1, QuickProfileMsg::Close(id));
        }
        assert!(p.profile(1).is_none() && p.profile(2).is_some());
    }

    /// The top row holds only New Section, paper and printing; the
    /// settings and the surfaces each have a bar, both closed at first and
    /// each opening alone.
    #[test]
    fn settings_and_surfaces_are_two_bars_closed_at_first() {
        use iced_test::simulator::Simulator;
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let settings = format!("{}  ×5", crate::t!("Settings"));
        let surfaces = format!("{}  2 / 2", crate::t!("Surfaces"));
        let exaggeration = crate::tr!("quick-profile", "exaggeration");
        let one_in = crate::tr!("quick-profile", "one-in");
        fn ui(p: &QuickProfilePalette) -> Simulator<'_, Message> {
            let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
            Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(p, 1, 420.0, chrome))
        }
        {
            let mut ui = ui(&p);
            for shown in ["A4", "A3", "PDF", "JPG", crate::tr!("quick-profile", "new-section").as_str(), settings.as_str(), surfaces.as_str()] {
                assert!(ui.find(shown).is_ok(), "{shown}");
            }
            for hidden in [exaggeration.as_str(), one_in.as_str(), "%", "Design", crate::tr!("quick-profile", "point-clouds").as_str()] {
                assert!(ui.find(hidden).is_err(), "{hidden} is in a closed bar");
            }
            ui.click(settings.as_str()).unwrap();
            assert!(ui.into_messages().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Settings))));
        }
        p.update(1, QuickProfileMsg::Settings);
        {
            let mut ui = ui(&p);
            assert!(ui.find(exaggeration.as_str()).is_ok() && ui.find(one_in.as_str()).is_ok());
            assert!(ui.find("Design").is_err(), "the surfaces stay closed");
            // The fields work once open.
            ui.click(one_in.as_str()).unwrap();
            ui.click(crate::tr!("quick-profile", "point-clouds").as_str()).unwrap();
            let got: Vec<_> = ui.into_messages().collect();
            assert!(got.iter().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::GradeStyle(GradeStyle::OneIn)))));
            assert!(got.iter().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Clouds))));
        }
        p.update(1, QuickProfileMsg::Settings);
        p.update(1, QuickProfileMsg::List);
        {
            let mut ui = ui(&p);
            assert!(ui.find("Design").is_ok());
            assert!(ui.find(exaggeration.as_str()).is_err(), "the settings stay closed");
        }
        // The settings bar gives the exaggeration in force.
        p.update(1, QuickProfileMsg::Exaggeration("10".into()));
        let mut ui = ui(&p);
        assert!(ui.find(format!("{}  ×10", crate::t!("Settings")).as_str()).is_ok());
    }

    /// With the settings closed and the clouds ticked, what the clouds say,
    /// a warning above all, is still read under the bar.
    #[test]
    fn the_cloud_warning_is_read_with_the_settings_closed() {
        use iced_test::simulator::Simulator;
        let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        p.update(1, QuickProfileMsg::Clouds);
        p.update(1, QuickProfileMsg::Thickness("0.2".into()));
        let mut cut = cloud_cut();
        cut.unread = vec!["far.rcs".into()];
        cut.read_thinned = vec![("flight".into(), 3)];
        p.profile_mut(1).unwrap().clouds.state = CloudState::Done(Arc::new(cut));
        let said = cloud_status(p.profile(1).unwrap()).unwrap();
        assert!(said.contains("far.rcs"), "{said}");
        assert!(said.contains("flight: one point in every 3 read from its file."), "{said}");
        assert!(!p.settings_open);
        {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(&p, 1, 420.0, chrome));
            assert!(ui.find(said.as_str()).is_ok());
        }
        // Unticked, nothing is said.
        p.update(1, QuickProfileMsg::Clouds);
        let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(&p, 1, 420.0, chrome));
        assert!(ui.find(said.as_str()).is_err());
    }

    /// The height the closed settings leave goes to the chart: it is
    /// taller than with them open, as they all were before.
    #[test]
    fn closed_settings_give_the_chart_their_height() {
        use iced_test::simulator::Simulator;
        let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let chart = |p: &QuickProfilePalette| {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(p, 1, 420.0, chrome));
            let bar = ui.find(format!("{}  2 / 2", crate::t!("Surfaces")).as_str()).unwrap().bounds();
            let readout = ui.find(format!("{} 80.000", crate::tr!("quick-profile", "length")).as_str()).unwrap().bounds();
            readout.y - (bar.y + bar.height)
        };
        let closed = chart(&p);
        p.update(1, QuickProfileMsg::Settings);
        let open = chart(&p);
        assert!(closed > open + 60.0, "closed {closed}, open {open}");
    }

    /// The tab strip shows once there is a second profile.
    #[test]
    fn the_tabs_show_from_the_second_profile() {
        use iced_test::simulator::Simulator;
        let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let mut p = QuickProfilePalette::default();
        let one = p.open(1, section());
        {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 600.0), view(&p, 1, 420.0, chrome));
            assert!(ui.find("pview1").is_err());
        }
        p.open(1, section());
        let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 600.0), view(&p, 1, 420.0, chrome));
        ui.click("pview1").unwrap();
        assert!(ui.into_messages().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Select(id)) if id == one)));
    }

    /// Clicks snap to a surface vertex, straight down to another surface,
    /// onto a surface, or are taken as they are with Shift or far from all.
    #[test]
    fn clicks_snap_to_vertices_and_straight_down_to_another_surface() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let pr = p.profile(1).unwrap();
        let f = pr.frame(SIZE).unwrap();
        let v = |x, y| iced::Vector::new(x, y);
        let ridge = f.point(30.0, 12.0);
        assert_eq!(snap(pr, &f, ridge + v(4.0, -3.0), None, false), Spot { chainage: 30.0, elevation: 12.0, surface: Some(0x10) });
        let free = snap(pr, &f, ridge + v(4.0, -3.0), None, true);
        assert!(free.surface.is_none() && free.chainage > 30.0 && free.elevation > 12.0);
        // On the design between vertices, then straight down to the as-built.
        let first = snap(pr, &f, f.point(15.0, 11.25) + v(0.0, -3.0), None, false);
        assert!(near(first.chainage, f.chainage(f.point(15.0, 11.25).x)) && first.surface == Some(0x10));
        assert!(near(first.elevation, elevation_at(&pr.section.surfaces[0].runs, first.chainage).unwrap()));
        let second = snap(pr, &f, f.point(first.chainage, 11.0) + v(3.0, 4.0), Some(first), false);
        assert_eq!((second.chainage, second.surface), (first.chainage, Some(0x11)));
        assert!(near(second.elevation, elevation_at(&pr.section.surfaces[1].runs, first.chainage).unwrap()));
        // Far from everything: the click itself.
        let far = snap(pr, &f, f.point(60.0, 11.5), None, false);
        assert!(far.surface.is_none() && (far.chainage - 60.0).abs() < 0.3);
    }

    /// Two clicks make a measurement; its values are true, not exaggerated.
    #[test]
    fn two_clicks_make_a_measurement_with_true_values() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let spot = |c, z| Spot { chainage: c, elevation: z, surface: Some(0x10) };
        p.update(1, QuickProfileMsg::Measure(spot(10.0, 11.0)));
        assert!(p.profile(1).unwrap().first.is_some());
        p.update(1, QuickProfileMsg::Exaggeration("20".into()));
        p.update(1, QuickProfileMsg::Measure(spot(30.0, 12.0)));
        let pr = p.profile(1).unwrap();
        assert!(pr.first.is_none());
        let m = pr.measures[0];
        assert!(near(m.horizontal(), 20.0) && near(m.vertical(), 1.0) && near(m.slope_distance(), 401f64.sqrt()) && near(m.grade().unwrap(), 0.05));
        assert_eq!(measure_text(pr, &m), "Ch 10.000 RL 11.000 Design → Ch 30.000 RL 12.000 Design  H 20.000  V +1.000  S 20.025  +5.00%  1 in 20.0");
        // Backwards along the section: the same slope, falling to the left.
        let back = Measure { from: spot(30.0, 12.0), to: spot(10.0, 11.0) };
        assert!(near(back.grade().unwrap(), 0.05) && near(back.vertical(), -1.0));
        // Straight up: no slope.
        assert_eq!(Measure { from: spot(5.0, 1.0), to: spot(5.0, 2.0) }.grade(), None);
        p.update(1, QuickProfileMsg::Measure(spot(40.0, 11.0)));
        p.update(1, QuickProfileMsg::CancelMeasure);
        p.update(1, QuickProfileMsg::KeepMeasures);
        let pr = p.profile(1).unwrap();
        assert!(pr.first.is_none() && pr.measures.len() == 1 && !pr.keep);
        p.update(1, QuickProfileMsg::ClearMeasures);
        assert!(p.profile(1).unwrap().measures.is_empty());
    }

    /// Clicks on the chart measure; Esc drops a first point.
    #[test]
    fn clicking_the_chart_measures() {
        use canvas::Program;
        use iced::mouse::{Button, Event as M};
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let bounds = Rectangle::new(Point::new(0.0, 0.0), SIZE);
        let mut state = ChartState::default();
        let mut send = |p: &mut QuickProfilePalette, event: canvas::Event, at: Point| {
            let shown = p.clone();
            let action = Chart { palette: &shown, profile: shown.profile(1).unwrap() }.update(&mut state, &event, bounds, mouse::Cursor::Available(at));
            if let Some(Message::QuickProfile(m)) = action.and_then(|a| a.into_inner().0) {
                p.update(1, m);
            }
        };
        let f = p.profile(1).unwrap().frame(SIZE).unwrap();
        let (a, b) = (f.point(0.0, 10.5), f.point(30.0, 12.0));
        send(&mut p, canvas::Event::Mouse(M::CursorMoved { position: a }), a);
        send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Left)), a);
        send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Left)), b);
        assert_eq!(p.profile(1).unwrap().measures, [Measure { from: Spot { chainage: 0.0, elevation: 10.5, surface: Some(0x10) }, to: Spot { chainage: 30.0, elevation: 12.0, surface: Some(0x10) } }]);
        send(&mut p, canvas::Event::Mouse(M::ButtonPressed(Button::Left)), a);
        let esc = iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::Escape),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        };
        send(&mut p, canvas::Event::Keyboard(esc), a);
        assert!(p.profile(1).unwrap().first.is_none());
        assert_eq!(p.profile(1).unwrap().chart_size, Some(SIZE));
    }

    /// The page shows what is on screen, with the name, date, exaggeration,
    /// surface names and the measurements.
    #[test]
    fn the_page_shows_what_is_on_screen_with_names_and_measurements() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        p.update(1, QuickProfileMsg::ChartSize(SIZE));
        p.update(1, QuickProfileMsg::Zoom { at: Point::new(150.0, 120.0), size: SIZE, notches: 3.0 });
        p.update(1, QuickProfileMsg::Measure(Spot { chainage: 10.0, elevation: 11.0, surface: Some(0x10) }));
        p.update(1, QuickProfileMsg::Measure(Spot { chainage: 30.0, elevation: 12.0, surface: Some(0x10) }));
        let pr = p.profile(1).unwrap();
        let marks = print_page(&p, pr, Paper::A4, "2026-12-22");
        let texts: Vec<&str> = marks.iter().filter_map(|m| if let Mark::Text { text, .. } = m { Some(text.as_str()) } else { None }).collect();
        assert!(texts[0].contains("pview1") && texts[0].contains("2026-12-22") && texts[0].ends_with(" 5"), "{}", texts[0]);
        assert!(texts.contains(&"Design") && texts.contains(&"Asbuilt"));
        assert!(texts.contains(&measure_text(pr, &pr.measures[0]).as_str()));
        // Everything is on the paper.
        let [w, h] = Paper::A4.size();
        for m in &marks {
            if let Mark::Line { points, .. } = m {
                assert!(points.iter().all(|q| (0.0..=w).contains(&q[0]) && (0.0..=h).contains(&q[1])), "{q:?}", q = points);
            }
        }
        // The same part of the section as on screen, as large as fits.
        let screen = pr.frame(SIZE).unwrap();
        let page = page_frame(pr, iced::Size::new(700.0, 400.0)).unwrap();
        let (sc, pc) = ((screen.chainage(LEFT), screen.chainage(SIZE.width - RIGHT)), (page.chainage(LEFT), page.chainage(700.0 - RIGHT)));
        let (sz, pz) = ((screen.elevation(screen.bottom), screen.elevation(TOP)), (page.elevation(page.bottom), page.elevation(TOP)));
        assert!(pc.0 <= sc.0 + 1e-6 && pc.1 >= sc.1 - 1e-6 && pz.0 <= sz.0 + 1e-6 && pz.1 >= sz.1 - 1e-6);
        assert!(near(pc.0, sc.0) || near(pz.0, sz.0));
        assert_eq!(page.exaggeration, 5.0);
    }

    /// A measurement's values keep clear of the surfaces and of the grades
    /// (as on the chart where a vertical measurement sat on "5.00%").
    #[test]
    fn measure_values_keep_clear_of_lines_and_other_text() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        for (c, z, h) in [(10.0, 11.0, 0x10), (10.0, 10.75, 0x11), (30.0, 12.0, 0x10), (70.0, 8.0, 0x10)] {
            p.update(1, QuickProfileMsg::Measure(Spot { chainage: c, elevation: z, surface: Some(h) }));
        }
        let size = iced::Size::new(560.0, 480.0);
        let pr = p.profile(1).unwrap();
        let f = pr.frame(size).unwrap();
        let marks = chart_marks(&p, pr, &f, size, [1.0, 1.0, 1.0, 1.0], None);
        let boxes: Vec<(Rectangle, bool)> = marks.iter().filter_map(|m| if let Mark::Text { at, text, size, align, color } = m { Some((text_box(text, *size, *at, *align), *color == MEASURE_COLOR)) } else { None }).collect();
        let values: Vec<Rectangle> = boxes.iter().filter(|b| b.1).map(|b| b.0).collect();
        assert_eq!(values.len(), 2);
        for v in &values {
            for (other, _) in boxes.iter().filter(|b| b.0 != *v) {
                assert!(!other.intersects(v), "{v:?} on {other:?}");
            }
            for m in &marks {
                if let Mark::Line { points, width, .. } = m {
                    if *width > 1.1 {
                        assert!(clip(points.iter().map(|q| [q[0] as f64, q[1] as f64]), *v).is_empty(), "{v:?} crossed by {points:?}");
                    }
                }
            }
        }
    }

    /// A cut of made-up cloud points: along the section from chainage 10 to
    /// 70, a metre under the design, in two colours.
    fn cloud_cut() -> CloudCut {
        use crate::modules::civil::quick_profile_clouds::CloudPoint;
        let points: Vec<CloudPoint> = (0..=60).map(|k| CloudPoint { chainage: 10.0 + k as f64, elevation: 9.0 + 0.01 * k as f64, color: if k < 30 { [200, 120, 40] } else { [40, 120, 200] } }).collect();
        CloudCut { found: points.len(), clouds: 1, unread: Vec::new(), read_thinned: Vec::new(), z: Some((9.0, 9.6)), points }
    }

    /// The tick box is there for every section; the thickness box only
    /// while it is ticked.
    #[test]
    fn the_thickness_box_shows_only_while_the_clouds_are_ticked() {
        use iced_test::simulator::Simulator;
        let chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        p.update(1, QuickProfileMsg::Settings);
        let clouds = crate::tr!("quick-profile", "point-clouds");
        let thickness = crate::tr!("quick-profile", "thickness");
        {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(&p, 1, 420.0, chrome));
            assert!(ui.find(thickness.as_str()).is_err());
            ui.click(clouds.as_str()).unwrap();
            assert!(ui.into_messages().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Clouds))));
        }
        p.update(1, QuickProfileMsg::Clouds);
        let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(&p, 1, 420.0, chrome));
        assert!(ui.find(thickness.as_str()).is_ok());
    }

    /// Unticked, the chart and the page are what they were without clouds,
    /// whatever was cut before; ticked, the points are drawn and the levels
    /// reach them.
    #[test]
    fn unticked_clouds_change_nothing_on_the_chart_or_the_page() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        let size = iced::Size::new(600.0, 300.0);
        p.update(1, QuickProfileMsg::ChartSize(size));
        let before = p.profile(1).unwrap().clone();
        let ink = [1.0, 1.0, 1.0, 1.0];
        let f = before.frame(size).unwrap();
        let chart = chart_marks(&p, &before, &f, size, ink, None);
        let page = print_page(&p, &before, Paper::A4, "2026-12-24");
        let profile = p.profile_mut(1).unwrap();
        profile.clouds.state = CloudState::Done(Arc::new(cloud_cut()));
        let unticked = p.profile(1).unwrap().clone();
        assert_eq!(unticked.frame(size), Some(f));
        assert_eq!(chart_marks(&p, &unticked, &f, size, ink, None), chart);
        assert!(cloud_marks(&unticked, &f, size, 2.0).is_empty());
        assert_eq!(print_page(&p, &unticked, Paper::A4, "2026-12-24"), page);
        assert_eq!(cloud_status(&unticked), None);

        p.profile_mut(1).unwrap().clouds.on = true;
        let ticked = p.profile(1).unwrap().clone();
        let g = ticked.frame(size).unwrap();
        assert!(g.elevation(g.bottom) < 9.0, "the levels reach the points");
        let dots = cloud_marks(&ticked, &g, size, 2.0);
        assert_eq!(dots.len(), 2, "one mark per colour");
        let shown: usize = dots.iter().map(|m| if let Mark::Squares { at, .. } = m { at.len() } else { 0 }).sum();
        assert_eq!(shown, 61);
        let page = print_page(&p, &ticked, Paper::A4, "2026-12-24");
        assert!(page.iter().any(|m| matches!(m, Mark::Squares { at, .. } if at.len() > 1)));
    }

    /// A cut starts only while the box is ticked with a thickness; a new one
    /// stops the one under way, whose end is then not taken.
    #[test]
    fn a_new_cut_stops_the_last_and_only_the_last_is_taken() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        assert!(p.start_cut(1).is_none(), "not ticked");
        p.update(1, QuickProfileMsg::Clouds);
        p.update(1, QuickProfileMsg::Thickness("0".into()));
        assert!(p.start_cut(1).is_none(), "no thickness");
        assert!(matches!(p.profile(1).unwrap().clouds.state, CloudState::Idle));
        p.update(1, QuickProfileMsg::Thickness("0.2".into()));
        let first = p.start_cut(1).expect("a cut");
        assert_eq!((first.thickness, first.path.clone()), (0.2, section().path));
        let second = p.start_cut(1).expect("a cut");
        assert!(first.stop.load(Ordering::Relaxed) && !second.stop.load(Ordering::Relaxed));
        let cut = CutDone(Arc::new(cloud_cut()));
        p.update(1, QuickProfileMsg::CloudsCut { profile: first.profile, job: first.job, cut: cut.clone() });
        assert!(matches!(p.profile(1).unwrap().clouds.state, CloudState::Reading));
        p.update(1, QuickProfileMsg::CloudsCut { profile: second.profile, job: second.job, cut });
        assert!(p.profile(1).unwrap().clouds.shown().is_some());
        // Unticked: nothing shown, and ticked again it is there at once.
        p.update(1, QuickProfileMsg::Clouds);
        assert!(p.profile(1).unwrap().clouds.shown().is_none());
        // Closing the tab stops its cut.
        p.update(1, QuickProfileMsg::Clouds);
        let third = p.start_cut(1).expect("a cut");
        let id = p.profile(1).unwrap().id;
        p.update(1, QuickProfileMsg::Close(id));
        assert!(third.stop.load(Ordering::Relaxed));
    }
}
