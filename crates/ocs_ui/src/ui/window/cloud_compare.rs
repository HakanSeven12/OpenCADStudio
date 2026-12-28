//! The Compare Cloud with Surface pallet (POINTCLOUDCOMPARE): how far a placed
//! point cloud is from a surface, in the colours of the cut/fill map. It
//! floats beside the drawing, which stays usable. The drawing changes only
//! with Keep in drawing, which is one undo step.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use document::Handle;
use iced::widget::{column, container, pick_list, text_input};
use iced::{Element, Fill};

use super::cloud_align::{answer_box, gap, green, label, line, small, swatch, Look, TEXT};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_compare::run::{Answer, Distances, Outcome, Painted, NOT_MEASURED};
use crate::modules::civil::cloud_compare::settings::{Field, Typed};
use crate::modules::civil::cutfill_map::Scheme;
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};
use ocs_cloud_align::compare::{Way, Why};

#[path = "cloud_compare_words.rs"]
pub mod words;

pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/cloud_compare.svg");

/// The pallet. What is typed stays for the next drawing.
#[derive(Debug, Default)]
pub struct CloudCompare {
    pub show: bool,
    pub typed: Typed,
    /// The settings of the normals are on show although nothing uses them.
    pub normals_open: bool,
    pub work: Option<Work>,
}

impl CloudCompare {
    /// Something is chosen or typed that the distances on show were not
    /// measured with.
    pub fn changed(&self) -> bool {
        let Some(work) = &self.work else { return false };
        let same = |d: &Distances| work.surface.as_ref().map(|s| s.0) == Some(d.surface.0) && self.typed.measuring() == Ok(d.options) && self.typed.colours().is_ok();
        let classes = |o: &Outcome| o.only == self.typed.classes;
        work.distances().is_some_and(|d| !same(d)) || work.outcome.as_ref().is_some_and(|o| o.distances.is_some() && !classes(o))
    }

    /// The colours on show are those of the settings as typed: only then are
    /// they kept or reported. A setting that cannot be used leaves the colours
    /// as they were.
    pub fn colours_as_typed(&self) -> bool {
        let painted = self.work.as_ref().and_then(|work| work.painted.as_ref());
        painted.is_some_and(|painted| self.typed.colours().as_ref() == Ok(&painted.request))
    }
}

/// What a run hands back: nothing yet, stopped, or its answer.
pub type Slot = Arc<Mutex<Option<Option<Answer>>>>;

/// A run in the background.
#[derive(Debug)]
pub struct Running {
    pub id: u64,
    pub progress: Arc<Progress>,
    pub answer: Slot,
    pub then: Then,
}

/// What a typed line wants done with the answer.
#[derive(Clone, Debug, Default)]
pub struct Then {
    /// A script waits for it, and what goes wrong is an error of the line.
    pub typed: bool,
    pub keep: bool,
    pub report: Option<std::path::PathBuf>,
}

/// The comparison in one drawing.
#[derive(Debug)]
pub struct Work {
    pub tab: u64,
    /// Tells the drawing from another one opened in the same tab.
    pub generation: u64,
    /// The length of a drawing unit.
    pub metres: f64,
    pub cloud: Option<Handle>,
    /// The handle and the name of the surface. The name finds it when it was
    /// made anew.
    pub surface: Option<(Handle, String)>,
    /// The scanners picked here, in the coordinates of the clouds' files.
    pub scanners: BTreeMap<Handle, [f64; 3]>,
    pub running: Option<Running>,
    /// What the cloud and the surface were like when the run started.
    pub marks: String,
    pub outcome: Option<Outcome>,
    /// The distances of the outcome in colours.
    pub painted: Option<Painted>,
    /// What there is to say beside the answer.
    pub said: Option<String>,
    /// The state of the drawing and the time of the cloud's file, as far as it
    /// is read, when the marks were looked at last, and whether they had
    /// changed.
    pub looked: std::cell::Cell<Option<((u64, Option<std::time::SystemTime>), bool)>>,
    /// How many points each class has, for a set of classes by its number.
    pub counted: std::cell::RefCell<Option<(u64, Classes)>>,
}

/// Classes with how many points each has.
pub type Classes = Arc<Vec<(u8, usize)>>;

impl Work {
    pub fn new(tab: u64, generation: u64, metres: f64) -> Self {
        Self {
            tab,
            generation,
            metres,
            cloud: None,
            surface: None,
            scanners: BTreeMap::new(),
            running: None,
            marks: String::new(),
            outcome: None,
            painted: None,
            said: None,
            looked: Default::default(),
            counted: Default::default(),
        }
    }

    pub fn distances(&self) -> Option<&Distances> {
        self.outcome.as_ref()?.distances.as_ref()
    }

    /// Something the answer hangs on was chosen anew, and a run under way is
    /// for nothing.
    pub fn forget_answer(&mut self, why: Option<String>) {
        self.stop();
        self.outcome = None;
        self.painted = None;
        self.said = why;
    }

    /// Stops the run under way.
    pub fn stop(&mut self) -> bool {
        let Some(running) = self.running.take() else { return false };
        running.progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloudCompareMsg {
    Cloud(Handle),
    Surface(Handle, String),
    /// Compare the points of a class, or leave them out.
    Class(u8),
    EveryClass,
    NoClass,
    ClassName(u8, String),
    Scanner,
    Way(Way),
    Facing,
    Field(Field, String),
    NormalsOpen,
    Millimetres(bool),
    Scheme(Scheme),
    Swap,
    Compare,
    FindNormals,
    Cancel,
    /// The run of this number ended.
    Finished(u64),
    /// Show the cloud in its own colours again.
    OwnColours,
    /// Turn to a visual style that draws points.
    ShowPoints,
    Keep,
    SaveReport,
    /// The file chosen for the report.
    ReportFile(Option<std::path::PathBuf>),
    Close,
}

fn msg(m: CloudCompareMsg) -> Message {
    Message::CloudCompare(m)
}

/// What the drawing says beside the pallet itself.
pub struct Seen {
    pub clouds: Vec<super::cloud_align::Listed>,
    pub surfaces: Vec<(Handle, String)>,
    /// The classes of the cloud chosen, empty when it has none; None while its
    /// file is not read.
    pub classes: Option<Classes>,
    /// It is known where the scanner of the cloud chosen stood.
    pub scanner_known: bool,
    /// The cloud or the surface changed after the comparison.
    pub outdated: bool,
    /// The view is in Wireframe 2D, which draws no points.
    pub without_points: bool,
}

const FIELD: f32 = 110.0;
/// The most the answer takes of the height of the pallet.
const ANSWER_HEIGHT: f32 = 380.0;

fn button<'a>(name: String, m: CloudCompareMsg, on: bool) -> Element<'a, Message> {
    kit::text_button(name, Some(msg(m)), on)
}

/// A field with its name and its unit; `proposed` shows in it while it is empty.
fn field<'a>(typed: &Typed, field: Field, unit: &'static str, proposed: String) -> Element<'a, Message> {
    let input = text_input(&proposed, typed.get(field)).on_input(move |v| msg(CloudCompareMsg::Field(field, v)));
    line(vec![container(label(words::field_text(field))).width(Fill).into(), input.padding([2, 6]).size(TEXT).width(FIELD).into(), container(small(unit)).width(24).into()])
}

fn choice<'a, T: Clone + PartialEq + 'a>(name: String, chosen: Option<T>, all: Vec<T>, says: impl Fn(&T) -> String + 'a, on: impl Fn(T) -> CloudCompareMsg + 'a) -> Element<'a, Message> {
    let list = pick_list(chosen, all, says).on_select(move |v| msg(on(v))).text_size(TEXT).width(Fill);
    line(vec![container(label(name)).width(90).into(), list.into()])
}

fn what_view<'a>(work: &Work, seen: &Seen) -> Element<'a, Message> {
    let clouds: Vec<(Handle, String)> = seen.clouds.iter().map(|c| (c.handle, c.name.clone())).collect();
    let chosen = clouds.iter().find(|c| Some(c.0) == work.cloud).cloned();
    let mut list = column![
        choice(crate::tr!("cloud-compare", "cloud"), chosen, clouds, |c| c.1.clone(), |c| CloudCompareMsg::Cloud(c.0)),
        choice(crate::tr!("cloud-compare", "surface"), work.surface.clone(), seen.surfaces.clone(), |s| s.1.clone(), |s| CloudCompareMsg::Surface(s.0, s.1)),
    ]
    .spacing(4);
    if seen.surfaces.is_empty() {
        list = list.push(kit::form::hint(crate::tr!("cloud-compare", "no-surfaces"), true));
    }
    let scanner = if seen.scanner_known { crate::tr!("cloud-compare", "scanner-known") } else { crate::tr!("cloud-compare", "scanner-unknown") };
    let pick = kit::text_button(crate::tr!("cloud-compare", "pick-scanner"), work.cloud.map(|_| msg(CloudCompareMsg::Scanner)), false);
    list.push(line(vec![container(small(scanner)).width(Fill).into(), pick])).into()
}

/// The classes the cloud has, each with a tick and its points.
fn classes_view<'a>(typed: &'a Typed, seen: &Seen) -> Element<'a, Message> {
    let mut list = column![kit::form::section(crate::tr!("cloud-compare", "classes"))].spacing(4);
    let Some(classes) = &seen.classes else {
        return list.push(small(crate::tr!("cloud-compare", "classes-unread"))).into();
    };
    if classes.is_empty() {
        list = list.push(small(crate::tr!("cloud-compare", "no-classes")));
        if typed.classes.is_some() {
            list = list.push(kit::form::hint(crate::tr!("cloud-compare", "classes-gone"), true));
            list = list.push(line(vec![button(crate::tr!("cloud-compare", "every-class"), CloudCompareMsg::EveryClass, false)]));
        }
        return list.into();
    }
    for (class, points) in classes.iter().copied() {
        let on = typed.classes.as_ref().is_none_or(|only| only.contains(&class));
        let tick = move |name: String| container(kit::form::check(name, on, Some(msg(CloudCompareMsg::Class(class)))));
        let colour = crate::scene::model::point_cloud::classes::color(class);
        let mut row = vec![];
        match words::usual_class(class) {
            Some(name) => row.push(tick(format!("{class}  {name}")).width(Fill).into()),
            None => {
                // a class of the user's own can have a name
                let name = typed.names.get(&class).map_or("", String::as_str);
                let input = text_input(&crate::tr!("cloud-compare", "class-name"), name).on_input(move |v| msg(CloudCompareMsg::ClassName(class, v)));
                row.push(tick(class.to_string()).width(80).into());
                row.push(input.padding([2, 6]).size(TEXT).width(Fill).into());
            }
        }
        row.extend([small(words::count(points)), swatch(colour)]);
        list = list.push(line(row));
    }
    let all = button(crate::tr!("cloud-compare", "every-class"), CloudCompareMsg::EveryClass, false);
    let none = button(crate::tr!("cloud-compare", "no-class"), CloudCompareMsg::NoClass, false);
    list = list.push(line(vec![all, none]));
    list.push(small(crate::tr!("cloud-compare", "classes-hint"))).into()
}

fn way_view<'a>(typed: &Typed) -> Element<'a, Message> {
    let way = |way: Way| button(words::way_text(way), CloudCompareMsg::Way(way), typed.way == way);
    let mut list = column![
        line(vec![way(Way::Square), way(Way::AlongNormal), way(Way::Height)]),
        small(words::way_hint(typed.way)),
        field(typed, Field::Most, "m", String::new()),
        small(crate::tr!("cloud-compare", "most-hint")),
    ]
    .spacing(4);
    if typed.way != Way::AlongNormal {
        list = list.push(kit::form::check(crate::tr!("cloud-compare", "facing"), typed.facing, Some(msg(CloudCompareMsg::Facing))));
    }
    if typed.wants_normals() {
        list = list.push(field(typed, Field::Angle, "°", String::new()));
    }
    list.into()
}

fn normals_view<'a>(pallet: &CloudCompare, ready: bool) -> Element<'a, Message> {
    let typed = &pallet.typed;
    let open = pallet.normals_open || typed.wants_normals();
    let mut list = column![kit::category_bar(crate::tr!("cloud-compare", "normals"), !open, msg(CloudCompareMsg::NormalsOpen))].spacing(4);
    if !open {
        return list.into();
    }
    let said = |v: Option<f64>| v.map_or(String::new(), |v| words::plain(v, 4));
    list = list
        .push(small(crate::tr!("cloud-compare", "normals-hint")))
        .push(field(typed, Field::Radius, "m", String::new()))
        .push(field(typed, Field::Spacing, "m", said(typed.proposed_spacing())));
    if typed.way == Way::AlongNormal {
        list = list.push(field(typed, Field::MeanRadius, "m", said(typed.proposed_mean_radius())));
    }
    for (one, unit) in [(Field::LeastPlaces, ""), (Field::Thickness, "%"), (Field::Breadth, "%")] {
        list = list.push(field(typed, one, unit, String::new()));
    }
    let go = (ready && typed.normals().is_ok()).then(|| msg(CloudCompareMsg::FindNormals));
    list.push(line(vec![kit::text_button(crate::tr!("cloud-compare", "find-normals"), go, false)])).push(small(crate::tr!("cloud-compare", "find-normals-hint"))).into()
}

fn colours_view<'a>(typed: &Typed) -> Element<'a, Message> {
    let unit = if typed.millimetres { "mm" } else { "m" };
    let schemes: Vec<Scheme> = Scheme::ALL.to_vec();
    let mut list = column![
        line(vec![
            button("mm".into(), CloudCompareMsg::Millimetres(true), typed.millimetres),
            button("m".into(), CloudCompareMsg::Millimetres(false), !typed.millimetres),
            gap(),
        ]),
        field(typed, Field::ToleranceAbove, unit, "0".into()),
        field(typed, Field::ToleranceBelow, unit, "0".into()),
        field(typed, Field::LimitsAbove, unit, String::new()),
        field(typed, Field::LimitsBelow, unit, String::new()),
        field(typed, Field::Step, unit, String::new()),
        small(crate::tr!("cloud-compare", "limits-hint")),
        choice(crate::tr!("cloud-compare", "colours"), Some(typed.scheme), schemes, |s| super::cutfill_map::scheme_name(*s).into_owned(), CloudCompareMsg::Scheme),
    ]
    .spacing(4);
    if typed.scheme == Scheme::RedBlue {
        list = list.push(kit::form::check(crate::tr!("cloud-compare", "swap"), typed.swap, Some(msg(CloudCompareMsg::Swap))));
    }
    let decimals = if typed.millimetres { "0" } else { "3" };
    list.push(field(typed, Field::Decimals, "", decimals.into())).push(field(typed, Field::TextHeight, "", String::new())).into()
}

fn left_view<'a>(left: &[usize; Why::ALL.len()]) -> Vec<Element<'a, Message>> {
    words::left_lines(left).into_iter().map(small).collect()
}

fn outcome_view<'a>(outcome: &Outcome, painted: Option<&Painted>, outdated: bool) -> Element<'a, Message> {
    let mut body = Vec::new();
    if outdated {
        body.push(kit::form::hint(crate::tr!("cloud-compare", "outdated"), true));
    }
    if outcome.in_file > outcome.points as u64 {
        body.push(small(crate::tr!("cloud-compare", "thinned", read = words::count(outcome.points), whole = words::count(outcome.in_file as usize))));
    }
    if let Some((d, p)) = outcome.distances.as_ref().zip(painted) {
        match &d.numbers {
            None => body.push(label(crate::tr!("cloud-compare", "none-measured"))),
            Some(n) => {
                body.extend(words::number_lines(p, n).into_iter().map(label));
                for r in p.rows() {
                    let count = r.count.map_or(String::new(), words::count);
                    body.push(line(vec![swatch(r.colour), label(r.text), small(words::side_text(r.side)), gap(), small(count)]));
                }
            }
        }
        if d.left.iter().any(|n| *n > 0) || outcome.left_out() > 0 {
            body.push(line(vec![swatch(NOT_MEASURED), label(crate::tr!("cloud-compare", "left"))]));
            body.extend(left_view(&d.left));
        }
    }
    if outcome.left_out() > 0 {
        body.push(small(crate::tr!("cloud-compare", "left-class", count = words::count(outcome.left_out()))));
    }
    if outcome.classes.is_empty() {
        let said = if outcome.only.is_some() { crate::tr!("cloud-compare", "classes-gone") } else { crate::tr!("cloud-compare", "no-classes") };
        body.push(small(said));
    }
    if let Some(n) = &outcome.normals {
        body.push(label(crate::tr!("cloud-compare", "normals-found", count = words::count(n.good), thick = words::plain(n.thickness * 100.0, 1))));
        if !outcome.scanner_known {
            body.push(kit::form::hint(crate::tr!("cloud-compare", "sides-unknown"), true));
        }
        if outcome.distances.is_none() {
            body.extend(left_view(&n.left));
            body.push(small(crate::tr!("cloud-compare", "see-normals")));
        }
    }
    let heading = if outcome.distances.is_some() { crate::tr!("cloud-compare", "compared") } else { crate::tr!("cloud-compare", "normals-ready") };
    let look = if outdated { Look { color: chrome::warning, sign: "!", heading } } else { Look { color: green, sign: "✓", heading } };
    answer_box(look, body)
}

fn run_view<'a>(pallet: &CloudCompare, work: &Work, seen: &Seen) -> Element<'a, Message> {
    if let Some(running) = &work.running {
        let percent = running.progress.percent.load(std::sync::atomic::Ordering::Relaxed);
        let bar = iced::widget::progress_bar(0.0..=100.0, f32::from(percent)).girth(8);
        let cancel = button(crate::t!("Cancel").into_owned(), CloudCompareMsg::Cancel, false);
        return column![line(vec![label(format!("{percent} %  {}", words::stage_text(running.progress.stage()))), gap(), cancel]), bar].spacing(4).into();
    }
    let typed = &pallet.typed;
    let wrong = typed.measuring().err().or(typed.colours().err());
    let chosen = work.cloud.is_some() && work.surface.is_some();
    let go = (chosen && wrong.is_none()).then(|| msg(CloudCompareMsg::Compare));
    let changed = pallet.changed();
    let mut list = column![line(vec![kit::text_button(crate::tr!("cloud-compare", "compare"), go, work.outcome.is_none() || seen.outdated || changed)])].spacing(4);
    if !chosen {
        list = list.push(kit::form::hint(crate::tr!("cloud-compare", "choose"), false));
    } else if let Some(wrong) = wrong {
        list = list.push(kit::form::hint(words::wrong_text(wrong), true));
    }
    if changed && !seen.outdated {
        list = list.push(kit::form::hint(crate::tr!("cloud-compare", "changed"), false));
    }
    if let Some(said) = &work.said {
        list = list.push(label(said.clone()));
    }
    if seen.without_points {
        let show = button(crate::tr!("cloud-compare", "show-points"), CloudCompareMsg::ShowPoints, false);
        let why = kit::form::hint(crate::tr!("cloud-compare", "without-points"), true);
        list = list.push(line(vec![container(why).width(Fill).into(), show]));
    }
    match &work.outcome {
        Some(outcome) => list.push(outcome_view(outcome, work.painted.as_ref(), seen.outdated)).into(),
        None => list.into(),
    }
}

/// The pallet over the drawing `tab`.
pub fn view<'a>(pallet: &'a CloudCompare, tab: u64, seen: &Seen, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::CloudCompare, crate::t!("Compare Cloud with Surface").into_owned(), chrome);
    let Some(work) = &pallet.work else {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-compare", "start-hint")), width);
    };
    if work.tab != tab {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-compare", "other-drawing")), width);
    }
    let part = |title: String, body: Element<'a, Message>| column![kit::form::section(title), container(body).padding([4, 8])];
    let ready = work.running.is_none() && work.cloud.is_some();
    let body = column![
        part(crate::tr!("cloud-compare", "step-what"), what_view(work, seen)),
        container(classes_view(&pallet.typed, seen)).padding([4, 8]),
        part(crate::tr!("cloud-compare", "step-way"), way_view(&pallet.typed)),
        container(normals_view(pallet, ready)).padding([4, 8]),
        part(crate::tr!("cloud-compare", "step-colours"), colours_view(&pallet.typed)),
    ]
    .spacing(km::TOOL_GAP);
    // Compare and its answer stay in sight, whatever is scrolled above them
    let answer = kit::scroll_area_up_to(part(crate::tr!("cloud-compare", "step-answer"), run_view(pallet, work, seen)), ANSWER_HEIGHT);
    let when = |on: bool, m: CloudCompareMsg| on.then(|| msg(m));
    let painted = pallet.colours_as_typed() && work.running.is_none();
    let footer = kit::form::footer(vec![
        kit::text_button(crate::tr!("cloud-compare", "keep"), when(painted && !seen.outdated && !pallet.changed() && pallet.typed.text_height().is_ok(), CloudCompareMsg::Keep), true),
        kit::text_button(crate::tr!("cloud-compare", "save-report"), when(painted, CloudCompareMsg::SaveReport), false),
        kit::text_button(crate::tr!("cloud-compare", "own-colours"), when(work.cloud.is_some(), CloudCompareMsg::OwnColours), false),
        button(crate::t!("Close").into_owned(), CloudCompareMsg::Close, false),
    ]);
    kit::palette(title_bar, column![container(kit::scroll_area(body)).height(Fill), answer, footer], width)
}
