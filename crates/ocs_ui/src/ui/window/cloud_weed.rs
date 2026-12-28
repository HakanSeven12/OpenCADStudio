//! The Weed Point Cloud pallet (POINTCLOUDWEED): a copy of a placed point cloud
//! with a typed spacing between its points, as a new LAS file. It floats beside
//! the drawing, which stays usable. The file of the cloud is never changed.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use document::Handle;
use iced::widget::{column, container, pick_list, text_input};
use iced::{Element, Fill};
use ocs_cloud_align::weed::Rule;

use super::cloud_align::{answer_box, gap, green, label, line, small, swatch, Look, TEXT};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_weed::run::Answer;
use crate::modules::civil::cloud_weed::settings::{Field, Typed};
use crate::scene::model::point_cloud::classes;
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};

#[path = "cloud_weed_words.rs"]
pub mod words;
use words::count;

pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/cloud_weed.svg");

/// What becomes of the cloud that was weeded, in the drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Original {
    #[default]
    Keep,
    /// Its switch in the Point Cloud Manager is turned off.
    Hide,
    Detach,
}

/// The pallet. What is typed stays for the next cloud.
#[derive(Debug, Default)]
pub struct CloudWeed {
    pub show: bool,
    pub typed: Typed,
    pub original: Original,
    pub work: Option<Work>,
}

/// What a run hands back: nothing yet, stopped, or its answer.
pub type Slot = Arc<Mutex<Option<Option<Answer>>>>;

/// A run in the background.
#[derive(Debug)]
pub struct Running {
    pub id: u64,
    pub progress: Arc<Progress>,
    pub answer: Slot,
    /// The cloud that is weeded, its file, and what becomes of it.
    pub cloud: Handle,
    pub source: PathBuf,
    pub original: Original,
}

/// The classes of a cloud with their points, and the state they are of.
pub type Counted = (PathBuf, u64, Arc<Vec<(u8, usize)>>);

/// The weeding in one drawing.
#[derive(Debug)]
pub struct Work {
    pub tab: u64,
    /// Tells the drawing from another one opened in the same tab.
    pub generation: u64,
    /// The length of a drawing unit.
    pub metres: f64,
    pub cloud: Option<Handle>,
    /// The new file, as proposed or typed.
    pub to: String,
    pub to_typed: bool,
    /// There is a file of that name already.
    pub exists: bool,
    pub write_over: bool,
    pub running: Option<Running>,
    /// What the last run came to, as it is told.
    pub told: Option<Told>,
    /// What there is to say beside that.
    pub said: Option<String>,
    pub counted: std::cell::RefCell<Option<Counted>>,
}

impl Work {
    pub fn new(tab: u64, generation: u64, metres: f64) -> Self {
        Self { tab, generation, metres, cloud: None, to: String::new(), to_typed: false, exists: false, write_over: false, running: None, told: None, said: None, counted: Default::default() }
    }

    /// Stops the run under way.
    pub fn stop(&mut self) -> bool {
        let Some(running) = self.running.take() else { return false };
        running.progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        true
    }
}

/// An answer in lines, and what is to be looked at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// It was a copy with every point.
    pub every: bool,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloudWeedMsg {
    Cloud(Handle),
    /// Every point stays, or the cloud is weeded.
    Every,
    Millimetres(bool),
    Field(Field, String),
    Rule(u8, Rule),
    Original(Original),
    To(String),
    Browse,
    /// The file chosen; the system asked before it gave one that is there.
    ToFile(Option<PathBuf>),
    WriteOver,
    Weed,
    Cancel,
    /// The run of this number ended.
    Finished(u64),
    Close,
}

fn msg(m: CloudWeedMsg) -> Message {
    Message::CloudWeed(m)
}

/// Why a cloud cannot be weeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// Its file is not found.
    Missing,
    /// It is no LAS file.
    NotLas,
}

/// What the drawing says beside the pallet itself.
pub struct Seen {
    pub clouds: Vec<super::cloud_align::Listed>,
    pub unfit: Option<Unfit>,
    /// The points in the file, when it has been read.
    pub points: Option<u64>,
    /// The classes of the cloud with their points; none when it has no classes.
    pub classes: Arc<Vec<(u8, usize)>>,
}

const FIELD: f32 = 110.0;
/// The most the answer takes of the height of the pallet.
const ANSWER_HEIGHT: f32 = 380.0;

fn button<'a>(name: String, m: CloudWeedMsg, on: bool) -> Element<'a, Message> {
    kit::text_button(name, Some(msg(m)), on)
}

/// A field with its name and its unit; what is proposed shows in it while it is
/// empty.
fn field<'a>(typed: &Typed, field: Field, unit: &'static str) -> Element<'a, Message> {
    let proposed = typed.proposed(field).unwrap_or_default();
    let input = text_input(&proposed, typed.get(field)).on_input(move |v| msg(CloudWeedMsg::Field(field, v)));
    line(vec![container(label(words::field_text(field))).width(Fill).into(), input.padding([2, 6]).size(TEXT).width(FIELD).into(), container(small(unit)).width(24).into()])
}

fn cloud_view<'a>(work: &Work, seen: &Seen) -> Element<'a, Message> {
    let clouds: Vec<(Handle, String)> = seen.clouds.iter().map(|c| (c.handle, c.name.clone())).collect();
    let chosen = clouds.iter().find(|c| Some(c.0) == work.cloud).cloned();
    let list = pick_list(chosen, clouds, |c: &(Handle, String)| c.1.clone()).on_select(|c| msg(CloudWeedMsg::Cloud(c.0))).text_size(TEXT).width(Fill);
    let mut body = column![line(vec![container(label(crate::tr!("cloud-weed", "cloud"))).width(90).into(), list.into()])].spacing(4);
    if let Some(points) = seen.points {
        body = body.push(small(crate::tr!("cloud-weed", "points-now", count = count(points as usize))));
    }
    if let Some(unfit) = seen.unfit {
        body = body.push(kit::form::hint(words::unfit_text(unfit), true));
    }
    body.into()
}

fn spacing_view<'a>(typed: &Typed) -> Element<'a, Message> {
    let every = kit::form::check(crate::tr!("cloud-weed", "every"), typed.every, Some(msg(CloudWeedMsg::Every)));
    if typed.every {
        return column![every, small(crate::tr!("cloud-weed", "every-hint"))].spacing(4).into();
    }
    let unit = if typed.millimetres { "mm" } else { "m" };
    let mut list = column![
        every,
        line(vec![button("mm".into(), CloudWeedMsg::Millimetres(true), typed.millimetres), button("m".into(), CloudWeedMsg::Millimetres(false), !typed.millimetres), gap()]),
        field(typed, Field::Spacing, unit),
        small(crate::tr!("cloud-weed", "spacing-hint")),
        field(typed, Field::EdgeSpacing, unit),
        small(crate::tr!("cloud-weed", "edge-hint")),
    ]
    .spacing(4);
    if typed.with_edges() {
        list = list.push(field(typed, Field::Radius, unit)).push(field(typed, Field::Flat, "%")).push(small(crate::tr!("cloud-weed", "flat-hint")));
    }
    list.into()
}

/// A rule with its name, for the list to choose from.
#[derive(Clone, PartialEq)]
struct Named(Rule, String);

fn classes_view<'a>(typed: &Typed, seen: &Seen) -> Element<'a, Message> {
    let edges = typed.with_edges();
    let mut list = column![].spacing(4);
    if edges && !typed.every {
        list = list.push(kit::form::hint(crate::tr!("cloud-weed", "plants"), false));
    }
    if seen.classes.is_empty() {
        return list.push(small(crate::tr!("cloud-weed", "no-classes"))).into();
    }
    let all = [Rule::Edges, Rule::Coarse, Rule::Fine, Rule::LeftOut];
    // with one spacing there is nothing to choose but in or out
    let offered: Vec<Named> = all.into_iter().filter(|r| edges || matches!(r, Rule::Edges | Rule::LeftOut)).map(|r| Named(r, words::rule_text(r, edges))).collect();
    for (class, points) in seen.classes.iter().copied() {
        let named = [swatch(classes::color(class)), label(words::class_text(class)), gap(), small(count(points))];
        if typed.every {
            list = list.push(line(named.into()));
            continue;
        }
        let rule = typed.rules[usize::from(class)];
        let rule = if edges || rule == Rule::LeftOut { rule } else { Rule::Edges };
        let chosen = offered.iter().find(|n| n.0 == rule).cloned();
        let choice = pick_list(chosen, offered.clone(), |n: &Named| n.1.clone()).on_select(move |n| msg(CloudWeedMsg::Rule(class, n.0))).text_size(TEXT).width(130);
        list = list.push(line(named.into_iter().chain([choice.into()]).collect()));
    }
    list.into()
}

fn file_view<'a>(pallet: &CloudWeed, work: &Work) -> Element<'a, Message> {
    let input = text_input("", &work.to).on_input(|v| msg(CloudWeedMsg::To(v))).padding([2, 6]).size(TEXT).width(Fill);
    let mut list = column![line(vec![input.into(), button(crate::t!("Browse...").into_owned(), CloudWeedMsg::Browse, false)])].spacing(4);
    if work.exists {
        list = list.push(kit::form::check(crate::tr!("cloud-weed", "write-over"), work.write_over, Some(msg(CloudWeedMsg::WriteOver))));
    }
    let original = |o: Original| button(words::original_text(o), CloudWeedMsg::Original(o), pallet.original == o);
    list.push(line(vec![container(label(crate::tr!("cloud-weed", "original"))).width(90).into(), original(Original::Keep), original(Original::Hide), original(Original::Detach)]))
        .push(small(crate::tr!("cloud-weed", "original-hint")))
        .into()
}

fn run_view<'a>(pallet: &CloudWeed, work: &Work, seen: &Seen) -> Element<'a, Message> {
    if let Some(running) = &work.running {
        let percent = running.progress.percent.load(std::sync::atomic::Ordering::Relaxed);
        let bar = iced::widget::progress_bar(0.0..=100.0, f32::from(percent)).girth(8);
        let cancel = button(crate::t!("Cancel").into_owned(), CloudWeedMsg::Cancel, false);
        return column![line(vec![label(format!("{percent} %  {}", words::stage_text(running.progress.stage()))), gap(), cancel]), bar].spacing(4).into();
    }
    let wrong = pallet.typed.wanted().err();
    let named = !work.to.trim().is_empty() && (!work.exists || work.write_over);
    let ready = work.cloud.is_some() && seen.unfit.is_none() && wrong.is_none() && named;
    let mut list = column![line(vec![kit::text_button(if pallet.typed.every { crate::tr!("cloud-weed", "copy") } else { crate::tr!("cloud-weed", "weed") }, ready.then(|| msg(CloudWeedMsg::Weed)), true)])].spacing(4);
    if work.cloud.is_none() {
        list = list.push(kit::form::hint(crate::tr!("cloud-weed", "choose"), false));
    } else if let Some(wrong) = wrong {
        list = list.push(kit::form::hint(words::wrong_text(wrong), true));
    } else if work.exists && !work.write_over {
        list = list.push(kit::form::hint(crate::tr!("cloud-weed", "exists"), true));
    }
    if let Some(said) = &work.said {
        list = list.push(label(said.clone()));
    }
    if let Some(told) = &work.told {
        let mut body: Vec<Element<'a, Message>> = told.lines.iter().map(|l| label(l.clone())).collect();
        body.extend(told.warnings.iter().map(|w| kit::form::hint(w.clone(), true)));
        let heading = if told.every { crate::tr!("cloud-weed", "copied") } else { crate::tr!("cloud-weed", "weeded") };
        let look = if told.warnings.is_empty() { Look { color: green, sign: "✓", heading } } else { Look { color: chrome::warning, sign: "!", heading } };
        list = list.push(answer_box(look, body));
    }
    list.into()
}

/// The pallet over the drawing `tab`.
pub fn view<'a>(pallet: &'a CloudWeed, tab: u64, seen: &Seen, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::CloudWeed, crate::t!("Weed Point Cloud").into_owned(), chrome);
    let Some(work) = &pallet.work else {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-weed", "start-hint")), width);
    };
    if work.tab != tab {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-weed", "other-drawing")), width);
    }
    let part = |title: String, body: Element<'a, Message>| column![kit::form::section(title), container(body).padding([4, 8])];
    let body = column![
        part(crate::tr!("cloud-weed", "step-cloud"), cloud_view(work, seen)),
        part(crate::tr!("cloud-weed", "step-spacing"), spacing_view(&pallet.typed)),
        part(crate::tr!("cloud-weed", "step-classes"), classes_view(&pallet.typed, seen)),
        part(crate::tr!("cloud-weed", "step-file"), file_view(pallet, work)),
    ]
    .spacing(km::TOOL_GAP);
    // Weed and its answer stay in sight, whatever is scrolled above them
    let answer = kit::scroll_area_up_to(part(crate::tr!("cloud-weed", "step-weed"), run_view(pallet, work, seen)), ANSWER_HEIGHT);
    let footer = kit::form::footer(vec![button(crate::t!("Close").into_owned(), CloudWeedMsg::Close, false)]);
    kit::palette(title_bar, column![container(kit::scroll_area(body)).height(Fill), answer, footer], width)
}
