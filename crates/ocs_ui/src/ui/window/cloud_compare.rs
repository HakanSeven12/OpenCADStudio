//! The Compare Cloud with Surface pallet (POINTCLOUDCOMPARE): how far a placed
//! point cloud is from a surface or from IFC objects, in the colours of the
//! cut/fill map. It floats beside the drawing, which stays usable. The drawing changes only
//! with Keep in drawing, which is one undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use document::Handle;
use iced::widget::{column, container, pick_list, text_input};
use iced::{Element, Fill};

use super::cloud_align::{answer_box, gap, green, label, line, small, swatch, Look, TEXT};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_compare::run::{Answer, Distances, Outcome, Painted, NOT_MEASURED};
use crate::modules::civil::cloud_compare::objects::{kind, short, Listed, Pick, Stamp};
use crate::modules::civil::cloud_compare::settings::{Field, Kept, Typed};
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
    /// Which IFC objects are listed.
    pub filter: Filter,
    pub work: Option<Work>,
}

/// Narrows the list of IFC objects. None takes every one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub kind: Option<String>,
    pub storey: Option<String>,
    /// A part of the name.
    pub name: String,
}

impl Filter {
    pub fn takes(&self, o: &Listed) -> bool {
        let part = self.name.trim().to_lowercase();
        self.kind.as_deref().is_none_or(|k| k == kind(o)) && self.storey.as_deref().is_none_or(|s| s == o.storey) && (part.is_empty() || o.name.to_lowercase().contains(&part))
    }
}

impl CloudCompare {
    /// Something is chosen or typed that the distances on show were not
    /// measured with.
    pub fn changed(&self) -> bool {
        let Some(work) = &self.work else { return false };
        let same = |d: &Distances| work.design().as_ref() == Some(&d.design.kept()) && self.typed.measuring() == Ok(d.options) && self.typed.colours().is_ok();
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
    /// The cloud is compared with IFC objects, and not with the surface.
    pub by_objects: bool,
    /// The objects chosen, for each IFC reference.
    pub picks: BTreeMap<Handle, Pick>,
    /// The IFC reference whose objects are listed.
    pub file: Option<Handle>,
    /// What the IFC files hold.
    pub lists: BTreeMap<Handle, List>,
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
    /// What there was when the marks were looked at last, and whether they had
    /// changed.
    pub looked: std::cell::RefCell<Option<(State, bool)>>,
    /// How many points each class has, for a set of classes by its number.
    pub counted: std::cell::RefCell<Option<(u64, Classes)>>,
}

/// The state of the drawing, the time of the cloud's file, as far as it is
/// read, and the IFC files.
pub type State = (u64, Option<std::time::SystemTime>, Vec<Option<Stamp>>);

/// The objects of an IFC file, or why it could not be read.
pub type Listing = Result<Arc<Vec<Listed>>, String>;

/// The objects of one IFC reference.
#[derive(Clone, Debug)]
pub struct List {
    pub path: PathBuf,
    pub stamp: Option<Stamp>,
    /// Where the worker puts them.
    pub slot: Arc<Mutex<Option<Listing>>>,
    /// None while they are read.
    pub all: Option<Listing>,
    /// The numbers of those chosen.
    pub chosen: BTreeSet<u32>,
}

impl List {
    pub fn objects(&self) -> &[Listed] {
        self.all.as_ref().and_then(|all| all.as_ref().ok()).map_or(&[], |all| all)
    }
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
            by_objects: false,
            picks: BTreeMap::new(),
            file: None,
            lists: BTreeMap::new(),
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

    /// The IFC references something is chosen of.
    pub fn chosen(&self) -> Vec<(Handle, Pick)> {
        self.picks.iter().filter(|(_, pick)| !pick.is_empty()).map(|(h, pick)| (*h, pick.clone())).collect()
    }

    /// What the cloud is compared with; none while nothing is chosen.
    pub fn design(&self) -> Option<Kept> {
        if self.by_objects {
            Some(Kept::Objects(self.chosen())).filter(|_| self.picks.values().any(|p| !p.is_empty()))
        } else {
            self.surface.as_ref().map(|s| Kept::Surface(s.0))
        }
    }

    /// Takes the objects `chosen` of a reference, and none else of it.
    pub fn choose(&mut self, insert: Handle, chosen: BTreeSet<u32>) {
        let Some(list) = self.lists.get_mut(&insert).filter(|list| matches!(list.all, Some(Ok(_)))) else { return };
        self.picks.insert(insert, Pick::just(list.objects(), &chosen));
        list.chosen = chosen;
    }

    /// Finds the objects the rules take in a list that was read, or after the
    /// rules changed.
    pub fn follow(&mut self) {
        for (insert, list) in &mut self.lists {
            list.chosen = self.picks.get(insert).map_or(BTreeSet::new(), |pick| pick.of(list.objects()));
        }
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
    /// Compare with IFC objects, or with a surface.
    ByObjects(bool),
    /// List the objects of this IFC reference.
    File(Handle),
    /// The objects of this reference are read.
    Listed(Handle),
    Filter(Filter),
    /// Choose an object, or leave it out.
    Object(u32),
    /// Choose all that are listed, or leave them out.
    Shown(bool),
    NoObjects,
    PickObjects,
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
    /// The attached IFC files.
    pub files: Vec<(Handle, String)>,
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
    field_of(typed, field, unit, proposed, false)
}

/// The same; `objects` when the cloud is compared with IFC objects.
fn field_of<'a>(typed: &Typed, field: Field, unit: &'static str, proposed: String, objects: bool) -> Element<'a, Message> {
    let input = text_input(&proposed, typed.get(field)).on_input(move |v| msg(CloudCompareMsg::Field(field, v)));
    line(vec![container(label(words::field_text(field, objects))).width(Fill).into(), input.padding([2, 6]).size(TEXT).width(FIELD).into(), container(small(unit)).width(24).into()])
}

fn choice<'a, T: Clone + PartialEq + 'a>(name: String, chosen: Option<T>, all: Vec<T>, says: impl Fn(&T) -> String + 'a, on: impl Fn(T) -> CloudCompareMsg + 'a) -> Element<'a, Message> {
    let list = pick_list(chosen, all, says).on_select(move |v| msg(on(v))).text_size(TEXT).width(Fill);
    line(vec![container(label(name)).width(90).into(), list.into()])
}

/// The most objects listed at once.
const MOST_LISTED: usize = 200;
/// The most the list of objects takes of the height of the pallet.
const LIST_HEIGHT: f32 = 200.0;

/// The objects of an IFC file, with a tick each.
fn objects_view<'a>(pallet: &'a CloudCompare, work: &'a Work, seen: &Seen) -> Element<'a, Message> {
    let mut body = column![].spacing(4);
    if seen.files.is_empty() {
        return body.push(kit::form::hint(crate::tr!("cloud-compare", "no-ifc"), true)).into();
    }
    let file = seen.files.iter().find(|f| Some(f.0) == work.file).cloned();
    body = body.push(choice(crate::tr!("cloud-compare", "ifc-file"), file, seen.files.clone(), |f| f.1.clone(), |f| CloudCompareMsg::File(f.0)));
    let Some(list) = work.file.and_then(|file| work.lists.get(&file)) else { return body.into() };
    match &list.all {
        None => return body.push(small(crate::tr!("cloud-compare", "objects-reading"))).into(),
        Some(Err(why)) => return body.push(kit::form::hint(crate::tr!("cloud-compare", "ifc-unread", why = why.clone()), true)).into(),
        Some(Ok(_)) => {}
    }
    let all = list.objects();
    let filter = &pallet.filter;
    let choices = |of: &dyn Fn(&Listed) -> String| -> Vec<(Option<String>, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        all.iter().for_each(|o| *counts.entry(of(o)).or_default() += 1);
        std::iter::once((None, all.len())).chain(counts.into_iter().map(|(name, n)| (Some(name), n))).collect()
    };
    let (kinds, storeys) = (choices(&|o| kind(o).to_string()), choices(&|o| o.storey.clone()));
    let now = |all: &[(Option<String>, usize)], chosen: &Option<String>| all.iter().find(|c| c.0 == *chosen).cloned();
    let (of_kind, of_storey) = (filter.clone(), filter.clone());
    let say_kind = |c: &(Option<String>, usize)| format!("{} ({})", c.0.as_deref().map_or_else(|| crate::tr!("cloud-compare", "every-type"), |k| short(k).to_string()), c.1);
    let say_storey = |c: &(Option<String>, usize)| {
        let name = match c.0.as_deref() {
            None => crate::tr!("cloud-compare", "every-storey"),
            Some("") => crate::tr!("cloud-compare", "without-storey"),
            Some(name) => name.to_string(),
        };
        format!("{name} ({})", c.1)
    };
    body = body
        .push(choice(crate::tr!("cloud-compare", "object-type"), now(&kinds, &filter.kind), kinds, say_kind, move |c| CloudCompareMsg::Filter(Filter { kind: c.0, ..of_kind.clone() })))
        .push(choice(crate::tr!("cloud-compare", "object-storey"), now(&storeys, &filter.storey), storeys, say_storey, move |c| CloudCompareMsg::Filter(Filter { storey: c.0, ..of_storey.clone() })));
    let of_name = filter.clone();
    let name = text_input(&crate::tr!("cloud-compare", "object-name-hint"), &filter.name).on_input(move |name| msg(CloudCompareMsg::Filter(Filter { name, ..of_name.clone() })));
    body = body.push(line(vec![container(label(crate::tr!("cloud-compare", "object-name"))).width(90).into(), name.padding([2, 6]).size(TEXT).width(Fill).into()]));
    let shown: Vec<&Listed> = all.iter().filter(|o| filter.takes(o)).collect();
    let mut rows = column![].spacing(2);
    for o in shown.iter().take(MOST_LISTED) {
        rows = rows.push(kit::form::check(words::object_name(o), list.chosen.contains(&o.step_id), Some(msg(CloudCompareMsg::Object(o.step_id)))));
    }
    if shown.len() > MOST_LISTED {
        rows = rows.push(small(crate::tr!("cloud-compare", "objects-more", count = (shown.len() - MOST_LISTED) as i64)));
    }
    body = body.push(kit::scroll_area_up_to(rows, LIST_HEIGHT));
    let some = !shown.is_empty();
    let count = shown.len() as i64;
    let chosen: usize = work.lists.values().map(|l| l.chosen.len()).sum();
    body.push(line(vec![
        kit::text_button(crate::tr!("cloud-compare", "choose-shown", count = count), some.then(|| msg(CloudCompareMsg::Shown(true))), false),
        kit::text_button(crate::tr!("cloud-compare", "drop-shown", count = count), some.then(|| msg(CloudCompareMsg::Shown(false))), false),
    ]))
    .push(line(vec![button(crate::tr!("cloud-compare", "pick-in-drawing"), CloudCompareMsg::PickObjects, false), button(crate::tr!("cloud-compare", "choose-none"), CloudCompareMsg::NoObjects, false)]))
    .push(label(crate::tr!("cloud-compare", "objects-chosen", count = chosen as i64)))
    .into()
}

fn what_view<'a>(pallet: &'a CloudCompare, work: &'a Work, seen: &Seen) -> Element<'a, Message> {
    let clouds: Vec<(Handle, String)> = seen.clouds.iter().map(|c| (c.handle, c.name.clone())).collect();
    let chosen = clouds.iter().find(|c| Some(c.0) == work.cloud).cloned();
    let mut list = column![
        choice(crate::tr!("cloud-compare", "cloud"), chosen, clouds, |c| c.1.clone(), |c| CloudCompareMsg::Cloud(c.0)),
        line(vec![
            container(label(crate::tr!("cloud-compare", "against"))).width(90).into(),
            button(crate::tr!("cloud-compare", "surface"), CloudCompareMsg::ByObjects(false), !work.by_objects),
            button(crate::tr!("cloud-compare", "ifc-objects"), CloudCompareMsg::ByObjects(true), work.by_objects),
        ]),
    ]
    .spacing(4);
    if work.by_objects {
        list = list.push(objects_view(pallet, work, seen));
    } else {
        list = list.push(choice(crate::tr!("cloud-compare", "surface"), work.surface.clone(), seen.surfaces.clone(), |s| s.1.clone(), |s| CloudCompareMsg::Surface(s.0, s.1)));
        if seen.surfaces.is_empty() {
            list = list.push(kit::form::hint(crate::tr!("cloud-compare", "no-surfaces"), true));
        }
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

fn way_view<'a>(typed: &Typed, objects: bool) -> Element<'a, Message> {
    let way = |way: Way| button(words::way_text(way, objects), CloudCompareMsg::Way(way), typed.way == way);
    let mut list = column![
        line(vec![way(Way::Square), way(Way::AlongNormal), way(Way::Height)]),
        small(words::way_hint(typed.way, objects)),
        field(typed, Field::Most, "m", String::new()),
        small(crate::tr!("cloud-compare", "most-hint")),
    ]
    .spacing(4);
    if typed.way != Way::AlongNormal {
        let facing = if objects { crate::tr!("cloud-compare", "facing-objects") } else { crate::tr!("cloud-compare", "facing") };
        list = list.push(kit::form::check(facing, typed.facing, Some(msg(CloudCompareMsg::Facing))));
        if objects && !typed.facing {
            list = list.push(kit::form::hint(crate::tr!("cloud-compare", "front-back"), true));
        }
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

fn colours_view<'a>(typed: &Typed, objects: bool) -> Element<'a, Message> {
    let unit = if typed.millimetres { "mm" } else { "m" };
    let schemes: Vec<Scheme> = Scheme::ALL.to_vec();
    let mut list = column![
        line(vec![
            button("mm".into(), CloudCompareMsg::Millimetres(true), typed.millimetres),
            button("m".into(), CloudCompareMsg::Millimetres(false), !typed.millimetres),
            gap(),
        ]),
        field_of(typed, Field::ToleranceAbove, unit, "0".into(), objects),
        field_of(typed, Field::ToleranceBelow, unit, "0".into(), objects),
        field_of(typed, Field::LimitsAbove, unit, String::new(), objects),
        field_of(typed, Field::LimitsBelow, unit, String::new(), objects),
        field(typed, Field::Step, unit, String::new()),
        small(crate::tr!("cloud-compare", "limits-hint")),
        choice(crate::tr!("cloud-compare", "colours"), Some(typed.scheme), schemes, |s| super::cutfill_map::scheme_name(*s).into_owned(), CloudCompareMsg::Scheme),
    ]
    .spacing(4);
    if typed.scheme == Scheme::RedBlue {
        let swap = if objects { crate::tr!("cloud-compare", "swap-objects") } else { crate::tr!("cloud-compare", "swap") };
        list = list.push(kit::form::check(swap, typed.swap, Some(msg(CloudCompareMsg::Swap))));
    }
    let decimals = if typed.millimetres { "0" } else { "3" };
    list.push(field(typed, Field::Decimals, "", decimals.into())).push(field(typed, Field::TextHeight, "", String::new())).into()
}

fn left_view<'a>(left: &[usize; Why::ALL.len()], objects: bool) -> Vec<Element<'a, Message>> {
    words::left_lines(left, objects).into_iter().map(small).collect()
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
                    body.push(line(vec![swatch(r.colour), label(r.text), small(words::side_text(r.side, p.objects)), gap(), small(count)]));
                }
            }
        }
        if d.left.iter().any(|n| *n > 0) || outcome.left_out() > 0 {
            body.push(line(vec![swatch(NOT_MEASURED), label(crate::tr!("cloud-compare", "left"))]));
            body.extend(left_view(&d.left, p.objects));
        }
        if let Some(of) = d.design.objects() {
            body.push(label(crate::tr!("cloud-compare", "by-object")));
            body.extend(words::object_lines(p, of).into_iter().map(small));
            body.extend(words::object_warnings(p, of).into_iter().map(|said| kit::form::hint(said, true)));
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
            body.extend(left_view(&n.left, false));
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
    let chosen = work.cloud.is_some() && work.design().is_some();
    let go = (chosen && wrong.is_none()).then(|| msg(CloudCompareMsg::Compare));
    let changed = pallet.changed();
    let mut list = column![line(vec![kit::text_button(crate::tr!("cloud-compare", "compare"), go, work.outcome.is_none() || seen.outdated || changed)])].spacing(4);
    if !chosen {
        list = list.push(kit::form::hint(crate::tr!("cloud-compare", "choose"), false));
    } else if let Some(wrong) = wrong {
        list = list.push(kit::form::hint(words::wrong_text(wrong, work.by_objects), true));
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
        part(crate::tr!("cloud-compare", "step-what"), what_view(pallet, work, seen)),
        container(classes_view(&pallet.typed, seen)).padding([4, 8]),
        part(crate::tr!("cloud-compare", "step-way"), way_view(&pallet.typed, work.by_objects)),
        container(normals_view(pallet, ready)).padding([4, 8]),
        part(crate::tr!("cloud-compare", "step-colours"), colours_view(&pallet.typed, work.by_objects)),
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
