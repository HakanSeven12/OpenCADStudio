//! The Align Point Cloud pallet (POINTCLOUDALIGN): fits one point cloud onto
//! clouds that are placed already. It floats beside the drawing, which stays
//! usable. Nothing in it changes the drawing until Accept.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use document::Handle;
use glam::DVec3;
use iced::widget::{column, container, row, text, text_input, Space};
use iced::{Color, Element, Fill, Theme};

use crate::modules::civil::cloud_align::run::{Answer, Fitted, Kept, Progress};
use crate::modules::civil::cloud_align::settings::{Setting, Settings, SETTINGS};
use crate::modules::civil::cloud_align::{NoStart, Pair, ScaleFrom, ScaleWhy, SliceKind, Start};
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};

#[path = "cloud_align_words.rs"]
pub mod words;

pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/modify_align.svg");

/// The colours of the three views: the clouds that stay, and the one that
/// moves.
pub const FIXED_COLOR: [u8; 3] = [70, 140, 255];
pub const MOVING_COLOR: [u8; 3] = [255, 80, 70];

/// The pallet. The settings stay for the next cloud.
#[derive(Debug, Default)]
pub struct CloudAlign {
    pub show: bool,
    pub settings: Settings,
    /// The setting typed last, as typed.
    pub typing: Option<(Setting, String)>,
    pub settings_open: bool,
    pub work: Option<Work>,
}

impl CloudAlign {
    /// The setting typed last does not read as a number it can have.
    fn mistyped(&self) -> bool {
        self.typing.as_ref().is_some_and(|(setting, typed)| number(typed) != Some(self.settings.get(*setting)))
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
}

/// What the third view shows of the cloud to move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Nothing,
    /// Where the picks put it.
    Start,
    /// Where the fit puts it: the place chosen.
    Answer,
}

/// The cloud being aligned in one drawing.
#[derive(Debug)]
pub struct Work {
    pub tab: u64,
    /// Tells the drawing from another one opened in the same tab.
    pub generation: u64,
    /// The length of a drawing unit.
    pub metres: f64,
    pub moving: Handle,
    pub onto: BTreeSet<Handle>,
    /// Where the scanners stood, in drawing units, by cloud.
    pub scanners: BTreeMap<Handle, DVec3>,
    pub pairs: Vec<Pair>,
    pub start: Result<Start, NoStart>,
    pub scale_from: ScaleFrom,
    pub scale_why: ScaleWhy,
    /// The combined factor where the picks put the cloud, when the drawing
    /// has a coordinate system.
    pub position_scale: Option<f64>,
    pub typed_scale: String,
    pub level_held: bool,
    pub nothing_moved: bool,
    pub running: Option<Running>,
    /// What the clouds were like when it started: an answer is only good for
    /// clouds that are still like that.
    pub marks: Vec<(Handle, String)>,
    /// The clouds made ready, kept while the window is open.
    pub kept: Kept,
    pub answer: Option<Answer>,
    /// The place chosen from several.
    pub chosen: Option<usize>,
    /// The loose directions were checked by eye.
    pub checked: bool,
    /// Why there is no answer any more, or none yet.
    pub said: Option<String>,
    pub shown: Shown,
    pub slice: SliceKind,
    /// The slice as typed, in drawing units and degrees.
    pub slice_at: String,
    pub slice_thick: String,
    pub slice_bearing: String,
    /// The place or the bearing of the slice was typed: the picks no longer
    /// set it.
    pub slice_typed: bool,
    /// The clouds in their own colours, for picking.
    pub scan_colors: bool,
}

impl Work {
    pub fn new(tab: u64, metres: f64, moving: Handle, onto: BTreeSet<Handle>) -> Self {
        Self {
            tab,
            generation: 0,
            metres,
            moving,
            onto,
            scanners: BTreeMap::new(),
            pairs: Vec::new(),
            start: Err(NoStart::TooFew),
            scale_from: ScaleFrom::Typed,
            scale_why: ScaleWhy::NoSystem,
            position_scale: None,
            typed_scale: String::new(),
            level_held: true,
            nothing_moved: false,
            running: None,
            marks: Vec::new(),
            kept: Kept::default(),
            answer: None,
            chosen: None,
            checked: false,
            said: None,
            shown: Shown::Nothing,
            slice: SliceKind::Plan,
            slice_at: String::new(),
            slice_thick: String::new(),
            slice_bearing: String::new(),
            slice_typed: false,
            scan_colors: false,
        }
    }

    /// The plan scale the fit holds; none while it does not read.
    pub fn scale(&self) -> Option<f64> {
        match self.scale_from {
            ScaleFrom::AsItIs => Some(1.0),
            ScaleFrom::Position => self.position_scale,
            ScaleFrom::Typed => number(&self.typed_scale),
        }
        .filter(|scale| *scale > 0.0)
    }

    /// The place on show in the answer: the one found, or the one chosen.
    pub fn fitted(&self) -> Option<&Fitted> {
        match self.answer.as_ref()? {
            Answer::Fits { fit, .. } => Some(fit),
            Answer::Places { places, .. } => places.get(self.chosen?),
            Answer::Refused(_) => None,
        }
    }

    /// The place Accept would take: one that is chosen, with its loose
    /// directions checked.
    pub fn acceptable(&self) -> Option<&Fitted> {
        self.fitted().filter(|fit| self.running.is_none() && (fit.loose.is_empty() || self.checked))
    }

    /// The place was one of several and chosen by hand.
    pub fn by_hand(&self) -> bool {
        matches!(self.answer, Some(Answer::Places { .. }))
    }

    /// Something the answer hangs on was changed: it is no longer true, and a
    /// run under way is for nothing.
    pub fn forget_answer(&mut self, why: Option<String>) {
        self.stop();
        self.answer = None;
        self.chosen = None;
        self.checked = false;
        self.said = why;
        if self.shown == Shown::Answer {
            self.shown = Shown::Nothing;
        }
    }

    /// Stops the run under way.
    pub fn stop(&mut self) -> bool {
        let Some(running) = self.running.take() else { return false };
        running.progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        true
    }
}

/// A plain number as typed in the pallet.
pub fn number(typed: &str) -> Option<f64> {
    use crate::entities::common::{parse_prop, PropKind};
    parse_prop(typed, PropKind::Factor).filter(|v| v.is_finite())
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloudAlignMsg {
    Move(Handle),
    Onto(Handle),
    Pick,
    Remove(usize),
    ShowStart,
    Scale(ScaleFrom),
    ScaleText(String),
    Level(bool),
    Scanner(Handle),
    NoScanner(Handle),
    NothingMoved,
    SettingsOpen,
    Setting(Setting, String),
    Align,
    Cancel,
    /// The run of this number ended.
    Finished(u64),
    Choose(usize),
    NoneOfThese,
    Checked,
    Slice(SliceKind),
    SliceAt(String),
    SliceThick(String),
    SliceBearing(String),
    Colors,
    Accept,
    Close,
}

fn msg(m: CloudAlignMsg) -> Message {
    Message::CloudAlign(m)
}

/// A cloud as the pallet lists it.
pub struct Listed {
    pub handle: Handle,
    pub name: String,
    pub georeferenced: bool,
}

/// The point clouds of a drawing, as the pallet lists them.
pub fn listed(document: &document::Document) -> Vec<Listed> {
    let cloud = |entity: &document::EntityType| {
        let document::EntityType::Extended(extended) = entity else { return None };
        let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data else { return None };
        let common = entity.common();
        let name = if data.name.is_empty() { format!("{:X}", common.handle.value()) } else { data.name.clone() };
        let georeferenced = crate::entities::point_cloud_state::CloudState::of(common).georeferenced;
        Some(Listed { handle: common.handle, name, georeferenced })
    };
    document.entities().filter_map(cloud).collect()
}

pub(super) const TEXT: f32 = 12.0;
const SMALL: f32 = 11.0;
/// The most the answer takes of the height of the pallet.
const ANSWER_HEIGHT: f32 = 300.0;

pub(super) fn label<'a>(value: impl Into<String>) -> Element<'a, Message> {
    text(value.into()).size(TEXT).into()
}

pub(super) fn small<'a>(value: impl Into<String>) -> Element<'a, Message> {
    text(value.into())
        .size(SMALL)
        .style(|theme: &Theme| iced::widget::text::Style { color: Some(chrome::muted(theme)) })
        .into()
}

fn field<'a>(value: &str, width: f32, on: impl Fn(String) -> CloudAlignMsg + 'a) -> Element<'a, Message> {
    text_input("", value).on_input(move |v| msg(on(v))).padding([2, 6]).size(TEXT).width(width).into()
}

pub(super) fn line<'a>(items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    row(items).spacing(6).align_y(iced::Center).into()
}

pub(super) fn gap<'a>() -> Element<'a, Message> {
    Space::new().width(Fill).into()
}

pub(super) fn swatch<'a>(color: [u8; 3]) -> Element<'a, Message> {
    let color = Color::from_rgb8(color[0], color[1], color[2]);
    container(Space::new().width(10).height(10))
        .style(move |_: &Theme| container::Style { background: Some(color.into()), ..Default::default() })
        .into()
}

/// How an answer looks: its colour, its sign and its heading.
pub(super) struct Look {
    pub(super) color: fn(&Theme) -> Color,
    pub(super) sign: &'static str,
    pub(super) heading: String,
}

/// The green of the theme, light enough to read on a pallet.
pub(super) fn green(theme: &Theme) -> Color {
    chrome::mix(chrome::success(theme), chrome::text(theme), 0.4)
}

pub(super) fn orange(theme: &Theme) -> Color {
    chrome::mix(chrome::warning(theme), chrome::danger(theme), 0.5)
}

pub(super) fn answer_box<'a>(look: Look, body: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let color = look.color;
    let head = row![
        text(look.sign).size(18).style(move |theme: &Theme| iced::widget::text::Style { color: Some(color(theme)) }),
        text(look.heading).size(13).font(kit::SEMIBOLD).style(move |theme: &Theme| iced::widget::text::Style { color: Some(color(theme)) }),
    ]
    .spacing(8)
    .align_y(iced::Center);
    container(column![head].extend(body).spacing(4))
        .width(Fill)
        .padding(8)
        .style(move |theme: &Theme| container::Style {
            border: iced::Border { color: color(theme), width: 2.0, radius: 0.0.into() },
            ..Default::default()
        })
        .into()
}

fn notes<'a>(notes: &[ocs_cloud_align::fine_fit::Note]) -> Vec<Element<'a, Message>> {
    notes.iter().map(|note| small(words::note_text(note))).collect()
}

/// The loose directions and the tick that says they were checked.
fn loose<'a>(work: &Work, fit: &Fitted) -> Vec<Element<'a, Message>> {
    let mut body: Vec<Element<'a, Message>> = fit.loose.iter().map(|w| label(words::loose_text(w))).collect();
    if !body.is_empty() {
        body.push(kit::form::check(crate::tr!("cloud-align", "checked"), work.checked, Some(msg(CloudAlignMsg::Checked))));
    }
    body
}

fn place_line(fit: &Fitted, number: Option<usize>) -> String {
    let picks = fit.from_picks.map_or_else(String::new, words::length);
    let overlap = format!("{:.0} %", fit.overlap * 100.0);
    match number {
        Some(number) => crate::tr!("cloud-align", "place-row", number = number as i64, picks = picks, overlap = overlap),
        None => crate::tr!("cloud-align", "worse-row", picks = picks, overlap = overlap),
    }
}

fn answer_view<'a>(work: &'a Work, answer: &'a Answer) -> Element<'a, Message> {
    match answer {
        Answer::Fits { fit, notes: said } => {
            let look = if fit.loose.is_empty() {
                Look { color: green, sign: "✓", heading: crate::tr!("cloud-align", "fits") }
            } else {
                Look { color: chrome::warning, sign: "→", heading: crate::tr!("cloud-align", "fits-loose") }
            };
            let mut body = vec![label(words::accuracy_text(fit)), label(words::quality_text(fit))];
            body.extend(loose(work, fit));
            body.extend(notes(said));
            answer_box(look, body)
        }
        Answer::Places { places, worse, scanners_known, near_picks } => {
            let look = Look { color: orange, sign: "?", heading: crate::tr!("cloud-align", "several", count = places.len() as i64) };
            let mut body = vec![label(crate::tr!("cloud-align", "may-be-missing"))];
            if !scanners_known {
                body.push(label(crate::tr!("cloud-align", "scanners-not-known")));
            }
            for (k, place) in places.iter().enumerate() {
                let mut name = place_line(place, Some(k + 1));
                if *near_picks == Some(k) {
                    name = format!("{name} {}", crate::tr!("cloud-align", "near-picks"));
                }
                body.push(line(vec![kit::text_button(name, Some(msg(CloudAlignMsg::Choose(k))), work.chosen == Some(k))]));
            }
            body.push(line(vec![kit::text_button(crate::tr!("cloud-align", "none-of-these"), Some(msg(CloudAlignMsg::NoneOfThese)), false)]));
            if let Some(fit) = work.fitted() {
                body.push(label(words::accuracy_text(fit)));
                body.push(label(words::quality_text(fit)));
                body.extend(loose(work, fit));
                body.push(small(crate::tr!("cloud-align", "by-hand-note")));
            }
            if !worse.is_empty() {
                body.push(small(crate::tr!("cloud-align", "clearly-worse")));
                body.extend(worse.iter().map(|place| small(place_line(place, None))));
            }
            answer_box(look, body)
        }
        Answer::Refused(refusal) => {
            let look = Look { color: chrome::danger, sign: "×", heading: crate::tr!("cloud-align", "refused") };
            answer_box(look, vec![label(words::refusal_text(refusal)), small(words::advice_text(refusal))])
        }
    }
}

fn clouds_view<'a>(work: &Work, clouds: &[Listed]) -> Element<'a, Message> {
    let mut list = column![line(vec![swatch(MOVING_COLOR), label(crate::tr!("cloud-align", "move"))])].spacing(3);
    for cloud in clouds.iter().filter(|c| c.handle == work.moving || !c.georeferenced) {
        list = list.push(line(vec![kit::text_button(cloud.name.clone(), Some(msg(CloudAlignMsg::Move(cloud.handle))), cloud.handle == work.moving)]));
    }
    list = list.push(line(vec![swatch(FIXED_COLOR), label(crate::tr!("cloud-align", "onto"))]));
    let others: Vec<&Listed> = clouds.iter().filter(|c| c.handle != work.moving).collect();
    if others.is_empty() {
        list = list.push(small(crate::tr!("cloud-align", "no-others")));
    }
    for cloud in others {
        let on = work.onto.contains(&cloud.handle);
        list = list.push(kit::form::check(cloud.name.clone(), on, Some(msg(CloudAlignMsg::Onto(cloud.handle)))));
    }
    list.into()
}

fn points_view<'a>(work: &Work) -> Element<'a, Message> {
    let mut list = column![].spacing(3);
    let misses = work.start.as_ref().map(|s| s.misses.clone()).unwrap_or_default();
    for (k, pair) in work.pairs.iter().enumerate() {
        let state = match (pair.fixed, pair.moving) {
            (Some(_), Some(_)) => misses.get(k).copied().flatten().map_or_else(|| crate::tr!("cloud-align", "picked"), |m| crate::tr!("cloud-align", "misses-by", miss = words::length(m * work.metres))),
            (Some(_), None) => crate::tr!("cloud-align", "wants-moving"),
            _ => crate::tr!("cloud-align", "wants-fixed"),
        };
        list = list.push(line(vec![label(format!("{}:  {state}", k + 1)), gap(), kit::text_button(crate::tr!("cloud-align", "remove"), Some(msg(CloudAlignMsg::Remove(k))), false)]));
    }
    let start = work.start.is_ok();
    list = list.push(line(vec![
        kit::text_button(crate::tr!("cloud-align", "pick"), Some(msg(CloudAlignMsg::Pick)), work.start.is_err()),
        kit::text_button(crate::tr!("cloud-align", "show-start"), start.then(|| msg(CloudAlignMsg::ShowStart)), work.shown == Shown::Start),
    ]));
    if let Err(why) = work.start {
        list = list.push(small(words::no_start_text(why)));
    }
    list.push(small(crate::tr!("cloud-align", "picks-are-rough"))).into()
}

fn scale_view<'a>(work: &Work) -> Element<'a, Message> {
    let choice = |name: String, from: ScaleFrom, enabled: bool| {
        kit::text_button(name, enabled.then(|| msg(CloudAlignMsg::Scale(from))), work.scale_from == from)
    };
    let position = work.position_scale.map_or_else(
        || crate::tr!("cloud-align", "scale-position"),
        |v| format!("{} {v:.8}", crate::tr!("cloud-align", "scale-position")),
    );
    let mut list = column![
        line(vec![choice(position, ScaleFrom::Position, work.scale_why != ScaleWhy::NoSystem)]),
        line(vec![choice(crate::tr!("cloud-align", "scale-typed"), ScaleFrom::Typed, true), field(&work.typed_scale, 110.0, CloudAlignMsg::ScaleText)]),
        line(vec![choice(crate::tr!("cloud-align", "scale-as-is"), ScaleFrom::AsItIs, true)]),
        small(words::scale_why_text(work.scale_why)),
    ]
    .spacing(3);
    if work.scale().is_none() {
        let wants = if work.scale_from == ScaleFrom::Typed { crate::tr!("cloud-align", "type-scale") } else { crate::tr!("cloud-align", "scale-after-picks") };
        list = list.push(kit::form::hint(wants, work.scale_from == ScaleFrom::Typed));
    }
    list.push(small(crate::tr!("cloud-align", "plan-only"))).into()
}

fn level_view<'a>(work: &Work, clouds: &[Listed]) -> Element<'a, Message> {
    let mut list = column![
        line(vec![
            kit::text_button(crate::tr!("cloud-align", "hold-level"), Some(msg(CloudAlignMsg::Level(true))), work.level_held),
            kit::text_button(crate::tr!("cloud-align", "free-level"), Some(msg(CloudAlignMsg::Level(false))), !work.level_held),
        ]),
        label(crate::tr!("cloud-align", "scanner-stood")),
    ]
    .spacing(3);
    for cloud in clouds.iter().filter(|c| c.handle == work.moving || work.onto.contains(&c.handle)) {
        let known = work.scanners.get(&cloud.handle);
        let state = known.map_or_else(|| crate::tr!("cloud-align", "not-known"), |p| format!("{:.2}, {:.2}, {:.2}", p.x, p.y, p.z));
        list = list.push(line(vec![
            small(format!("{}: {state}", cloud.name)),
            gap(),
            kit::text_button(crate::tr!("cloud-align", "pick"), Some(msg(CloudAlignMsg::Scanner(cloud.handle))), false),
            kit::text_button(crate::tr!("cloud-align", "not-known"), known.map(|_| msg(CloudAlignMsg::NoScanner(cloud.handle))), false),
        ]));
    }
    list.push(small(crate::tr!("cloud-align", "scanner-why")))
        .push(kit::form::check(crate::tr!("cloud-align", "nothing-moved"), work.nothing_moved, Some(msg(CloudAlignMsg::NothingMoved))))
        .push(small(crate::tr!("cloud-align", "nothing-moved-why")))
        .into()
}

fn settings_view<'a>(pallet: &CloudAlign) -> Element<'a, Message> {
    let mut list = column![kit::category_bar(crate::t!("Settings").into_owned(), !pallet.settings_open, msg(CloudAlignMsg::SettingsOpen))].spacing(3);
    if pallet.settings_open {
        for (setting, unit, _) in SETTINGS {
            let typed = pallet.typing.as_ref().filter(|(typing, _)| typing == setting).map(|(_, typed)| typed.clone());
            let bad = typed.is_some() && pallet.mistyped();
            let value = typed.unwrap_or_else(|| pallet.settings.get(*setting).to_string());
            let setting = *setting;
            let name = container(label(words::setting_text(setting))).width(Fill);
            let unit = container(small(if bad { "!".to_string() } else { unit.symbol().to_string() })).width(34);
            list = list.push(line(vec![name.into(), field(&value, 80.0, move |v| CloudAlignMsg::Setting(setting, v)), unit.into()]));
        }
    }
    list.into()
}

fn slice_view<'a>(work: &Work) -> Element<'a, Message> {
    let kind = |name: String, kind: SliceKind| kit::text_button(name, Some(msg(CloudAlignMsg::Slice(kind))), work.slice == kind);
    let at = if work.slice == SliceKind::Plan { crate::tr!("cloud-align", "slice-height") } else { crate::tr!("cloud-align", "slice-offset") };
    let mut list = column![
        line(vec![
            kind(crate::tr!("cloud-align", "slice-plan"), SliceKind::Plan),
            kind(crate::tr!("cloud-align", "slice-along"), SliceKind::Along),
            kind(crate::tr!("cloud-align", "slice-across"), SliceKind::Across),
        ]),
        line(vec![
            label(at),
            field(&work.slice_at, 80.0, CloudAlignMsg::SliceAt),
            label(crate::tr!("cloud-align", "slice-thick")),
            field(&work.slice_thick, 60.0, CloudAlignMsg::SliceThick),
        ]),
    ]
    .spacing(3);
    if work.slice != SliceKind::Plan {
        list = list.push(line(vec![label(crate::tr!("cloud-align", "slice-bearing")), field(&work.slice_bearing, 80.0, CloudAlignMsg::SliceBearing)]));
    }
    list.push(kit::form::check(crate::tr!("cloud-align", "scan-colors"), work.scan_colors, Some(msg(CloudAlignMsg::Colors)))).into()
}

fn run_view<'a>(pallet: &'a CloudAlign, work: &'a Work) -> Element<'a, Message> {
    if let Some(running) = &work.running {
        let percent = running.progress.percent.load(std::sync::atomic::Ordering::Relaxed);
        let bar = iced::widget::progress_bar(0.0..=100.0, f32::from(percent)).girth(8);
        return column![
            line(vec![label(format!("{percent} %  {}", words::stage_text(running.progress.stage()))), gap(), kit::text_button(crate::t!("Cancel").into_owned(), Some(msg(CloudAlignMsg::Cancel)), false)]),
            bar
        ]
        .spacing(4)
        .into();
    }
    let ready = work.start.is_ok() && work.scale().is_some() && !work.onto.is_empty() && !pallet.mistyped() && pallet.settings.in_order();
    let mut list = column![line(vec![kit::text_button(crate::tr!("cloud-align", "align"), ready.then(|| msg(CloudAlignMsg::Align)), ready && work.answer.is_none())])].spacing(4);
    if work.onto.is_empty() {
        list = list.push(small(crate::tr!("cloud-align", "tick-onto")));
    }
    if pallet.mistyped() || !pallet.settings.in_order() {
        list = list.push(kit::form::hint(crate::tr!("cloud-align", "check-settings"), true));
    }
    if let Some(said) = &work.said {
        list = list.push(label(said.clone()));
    }
    if let Some(answer) = &work.answer {
        list = list.push(answer_view(work, answer));
    }
    list.into()
}

/// The pallet over the drawing `tab`, whose point clouds are `clouds`.
pub fn view<'a>(pallet: &'a CloudAlign, tab: u64, clouds: &[Listed], width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::CloudAlign, crate::t!("Align Point Cloud").into_owned(), chrome);
    let Some(work) = &pallet.work else {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-align", "start-hint")), width);
    };
    if work.tab != tab {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-align", "other-drawing")), width);
    }
    let part = |title: String, body: Element<'a, Message>| column![kit::form::section(title), container(body).padding([4, 8])];
    let body = column![
        container(clouds_view(work, clouds)).padding([4, 8]),
        part(crate::tr!("cloud-align", "step-points"), points_view(work)),
        part(crate::tr!("cloud-align", "step-scale"), scale_view(work)),
        part(crate::tr!("cloud-align", "step-level"), level_view(work, clouds)),
        container(settings_view(pallet)).padding([4, 8]),
        part(crate::tr!("cloud-align", "slice"), slice_view(work)),
    ]
    .spacing(km::TOOL_GAP);
    // Align and its answer stay in sight, whatever is scrolled above them
    let answer = kit::scroll_area_up_to(part(crate::tr!("cloud-align", "step-align"), run_view(pallet, work)), ANSWER_HEIGHT);
    let footer = kit::form::footer(vec![
        kit::text_button(crate::tr!("cloud-align", "accept"), work.acceptable().map(|_| msg(CloudAlignMsg::Accept)), true),
        kit::text_button(crate::t!("Close").into_owned(), Some(msg(CloudAlignMsg::Close)), false),
    ]);
    kit::palette(title_bar, column![container(kit::scroll_area(body)).height(Fill), answer, footer], width)
}
